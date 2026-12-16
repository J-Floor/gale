use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind, ValueNode};
use gale_diagnostics::{Diagnostic, Edit, Fix, Span};

use crate::chars::{is_css_whitespace_byte, is_word_byte};
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};
use crate::standard_syntax;

const NAME: &str = "function-url-quotes";

declare_rule! {
  /// Require or disallow quotes around `url()` values.
  ///
  /// Equivalent to Stylelint's `function-url-quotes` rule: every `url()` in
  /// declaration values and at-rule params, as written, is checked; the fix
  /// wraps an unquoted argument in `"` or unwraps a quoted one, leaving the
  /// whitespace inside the parentheses alone.
  ///
  /// Primary option: `"always"` (default) or `"never"`.
  ///
  /// Secondary options:
  ///   - `except`: `["empty"]` — invert the primary for empty `url()` calls.
  pub struct FunctionUrlQuotes => FunctionUrlQuotesCheck {
    name: NAME,
    description: "Require or disallow quotes around url() values",
    default_severity: Warning,
  }
}

/// `function-url-quotes` as configured.
pub struct FunctionUrlQuotesCheck {
  /// `"always"` (the default) rather than `"never"`.
  always: bool,
  /// `except: ["empty"]`: the primary option is inverted for empty URLs.
  except_empty: bool,
}

impl FunctionUrlQuotesCheck {
  /// Stylelint's options: `"always"` or `"never"`, then
  /// `except: ["empty"]`.  Gale reads no option as `"always"`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let expectation = options.primary_one_of(&["always", "never"]);
    let except = options.keywords("except", &["empty"]);
    options.finish()?;
    Ok(Self {
      always: expectation != Some("never"),
      except_empty: except.contains(&"empty"),
    })
  }
}

/// Whether a reported `url()` needs quotes added or removed.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Problem {
  Expected,
  Rejected,
}

impl Check for FunctionUrlQuotesCheck {
  /// Flags `url()` arguments whose quoting does not match the option, in
  /// declaration values and at-rule params. With `except: ["empty"]` the
  /// primary is inverted for empty URLs.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let (always, except_empty) = (self.always, self.except_empty);

    let mut diags = Vec::new();
    for node in tree.walk() {
      let (text, start, fixable) = if let Some(at) = node.as_at_rule() {
        // A Less mixin call is no at-rule in the source.
        if at.mixin {
          continue;
        }
        (at.raw_params(), at.params_start(), at.params_fixable())
      } else if let Some(decl) = node.as_decl() {
        let value = decl.raw_value();
        if !contains_url_call(&value) || !decl.is_standard_syntax() {
          continue;
        }
        (value, decl.value_start(), decl.value_fixable())
      } else {
        continue;
      };
      self.check_text(&text, start, always, except_empty, fixable, &mut diags);
    }
    diags
  }
}

impl FunctionUrlQuotesCheck {
  /// Check every `url()` in `text`, which starts at byte `start` of the
  /// source, as Stylelint's `functionArgumentsSearch` finds them.
  fn check_text(
    &self,
    text: &str,
    start: usize,
    always: bool,
    except_empty: bool,
    fixable: bool,
    diags: &mut Vec<Diagnostic>,
  ) {
    let nodes = value_parser::parse(text);
    value_parser::walk(&nodes, &mut |node: &ValueNode| {
      if !node.is_function_named("url") || has_url_modifier(node) {
        return true;
      }
      let Some(args) = url_arguments(text, node) else {
        return true;
      };
      let Some(problem) = check_args(args, always, except_empty) else {
        return true;
      };
      let leading = args.len() - args.trim_start().len();
      let args_start = start + node.source_index + node.value.len() + 1;
      let span = Span::new(args_start + leading, args.len() - leading);
      let (message, description, edits) = match problem {
        Problem::Expected => (
          "Expected quotes around \"url\" function argument",
          "Add quotes",
          node
            .nodes
            .iter()
            .filter(|arg| arg.kind == NodeKind::Word)
            .map(|arg| {
              Edit::new(
                Span::from_range(start + arg.source_index, start + arg.source_end_index),
                format!("\"{}\"", arg.value),
              )
            })
            .collect::<Vec<_>>(),
        ),
        Problem::Rejected => (
          "Unexpected quotes around \"url\" function argument",
          "Remove quotes",
          node
            .nodes
            .iter()
            .filter(|arg| arg.kind == NodeKind::String)
            .map(|arg| {
              Edit::new(
                Span::from_range(start + arg.source_index, start + arg.source_end_index),
                arg.value,
              )
            })
            .collect(),
        ),
      };
      let diag = Diagnostic::new(NAME, message).span(span);
      diags.push(if fixable {
        diag.fix(Fix::new(description, edits))
      } else {
        diag
      });
      true
    });
  }
}

