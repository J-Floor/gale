use gale_css_parser::Syntax;
use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scss/double-slash-comment-whitespace-inside";

declare_rule! {
  /// Require or disallow whitespace after `//` in SCSS line comments.
  ///
  /// By default expects `"always"` — a space after `//`:
  ///
  /// ```scss
  /// // Good
  /// // comment text
  ///
  /// // Bad
  /// //comment text
  /// ```
  ///
  /// Equivalent to `scss/double-slash-comment-whitespace-inside`.
  pub struct ScssDoubleSlashCommentWhitespaceInside => ScssDoubleSlashCommentWhitespaceInsideCheck {
    name: NAME,
    description: "Require or disallow whitespace after // in line comments",
    default_severity: Warning,
  }
}

/// `scss/double-slash-comment-whitespace-inside` as configured.
pub struct ScssDoubleSlashCommentWhitespaceInsideCheck {
  /// The primary option: `"always"` or `"never"`.
  expectation: &'static str,
}

impl ScssDoubleSlashCommentWhitespaceInsideCheck {
  /// Stylelint's options: `"always"` or `"never"`, `"always"` when not given.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let expectation = options
      .primary_one_of(&["always", "never"])
      .unwrap_or("always");
    options.finish()?;
    Ok(Self { expectation })
  }
}

impl Check for ScssDoubleSlashCommentWhitespaceInsideCheck {
  /// Flags a `//` comment whose whitespace after the slashes does not match the
  /// option.  Only comment nodes are checked: a `//` comment inside a
  /// selector, value or params lives in that node's raws, where
  /// stylelint-scss's `walkComments` does not see it either.
  fn check(&self, tree: &PostcssTree, ctx: &RuleContext) -> Vec<Diagnostic> {
    if !matches!(ctx.syntax, Syntax::Scss | Syntax::Sass) {
      return vec![];
    }
    let mut diags = Vec::new();
    for comment in tree.walk_comments() {
      // Only `//` comments, and not the empty ones (`//` with nothing but
      // whitespace after it), which stylelint-scss skips.
      if !comment.is_inline() || comment.text().is_empty() {
        continue;
      }
      // The text after `//`, as written: postcss-scss's `raws.left` (the
      // whitespace) and `raws.text` (the rest).
      let content = comment.source_text().get(2..).unwrap_or("");
      let text = content.trim_start();
      let left = &content[..content.len() - text.len()];
      let slashes = text.bytes().take_while(|b| *b == b'/').count();
      let after_slashes = &text[slashes..];
      let spaced = after_slashes.is_empty() || after_slashes.starts_with(char::is_whitespace);
      let message = match self.expectation {
        "never" if !left.is_empty() || (slashes > 0 && spaced && !after_slashes.is_empty()) => {
          "Unexpected space after //"
        }
        "always" if left.is_empty() && !spaced => "Expected a space after //",
        _ => continue,
      };
      // Stylelint points to the character after `//` and any further slashes.
      let at = comment.start + 2 + slashes;
      diags.push(Diagnostic::new(NAME, message).span(Span::new(at, 1)));
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use serde_json::json;

  use crate::testing::{invalid_options, lint};

  fn always(source: &str) -> Vec<Diagnostic> {
    lint(NAME, json!("always"), source, Syntax::Scss)
  }

  #[test]
  fn reports_missing_space_always() {
    let d = always("a {}\n//comment");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("Expected a space"));
    assert_eq!((d[0].span.offset, d[0].span.length), (7, 1));
    assert_eq!(always("a {\n  //TODO fix this\n}").len(), 1);
  }

  #[test]
  fn reports_space_never() {
    let d = lint(NAME, json!("never"), "// comment\n//comment", Syntax::Scss);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].message, "Unexpected space after //");
    assert_eq!(d[0].span.offset, 2);
  }

  #[test]
  fn allows_space_and_empty_comments() {
    assert!(always("// comment\n//\n//   \r\n").is_empty());
  }

  #[test]
  fn skips_block_comments() {
    assert!(always("/*comment*/").is_empty());
  }

  #[test]
  fn allows_sassdoc_and_empty_comments() {
    for comment in ["/// @param", "///", "//"] {
      assert!(always(comment).is_empty(), "{comment}");
    }
  }

  #[test]
  fn reports_bang_and_separator_comments_without_a_space() {
    for comment in [
      "//! important",
      "//========",
      "//--------",
      "//***",
      "///text",
    ] {
      assert_eq!(always(comment).len(), 1, "{comment}");
    }
  }

  #[test]
  fn ignores_comments_inside_selectors_and_values() {
    assert!(always("a, //x\nb { c: d //y\n; }").is_empty());
  }

  #[test]
  fn skips_non_scss_syntaxes_that_have_no_such_comments() {
    assert!(lint(NAME, json!("always"), "/*comment*/\na {}", Syntax::Css).is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!("always")).is_empty());
    assert!(invalid_options(NAME, serde_json::json!("never")).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("sideways")),
      [
        "Invalid option value \"sideways\" for rule \"scss/double-slash-comment-whitespace-inside\""
      ]
    );
  }
}
