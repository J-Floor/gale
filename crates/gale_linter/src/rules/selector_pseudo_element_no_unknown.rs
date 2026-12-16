use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::selector::postcss::{self, Kind};
use gale_diagnostics::{Diagnostic, Span};

use crate::autoprefixable;
use crate::data::is_known_pseudo_element;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Matchers, Setting};
use crate::rule::{Check, RuleContext, declare_rule};
use crate::standard_syntax::is_standard_syntax_selector;

const NAME: &str = "selector-pseudo-element-no-unknown";

declare_rule! {
  pub struct SelectorPseudoElementNoUnknown => SelectorPseudoElementNoUnknownCheck {
    name: NAME,
    description: "Disallow unknown pseudo-element selectors",
    default_severity: Warning,
  }
}

/// `selector-pseudo-element-no-unknown` as configured.
pub struct SelectorPseudoElementNoUnknownCheck {
  /// The `ignorePseudoElements` option: names and `/regex/` entries.
  ignored: Matchers,
}

impl SelectorPseudoElementNoUnknownCheck {
  /// Stylelint's options: nothing but `true`, then `ignorePseudoElements`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let ignored = options.strings("ignorePseudoElements");
    options.finish()?;
    Ok(Self {
      ignored: Matchers::new(&ignored),
    })
  }
}

impl Check for SelectorPseudoElementNoUnknownCheck {
  /// Flags pseudo-elements that are not standard, at the pseudo-element as
  /// written.  Vendor-prefixed names, and names the `ignorePseudoElements`
  /// option lists, are skipped, and so are rules that are not standard
  /// syntax.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for rule in tree.walk_rules().filter(|rule| rule.is_standard_syntax()) {
      let Some(selectors) = postcss::parse(&rule.raw_selector(), rule.selector_start()) else {
        continue;
      };
      postcss::walk(&selectors, &mut |visit| {
        let node = visit.node;
        let value = node.value.as_str();
        if node.kind != Kind::Pseudo
          || !value.starts_with("::")
          || !is_standard_syntax_selector(value)
        {
          return;
        }
        let name = &value[2..];
        if self.ignored.matches(name)
          || autoprefixable::vendor_prefix_len(name) > 0
          || is_known_pseudo_element(name)
        {
          return;
        }
        diags.push(
          Diagnostic::new(NAME, format!("Unknown pseudo-element selector \"{value}\""))
            .message_args([value])
            .span(Span::new(node.start, value.len())),
        );
      });
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;

  use crate::testing::{CheckSource, configured, context, invalid_options};

  /// A rule with the selector `sel`.
  fn style_with_selector(sel: &str) -> String {
    format!("{sel} {{ color: red; }}")
  }

  #[test]
  fn reports_unknown_pseudo_element() {
    let rule = configured(&SelectorPseudoElementNoUnknown, None);
    let d = rule.check_source(&context(&style_with_selector("a::beforre"), Syntax::Css));
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("::beforre"));
  }

  #[test]
  fn ignore_pseudo_elements_skips_listed_names() {
    let options = serde_json::json!([true, { "ignorePseudoElements": ["v-deep", "/^my-/"] }]);
    let rule = configured(&SelectorPseudoElementNoUnknown, options.clone());
    assert!(
      rule
        .check_source(&context(&style_with_selector(".a::v-deep"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style_with_selector(".a::my-thing"), Syntax::Css))
        .is_empty()
    );
    assert_eq!(
      rule
        .check_source(&context(&style_with_selector(".a::v-global"), Syntax::Css))
        .len(),
      1
    );
  }

  #[test]
  fn allows_known_pseudo_element() {
    let rule = configured(&SelectorPseudoElementNoUnknown, None);
    assert!(
      rule
        .check_source(&context(&style_with_selector("a::before"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(
          &style_with_selector("a::placeholder"),
          Syntax::Css
        ))
        .is_empty()
    );
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignorePseudoElements": ["v-deep", "/^my-/"] }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"selector-pseudo-element-no-unknown\""]
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!([true, { "ignorePseudoClasses": ["x"] }])
      ),
      [
        "Invalid option name \"ignorePseudoClasses\" for rule \"selector-pseudo-element-no-unknown\""
      ]
    );
  }
}
