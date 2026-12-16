use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::selector::postcss::{self, Kind, rule_selectors};
use gale_diagnostics::{Diagnostic, Span};

use crate::data::is_known_type_selector;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Matchers, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "selector-type-no-unknown";

declare_rule! {
  /// Reports unknown type selectors (HTML element names).
  ///
  /// Custom elements (containing a hyphen like `my-component`) are skipped.
  ///
  /// Equivalent to Stylelint's `selector-type-no-unknown` rule.
  pub struct SelectorTypeNoUnknown => SelectorTypeNoUnknownCheck {
    name: NAME,
    description: "Disallow unknown type selectors",
    default_severity: Warning,
  }
}

/// `selector-type-no-unknown` as configured.
pub struct SelectorTypeNoUnknownCheck {
  /// The `ignoreTypes` option.
  ignore_types: Matchers,
  /// `ignore: ["custom-elements"]`.
  ignore_custom_elements: bool,
  /// `ignore: ["default-namespace"]`.
  ignore_default_namespace: bool,
  /// `ignoreNamespaces`.
  ignore_namespaces: Matchers,
}

impl SelectorTypeNoUnknownCheck {
  /// Stylelint's options: nothing but `true`, then `ignore`
  /// (`"custom-elements"`, `"default-namespace"`), `ignoreNamespaces` and
  /// `ignoreTypes`.  Gale applies `ignoreTypes`; it always passes over
  /// custom elements, and accepts the rest without applying them yet.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let ignore = options.keywords("ignore", &["custom-elements", "default-namespace"]);
    let ignore_namespaces = options.matchers("ignoreNamespaces");
    let ignore_types = options.matchers("ignoreTypes");
    options.finish()?;
    Ok(Self {
      ignore_types,
      ignore_custom_elements: ignore.contains(&"custom-elements"),
      ignore_default_namespace: ignore.contains(&"default-namespace"),
      ignore_namespaces,
    })
  }
}

/// `STARTS_A_TAG_NAME_REGEX`: a letter that is not part of a class, id,
/// attribute, pseudo or hyphenated name, so the selector may hold a type.
fn starts_a_tag_name(selector: &str) -> bool {
  let mut previous: Option<char> = None;
  for ch in selector.chars() {
    if ch.is_ascii_alphabetic()
      && previous.is_none_or(|p| !(".#[:-".contains(p) || p.is_ascii_alphabetic()))
    {
      return true;
    }
    previous = Some(ch);
  }
  false
}

/// Stylelint's `isKeyframeSelector`.
fn is_keyframe_selector(selector: &str) -> bool {
  if selector == "from" || selector == "to" {
    return true;
  }
  let is_percentage = |text: &str| {
    text.strip_suffix('%').is_some_and(|number| {
      let (whole, fraction) = number
        .split_once('.')
        .map_or((number, None), |(w, f)| (w, Some(f)));
      let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
      match fraction {
        None => digits(whole),
        Some(fraction) => (whole.is_empty() || digits(whole)) && digits(fraction),
      }
    })
  };
  if is_percentage(selector) {
    return true;
  }
  let lower = selector.to_ascii_lowercase();
  [
    "contain",
    "cover",
    "entry",
    "entry-crossing",
    "exit",
    "exit-crossing",
  ]
  .iter()
  .any(|range| {
    lower
      .strip_prefix(range)
      .is_some_and(|rest| rest.starts_with(char::is_whitespace) && is_percentage(rest.trim_start()))
  })
}

/// Stylelint's `isCustomElement`.
fn is_custom_element(name: &str) -> bool {
  name.starts_with(|c: char| c.is_ascii_lowercase())
    && name.contains('-')
    && name == name.to_ascii_lowercase()
    && !is_known_type_selector(name)
}

/// The pseudo-classes and elements whose arguments are not selectors in
/// Stylelint's eyes (An+B notation, languages, `::part()` names).
const NOT_SELECTOR_ARGUMENTS: &[&str] = &[
  "nth-column",
  "nth-last-column",
  "nth-last-of-type",
  "nth-of-type",
  "nth-child",
  "nth-last-child",
  "dir",
  "lang",
  "part",
];
const IGNORED_PSEUDO_ELEMENTS: &[&str] = &[
  "::highlight",
  "::view-transition-group",
  "::view-transition-image-pair",
  "::view-transition-new",
  "::view-transition-old",
];
const IGNORED_PSEUDO_CLASSES: &[&str] = &[
  ":active-view-transition-type",
  ":dir",
  ":-moz-locale-dir",
  ":state",
  ":lang",
];

