use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use gale_css_parser::postcss_tree::{DeclRef, NodeRef, PostcssTree};
use gale_diagnostics::{Diagnostic, Span};
use serde_json::Value;

use crate::lint_env::LintEnv;
use crate::options::{Accept, InvalidOption, Setting};
use crate::pattern::{self, Regex};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scale-unlimited/declaration-strict-value";

declare_rule! {
  /// Requires the listed properties to take a variable, a function or one of
  /// a list of allowed keywords and values.
  ///
  /// A port of `stylelint-declaration-strict-value` 1.13.0 (MIT, AndyOGo)
  /// without `expandShorthand`, `recurseLonghand` and `autoFixFunc`, which
  /// are refused as invalid options. Its fix is not ported either.
  pub struct ScaleUnlimitedDeclarationStrictValue => StrictValueCheck {
    name: NAME,
    description: "Require variables, functions or listed values for properties",
    default_severity: Error,
    primary_option_array: true,
  }
}

/// A list that is either the same for every property or keyed by the
/// configured property (with `""` as the fallback key).
#[derive(Debug, Clone, Default)]
struct PerProperty {
  fallback: Option<Vec<String>>,
  by_key: HashMap<String, Vec<String>>,
  /// Whether the option was given at all.
  given: bool,
}

impl PerProperty {
  fn from_value(value: &Value) -> Self {
    let list = |value: &Value| -> Vec<String> {
      match value {
        Value::Array(items) => items.iter().map(scalar).collect(),
        other => vec![scalar(other)],
      }
    };
    match value {
      Value::Null => Self::default(),
      Value::Object(map) => Self {
        fallback: map.get("").map(list),
        by_key: map
          .iter()
          .filter(|(key, _)| !key.is_empty())
          .map(|(key, value)| (key.clone(), list(value)))
          .collect(),
        given: true,
      },
      other => Self {
        fallback: Some(list(other)),
        by_key: HashMap::new(),
        given: true,
      },
    }
  }

  /// `mo` / `go`: the list for `entry`, its own or the fallback.
  fn for_entry(&self, entry: &str) -> Option<&Vec<String>> {
    if !self.given {
      return None;
    }
    self.by_key.get(entry).or(self.fallback.as_ref())
  }
}

fn scalar(value: &Value) -> String {
  match value {
    Value::String(text) => text.clone(),
    other => other.to_string(),
  }
}

/// `ignoreVariables` / `ignoreFunctions`: a flag, or a flag per property.
#[derive(Debug, Clone)]
enum Flag {
  All(bool),
  Per(HashMap<String, bool>),
}

impl Flag {
  /// The plugin's `bo(option, property)`.
  fn applies(&self, entry: &str) -> bool {
    match self {
      Self::All(on) => *on,
      Self::Per(map) => map.get(entry).copied().unwrap_or(true),
    }
  }

  fn any(&self) -> bool {
    match self {
      Self::All(on) => *on,
      Self::Per(_) => true,
    }
  }
}

/// What `ignoreAtRules` holds.
#[derive(Debug, Clone)]
enum AtRules {
  List(Vec<String>),
  ByEntry(Vec<(String, Vec<AtRuleMatch>)>),
}
#[derive(Debug, Clone)]
enum AtRuleMatch {
  Always,
  Pattern(String),
}

/// `plugin options` as the rule keeps them.
pub struct StrictValueCheck {
  entries: Vec<String>,
  ignore_variables: Flag,
  ignore_functions: Flag,
  ignore_keywords: PerProperty,
  ignore_values: PerProperty,
  ignore_at_rules: Option<AtRules>,
}

fn is_scalar(value: &Value) -> bool {
  value.is_string() || value.is_number()
}

fn is_scalar_list(value: &Value) -> bool {
  is_scalar(value)
    || value
      .as_array()
      .is_some_and(|items| items.iter().all(is_scalar))
}

fn is_scalar_lists(value: &Value) -> bool {
  value
    .as_object()
    .is_some_and(|map| map.values().all(is_scalar_list))
}

fn is_flags(value: &Value) -> bool {
  value.is_boolean()
    || value.is_null()
    || value
      .as_object()
      .is_some_and(|map| map.values().all(Value::is_boolean))
}

