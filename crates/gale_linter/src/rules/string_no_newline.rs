use gale_css_parser::Syntax;
use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "string-no-newline";

declare_rule! {
  /// Reports literal newlines inside CSS string values.
  ///
  /// CSS strings cannot span multiple lines without escaping. An unescaped
  /// newline inside a quoted string is invalid.
  ///
  /// Equivalent to Stylelint's `string-no-newline` rule.
  pub struct StringNoNewline => StringNoNewlineCheck {
    name: NAME,
    description: "Disallow newlines in strings",
    default_severity: Warning,
  }
}

/// `string-no-newline`, whose options gale does not apply yet.
pub struct StringNoNewlineCheck;

impl StringNoNewlineCheck {
  /// Stylelint's options: nothing but `true`, then `ignore` listing
  /// `"at-rule-preludes"` and `"declaration-values"`, which gale accepts but
  /// does not yet apply.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.keywords("ignore", &["at-rule-preludes", "declaration-values"]);
    options.finish()?;
    Ok(Self)
  }
}

impl Check for StringNoNewlineCheck {
  /// Scans each declaration value, at-rule prelude and rule selector (the
  /// units Stylelint tokenizes, one at a time) for strings holding an
  /// unescaped newline.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let selector = rule.raw_selector();
      if selector.contains(['\n', '\r']) && rule.is_standard_syntax() {
        scan(&selector, rule.selector_start(), &mut diagnostics);
      }
    }
    for at_rule in tree.walk_at_rules() {
      scan(
        &at_rule.raw_params(),
        at_rule.params_start(),
        &mut diagnostics,
      );
    }
    for decl in tree.walk_decls() {
      scan(&decl.raw_value(), decl.value_start(), &mut diagnostics);
    }
    diagnostics.sort_by_key(|diagnostic| diagnostic.span.offset);
    diagnostics
  }
}

/// Report the strings of `text` (which starts at `base` in the source) that
/// run into a newline.
fn scan(text: &str, base: usize, diagnostics: &mut Vec<Diagnostic>) {
  if !text.contains(['\n', '\r']) {
    return;
  }
  for diagnostic in scan_source_for_string_newlines(text, Syntax::Css) {
    let mut diagnostic = diagnostic;
    diagnostic.span.offset += base;
    diagnostics.push(diagnostic);
  }
}

/// Scan raw source text for strings containing literal newlines.
/// Handles `//` line comments (SCSS) and `/* */` block comments to avoid FPs.
fn scan_source_for_string_newlines(source: &str, syntax: Syntax) -> Vec<Diagnostic> {
  let mut diagnostics = Vec::new();
  let bytes = source.as_bytes();
  let len = bytes.len();
  let mut i = 0;

  while i < len {
    // Skip // line comments in SCSS/Less
    if matches!(syntax, Syntax::Scss | Syntax::Less | Syntax::Sass)
      && i + 1 < len
      && bytes[i] == b'/'
      && bytes[i + 1] == b'/'
    {
      // Skip to end of line
      while i < len && bytes[i] != b'\n' {
        i += 1;
      }
      continue;
    }

    // Skip /* */ block comments
    if i + 1 < len && bytes[i] == b'/' && bytes[i + 1] == b'*' {
      i += 2;
      while i + 1 < len && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
        i += 1;
      }
      i += 2;
      continue;
    }

    // Found a string delimiter
    if bytes[i] == b'"' || bytes[i] == b'\'' {
      let quote = bytes[i];
      let string_start = i;
      i += 1;
      while i < len {
        if bytes[i] == b'\\' {
          // Skip escaped character
          i += 2;
          continue;
        }
        if bytes[i] == b'\n' || bytes[i] == b'\r' {
          diagnostics.push(
            Diagnostic::new(NAME, "Newline in string")
              .span(Span::new(string_start, i - string_start)),
          );
          // Skip past the newline and break out of string
          break;
        }
        if bytes[i] == quote {
          i += 1;
          break;
        }
        i += 1;
      }
    } else {
      i += 1;
    }
  }

  diagnostics
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, ctx_with_source, invalid_options};

  fn check(source: &str) -> Vec<Diagnostic> {
    configured(&StringNoNewline, None).check_source(&ctx_with_source(source))
  }

  #[test]
  fn reports_newline_in_string_value() {
    let diags = check("a { content: \"hello\nworld\"; }");
    // Once, where it used to be reported twice.
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].message, "Newline in string");
    assert_eq!(diags[0].span, Span::new(13, 6));
  }

  #[test]
  fn ignores_string_without_newline() {
    assert!(check("a { content: \"hello world\"; }").is_empty());
  }

  #[test]
  fn ignores_escaped_newline() {
    assert!(check("a { content: \"hello\\\nworld\"; }").is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignore": ["at-rule-preludes", "declaration-values"] }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"string-no-newline\""]
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!([true, { "ignore": ["comments"] }])),
      ["Invalid value \"comments\" for option \"ignore\" of rule \"string-no-newline\""]
    );
  }
}
