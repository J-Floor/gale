use std::collections::HashSet;

use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Matchers, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

use super::font_family_name_quotes::{find_font_family, is_font_family_keyword};

const NAME: &str = "font-family-no-duplicate-names";

declare_rule! {
  /// Disallow duplicate font family names within `font-family` or `font` declarations.
  ///
  /// Equivalent to Stylelint's `font-family-no-duplicate-names` rule.
  pub struct FontFamilyNoDuplicateNames => FontFamilyNoDuplicateNamesCheck {
    name: NAME,
    description: "Disallow duplicate names in font-family declarations",
    default_severity: Warning,
  }
}

/// `font-family-no-duplicate-names` as configured.
pub struct FontFamilyNoDuplicateNamesCheck {
  /// `ignoreFontFamilyNames`: names (unquoted, as written) that may repeat.
  ignore_font_family_names: Matchers,
}

impl FontFamilyNoDuplicateNamesCheck {
  /// Stylelint's options: `true`, then `ignoreFontFamilyNames`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let ignore_font_family_names = options.matchers("ignoreFontFamilyNames");
    options.finish()?;
    Ok(Self {
      ignore_font_family_names,
    })
  }
}

impl Check for FontFamilyNoDuplicateNamesCheck {
  /// Flags a family name listed twice in the same `font-family` or `font`
  /// value.  Keywords match ignoring case, other names exactly, and the
  /// report covers the repeated family as written.
  fn check(&self, tree: &PostcssTree, _context: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let prop = decl.prop().to_ascii_lowercase();
      if prop != "font" && prop != "font-family" {
        continue;
      }
      let value = decl.value();
      let mut keywords: HashSet<String> = HashSet::new();
      let mut names: HashSet<String> = HashSet::new();
      for family in find_font_family(value) {
        let name = family.name.trim().to_string();
        if self.ignore_font_family_names.matches(&name) {
          continue;
        }
        let repeated = if family.quote.is_none() && is_font_family_keyword(&name.to_ascii_lowercase())
        {
          // Stylelint looks a keyword up in lower case but stores it as
          // written, so `Serif, serif` is no repeat.
          let repeated = keywords.contains(&name.to_ascii_lowercase());
          keywords.insert(name.clone());
          repeated
        } else {
          !names.insert(name.clone())
        };
        if !repeated {
          continue;
        }
        let start = decl.value_start() + family.source_index;
        diagnostics.push(
          Diagnostic::new(NAME, format!("Duplicate font-family name \"{name}\""))
            .message_args([name.as_str()])
            .span(Span::new(start, family.raw_name().len())),
        );
      }
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_diagnostics::Span;

  use crate::testing::{CheckSource, configured, ctx_with_source, invalid_options};

  fn check(rule: &dyn Check, value: &str) -> Vec<Diagnostic> {
    let source = format!("a {{ font-family: {value}; }}");
    rule.check_source(&ctx_with_source(&source))
  }

  #[test]
  fn reports_duplicate_font_family_names() {
    let rule = configured(&FontFamilyNoDuplicateNames, None);
    let diags = check(&*rule, "Arial, Helvetica, Arial");
    assert_eq!(diags.len(), 1);
    assert_eq!(
      diags[0].message,
      "Duplicate font-family name \"arial\""
    );
    // The whole declaration.
    assert_eq!(diags[0].span, Span::new(4, 37));
  }

  #[test]
  fn ignores_unique_font_family_names() {
    let rule = configured(&FontFamilyNoDuplicateNames, None);
    assert!(check(&*rule, "Arial, Helvetica, sans-serif").is_empty());
  }

  #[test]
  fn detects_duplicates_with_quotes() {
    let rule = configured(&FontFamilyNoDuplicateNames, None);
    assert_eq!(check(&*rule, "\"Arial\", Arial, sans-serif").len(), 1);
  }

  #[test]
  fn ignore_font_family_names_may_repeat() {
    let rule = configured(
      &FontFamilyNoDuplicateNames,
      serde_json::json!([true, { "ignoreFontFamilyNames": ["/^My /", "monospace"] }]),
    );
    let d = check(
      &*rule,
      "\"My Font\", My Font, monospace, monospace, serif, serif",
    );
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("serif"));
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignoreFontFamilyNames": "monospace" }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"font-family-no-duplicate-names\""]
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignoreFontFamilies": ["x"] }])
      ),
      ["Invalid option name \"ignoreFontFamilies\" for rule \"font-family-no-duplicate-names\""]
    );
  }
}
