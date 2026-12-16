use gale_css_parser::postcss_tree::{NodeRef, PostcssTree, RuleRef};
use gale_css_parser::selector::postcss::{self, Kind, Selector};
use gale_diagnostics::Diagnostic;

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::pattern;
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "csstools/use-nesting";

declare_rule! {
  /// Reports a rule that can be written inside the rule next to it, or an
  /// `@media` block that repeats the rule before it.
  ///
  /// A port of `stylelint-use-nesting` 6.0.2 (CC0-1.0, csstools). Only its
  /// reporting is ported; Gale's own fixers are not wired to it.
  pub struct CsstoolsUseNesting => CsstoolsUseNestingCheck {
    name: NAME,
    description: "Require nesting for adjacent rules that share a selector prefix or suffix",
    default_severity: Warning,
  }
}

/// `csstools/use-nesting` as configured.
pub struct CsstoolsUseNestingCheck {
  /// `except`: rest-of-selector entries (names or `/regex/`) that need no nesting.
  except: Vec<String>,
  /// `only`: the only rest-of-selector entries that call for nesting.
  only: Vec<String>,
  /// Whether the primary option turns the rule on (`always` or `true`).
  on: bool,
}

impl CsstoolsUseNestingCheck {
  /// The plugin's options: a primary `always`, `true`, `ignore`, `false` or
  /// `null`, then `except` and `only`; it reads nothing else and ignores
  /// the rest, as the plugin does.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let primary = options.primary_value(&[
      crate::options::Accept::Exactly("always"),
      crate::options::Accept::Exactly("ignore"),
      crate::options::Accept::True,
      crate::options::Accept::Test(|value| {
        value.is_null() || value == &serde_json::Value::Bool(false)
      }),
    ]);
    let except = options.lenient_strings("except");
    let only = options.lenient_strings("only");
    options.finish()?;
    let on =
      primary.is_none_or(|value| value == "always" || value == &serde_json::Value::Bool(true));
    Ok(Self { except, only, on })
  }
}

/// Whether `entry` (a name, or a `/regex/` literal) matches `rest`.
fn entry_matches(entry: &str, rest: &str) -> bool {
  match pattern::regex_entry(entry) {
    Some(regex) => pattern::is_match(&regex, rest),
    None => entry == rest,
  }
}

/// The `except` and `only` tests of the plugin's `areRulesPotentialNesting*`
/// for the rest of a selector.
fn allowed_by_options(options: &CsstoolsUseNestingCheck, rest: &str) -> bool {
  let not_excepted = options.except.is_empty()
    || options
      .except
      .iter()
      .any(|entry| match pattern::regex_entry(entry) {
        Some(regex) => !pattern::is_match(&regex, rest),
        None => entry != rest,
      });
  let included =
    options.only.is_empty() || options.only.iter().any(|entry| entry_matches(entry, rest));
  not_excepted && included
}