fn parse_flag(value: Option<&Value>, default: bool) -> Flag {
  match value {
    None | Some(Value::Null) => Flag::All(default),
    Some(Value::Bool(on)) => Flag::All(*on),
    Some(Value::Object(map)) => Flag::Per(
      map
        .iter()
        .filter_map(|(key, value)| value.as_bool().map(|on| (key.clone(), on)))
        .collect(),
    ),
    Some(_) => Flag::All(default),
  }
}

impl StrictValueCheck {
  /// The plugin's options: a property or a list of them (names or
  /// `/regex/`), then `ignoreVariables`, `ignoreFunctions`,
  /// `ignoreKeywords`, `ignoreValues`, `ignoreAtRules`, `severity` and
  /// `disableFix`.  The plugin's `message`, `expandShorthand`,
  /// `recurseLonghand` and `autoFixFunc` are not supported.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let entries = options
      .primary_value(&[Accept::Test(is_scalar_list)])
      .map(|primary| match primary {
        Value::Array(items) => items.iter().map(scalar).collect(),
        other => vec![scalar(other)],
      })
      .unwrap_or_default();
    let flags = Accept::Test(is_flags);
    let lists =
      Accept::Test(|value| is_scalar_list(value) || is_scalar_lists(value) || value.is_null());
    let ignore_variables = options.value("ignoreVariables", &[flags]);
    let ignore_functions = options.value("ignoreFunctions", &[flags]);
    let ignore_keywords = options.value("ignoreKeywords", &[lists]);
    let ignore_values = options.value("ignoreValues", &[lists]);
    let ignore_at_rules = options.value(
      "ignoreAtRules",
      &[Accept::Test(|value| {
        is_scalar_list(value)
          || value
            .as_object()
            .is_some_and(|map| map.values().all(|v| v.is_boolean() || is_scalar_list(v)))
      })],
    );
    for unsupported in [
      "expandShorthand",
      "recurseLonghand",
      "autoFixFunc",
      "message",
    ] {
      let given = setting
        .secondary()
        .and_then(|secondary| secondary.get(unsupported))
        .is_some_and(|value| !value.is_null() && value != &Value::Bool(false));
      if given {
        options.report(InvalidOption::new(format!(
          "Unsupported option \"{unsupported}\" for rule \"{NAME}\": Gale does not implement it"
        )));
      }
    }
    options.finish()?;
    let at_rules = ignore_at_rules.and_then(|value| match value {
      Value::Object(map) => Some(AtRules::ByEntry(
        map
          .iter()
          .map(|(key, value)| {
            let matches = match value {
              Value::Bool(true) => vec![AtRuleMatch::Always],
              Value::Bool(false) => Vec::new(),
              Value::Array(items) => items
                .iter()
                .map(|item| AtRuleMatch::Pattern(scalar(item)))
                .collect(),
              other => vec![AtRuleMatch::Pattern(scalar(other))],
            };
            (key.clone(), matches)
          })
          .collect(),
      )),
      Value::Array(items) => Some(AtRules::List(items.iter().map(scalar).collect())),
      Value::Null => None,
      other => Some(AtRules::List(vec![scalar(other)])),
    });
    Ok(Self {
      entries,
      ignore_variables: parse_flag(ignore_variables, true),
      ignore_functions: parse_flag(ignore_functions, true),
      ignore_keywords: ignore_keywords
        .map(PerProperty::from_value)
        .unwrap_or_default(),
      ignore_values: ignore_values
        .map(PerProperty::from_value)
        .unwrap_or_default(),
      ignore_at_rules: at_rules,
    })
  }
}

/// `/^-?(?:@.+|(?:(?:[a-zA-Z_-]|[^\x20-\x7F])+(?:[a-zA-Z0-9_-]|[^\x20-\x7F])*\.)?\$.+|var\(\s*--[\s\S]+\))$/`
static VARIABLE: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"^-?(?:@.+|(?:(?:[a-zA-Z_-]|[^\x20-\x7F])+(?:[a-zA-Z0-9_-]|[^\x20-\x7F])*\.)?\$.+|var\(\s*--[\s\S]+\))$").expect("a valid pattern")
});
/// `/^(?!var\(\s*--)[\s\S]+\([\s\S]*\)$/`
static FUNCTION: LazyLock<Regex> =
  LazyLock::new(|| Regex::new(r"^(?!var\(\s*--)[\s\S]+\([\s\S]*\)$").expect("a valid pattern"));
