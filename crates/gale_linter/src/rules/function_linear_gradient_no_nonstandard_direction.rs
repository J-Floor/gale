use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser;
use gale_diagnostics::{Diagnostic, Span};

use crate::autoprefixable;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};
use crate::standard_syntax::is_standard_syntax_value;

const NAME: &str = "function-linear-gradient-no-nonstandard-direction";

declare_rule! {
  /// Disallow non-standard direction values in `linear-gradient()` calls.
  ///
  /// The standard syntax uses `to top`, `to right`, etc. Non-standard
  /// (legacy WebKit) syntax uses `top`, `left`, etc. without the `to` keyword.
  ///
  /// This rule only checks **unprefixed** `linear-gradient()` and
  /// `repeating-linear-gradient()`.  Vendor-prefixed versions
  /// (`-webkit-linear-gradient`, `-moz-linear-gradient`, `-o-linear-gradient`)
  /// legitimately use the old syntax, so they are **not** flagged.
  ///
  /// Equivalent to Stylelint's `function-linear-gradient-no-nonstandard-direction` rule.
  pub struct FunctionLinearGradientNoNonstandardDirection => FunctionLinearGradientNoNonstandardDirectionCheck {
    name: NAME,
    description: "Disallow direction values in linear-gradient() calls that are not valid according to the standard syntax",
    default_severity: Warning,
  }
}

/// `function-linear-gradient-no-nonstandard-direction`, which takes no options.
pub struct FunctionLinearGradientNoNonstandardDirectionCheck;

impl FunctionLinearGradientNoNonstandardDirectionCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// Whether `name` (lower case) is `linear-gradient`, with or without a
/// vendor prefix.
fn is_linear_gradient_name(name: &str) -> bool {
  let unprefixed = ["-webkit-", "-moz-", "-o-", "-ms-"]
    .iter()
    .find_map(|prefix| name.strip_prefix(prefix))
    .unwrap_or(name);
  unprefixed == "linear-gradient"
}

/// The side or corner keywords a direction is made of.
fn direction_words(text: &str) -> Option<(&str, Option<&str>)> {
  const SIDES: &[&str] = &["top", "left", "bottom", "right"];
  let mut words = text.split(' ');
  let first = words.next()?;
  let second = words.next();
  if words.next().is_some() {
    return None;
  }
  let side = |word: &str| SIDES.iter().any(|side| word.eq_ignore_ascii_case(side));
  (side(first) && second.is_none_or(side)).then_some((first, second))
}

/// Stylelint's `isStandardDirection`: a side or corner, with `to` before it
/// unless the function is vendor-prefixed, and never one side twice.
fn is_standard_direction(source: &str, with_to_prefix: bool) -> bool {
  let rest = if with_to_prefix {
    match source.get(..3) {
      Some(to) if to.eq_ignore_ascii_case("to ") => &source[3..],
      _ => return false,
    }
  } else {
    source
  };
  match direction_words(rest) {
    None => false,
    Some((first, Some(second))) => first != second,
    Some((_, None)) => true,
  }
}

/// Whether `text` is `[\d.]+` followed by an angle unit.
fn is_angle(text: &str) -> bool {
  ["deg", "grad", "rad", "turn"].iter().any(|unit| {
    text.strip_suffix(unit).is_some_and(|number| {
      !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit() || b == b'.')
    })
  })
}

/// Whether `text` has `in` as a word (`\bin\b`, ignoring case).
fn has_in_keyword(text: &str) -> bool {
  let lower = text.to_ascii_lowercase();
  lower.match_indices("in").any(|(at, _)| {
    let before = lower[..at].chars().next_back();
    let after = lower[at + 2..].chars().next();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
    !word(before) && !word(after)
  })
}

impl Check for FunctionLinearGradientNoNonstandardDirectionCheck {
  /// Flags a `linear-gradient()` whose first argument is a side or corner
  /// written wrongly (`top` where `to top` is meant, or the reverse for a
  /// vendor-prefixed function) or an angle without a unit, at that argument.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for decl in tree.walk_decls() {
      let value = decl.value();
      if !value.to_ascii_lowercase().contains("linear-gradient(") {
        continue;
      }
      let value_start = decl.value_start();
      let parsed = value_parser::parse(value);
      value_parser::walk(&parsed, &mut |outer| {
        if !outer.is_function() {
          return true;
        }
        let source = value[outer.source_index..outer.source_end_index].to_ascii_lowercase();
        let with_to_prefix = autoprefixable::vendor_prefix_len(outer.value) == 0;
        let inner = value_parser::parse(&source);
        value_parser::walk(&inner, &mut |node| {
          if !node.is_function() || !is_linear_gradient_name(node.value) {
            return true;
          }
          let expression_index = node.source_index + node.value.len() + 1;
          let end =
            node.source_end_index - usize::from(source[..node.source_end_index].ends_with(')'));
          let Some(expression) = source.get(expression_index..end) else {
            return true;
          };
          let first_raw = expression.split(',').next().unwrap_or("");
          let first = first_raw.trim();
          if !is_standard_syntax_value(first) || first.starts_with("var(") || has_in_keyword(first)
          {
            return true;
          }
          let complain = first.starts_with(|c: char| c.is_ascii_digit() || c == '.')
            && !is_angle(first)
            || !first.starts_with(|c: char| c.is_ascii_digit() || c == '.')
              && ["top", "left", "bottom", "right"]
                .iter()
                .any(|side| first.contains(side))
              && !is_standard_direction(first, with_to_prefix);
          if complain {
            let index = value_start + outer.source_index + expression_index;
            diags.push(
              Diagnostic::new(NAME, "Nonstandard direction".to_string())
                .span(Span::new(index, first_raw.trim_end().len())),
            );
          }
          true
        });
        true
      });
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, ctx_with_source, invalid_options};

  fn style_with_value(val: &str) -> String {
    format!("a {{ background: {val}; }}")
  }

  fn decl_with_value(val: &str) -> String {
    format!("@media print {{ background: {val}; }}")
  }

  #[test]
  fn reports_nonstandard_direction() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "linear-gradient(top, red, blue)",
    )));
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].message, "Nonstandard direction");
  }

  #[test]
  fn accepts_standard_direction() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "linear-gradient(to top, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn accepts_angle() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "linear-gradient(45deg, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn reports_nonstandard_in_declaration_node() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&decl_with_value(
      "linear-gradient(bottom, red, blue)",
    )));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn reports_two_word_direction() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "linear-gradient(top right, red, blue)",
    )));
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].message, "Nonstandard direction");
  }

  #[test]
  fn ignores_non_gradient() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value("rgb(255, 0, 0)")));
    assert!(d.is_empty());
  }

  #[test]
  fn ignores_vendor_prefixed_gradient() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    // Vendor-prefixed gradients use the old syntax legitimately
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "-webkit-linear-gradient(top, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn ignores_moz_prefixed_gradient() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "-moz-linear-gradient(top, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn leaves_repeating_linear_gradient_alone() {
    // Stylelint matches only `linear-gradient`, vendor-prefixed or not.
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "repeating-linear-gradient(top, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn accepts_standard_repeating() {
    let rule = configured(&FunctionLinearGradientNoNonstandardDirection, None);
    let d = rule.check_source(&ctx_with_source(&style_with_value(
      "repeating-linear-gradient(to top, red, blue)",
    )));
    assert!(d.is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      [
        "Unexpected option value \"always\" for rule \"function-linear-gradient-no-nonstandard-direction\""
      ]
    );
  }
}
