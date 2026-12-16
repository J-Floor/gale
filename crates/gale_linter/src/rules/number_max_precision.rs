use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{
  Accept, InvalidOption, Matchers, Setting, is_object_of_non_negative_integers,
};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "number-max-precision";

declare_rule! {
  /// Reports numbers with more than 4 decimal places.
  ///
  /// Equivalent to Stylelint's `number-max-precision` rule (default: 4).
  pub struct NumberMaxPrecision => NumberMaxPrecisionCheck {
    name: NAME,
    description: "Limit the number of decimal places allowed in numbers",
    default_severity: Warning,
  }
}

/// `number-max-precision` as configured.
pub struct NumberMaxPrecisionCheck {
  /// The most decimal places a number may have.
  max: usize,
  /// Declarations of these properties are skipped.
  ignore_properties: Matchers,
  /// Numbers with these units are skipped (`%` for a percentage).
  ignore_units: Matchers,
  /// The precision inside each named function, in the config's order.
  inside_functions: Vec<(String, usize)>,
}

/// The precision allowed when the config gives none.
const MAX_PRECISION: usize = 4;

impl NumberMaxPrecisionCheck {
  /// Stylelint's options: a whole number of zero or more, then
  /// `ignoreProperties`, `ignoreUnits` and `insideFunctions`.  Gale reads no
  /// number as 4.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let max = options.primary_number(&[Accept::NonNegativeInteger]);
    let ignore_properties = options.strings("ignoreProperties");
    let ignore_units = options.strings("ignoreUnits");
    let inside_functions = options
      .value(
        "insideFunctions",
        &[Accept::Test(is_object_of_non_negative_integers)],
      )
      .and_then(|value| value.as_object())
      .map(|map| {
        map
          .iter()
          .filter_map(|(name, precision)| Some((name.clone(), precision.as_u64()? as usize)))
          .collect()
      })
      .unwrap_or_default();
    options.finish()?;
    Ok(Self {
      max: max.map_or(MAX_PRECISION, |max| max as usize),
      ignore_properties: Matchers::new(&ignore_properties),
      ignore_units: Matchers::new(&ignore_units),
      inside_functions,
    })
  }

  /// `precisionInsideFunction`: the precision for the children of `name`.
  fn precision_inside(&self, name: &str, current: usize) -> usize {
    if let Some((_, precision)) = self.inside_functions.iter().find(|(key, _)| key == name) {
      return *precision;
    }
    for (key, precision) in &self.inside_functions {
      if Matchers::new(&[key.as_str()]).matches(name) {
        return *precision;
      }
    }
    current
  }

  /// Reports every number in `text`, which starts `start` bytes into the source.
  fn check_text(&self, text: &str, start: usize, diags: &mut Vec<Diagnostic>) {
    // The precision of each open function or block; `None` once a `url(` ignores its children.
    let mut stack: Vec<Option<usize>> = vec![Some(self.max)];
    for token in tokenize(text) {
      match token.kind {
        Token::Function(name) => {
          let state = stack.last().copied().flatten();
          let inside = if name.eq_ignore_ascii_case("url") {
            None
          } else {
            state.map(|precision| self.precision_inside(&name.to_lowercase(), precision))
          };
          stack.push(inside);
        }
        Token::Open => stack.push(stack.last().copied().flatten()),
        Token::Close => {
          if stack.len() > 1 {
            stack.pop();
          }
        }
        Token::Number {
          unit_len,
          is_percent,
        } => {
          let Some(precision) = stack.last().copied().flatten() else {
            continue;
          };
          let raw = &text[token.start..token.end];
          let unit = &raw[raw.len() - unit_len..];
          if is_percent {
            if self.ignore_units.matches("%") {
              continue;
            }
          } else if unit_len > 0 && self.ignore_units.matches(unit) {
            continue;
          }
          let number = &raw[..raw.len() - unit_len];
          let Some(decimals) = decimals_of(number) else {
            continue;
          };
          if decimals <= precision {
            continue;
          }
          let value: f64 = number.parse().unwrap_or(0.0);
          let shown = crate::js_number::to_js_string(value);
          let fixed = js_to_fixed(value, precision);
          diags.push(
            Diagnostic::new(NAME, format!("Expected \"{shown}\" to be \"{fixed}\""))
              .message_args([shown.as_str(), fixed.as_str()])
              .span(Span::new(start + token.start, number.len())),
          );
        }
        Token::Other => {}
      }
    }
  }
}

impl Check for NumberMaxPrecisionCheck {
  /// Flags every number with more decimal places than allowed, in the
  /// params of every at-rule but `@import` and in every declaration's value.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for at in tree.walk_at_rules() {
      if at.name().eq_ignore_ascii_case("import") {
        continue;
      }
      let params = at.raw_params();
      if params.contains('.') {
        self.check_text(&params, at.params_start(), &mut diags);
      }
    }
    for decl in tree.walk_decls() {
      let value = decl.raw_value();
      if !value.contains('.') || self.ignore_properties.matches(decl.prop()) {
        continue;
      }
      self.check_text(&value, decl.value_start(), &mut diags);
    }
    diags
  }
}