/// Stylelint's `mayIncludeRegexes.urlFunction` (`/\burl\(/i`).
fn contains_url_call(value: &str) -> bool {
  let lower = value.to_ascii_lowercase();
  lower.match_indices("url(").any(|(i, _)| {
    i == 0 || {
      let before = lower.as_bytes()[i - 1];
      !is_word_byte(before)
    }
  })
}

/// Stylelint's `hasUrlModifier`: an argument that is not a string, space or
/// word (such as `crossorigin(anonymous)`), or a word holding unescaped
/// whitespace.
fn has_url_modifier(function: &ValueNode) -> bool {
  function.nodes.iter().any(|n| match n.kind {
    NodeKind::String | NodeKind::Space => false,
    NodeKind::Word => {
      let bytes = n.value.as_bytes();
      (0..bytes.len()).any(|i| bytes[i].is_ascii_whitespace() && (i == 0 || bytes[i - 1] != b'\\'))
    }
    _ => true,
  })
}

/// The text between a `url(`'s parentheses, whitespace included, read the
/// way `functionArgumentsSearch` reads it: the parenthesised group from `(`
/// re-parsed as an ordinary value, so quotes and nested parentheses balance.
fn url_arguments<'a>(text: &'a str, function: &ValueNode) -> Option<&'a str> {
  let open = function.source_index + function.value.len();
  let expression = open + 1;
  let group = value_parser::parse(text.get(open..)?).into_iter().next()?;
  let group_end = open + group.source_end_index;
  let end = if group_end > expression && text.as_bytes().get(group_end - 1) == Some(&b')') {
    group_end - 1
  } else {
    group_end
  };
  text.get(expression..end.max(expression))
}

/// Whether the argument breaks the option, and how.  `None` for one that
/// complies, uses preprocessor syntax, or needs its quotes to be valid CSS.
fn check_args(args: &str, always: bool, except_empty: bool) -> Option<Problem> {
  let trimmed = args.trim_start();
  if !standard_syntax::is_standard_syntax_url(trimmed) {
    return None;
  }
  let mut expect_quotes = always;
  if except_empty && matches!(args.trim(), "" | "''" | "\"\"") {
    expect_quotes = !expect_quotes;
  }
  let has_quotes = trimmed.starts_with('\'') || trimmed.starts_with('"');
  if has_quotes && requires_quotes(trimmed) {
    return None;
  }
  match (expect_quotes, has_quotes) {
    (true, false) => Some(Problem::Expected),
    (false, true) => Some(Problem::Rejected),
    _ => None,
  }
}

/// Stylelint's `requiresQuotes`: whether the quoted argument's content
/// would not survive as an unquoted `url(...)` token, because it holds
/// whitespace, quotes, parentheses, control characters or a bad escape.
fn requires_quotes(url: &str) -> bool {
  let content = match url.chars().next() {
    Some(quote) => match url.rfind(quote) {
      Some(end) if end > 0 => &url[quote.len_utf8()..end],
      _ => url,
    },
    None => url,
  };
  !is_plain_url_token(content)
}

/// Whether `url(<content>)` tokenizes as exactly one `<url-token>`, per CSS
/// Syntax Level 3 "consume a url token".
fn is_plain_url_token(content: &str) -> bool {
  let bytes = content.as_bytes();
  let mut i = 0;
  while i < bytes.len() && is_css_whitespace_byte(bytes[i]) {
    i += 1;
  }
  if matches!(bytes.get(i), Some(b'"' | b'\'')) {
    // `url("...` is a function token, not a url token.
    return false;
  }
  while i < bytes.len() {
    match bytes[i] {
      b')' => return false,
      b if is_css_whitespace_byte(b) => {
        while i < bytes.len() && is_css_whitespace_byte(bytes[i]) {
          i += 1;
        }
        return i == bytes.len();
      }
      b'"' | b'\'' | b'(' => return false,
      0x00..=0x08 | 0x0B | 0x0E..=0x1F | 0x7F => return false,
      b'\\' => {
        match bytes.get(i + 1) {
          // A backslash before a newline is not an escape; before the end,
          // it escapes the closing parenthesis.
          Some(b'\n' | b'\r' | b'\x0c') => return false,
          None => return true,
          Some(b) if b.is_ascii_hexdigit() => {
            i += 1;
            let mut digits = 0;
            while digits < 6 && i < bytes.len() && bytes[i].is_ascii_hexdigit() {
              i += 1;
              digits += 1;
            }
            if i < bytes.len() && is_css_whitespace_byte(bytes[i]) {
              i += 1;
            }
            continue;
          }
          Some(_) => {
            i += 1 + content[i + 1..].chars().next().map_or(1, char::len_utf8);
            continue;
          }
        }
      }
      _ => {}
    }
    i += 1;
  }
  true
}