/// `rule.selectors`: the selector list split at top-level commas.
fn selectors_of(rule: RuleRef) -> Vec<String> {
  postcss::rule_selectors(rule.selector())
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// `areRulesPotentialNestingRule(rule1, rule2)`: every selector of `rule2`
/// is the start of every selector of `rule1`, followed by a non-name
/// character.
fn is_prefix_nesting(options: &CsstoolsUseNestingCheck, rule1: RuleRef, rule2: RuleRef) -> bool {
  let (first, second) = (selectors_of(rule1), selectors_of(rule2));
  second.iter().all(|inner| {
    first.iter().all(|outer| {
      let Some(rest) = outer.strip_prefix(inner.as_str()) else {
        return false;
      };
      inner.len() < outer.len()
        && !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        && !rest.starts_with('(')
        && allowed_by_options(options, rest)
    })
  })
}

/// `areRulesPotentialNestingAtRule(rule1, rule2)`: every selector of
/// `rule2` ends every selector of `rule1`, after a space.
fn is_suffix_nesting(options: &CsstoolsUseNestingCheck, rule1: RuleRef, rule2: RuleRef) -> bool {
  let (first, second) = (selectors_of(rule1), selectors_of(rule2));
  second.iter().all(|inner| {
    first.iter().all(|outer| {
      let suffix = format!(" {inner}");
      let Some(rest) = outer.strip_suffix(suffix.as_str()) else {
        return false;
      };
      inner.len() < outer.len() && allowed_by_options(options, rest)
    })
  })
}

/// `areRulesPotentialNestingMediaRule(rule1, media)`: `media` is an
/// `@media` whose first child has the selector of `rule1`.
fn is_media_nesting(options: &CsstoolsUseNestingCheck, rule1: NodeRef, media: NodeRef) -> bool {
  let (Some(rule1), Some(media)) = (rule1.as_rule(), media.as_at_rule()) else {
    return false;
  };
  if media.name() != "media" {
    return false;
  }
  let Some(inner) = media.node().children().next().and_then(NodeRef::as_rule) else {
    return false;
  };
  rule1.selector() == inner.selector() && allowed_by_options(options, rule1.selector())
}

/// What `serialize` makes of a selector node: its text trimmed, or a space.
fn serialize(text: &str, node: &postcss::Node) -> String {
  let written = text.get(node.start..node.end).unwrap_or("").trim();
  if written.is_empty() {
    " ".to_string()
  } else {
    written.to_string()
  }
}

/// `canRulesBeRewrittenWithNesting(rule1, rule2)`: no `&` or pseudo-element,
/// no selector that starts with a combinator, and a prefix or suffix of
/// nodes that every selector of both rules shares.
fn can_be_rewritten(rule1: RuleRef, rule2: RuleRef) -> bool {
  let texts = [rule1.selector().to_string(), rule2.selector().to_string()];
  let mut selectors: Vec<(&str, Selector)> = Vec::new();
  for text in &texts {
    let Some(parsed) = postcss::parse(text, 0) else {
      return false;
    };
    selectors.extend(parsed.into_iter().map(|selector| (text.as_str(), selector)));
  }
  let mut blocked = false;
  for text in &texts {
    let Some(parsed) = postcss::parse(text, 0) else {
      return false;
    };
    postcss::walk(&parsed, &mut |visit| {
      let node = visit.node;
      let legacy = matches!(
        node.value.to_ascii_lowercase().as_str(),
        ":before" | ":after" | ":first-line" | ":first-letter"
      );
      if node.kind == Kind::Nesting
        || (node.kind == Kind::Pseudo && (node.value.starts_with("::") || legacy))
      {
        blocked = true;
      }
    });
  }
  if blocked
    || selectors.iter().any(|(_, selector)| {
      selector
        .nodes
        .first()
        .is_some_and(|node| node.kind == Kind::Combinator)
    })
  {
    return false;
  }
  let lists: Vec<Vec<String>> = selectors
    .iter()
    .map(|(text, selector)| {
      selector
        .nodes
        .iter()
        .map(|node| serialize(text, node))
        .collect()
    })
    .collect();
  let Some(first) = lists.first() else {
    return false;
  };
  let max = lists.iter().map(Vec::len).max().unwrap_or(0);
  let mut shares_prefix = false;
  for i in 0..max {
    let Some(current) = first.get(i) else { break };
    if lists[1..].iter().any(|other| other.get(i) != Some(current)) {
      break;
    }
    shares_prefix = true;
  }
  let mut shares_suffix = false;
  for i in 0..max {
    let Some(current) = first.len().checked_sub(i + 1).map(|at| &first[at]) else {
      break;
    };
    if lists[1..]
      .iter()
      .any(|other| other.len().checked_sub(i + 1).map(|at| &other[at]) != Some(current))
    {
      break;
    }
    shares_suffix = true;
  }
  shares_prefix || shares_suffix
}

impl Check for CsstoolsUseNestingCheck {
  /// Flags each rule or at-rule that follows a sibling it could be nested
  /// with, at the rule that would move, once per statement.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    if !self.on {
      return Vec::new();
    }
    let mut diagnostics = Vec::new();
    for node in tree.walk() {
      let (Some(prev), true) = (
        node.prev(),
        node.as_rule().is_some() || node.as_at_rule().is_some(),
      ) else {
        continue;
      };
      if prev.as_rule().is_none() && prev.as_at_rule().is_none() {
        continue;
      }
      // (nested candidate, outer candidate) pairs in the plugin's order.
      fn nested<'t>(inner: NodeRef<'t>, outer: NodeRef<'t>) -> Option<(RuleRef<'t>, RuleRef<'t>)> {
        Some((inner.as_rule()?, outer.as_rule()?))
      }
      let mut found: Option<(NodeRef, NodeRef)> = None;
      for (a, b) in [(node, prev), (prev, node)] {
        if let Some((rule1, rule2)) = nested(a, b)
          && is_prefix_nesting(self, rule1, rule2)
          && can_be_rewritten(rule1, rule2)
        {
          found = Some((a, b));
          break;
        }
      }
      if found.is_none() {
        for (a, b) in [(node, prev), (prev, node)] {
          if let Some((rule1, rule2)) = nested(a, b)
            && is_suffix_nesting(self, rule1, rule2)
            && can_be_rewritten(rule1, rule2)
          {
            found = Some((a, b));
            break;
          }
        }
      }
      if found.is_none() {
        for (a, b) in [(node, prev), (prev, node)] {
          if is_media_nesting(self, a, b) {
            found = Some((a, b));
            break;
          }
        }
      }
      let Some((first, second)) = found else {
        continue;
      };
      let Some(rule1) = first.as_rule() else {
        continue;
      };
      let message = match second.as_at_rule() {
        Some(at) => format!(
          "Expected \"@{} {}\" inside \"{}\".",
          at.name(),
          at.params(),
          rule1.selector()
        ),
        None => {
          let rule2 = second.as_rule().map_or("", RuleRef::selector);
          format!("Expected \"{}\" inside \"{rule2}\".", rule1.selector())
        }
      };
      diagnostics.push(Diagnostic::new(NAME, message).span(rule1.span()));
    }
    diagnostics
  }
}