/// The number of digits after the point, for a number written with one
/// (Stylelint's `/\d*\.(\d+)/` on the raw token).
fn decimals_of(raw: &str) -> Option<usize> {
  let dot = raw.find('.')?;
  let digits = raw[dot + 1..]
    .bytes()
    .take_while(u8::is_ascii_digit)
    .count();
  (digits > 0).then_some(digits)
}

/// JavaScript's `Number.prototype.toFixed`: the exact value rounded half up.
fn js_to_fixed(value: f64, places: usize) -> String {
  let negative = value < 0.0;
  let exact = format!("{:.60}", value.abs());
  let (whole, fraction) = exact.split_once('.').unwrap_or((&exact, ""));
  let mut digits: Vec<u8> = whole.bytes().chain(fraction.bytes().take(places)).collect();
  let round_up = fraction
    .as_bytes()
    .get(places)
    .is_some_and(|digit| *digit >= b'5');
  if round_up {
    let mut i = digits.len();
    loop {
      if i == 0 {
        digits.insert(0, b'1');
        break;
      }
      i -= 1;
      if digits[i] == b'9' {
        digits[i] = b'0';
      } else {
        digits[i] += 1;
        break;
      }
    }
  }
  let whole_len = digits.len() - places;
  let mut text = String::from_utf8(digits[..whole_len].to_vec()).unwrap_or_default();
  if places > 0 {
    text.push('.');
    text.push_str(&String::from_utf8(digits[whole_len..].to_vec()).unwrap_or_default());
  }
  if negative && text.bytes().any(|b| b != b'0' && b != b'.') {
    text.insert(0, '-');
  }
  text
}

/// A token the rule cares about.
enum Token<'t> {
  /// `name(`, which opens a block.
  Function(&'t str),
  /// A bare `(` or `[` or `{`.
  Open,
  /// `)` or `]` or `}`.
  Close,
  /// A number, dimension or percentage; `unit_len` bytes of unit follow the number.
  Number {
    unit_len: usize,
    is_percent: bool,
  },
  Other,
}

struct Spanned<'t> {
  kind: Token<'t>,
  start: usize,
  end: usize,
}

fn is_name_start(c: char) -> bool {
  c.is_ascii_alphabetic() || c == '_' || !c.is_ascii()
}

fn is_name_char(c: char) -> bool {
  is_name_start(c) || c.is_ascii_digit() || c == '-'
}

/// Whether `rest` starts an identifier (CSS Syntax: "would start an ident sequence").
fn starts_ident(rest: &str) -> bool {
  let mut chars = rest.chars();
  match chars.next() {
    Some('-') => match chars.next() {
      Some(c) if is_name_start(c) || c == '-' => true,
      Some('\\') => chars.next().is_some_and(|c| c != '\n'),
      _ => false,
    },
    Some(c) if is_name_start(c) => true,
    Some('\\') => chars.next().is_some_and(|c| c != '\n'),
    _ => false,
  }
}

/// Whether `rest` starts a number.
fn starts_number(rest: &str) -> bool {
  let bytes = rest.as_bytes();
  match bytes.first() {
    Some(b'+' | b'-') => match bytes.get(1) {
      Some(b) if b.is_ascii_digit() => true,
      Some(b'.') => bytes.get(2).is_some_and(u8::is_ascii_digit),
      _ => false,
    },
    Some(b'.') => bytes.get(1).is_some_and(u8::is_ascii_digit),
    Some(b) => b.is_ascii_digit(),
    None => false,
  }
}

/// Consumes an identifier from `text[i..]`, returning where it ends.
fn consume_name(text: &str, mut i: usize) -> usize {
  while let Some(c) = text[i..].chars().next() {
    if is_name_char(c) {
      i += c.len_utf8();
    } else if c == '\\' && text[i + 1..].chars().next().is_some_and(|n| n != '\n') {
      i += 1 + text[i + 1..].chars().next().map_or(0, char::len_utf8);
    } else {
      break;
    }
  }
  i
}

