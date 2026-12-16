use gale_css_parser::postcss_tree::{NodeRef, PostcssTree};
use gale_diagnostics::{Diagnostic, Span};

use crate::data::is_css_wide_keyword;
use crate::standard_syntax::is_standard_syntax_value;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Matchers, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

use super::font_family_name_quotes::{find_font_family, is_font_family_keyword};

const NAME: &str = "font-family-no-missing-generic-family-keyword";

declare_rule! {
  /// Reports when a `font-family` declaration does not end with a generic family keyword.
  ///
  /// Equivalent to Stylelint's `font-family-no-missing-generic-family-keyword` rule.
  pub struct FontFamilyNoMissingGenericFamilyKeyword => FontFamilyNoMissingGenericFamilyKeywordCheck {
    name: NAME,
    description: "Require a generic family keyword in font-family declarations",
    default_severity: Warning,
  }
}

/// `font-family-no-missing-generic-family-keyword` as configured.
pub struct FontFamilyNoMissingGenericFamilyKeywordCheck {
  /// `ignoreFontFamilies`: a declaration naming one of these families
  /// (unquoted) needs no generic family.
  ignore_font_families: Matchers,
}

impl FontFamilyNoMissingGenericFamilyKeywordCheck {
  /// Stylelint's options: `true`, then `ignoreFontFamilies`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let ignore_font_families = options.matchers("ignoreFontFamilies");
    options.finish()?;
    Ok(Self {
      ignore_font_families,
    })
  }
}

/// Stylelint's `systemFontKeywords`: what a `font` shorthand may be set to
/// instead of a font.
fn is_system_font_keyword(lower: &str) -> bool {
  is_css_wide_keyword(lower)
    || matches!(
      lower,
      "caption" | "icon" | "menu" | "message-box" | "small-caption" | "status-bar"
    )
}

/// Whether the last comma-separated part of `value` is a variable or not
/// standard syntax, so the family it stands for cannot be known.
fn is_last_font_family_variable(value: &str) -> bool {
  let last = comma_parts(value).pop().unwrap_or_default();
  !last.is_empty()
    && (last.to_ascii_lowercase().starts_with("var(") || !is_standard_syntax_value(&last))
}

/// `postcss.list.comma`: `value` split at the commas outside parentheses
/// and strings, each part trimmed.
fn comma_parts(value: &str) -> Vec<String> {
  let mut parts = Vec::new();
  let mut current = String::new();
  let mut depth = 0usize;
  let mut quote: Option<char> = None;
  let mut escaped = false;
  for ch in value.chars() {
    match quote {
      Some(q) => {
        current.push(ch);
        if escaped {
          escaped = false;
        } else if ch == '\\' {
          escaped = true;
        } else if ch == q {
          quote = None;
        }
      }
      None => match ch {
        '"' | '\'' => {
          quote = Some(ch);
          current.push(ch);
        }
        '(' => {
          depth += 1;
          current.push(ch);
        }
        ')' => {
          depth = depth.saturating_sub(1);
          current.push(ch);
        }
        ',' if depth == 0 => {
          parts.push(current.trim().to_string());
          current.clear();
        }
        _ => current.push(ch),
      },
    }
  }
  parts.push(current.trim().to_string());
  parts
}

impl Check for FontFamilyNoMissingGenericFamilyKeywordCheck {
  /// Flags a `font-family` or `font` value that names no generic family,
  /// at its last family.  `@font-face` and `@font-palette-values` are left
  /// alone, and so is a value that ends in something that may stand for a
  /// generic family (a variable, a Sass expression).
  fn check(&self, tree: &PostcssTree, _context: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let prop = decl.prop().to_ascii_lowercase();
      if prop != "font" && prop != "font-family" {
        continue;
      }
      if let Some(at_rule) = decl.node().parent().and_then(NodeRef::as_at_rule)
        && matches!(
          at_rule.name().to_ascii_lowercase().as_str(),
          "font-face" | "font-palette-values"
        )
      {
        continue;
      }
      let value = decl.value();
      if decl.prop() == "font" && is_system_font_keyword(&value.to_ascii_lowercase()) {
        continue;
      }
      if is_last_font_family_variable(value) {
        continue;
      }
      let families = find_font_family(value);
      let Some(last) = families.last() else {
        continue;
      };
      if families
        .iter()
        .any(|family| family.quote.is_none() && is_font_family_keyword(&family.name.to_ascii_lowercase()))
      {
        continue;
      }
      if families
        .iter()
        .any(|family| self.ignore_font_families.matches(&family.name))
      {
        continue;
      }
      let start = decl.value_start() + last.source_index;
      diagnostics.push(
        Diagnostic::new(NAME, "Missing generic font family").span(Span::new(start, last.raw_name().len())),
      );
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_diagnostics::Span;

  use crate::testing::{CheckSource, configured, ctx_with_source, invalid_options};

  fn check(rule: &dyn Check, source: &str) -> Vec<Diagnostic> {
    rule.check_source(&ctx_with_source(source))
  }

  #[test]
  fn reports_missing_generic_family() {
    let rule = configured(&FontFamilyNoMissingGenericFamilyKeyword, None);
    let diags = check(&*rule, "body { font-family: Arial, Helvetica; }");
    assert_eq!(diags.len(), 1);
    assert!(diags[0].message.contains("missing generic font family"));
    assert_eq!(diags[0].span, Span::new(7, 30));
  }

  #[test]
  fn ignores_when_generic_family_present() {
    let rule = configured(&FontFamilyNoMissingGenericFamilyKeyword, None);
    assert!(
      check(
        &*rule,
        "body { font-family: Arial, Helvetica, sans-serif; }"
      )
      .is_empty()
    );
  }

  #[test]
  fn accepts_system_ui() {
    let rule = configured(&FontFamilyNoMissingGenericFamilyKeyword, None);
    assert!(check(&*rule, "body { font-family: system-ui; }").is_empty());
  }

  #[test]
  fn skips_font_face() {
    let rule = configured(&FontFamilyNoMissingGenericFamilyKeyword, None);
    assert!(check(&*rule, "@font-face { font-family: Arial; }").is_empty());
  }

  #[test]
  fn ignore_font_families_needs_no_generic_family() {
    let rule = configured(
      &FontFamilyNoMissingGenericFamilyKeyword,
      serde_json::json!([true, { "ignoreFontFamilies": ["/^Icon/"] }]),
    );
    assert!(check(&*rule, "a { font-family: Arial, \"Icon Font\"; }").is_empty());
    assert_eq!(check(&*rule, "a { font-family: Arial; }").len(), 1);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignoreFontFamilies": "Icons" }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      [
        "Unexpected option value \"always\" for rule \"font-family-no-missing-generic-family-keyword\""
      ]
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignoreFontFamilies": [false] }])
      ),
      [
        "Invalid value \"false\" for option \"ignoreFontFamilies\" of rule \"font-family-no-missing-generic-family-keyword\""
      ]
    );
  }
}
