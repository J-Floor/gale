use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::selector::postcss::{self, Kind};
use gale_diagnostics::Diagnostic;
use gale_diagnostics::Span;

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Pattern, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const DEFAULT_PATTERN: &str = "^([a-z][a-z0-9]*)(-[a-z0-9]+)*$";

const NAME: &str = "selector-id-pattern";

declare_rule! {
  /// Enforces a naming pattern for ID selectors.
  ///
  /// Extracts `#id` patterns from selectors (excluding hex colors in values)
  /// and validates them against the configured regex pattern.
  ///
  /// Accepts a regex string as the primary option.
  /// Defaults to kebab-case pattern if no option is provided.
  ///
  /// Equivalent to Stylelint's `selector-id-pattern` rule.
  pub struct SelectorIdPattern => SelectorIdPatternCheck {
    name: NAME,
    description: "Specify a pattern for ID selectors",
    default_severity: Warning,
  }
}

/// `selector-id-pattern` as configured.
pub struct SelectorIdPatternCheck {
  /// The pattern every ID must match.
  pattern: Pattern,
}

impl SelectorIdPatternCheck {
  /// Stylelint's options: a regular expression, as a string or `/regex/`.
  /// Gale reads no option as kebab-case, and a pattern that does not
  /// compile is an invalid option, as Stylelint reports it.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let pattern = options.primary_pattern_or(DEFAULT_PATTERN);
    options.finish()?;
    Ok(Self { pattern })
  }
}

impl Check for SelectorIdPatternCheck {
  /// Flags ID selectors whose name does not match the configured regex,
  /// defaulting to kebab-case, at the ID as written.
  ///
  /// Rules that are not standard syntax (interpolation, placeholders, Less
  /// mixins) are skipped, as Stylelint skips them.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let pattern_str = self.pattern.source.as_str();
    let mut diags = Vec::new();
    for rule in tree.walk_rules().filter(|rule| rule.is_standard_syntax()) {
      if !rule.selector().contains('#') {
        continue;
      }
      let Some(selectors) = postcss::parse(&rule.raw_selector(), rule.selector_start()) else {
        continue;
      };
      postcss::walk(&selectors, &mut |visit| {
        let node = visit.node;
        if node.kind != Kind::Id || self.pattern.is_match(&node.value) {
          return;
        }
        let selector = format!("#{}", node.value);
        diags.push(
          Diagnostic::new(
            NAME,
            format!("Expected \"{selector}\" to match pattern \"{pattern_str}\""),
          )
          .message_args([selector.as_str(), pattern_str])
          .span(Span::new(node.start, selector.len())),
        );
      });
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, ctx_with_source, invalid_options};

  /// A rule with the selector `sel`.
  fn style_with_selector(sel: &str) -> String {
    format!("{sel} {{ color: red; }}")
  }

  #[test]
  fn reports_camel_case_id() {
    let rule = configured(&SelectorIdPattern, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("#myId")));
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("myId"));
  }

  #[test]
  fn allows_kebab_case_id() {
    let rule = configured(&SelectorIdPattern, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("#my-id")))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("#foo")))
        .is_empty()
    );
  }

  #[test]
  fn reports_underscore_id() {
    let rule = configured(&SelectorIdPattern, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("#my_id")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn reports_multiple_bad_ids() {
    let rule = configured(&SelectorIdPattern, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("#myId #anotherId")));
    assert_eq!(d.len(), 2);
  }

  #[test]
  fn custom_pattern_camel_case() {
    let opts = serde_json::json!("^[a-z][a-zA-Z0-9]+$");
    let rule = configured(&SelectorIdPattern, opts.clone());
    // camelCase should pass
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("#myId")))
        .is_empty()
    );
    // kebab-case should fail
    let d = rule.check_source(&ctx_with_source(&style_with_selector("#my-id")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn ignores_non_style_nodes() {
    let rule = configured(&SelectorIdPattern, None);
    let d = rule.check_source(&ctx_with_source(
      "@media (min-width: 768px) { color: red; }",
    ));
    assert!(d.is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    // The rule validates no secondary options, so it ignores them.
    assert!(
      invalid_options(
        NAME,
        serde_json::json!(["/^[a-z]+$/i", { "anything": true }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!(5)),
      ["Invalid option value \"5\" for rule \"selector-id-pattern\""]
    );
    let broken = invalid_options(NAME, serde_json::json!("^[a-z"));
    assert_eq!(broken.len(), 1);
    assert!(
      broken[0].starts_with("Invalid option value \"^[a-z\" for rule \"selector-id-pattern\": "),
      "{broken:?}"
    );
  }
}