/// `/^(?:@|\$|--).+$/`
static SKIPPED_PROPERTY: LazyLock<Regex> =
  LazyLock::new(|| Regex::new(r"^(?:@|\$|--).+$").expect("a valid pattern"));

fn test(regex: &Regex, text: &str) -> bool {
  regex.is_match(text).unwrap_or(false)
}

/// `oo`: a `/regex/flags` literal, or an exact string.
fn value_matcher(text: &str) -> Option<Arc<Regex>> {
  if pattern::split_literal(text).is_some() {
    pattern::compile(text).ok()
  } else {
    pattern::compile(&format!("^{}$", fancy_regex::escape(text))).ok()
  }
}

/// The plugin's `split` on spaces, tabs and newlines outside parentheses
/// and strings.
fn split_spaces(value: &str) -> Vec<String> {
  let mut parts = Vec::new();
  let mut current = String::new();
  let (mut depth, mut quote, mut escaped) = (0usize, None::<char>, false);
  for ch in value.chars() {
    let mut separator = false;
    match quote {
      Some(open) => {
        if escaped {
          escaped = false;
        } else if ch == '\\' {
          escaped = true;
        } else if ch == open {
          quote = None;
        }
      }
      None => match ch {
        '"' | '\'' => quote = Some(ch),
        '(' => depth += 1,
        ')' => depth = depth.saturating_sub(1),
        ' ' | '\n' | '\t' if depth == 0 => separator = true,
        _ => {}
      },
    }
    if separator {
      if !current.is_empty() {
        parts.push(current.trim().to_string());
      }
      current.clear();
    } else {
      current.push(ch);
    }
  }
  if !current.is_empty() {
    parts.push(current.trim().to_string());
  }
  parts
}

/// `fo`: the allowed kinds, worded `a`, `a or b`, `a, b or c`.
fn list_kinds(kinds: &[&str]) -> String {
  match kinds {
    [] => String::new(),
    [one] => (*one).to_string(),
    [rest @ .., last] => format!("{} or {last}", rest.join(", ")),
  }
}

impl StrictValueCheck {
  /// `io`: the at-rules around `node`, nearest first, as `@name params`.
  fn at_rule_ancestors(node: NodeRef) -> Vec<String> {
    let mut found = Vec::new();
    let mut current = node.parent();
    while let Some(parent) = current {
      if let Some(at_rule) = parent.as_at_rule() {
        let params = at_rule.params().trim();
        let name = at_rule.name().trim();
        found.push(if params.is_empty() {
          format!("@{name}")
        } else {
          format!("@{name} {params}")
        });
      }
      current = parent.parent();
    }
    found
  }

  /// Whether the declaration sits in an at-rule `ignoreAtRules` names.
  fn in_ignored_at_rule(&self, node: NodeRef, property: &str) -> bool {
    let Some(config) = &self.ignore_at_rules else {
      return false;
    };
    let wanted: Vec<String> = match config {
      AtRules::List(names) => names.clone(),
      AtRules::ByEntry(entries) => entries
        .iter()
        .filter(|(_, matches)| {
          matches.iter().any(|item| match item {
            AtRuleMatch::Always => true,
            AtRuleMatch::Pattern(text) => {
              value_matcher(text).is_some_and(|regex| pattern::is_match(&regex, property))
            }
          })
        })
        .map(|(key, _)| key.clone())
        .collect(),
    };
    if wanted.is_empty() {
      return false;
    }
    let ancestors = Self::at_rule_ancestors(node);
    !ancestors.is_empty()
      && wanted.iter().any(|name| {
        value_matcher(name).is_some_and(|regex| {
          ancestors
            .iter()
            .any(|ancestor| pattern::is_match(&regex, ancestor))
        })
      })
  }