#[cfg(test)]
mod tests {
  use gale_css_parser::Syntax;

  use crate::testing::{fix, lint};

  const RULE: &str = "function-url-quotes";

  #[test]
  fn always_adds_double_quotes_inside_the_parentheses() {
    let always = serde_json::json!("always");
    assert_eq!(
      fix(RULE, always.clone(), "@import url( foo.css );", Syntax::Css),
      "@import url( \"foo.css\" );"
    );
    assert_eq!(
      fix(
        RULE,
        always.clone(),
        "@import url(foo\\ .css);",
        Syntax::Css
      ),
      "@import url(\"foo\\ .css\");"
    );
    assert_eq!(
      fix(
        RULE,
        always.clone(),
        "@font-face { font-family: 'foo'; src: url(foo.ttf); }",
        Syntax::Css
      ),
      "@font-face { font-family: 'foo'; src: url(\"foo.ttf\"); }"
    );
    assert_eq!(
      fix(
        RULE,
        always.clone(),
        "a { b: url(data:image/png;base64,abc), image-set(url(a.png) 1x) }",
        Syntax::Css
      ),
      "a { b: url(\"data:image/png;base64,abc\"), image-set(url(\"a.png\") 1x) }"
    );
    let warnings = lint(RULE, always, "a { cursor: url( foo.png ); }", Syntax::Css);
    assert_eq!(warnings.len(), 1);
    assert_eq!((warnings[0].span.offset, warnings[0].span.length), (17, 8));
  }

  #[test]
  fn never_removes_quotes_unless_the_url_needs_them() {
    let never = serde_json::json!("never");
    assert_eq!(
      fix(
        RULE,
        never.clone(),
        "@import URL( 'foo.css' );",
        Syntax::Css
      ),
      "@import URL( foo.css );"
    );
    assert_eq!(
      fix(
        RULE,
        never.clone(),
        "@document url(\"http://www.w3.org/\");",
        Syntax::Css
      ),
      "@document url(http://www.w3.org/);"
    );
    assert_eq!(
      fix(
        RULE,
        never.clone(),
        "a { b: url( \"a\\ b\" ) }",
        Syntax::Css
      ),
      "a { b: url( a\\ b ) }"
    );
    for css in [
      "a { b: url(\"image file.png\") }",
      "a { b: url(\"foo(bar).png\") }",
      "a { b: url(\"foo)bogus\") }",
      "a { b: url(\"'foo'\") }",
      "a { b: url('foo.svg' crossorigin(anonymous)) }",
    ] {
      assert!(
        lint(RULE, never.clone(), css, Syntax::Css).is_empty(),
        "{css}"
      );
    }
  }

  #[test]
  fn except_empty_inverts_the_option_for_empty_urls() {
    let options = serde_json::json!(["never", { "except": ["empty"] }]);
    assert!(lint(RULE, options.clone(), "a { b: url(\"\") }", Syntax::Css).is_empty());
    assert_eq!(lint(RULE, options, "a { b: url() }", Syntax::Css).len(), 1);
  }

  #[test]
  fn skips_preprocessor_urls() {
    let always = serde_json::json!("always");
    for css in [
      "@import url(@variable);",
      "@import url($variable + 'foo.css');",
      "a { b: url(#{$a}/b.png) }",
    ] {
      assert!(
        lint(RULE, always.clone(), css, Syntax::Css).is_empty(),
        "{css}"
      );
    }
  }

  #[test]
  fn disable_fix_keeps_the_warning_but_not_the_fix() {
    let options = serde_json::json!(["always", { "disableFix": true }]);
    assert_eq!(
      lint(RULE, options.clone(), "a { b: url(x) }", Syntax::Css).len(),
      1
    );
    assert_eq!(
      fix(RULE, options, "a { b: url(x) }", Syntax::Css),
      "a { b: url(x) }"
    );
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    use crate::testing::invalid_options;
    assert!(invalid_options(RULE, serde_json::json!(["never", { "except": "empty" }])).is_empty());
    assert_eq!(
      invalid_options(RULE, serde_json::json!("double")),
      ["Invalid option value \"double\" for rule \"function-url-quotes\""]
    );
    assert_eq!(
      invalid_options(RULE, serde_json::json!(["always", { "except": ["blank"] }])),
      ["Invalid value \"blank\" for option \"except\" of rule \"function-url-quotes\""]
    );
  }
}