/// The tokens of `text`, as far as finding numbers needs them.
fn tokenize(text: &str) -> Vec<Spanned<'_>> {
  let bytes = text.as_bytes();
  let mut tokens = Vec::new();
  let mut i = 0;
  while i < text.len() {
    let rest = &text[i..];
    let c = rest.chars().next().unwrap_or(' ');
    let start = i;
    if c.is_whitespace() {
      i += c.len_utf8();
      continue;
    }
    if let Some(after_open) = rest.strip_prefix("/*") {
      i = after_open
        .find("*/")
        .map_or(text.len(), |end| i + 2 + end + 2);
      continue;
    }
    if c == '"' || c == '\'' {
      i += 1;
      while i < text.len() {
        match bytes[i] {
          b'\\' => i += 2,
          b if b as char == c => {
            i += 1;
            break;
          }
          b'\n' => break,
          _ => i += 1,
        }
      }
      i = i.min(text.len());
      continue;
    }
    if starts_number(rest) {
      let mut j = i;
      if matches!(bytes[j], b'+' | b'-') {
        j += 1;
      }
      while j < text.len() && bytes[j].is_ascii_digit() {
        j += 1;
      }
      if bytes.get(j) == Some(&b'.') && bytes.get(j + 1).is_some_and(u8::is_ascii_digit) {
        j += 1;
        while j < text.len() && bytes[j].is_ascii_digit() {
          j += 1;
        }
      }
      if matches!(bytes.get(j), Some(b'e' | b'E')) {
        let mut k = j + 1;
        if matches!(bytes.get(k), Some(b'+' | b'-')) {
          k += 1;
        }
        if bytes.get(k).is_some_and(u8::is_ascii_digit) {
          while k < text.len() && bytes[k].is_ascii_digit() {
            k += 1;
          }
          j = k;
        }
      }
      let number_end = j;
      let (end, is_percent) = if starts_ident(&text[j..]) {
        (consume_name(text, j), false)
      } else if bytes.get(j) == Some(&b'%') {
        (j + 1, true)
      } else {
        (j, false)
      };
      tokens.push(Spanned {
        kind: Token::Number {
          unit_len: end - number_end,
          is_percent,
        },
        start,
        end,
      });
      i = end;
      continue;
    }
    if starts_ident(rest) {
      let end = consume_name(text, i);
      if bytes.get(end) == Some(&b'(') {
        let name = &text[i..end];
        if name.eq_ignore_ascii_case("url") {
          let after = text[end + 1..].trim_start();
          if !after.starts_with(['"', '\'']) {
            // An unquoted url is one token.
            let close = text[end + 1..]
              .find(')')
              .map_or(text.len(), |p| end + 1 + p + 1);
            i = close;
            continue;
          }
        }
        tokens.push(Spanned {
          kind: Token::Function(name),
          start,
          end: end + 1,
        });
        i = end + 1;
      } else {
        i = end;
      }
      continue;
    }
    if (c == '#' || c == '@')
      && rest[1..]
        .chars()
        .next()
        .is_some_and(|n| is_name_char(n) || n == '\\')
    {
      i = consume_name(text, i + 1);
      continue;
    }
    let kind = match c {
      '(' | '[' | '{' => Token::Open,
      ')' | ']' | '}' => Token::Close,
      _ => Token::Other,
    };
    tokens.push(Spanned {
      kind,
      start,
      end: i + c.len_utf8(),
    });
    i += c.len_utf8();
  }
  tokens
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;
  use serde_json::{Value, json};

  use crate::testing::{invalid_options, lint};

  /// The reports for `a { width: <value>; }` in CSS.
  fn width(options: Value, value: &str) -> Vec<Diagnostic> {
    lint(
      NAME,
      options,
      &format!("a {{ width: {value}; }}"),
      Syntax::Css,
    )
  }

  #[test]
  fn reports_excess_precision() {
    assert_eq!(width(json!(4), "0.12345em").len(), 1);
  }

  #[test]
  fn allows_within_precision() {
    assert!(width(json!(4), "0.1234em").is_empty());
    assert!(width(json!(4), "10px").is_empty());
  }

  #[test]
  fn reports_excess_in_multiple_values() {
    assert_eq!(width(json!(4), "0.12345 0.6789").len(), 1);
  }

  #[test]
  fn checks_declarations_in_at_rules_and_style_rules() {
    let css = "@font-face { size-adjust: 1.123456%; }\n\
      a { @media print { top: 1.123456px; } b { top: 1.123456px; } }";
    let d = lint(NAME, json!(4), css, Syntax::Css);
    assert_eq!(d.len(), 3);
  }

  #[test]
  fn honours_array_form_primary_option() {
    // `[2, { ... }]` is Stylelint's standard shape; the max must be read
    // from element 0, not from the array itself.
    let d = width(json!([2, {}]), "1.234px");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("to be \"1.23\""), "{}", d[0].message);
  }

  #[test]
  fn array_form_can_disable_by_raising_max() {
    assert!(width(json!([6, {}]), "1.234px").is_empty());
  }

  #[test]
  fn reports_the_source_literal_at_its_column() {
    let source = "a { width: 1.123456789px !important; }";
    let d = lint(NAME, json!(2), source, Syntax::Css);
    assert_eq!(d.len(), 1);
    assert!(
      d[0].message.contains("\"1.123456789\""),
      "should quote the source literal, got: {}",
      d[0].message
    );
    assert_eq!(
      (d[0].span.offset, d[0].span.length),
      (source.find("1.123456789").unwrap(), 11),
      "should point at the number, not the declaration start"
    );
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!([2, {
          "ignoreProperties": ["/^my-/"],
          "ignoreUnits": ["px"],
          "insideFunctions": { "/^(?:rgb|hsl)a?$/": 0 }
        }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!(-1)),
      ["Invalid option value \"-1\" for rule \"number-max-precision\""]
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!(1.5)),
      ["Invalid option value \"1.5\" for rule \"number-max-precision\""]
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!([2, { "insideFunctions": { "rgb": "x" } }])
      ),
      [
        "Invalid value \"{\"rgb\":\"x\"}\" for option \"insideFunctions\" of rule \"number-max-precision\""
      ]
    );
  }
}