  /// The plugin's per-value test: whether `value` of `decl`, checked for
  /// the configured `entry`, is reported.
  fn violates(
    &self,
    decl: DeclRef,
    entry: &str,
    value: &str,
    module_values: &Option<Arc<Regex>>,
  ) -> Option<(String, String)> {
    if self.in_ignored_at_rule(decl.node(), decl.prop()) {
      return None;
    }
    let (mut valid_variable, mut valid_function, mut valid_keyword, mut valid_value) =
      (false, false, false, false);
    if self.ignore_variables.any() && self.ignore_variables.applies(entry) {
      valid_variable = test(&VARIABLE, value)
        || module_values
          .as_ref()
          .is_some_and(|regex| pattern::is_match(regex, value));
    }
    if self.ignore_functions.any() && !valid_variable && self.ignore_functions.applies(entry) {
      valid_function = test(&FUNCTION, value);
    }
    if self.ignore_keywords.given
      && (!valid_variable || !valid_function)
      && let Some(list) = self.ignore_keywords.for_entry(entry)
    {
      let source = format!("^{}$", list.join("$|^"));
      valid_keyword = Regex::new(&source).is_ok_and(|regex| test(&regex, value));
    }
    if self.ignore_values.given
      && (!valid_variable || !valid_function || !valid_keyword)
      && let Some(list) = self.ignore_values.for_entry(entry)
    {
      valid_value = list
        .iter()
        .filter_map(|item| value_matcher(item))
        .any(|regex| pattern::is_match(&regex, value));
    }
    if valid_variable || valid_function || valid_keyword || valid_value {
      return None;
    }
    let mut kinds: Vec<&str> = Vec::new();
    if self.ignore_variables.any() {
      kinds.push("variable");
    }
    if self.ignore_functions.any() {
      kinds.push("function");
    }
    if self.ignore_keywords.given && self.ignore_keywords.for_entry(entry).is_some() {
      kinds.push("keyword");
    }
    if !kinds.contains(&"keyword")
      && self.ignore_values.given
      && self.ignore_values.for_entry(entry).is_some()
    {
      kinds.push("keyword");
    }
    Some((list_kinds(&kinds), value.to_string()))
  }
}

impl Check for StrictValueCheck {
  /// Flags a declaration of a listed property whose value (or whose first
  /// offending space-separated part) is none of the allowed kinds, over the
  /// whole declaration.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    // `@value` names of CSS modules count as variables.
    let module_values = if self.ignore_variables.any() {
      let names: Vec<String> = tree
        .walk_at_rules()
        .filter(|at| at.name() == "value")
        .map(|at| {
          at.params()
            .split(':')
            .next()
            .unwrap_or("")
            .trim()
            .to_string()
        })
        .collect();
      pattern::compile(&format!("^-?(:?{})$", names.join("|"))).ok()
    } else {
      None
    };
    for entry in &self.entries {
      let matcher = if pattern::split_literal(entry).is_some() {
        pattern::compile(entry).ok()
      } else {
        None
      };
      for decl in tree.walk_decls() {
        let (prop, value) = (decl.prop(), decl.value());
        if test(&SKIPPED_PROPERTY, prop) {
          continue;
        }
        let selected = prop == entry
          || matcher
            .as_ref()
            .is_some_and(|regex| pattern::is_match(regex, prop));
        if !selected {
          continue;
        }
        let parts = split_spaces(value);
        let candidates: Vec<String> = if parts.len() > 1 {
          parts
        } else {
          vec![value.to_string()]
        };
        for candidate in candidates {
          // `r || s`: an empty part is checked as the whole value.
          let candidate = if candidate.is_empty() {
            value.to_string()
          } else {
            candidate
          };
          if let Some((kinds, shown)) = self.violates(decl, entry, &candidate, &module_values) {
            let span = decl.span();
            diagnostics.push(
              Diagnostic::new(
                NAME,
                format!("Expected {kinds} for \"{shown}\" of \"{prop}\""),
              )
              .message_args([kinds.as_str(), shown.as_str(), prop])
              .span(Span::new(span.offset, span.length.saturating_sub(1))),
            );
            break;
          }
        }
      }
    }
    diagnostics
  }
}