impl Check for SelectorTypeNoUnknownCheck {
  /// Flags type selectors that are neither HTML, SVG nor MathML elements, at
  /// the type as written.  Custom elements, keyframe selectors and
  /// preprocessor syntax are skipped, as in Stylelint.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for rule in tree.walk_rules() {
      if !starts_a_tag_name(rule.selector()) || !rule.is_standard_syntax() {
        continue;
      }
      if rule_selectors(rule.selector())
        .iter()
        .any(|selector| is_keyframe_selector(selector))
      {
        continue;
      }
      let Some(selectors) = postcss::parse(&rule.raw_selector(), rule.selector_start()) else {
        continue;
      };
      postcss::walk(&selectors, &mut |visit| {
        let node = visit.node;
        if node.kind != Kind::Tag {
          return;
        }
        // The arguments of some pseudos are not selectors, and a tag that
        // follows `&` is a suffix.
        let parent = visit.parent_pseudo;
        if let Some(pseudo) = parent {
          let name = pseudo.value.trim_start_matches(':').to_ascii_lowercase();
          if NOT_SELECTOR_ARGUMENTS.contains(&name.as_str()) {
            return;
          }
        }
        if visit.prev().is_some_and(|prev| prev.kind == Kind::Nesting)
          || node.value.starts_with('%')
          || (node.value.starts_with('/') && node.value.ends_with('/'))
        {
          return;
        }
        if is_custom_element(&node.value) && self.ignore_custom_elements {
          return;
        }
        if self.ignore_default_namespace && node.namespace.is_none() {
          return;
        }
        if node
          .namespace
          .as_deref()
          .is_some_and(|ns| self.ignore_namespaces.matches(ns))
        {
          return;
        }
        if self.ignore_types.matches(&node.value) {
          return;
        }
        if let Some(pseudo) = parent {
          let value = pseudo.value.as_str();
          if IGNORED_PSEUDO_ELEMENTS.contains(&value) || IGNORED_PSEUDO_CLASSES.contains(&value) {
            return;
          }
        }
        if is_known_type_selector(&node.value) {
          return;
        }
        diags.push(
          Diagnostic::new(NAME, format!("Unknown type selector \"{}\"", node.value))
            .message_args([node.value.as_str()])
            .span(Span::new(node.start, node.value.len())),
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
  fn style(sel: &str) -> String {
    format!("{sel} {{ color: red; }}")
  }

  #[test]
  fn reports_unknown_type_selector() {
    let rule = configured(&SelectorTypeNoUnknown, None);
    let d = rule.check_source(&context(&style("fakeelement"), Syntax::Css));
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("fakeelement"));
  }

  #[test]
  fn ignore_types_skips_listed_names() {
    let rule = configured(
      &SelectorTypeNoUnknown,
      serde_json::json!([true, { "ignoreTypes": ["fakeelement", "/^my/"] }]),
    );
    assert!(
      rule
        .check_source(&context(&style("fakeelement"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style("mything"), Syntax::Css))
        .is_empty()
    );
    assert_eq!(
      rule
        .check_source(&context(&style("otherthing"), Syntax::Css))
        .len(),
      1
    );
  }

  #[test]
  fn allows_known_html_elements() {
    let rule = configured(&SelectorTypeNoUnknown, None);
    assert!(
      rule
        .check_source(&context(&style("div"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style("a"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style("span"), Syntax::Css))
        .is_empty()
    );
  }

  #[test]
  fn skips_custom_elements() {
    let rule = configured(
      &SelectorTypeNoUnknown,
      Some(serde_json::json!([true, { "ignore": ["custom-elements"] }])),
    );
    assert!(
      rule
        .check_source(&context(&style("my-component"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style("app-header"), Syntax::Css))
        .is_empty()
    );
  }

  #[test]
  fn ignores_class_and_id_selectors() {
    let rule = configured(&SelectorTypeNoUnknown, None);
    assert!(
      rule
        .check_source(&context(&style(".foo"), Syntax::Css))
        .is_empty()
    );
    assert!(
      rule
        .check_source(&context(&style("#bar"), Syntax::Css))
        .is_empty()
    );
  }

  #[test]
  fn skips_non_standard_rules_and_keyframe_selectors() {
    let rule = configured(&SelectorTypeNoUnknown, None);
    let less = ".m() when (iscolor(@c)) { color: @c; }\n.n(@a) when (@a > 0) {}";
    assert!(rule.check_source(&context(less, Syntax::Less)).is_empty());
    let css = "@keyframes k { from {} 50% {} to {} }";
    assert!(rule.check_source(&context(css, Syntax::Css)).is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!([true, { "ignore": ["custom-elements", "default-namespace"], "ignoreNamespaces": ["/^svg/"], "ignoreTypes": ["x"] }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"selector-type-no-unknown\""]
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!([true, { "ignore": ["types"] }])),
      ["Invalid value \"types\" for option \"ignore\" of rule \"selector-type-no-unknown\""]
    );
  }
}
