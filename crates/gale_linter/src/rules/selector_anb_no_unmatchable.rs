use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::selector::postcss::{self, Kind};
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "selector-anb-no-unmatchable";

declare_rule! {
  /// Disallow unmatchable An+B selectors like `:nth-child(0n+0)` or
  /// `:nth-child(-n+0)` which can never match any element.
  ///
  /// Equivalent to Stylelint's `selector-anb-no-unmatchable` rule.
  pub struct SelectorAnbNoUnmatchable => SelectorAnbNoUnmatchableCheck {
    name: NAME,
    description: "Disallow unmatchable An+B selectors",
    default_severity: Error,
  }
}

/// `selector-anb-no-unmatchable`, which takes no options.
pub struct SelectorAnbNoUnmatchableCheck;

impl SelectorAnbNoUnmatchableCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// The pseudo-classes whose argument is An+B notation.
const ANB_PSEUDOS: &[&str] = &[
  "nth-column",
  "nth-last-column",
  "nth-last-of-type",
  "nth-of-type",
  "nth-child",
  "nth-last-child",
];

/// Whether a coefficient written as `text` is absent or zero, as
/// Stylelint's `isUnmatchableNth` reads css-tree's `a` and `b`.
fn is_zero(text: &str) -> bool {
  text.is_empty() || text == "0" || text == "-0"
}

/// Whether `argument` (the text between a pseudo-class's parentheses, up to
/// any `of <selector>`) is An+B notation that matches nothing: both its `a`
/// and its `b` are absent or zero.
fn is_unmatchable(argument: &str) -> bool {
  let text: String = argument
    .split_whitespace()
    .take_while(|word| !word.eq_ignore_ascii_case("of"))
    .collect();
  let text = text.to_ascii_lowercase();
  if text.is_empty() || text == "odd" || text == "even" {
    return false;
  }
  let unsigned = |part: &str| part.strip_prefix('+').unwrap_or(part).to_string();
  match text.find('n') {
    // `a n + b`: `a` is zero only when written as a zero; none means one.
    Some(n) => {
      let a = unsigned(&text[..n]);
      let b = unsigned(&text[n + 1..]);
      !matches!(a.as_str(), "" | "-") && is_zero(&a) && is_zero(&b)
    }
    // A bare integer is `b`.
    None => is_zero(&unsigned(&text)),
  }
}

impl Check for SelectorAnbNoUnmatchableCheck {
  /// Flags An+B notation that can match nothing, at the pseudo-class as
  /// written.
  fn check(&self, tree: &PostcssTree, ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for rule in tree.walk_rules().filter(|rule| rule.is_standard_syntax()) {
      let Some(selectors) = postcss::parse(&rule.raw_selector(), rule.selector_start()) else {
        continue;
      };
      postcss::walk(&selectors, &mut |visit| {
        let node = visit.node;
        let Some(args) = &node.args else { return };
        if node.kind != Kind::Pseudo || node.value.starts_with("::") {
          return;
        }
        if !ANB_PSEUDOS.contains(&node.value.trim_start_matches(':')) {
          return;
        }
        let Some(argument) = ctx.source_slice(args.open + 1, args.close) else {
          return;
        };
        if !is_unmatchable(argument) {
          return;
        }
        let Some(written) = ctx.source_slice(node.start, node.end) else {
          return;
        };
        diags.push(
          Diagnostic::new(NAME, format!("Unmatchable An+B selector \"{written}\""))
            .message_args([written])
            .span(Span::new(node.start, node.end - node.start)),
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
  fn reports_zero() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("li:nth-child(0)")));
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("0"));
  }

  #[test]
  fn reports_0n_plus_0() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("li:nth-child(0n+0)")));
    assert_eq!(d.len(), 1);
    // The whole pseudo-class as written, as Stylelint quotes it.
    assert_eq!(
      d[0].message,
      "Unmatchable An+B selector \":nth-child(0n+0)\""
    );
  }

  #[test]
  fn leaves_negative_n_plus_0_alone() {
    // Stylelint reads `a` as -1 here, which is not zero.
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("li:nth-child(-n+0)")));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_odd() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(odd)")))
        .is_empty()
    );
  }

  #[test]
  fn allows_even() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(even)")))
        .is_empty()
    );
  }

  #[test]
  fn allows_2n_plus_1() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(2n+1)")))
        .is_empty()
    );
  }

  #[test]
  fn allows_n_plus_3() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(n+3)")))
        .is_empty()
    );
  }

  #[test]
  fn allows_negative_n_plus_5() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    // -n+5 matches elements 1 through 5
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(-n+5)")))
        .is_empty()
    );
  }

  #[test]
  fn allows_positive_integer() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    assert!(
      rule
        .check_source(&ctx_with_source(&style_with_selector("li:nth-child(3)")))
        .is_empty()
    );
  }

  #[test]
  fn works_with_nth_of_type() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector("li:nth-of-type(0)")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn works_with_nth_last_child() {
    let rule = configured(&SelectorAnbNoUnmatchable, None);
    let d = rule.check_source(&ctx_with_source(&style_with_selector(
      "li:nth-last-child(0)",
    )));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!(true)).is_empty());
    // Upstream validates no secondary options, so it ignores them all.
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"selector-anb-no-unmatchable\""]
    );
  }
}
