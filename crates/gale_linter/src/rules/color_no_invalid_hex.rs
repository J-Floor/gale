use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser;
use gale_diagnostics::{Diagnostic, Span};

use crate::hex_colors::is_valid_hex;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "color-no-invalid-hex";

declare_rule! {
  pub struct ColorNoInvalidHex => ColorNoInvalidHexCheck {
    name: NAME,
    description: "Disallow invalid hex colors",
    default_severity: Error,
  }
}

/// `color-no-invalid-hex`, which takes no options.
pub struct ColorNoInvalidHexCheck;

impl ColorNoInvalidHexCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

impl Check for ColorNoInvalidHexCheck {
  /// Flags the words of a declaration's value that start with an invalid hex
  /// color, at the color, as Stylelint reports it: `url()` is left alone.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for decl in tree.walk_decls() {
      let value = decl.value();
      if !value.contains('#') || value.contains('[') {
        continue;
      }
      let parsed = value_parser::parse(value);
      value_parser::walk(&parsed, &mut |node| {
        if node.is_function() && node.value.to_ascii_lowercase().ends_with("url") {
          return false;
        }
        if !node.is_word() {
          return true;
        }
        let Some(rest) = node.value.strip_prefix('#') else {
          return true;
        };
        let digits = rest.bytes().take_while(u8::is_ascii_alphanumeric).count();
        if digits == 0 {
          return true;
        }
        let hex = &node.value[..=digits];
        if !is_valid_hex(hex) {
          diags.push(
            Diagnostic::new(NAME, format!("Invalid hex color \"{hex}\""))
              .message_args([hex])
              .span(Span::new(decl.value_start() + node.source_index, hex.len())),
          );
        }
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

  fn check(value: &str) -> Vec<Diagnostic> {
    let source = format!("a {{ color: {value}; }}");
    configured(&ColorNoInvalidHex, None).check_source(&ctx_with_source(&source))
  }

  #[test]
  fn reports_invalid_hex_chars() {
    let d = check("#gg0000");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("#gg0000"));
    // At the color, as Stylelint reports it.
    assert_eq!(d[0].span, Span::new(11, 7));
  }

  #[test]
  fn reports_invalid_hex_length() {
    assert_eq!(check("#12345").len(), 1);
  }

  #[test]
  fn allows_valid_hex() {
    assert!(check("#fff").is_empty());
    assert!(check("#ff00ff").is_empty());
    assert!(check("#ff00ff80").is_empty());
  }

  #[test]
  fn skips_comments_and_urls() {
    assert!(check("red /* #zz */").is_empty());
    assert!(check("url(a.svg#zz)").is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"color-no-invalid-hex\""]
    );
  }
}
