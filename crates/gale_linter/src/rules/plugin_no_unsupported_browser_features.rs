//! `plugin/no-unsupported-browser-features`: a port of
//! `stylelint-no-unsupported-browser-features` 8.1.2 and the `doiuse` 6.0.6
//! engine under it (both MIT), reading browser support from tables generated
//! from caniuse-lite (see `scripts/gen-caniuse-data.mjs`) and resolving
//! browsers without running `browserslist`.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, Mutex};

use gale_css_parser::postcss_tree::{NodeRef, PostcssTree};
use gale_diagnostics::Diagnostic;

use crate::data::{CANIUSE_AGENTS, CANIUSE_FEATURES};
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::pattern::Regex;
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "plugin/no-unsupported-browser-features";

declare_rule! {
  /// Reports CSS that a target browser does not (fully) support.
  pub struct PluginNoUnsupportedBrowserFeatures => NoUnsupportedBrowserFeaturesCheck {
    name: NAME,
    description: "Disallow CSS features that the target browsers do not support",
    default_severity: Error,
  }
}

/// `plugin/no-unsupported-browser-features` as configured.
pub struct NoUnsupportedBrowserFeaturesCheck {
  /// `browsers`: browserslist queries, or none to look them up per file.
  browsers: Option<Vec<String>>,
  /// `ignore`: doiuse feature keys to leave out.
  ignore: Vec<String>,
  /// `ignorePartialSupport`.
  ignore_partial_support: bool,
}

impl NoUnsupportedBrowserFeaturesCheck {
  /// The plugin's options: nothing but `true` (or `null`, which turns it
  /// off), then `browsers`, `ignore` and `ignorePartialSupport`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let browsers = options.strings("browsers");
    let ignore = options.strings("ignore");
    let ignore_partial_support = options.flag("ignorePartialSupport");
    options.finish()?;
    Ok(Self {
      browsers: (!browsers.is_empty()).then_some(browsers),
      ignore,
      ignore_partial_support,
    })
  }
}

/// How a feature check reads a value: doiuse's `performFeatureCheck`.
enum Pat {
  /// `true`: any value.
  Any,
  /// `candidate.includes(text)`.
  Has(&'static str),
  /// One of several.
  OneOf(&'static [&'static str]),
  /// A regular expression.
  Re(&'static str),
}

/// A feature's detector, doiuse's `data/features/*.js`.
enum Detector {
  /// A declaration whose property is `prop` (any property when empty) and
  /// whose value (URLs stripped) matches.
  Props(&'static [(&'static str, Pat)]),
  /// An at-rule whose name matches and, when given, whose params match.
  AtRule(Pat, Option<Pat>),
  /// A rule whose selector matches.
  Selector(Pat),
  /// A rule whose selector holds this but is no simple `:not()`.
  NotSelectorList,
  /// `:nth-child(<n> of ...)`.
  NthChildOf,
  /// A length unit in a declaration value or at-rule params.
  Units(&'static [&'static str]),
  /// Hand-written checks.
  Custom(fn(NodeRef) -> bool),
  /// A check that only reads HTML, so never fires in CSS.
  Never,
}

fn matches_pat(pat: &Pat, candidate: &str) -> bool {
  match pat {
    Pat::Any => true,
    Pat::Has(text) => candidate.contains(text),
    Pat::OneOf(texts) => texts.iter().any(|text| candidate.contains(text)),
    Pat::Re(source) => regex(source).is_match(candidate).unwrap_or(false),
  }
}

/// Compiled patterns, by source.
fn regex(source: &str) -> std::sync::Arc<Regex> {
  static CACHE: LazyLock<Mutex<HashMap<String, std::sync::Arc<Regex>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
  let mut cache = CACHE.lock().unwrap_or_else(|e| e.into_inner());
  cache
    .entry(source.to_string())
    .or_insert_with(|| std::sync::Arc::new(Regex::new(source).expect("a valid pattern")))
    .clone()
}

/// `stripUrls`: the contents of `url(...)` removed.
fn strip_urls(value: &str) -> String {
  regex(r"url\([^)]*\)")
    .replace_all(value, "url()")
    .into_owned()
}

fn units_regex(units: &[&str]) -> std::sync::Arc<Regex> {
  regex(&format!(
    r"(?i)(\+-)?[\d.]*\.?\d+(e(\+-)?\d+)?({})",
    units.join("|")
  ))
}

impl Detector {
  fn fires(&self, node: NodeRef) -> bool {
    match self {
      Self::Never => false,
      Self::Props(list) => {
        let Some(decl) = node.as_decl() else {
          return false;
        };
        let value = strip_urls(decl.value());
        list
          .iter()
          .any(|(prop, pat)| (prop.is_empty() || *prop == decl.prop()) && matches_pat(pat, &value))
      }
      Self::AtRule(name, params) => node.as_at_rule().is_some_and(|at| {
        matches_pat(name, at.name())
          && params
            .as_ref()
            .is_none_or(|params| matches_pat(params, at.params()))
      }),
      Self::Selector(pat) => node
        .as_rule()
        .is_some_and(|rule| matches_pat(pat, rule.selector())),
      Self::NotSelectorList => node.as_rule().is_some_and(|rule| {
        let selector = rule.selector();
        selector.contains(":not(")
          && !regex(r":not\(\s*.?#?-?[\w\[\]-]+\s*\)")
            .is_match(selector)
            .unwrap_or(false)
      }),
      Self::NthChildOf => node.as_rule().is_some_and(|rule| {
        regex(r":nth-(child|last-child)\(\s*\d+\s*of")
          .is_match(rule.selector())
          .unwrap_or(false)
      }),
      Self::Units(units) => {
        let regex = units_regex(units);
        if let Some(decl) = node.as_decl() {
          regex.is_match(&strip_urls(decl.value())).unwrap_or(false)
        } else if let Some(at) = node.as_at_rule() {
          regex.is_match(at.params()).unwrap_or(false)
        } else {
          false
        }
      }
      Self::Custom(check) => check(node),
    }
  }
}

const ALL_UNITS_VIEWPORT: &[&str] = &[
  "svb", "svh", "svi", "svmax", "svmin", "svw", "lvb", "lvh", "lvi", "lvmax", "lvmin", "lvw",
  "dvb", "dvh", "dvi", "dvmax", "dvmin", "dvw", "vi", "vb",
];

fn nesting(node: NodeRef) -> bool {
  (node.as_rule().is_some() || node.as_at_rule().is_some())
    && node
      .parent()
      .is_some_and(|parent| parent.as_rule().is_some())
}

fn canvas(node: NodeRef) -> bool {
  node.as_decl().is_some_and(|decl| {
    decl.prop().starts_with("background") && decl.value().starts_with("-webkit-canvas")
  })
}

fn attr_function(node: NodeRef) -> bool {
  node.as_decl().is_some_and(|decl| {
    decl.prop() != "content" && decl.source_text().trim_end_matches(';').contains("attr(")
  })
}

fn flexbox_gap(node: NodeRef) -> bool {
  if node.as_rule().is_none() && node.as_at_rule().is_none() {
    return false;
  }
  let (mut flex, mut gap) = (false, false);
  node.children().filter_map(NodeRef::as_decl).any(|decl| {
    flex |= decl.prop() == "display" && (decl.value() == "flex" || decl.value() == "inline-flex");
    gap |= matches!(decl.prop(), "gap" | "column-gap" | "row-gap");
    flex && gap
  })
}

fn font_palette(node: NodeRef) -> bool {
  node.as_at_rule().is_some_and(|at| {
    at.name().contains("font-palette") || at.name().contains("font-palette-values")
  })
}

/// The detector for a doiuse feature key, when this port has one.
fn detector(key: &str) -> Option<Detector> {
  use Detector::{AtRule, Custom, Never, Props, Selector, Units};
  use Pat::{Any, Has, OneOf, Re};
  Some(match key {
    "alternate-stylesheet" | "style-scoped" => Never,
    "css-appearance" => Props(&[
      ("appearance", Any),
      ("-webkit-appearance", Any),
      ("-moz-appearance", Any),
    ]),
    "css-at-counter-style" => AtRule(Has("counter-style"), None),
    "css-boxdecorationbreak" => Props(&[
      ("box-decoration-break", Any),
      ("-webkit-box-decoration-break", Any),
    ]),
    "css-canvas" => Custom(canvas),
    "css-cascade-layers" => AtRule(Has("layer"), None),
    "css-clip-path" => Props(&[("clip-path", Any)]),
    "css-color-function" => Props(&[("", Has("color("))]),
    "css-container-queries" => AtRule(Has("container"), None),
    "css-container-queries-style" => AtRule(Has("container"), Some(Has("style("))),
    "css-container-query-units" => Units(&["cqw", "cqh", "cqi", "cqb", "cqmin", "cqmax"]),
    "css-content-visibility" => Props(&[("content-visibility", Any)]),
    "css-descendant-gtgt" => Selector(Has(">>")),
    "css-deviceadaptation" => AtRule(Has("viewport"), None),
    "css-dir-pseudo" => Selector(Has(":dir(")),
    "css-display-contents" => Props(&[("display", Has("contents"))]),
    "css-element-function" => Props(&[("", Has("element("))]),
    "css-exclusions" => Props(&[("wrap-flow", Any), ("-ms-wrap-flow", Any)]),
    "css-filter-function" => Props(&[("", Has("filter("))]),
    "css-focus-visible" => Selector(Has(":focus-visible")),
    "css-font-palette" => Custom(font_palette),
    "css-grid-animation" => Props(&[
      ("transition", Re("grid")),
      ("transition-property", Re("grid")),
    ]),
    "css-hanging-punctuation" => Props(&[("hanging-punctuation", Any)]),
    "css-has" => Selector(Has(":has")),
    "css-hyphens" => Props(&[("hyphens", Any)]),
    "css-image-orientation" => Props(&[("image-orientation", Any)]),
    "css-image-set" => Props(&[("", Has("image-set("))]),
    "css-initial-letter" => Props(&[("initial-letter", Any)]),
    "css-lch-lab" => Props(&[("", OneOf(&["lch(", "lab("]))]),
    "css-logical-props" => Props(&[
      ("block-size", Any),
      ("inline-size", Any),
      ("min-block-size", Any),
      ("min-inline-size", Any),
      ("max-block-size", Any),
      ("max-inline-size", Any),
      ("margin-block-start", Any),
      ("margin-block-end", Any),
      ("margin-inline-start", Any),
      ("margin-inline-end", Any),
      ("margin-block", Any),
      ("margin-inline", Any),
      ("inset-block-start", Any),
      ("inset-block-end", Any),
      ("inset-inline-start", Any),
      ("inset-inline-end", Any),
      ("inset-block", Any),
      ("inset-inline", Any),
      ("inset", Any),
      ("padding-block-start", Any),
      ("padding-block-end", Any),
      ("padding-inline-start", Any),
      ("padding-inline-end", Any),
      ("padding-block", Any),
      ("padding-inline", Any),
      ("border-block-start-width", Any),
      ("border-block-end-width", Any),
      ("border-inline-start-width", Any),
      ("border-inline-end-width", Any),
      ("border-block-width", Any),
      ("border-inline-width", Any),
      ("border-block-start-style", Any),
      ("border-block-end-style", Any),
      ("border-inline-start-style", Any),
      ("border-inline-end-style", Any),
      ("border-block-style", Any),
      ("border-inline-style", Any),
      ("border-block-start-color", Any),
      ("border-block-end-color", Any),
      ("border-inline-start-color", Any),
      ("border-inline-end-color", Any),
      ("border-block-color", Any),
      ("border-inline-color", Any),
      ("border-block-start", Any),
      ("border-block-end", Any),
      ("border-inline-start", Any),
      ("border-inline-end", Any),
      ("border-block", Any),
      ("border-inline", Any),
      ("border-start-start-radius", Any),
      ("border-start-end-radius", Any),
      ("border-end-start-radius", Any),
      ("border-end-end-radius", Any),
      ("text-align", OneOf(&["start", "end"])),
      ("float", OneOf(&["inline-start", "inline-end"])),
      ("resize", OneOf(&["block", "inline"])),
      ("overflow-block", Any),
      ("overflow-inline", Any),
    ]),
    "css-marker-pseudo" => Selector(Has(":marker")),
    "css-masks" => Props(&[
      ("clip-path", Any),
      ("mask", Any),
      ("mask-border", Any),
      ("mask-border-mode", Any),
      ("mask-border-outset", Any),
      ("mask-border-repeat", Any),
      ("mask-border-slice", Any),
      ("mask-border-source", Any),
      ("mask-border-width", Any),
      ("mask-clip", Any),
      ("mask-composite", Any),
      ("mask-image", Any),
      ("mask-mode", Any),
      ("mask-origin", Any),
      ("mask-position", Any),
      ("mask-repeat", Any),
      ("mask-size", Any),
      ("mask-type", Any),
      ("-webkit-clip-path", Any),
      ("-webkit-mask", Any),
      ("-webkit-mask-border", Any),
      ("-webkit-mask-border-mode", Any),
      ("-webkit-mask-border-outset", Any),
      ("-webkit-mask-border-repeat", Any),
      ("-webkit-mask-border-slice", Any),
      ("-webkit-mask-border-source", Any),
      ("-webkit-mask-border-width", Any),
      ("-webkit-mask-clip", Any),
      ("-webkit-mask-composite", Any),
      ("-webkit-mask-image", Any),
      ("-webkit-mask-mode", Any),
      ("-webkit-mask-origin", Any),
      ("-webkit-mask-position", Any),
      ("-webkit-mask-repeat", Any),
      ("-webkit-mask-size", Any),
      ("-webkit-mask-type", Any),
    ]),
    "css-matches-pseudo" => Selector(OneOf(&[
      ":is",
      ":where",
      ":matches",
      ":any",
      ":-webkit-any",
      ":-webkit-is",
      ":-webkit-where",
      ":-webkit-matches",
    ])),
    "css-math-functions" => Props(&[("", OneOf(&["min(", "max(", "clamp("]))]),
    "css-media-range-syntax" => AtRule(Has("media"), Some(OneOf(&[" > ", " < ", " <= ", " >= "]))),
    "css-media-scripting" => AtRule(Has("media"), Some(OneOf(&["scripting"]))),
    "css-nesting" => Custom(nesting),
    "css-not-sel-list" => Detector::NotSelectorList,
    "css-nth-child-of" => Detector::NthChildOf,
    "css-overflow" => Props(&[("overflow", Any), ("overflow-x", Any), ("overflow-y", Any)]),
    "css-page-break" => Props(&[
      ("page-break-after", Any),
      ("page-break-before", Any),
      ("page-break-inside", Any),
    ]),
    "css-regions" => Props(&[
      ("flow-into", Any),
      ("flow-from", Any),
      ("-webkit-flow-into", Any),
      ("-webkit-flow-from", Any),
    ]),
    "css-relative-colors" => Props(&[("", Re(r"((rgb)|(rgba)|(hsl)|(hsla)|(hwb))\(\s*from"))]),
    "css-revert-value" => Props(&[("", Has("revert"))]),
    "css-scrollbar" => Props(&[("scrollbar-color", Any), ("scrollbar-width", Any)]),
    "css-sticky" => Props(&[("position", Has("sticky"))]),
    "css-subgrid" => Props(&[("", Has("subgrid"))]),
    "css-text-box-trim" => Props(&[("text-box-trim", Any), ("text-box-edge", Any)]),
    "css-text-indent" => Props(&[("text-indent", Any)]),
    "css-text-justify" => Props(&[("text-justify", Any)]),
    "css-text-spacing" => Props(&[("text-spacing", Any)]),
    "css-when-else" => AtRule(OneOf(&["when", "else"]), None),
    "css3-attr" => Custom(attr_function),
    "extended-system-fonts" => Props(&[(
      "font-family",
      OneOf(&["ui-serif", "ui-sans-serif", "ui-monospace", "ui-rounded"]),
    )]),
    "flexbox-gap" => Custom(flexbox_gap),
    "font-size-adjust" => Props(&[("font-size-adjust", Any)]),
    "font-smooth" => Props(&[("font-smooth", Any)]),
    "font-variant-alternates" => Props(&[("font-variant-alternates", Any)]),
    "multicolumn" => Props(&[
      ("columns", Any),
      ("column-width", Any),
      ("column-gap", Any),
      ("column-rule", Any),
      ("column-rule-color", Any),
      ("column-rule-width", Any),
      ("column-count", Any),
      ("column-rule-style", Any),
      ("column-span", Any),
      ("column-fill", Any),
      ("break-before", Any),
      ("break-after", Any),
      ("break-inside", Any),
    ]),
    "run-in" => Props(&[("display", Has("run-in"))]),
    "text-decoration" => Props(&[
      ("text-decoration-style", Any),
      ("text-decoration-line", Any),
      ("text-decoration-color", Any),
      ("text-decoration", Re(r"\w \w")),
      ("text-decoration-thickness", Any),
      ("text-decoration-skip", Any),
      ("text-decoration-skip-ink", Any),
    ]),
    "text-emphasis" => Props(&[
      ("text-emphasis", Any),
      ("text-emphasis-style", Any),
      ("text-emphasis-color", Any),
      ("text-emphasis-position", Any),
    ]),
    "viewport-unit-variants" => Units(ALL_UNITS_VIEWPORT),
    "webkit-user-drag" => Props(&[("webkit-user-drag", Any)]),
    _ => return None,
  })
}

/// One browser version a query selected.
type Selected = (String, String);

/// Why a browserslist query cannot be resolved here.
fn query_error(query: &str, why: &str) -> String {
  format!("browserslist query \"{query}\" is not supported by Gale: {why}")
}

fn agent_versions(agent: &str) -> Option<&'static [&'static str]> {
  CANIUSE_AGENTS
    .iter()
    .find(|(id, _, _)| *id == agent)
    .map(|(_, _, versions)| *versions)
}

/// The browser versions `queries` select: `<browser> <version>`,
/// `<browser> >= <version>` (also `>`, `<`, `<=`) and `<browser> <a>-<b>`,
/// joined with commas or `or`.  Anything else (`defaults`, `last 2
/// versions`, usage queries, `not ...`) needs browserslist's own data and is
/// refused.
pub(crate) fn resolve_queries(queries: &[String]) -> Result<Vec<Selected>, String> {
  let mut selected: Vec<Selected> = Vec::new();
  for text in queries {
    for query in text.split(',').flat_map(|part| part.split(" or ")) {
      let query = query.trim();
      if query.is_empty() {
        continue;
      }
      let lower = query.to_ascii_lowercase();
      let (name, rest) = lower
        .split_once(' ')
        .ok_or_else(|| query_error(query, "expected `<browser> <version>`"))?;
      let agent = match name {
        "chrome" | "firefox" | "safari" | "edge" | "ie" | "opera" | "android" | "baidu"
        | "kaios" | "samsung" | "bb" | "op_mob" | "op_mini" | "ie_mob" | "ios_saf" | "and_chr"
        | "and_ff" | "and_qq" | "and_uc" => name,
        "ff" | "fx" => "firefox",
        "ios" => "ios_saf",
        "chromeandroid" => "and_chr",
        "firefoxandroid" => "and_ff",
        _ => return Err(query_error(query, "unknown browser")),
      };
      let versions = agent_versions(agent).ok_or_else(|| query_error(query, "unknown browser"))?;
      let rest = rest.trim();
      let number = |text: &str| text.trim().parse::<f64>().ok();
      let in_range = |version: &str, test: &dyn Fn(f64) -> bool| {
        version
          .split('-')
          .next()
          .and_then(|first| first.parse::<f64>().ok())
          .is_some_and(test)
      };
      let mut chosen: Vec<&str> = Vec::new();
      if let Some(bound) = rest.strip_prefix(">=") {
        let n = number(bound).ok_or_else(|| query_error(query, "bad version"))?;
        chosen.extend(
          versions
            .iter()
            .copied()
            .filter(|v| in_range(v, &|x| x >= n)),
        );
      } else if let Some(bound) = rest.strip_prefix("<=") {
        let n = number(bound).ok_or_else(|| query_error(query, "bad version"))?;
        chosen.extend(
          versions
            .iter()
            .copied()
            .filter(|v| in_range(v, &|x| x <= n)),
        );
      } else if let Some(bound) = rest.strip_prefix('>') {
        let n = number(bound).ok_or_else(|| query_error(query, "bad version"))?;
        chosen.extend(versions.iter().copied().filter(|v| in_range(v, &|x| x > n)));
      } else if let Some(bound) = rest.strip_prefix('<') {
        let n = number(bound).ok_or_else(|| query_error(query, "bad version"))?;
        chosen.extend(versions.iter().copied().filter(|v| in_range(v, &|x| x < n)));
      } else if let Some((from, to)) = rest
        .split_once(" - ")
        .or_else(|| rest.split_once('-'))
        .filter(|_| versions.iter().all(|v| *v != rest))
      {
        let (a, b) = (number(from), number(to));
        let (Some(a), Some(b)) = (a, b) else {
          return Err(query_error(query, "bad version range"));
        };
        chosen.extend(
          versions
            .iter()
            .copied()
            .filter(|v| in_range(v, &|x| x >= a && x <= b)),
        );
      } else if let Some(version) = versions.iter().find(|v| **v == rest) {
        chosen.push(version);
      } else {
        return Err(query_error(query, &format!("unknown version of {agent}")));
      }
      for version in chosen {
        let entry = (agent.to_string(), version.to_string());
        if !selected.contains(&entry) {
          selected.push(entry);
        }
      }
    }
  }
  Ok(selected)
}

/// The queries browserslist would find for a file: the closest
/// `browserslist` key of a `package.json`, `.browserslistrc` or
/// `browserslist` file above it.
pub(crate) fn config_queries(file_path: &str) -> Result<Vec<String>, String> {
  let absolute = std::env::current_dir()
    .map(|cwd| cwd.join(file_path))
    .unwrap_or_else(|_| PathBuf::from(file_path));
  let mut dir = absolute.parent().map(Path::to_path_buf);
  while let Some(current) = dir {
    for name in [".browserslistrc", "browserslist"] {
      if let Ok(text) = std::fs::read_to_string(current.join(name)) {
        let queries: Vec<String> = text
          .lines()
          .map(|line| line.split('#').next().unwrap_or("").trim().to_string())
          .filter(|line| !line.is_empty())
          .collect();
        if queries.iter().any(|line| line.starts_with('[')) {
          return Err(format!(
            "{}: environment sections are not supported by Gale",
            current.join(name).display()
          ));
        }
        return Ok(queries);
      }
    }
    if let Ok(text) = std::fs::read_to_string(current.join("package.json"))
      && let Ok(json) = serde_json::from_str::<serde_json::Value>(&text)
      && let Some(value) = json.get("browserslist")
    {
      return match value {
        serde_json::Value::String(query) => Ok(vec![query.clone()]),
        serde_json::Value::Array(items) => Ok(
          items
            .iter()
            .filter_map(|item| item.as_str().map(str::to_string))
            .collect(),
        ),
        _ => Err(format!(
          "{}: the \"browserslist\" key must be a string or an array",
          current.join("package.json").display()
        )),
      };
    }
    dir = current.parent().map(Path::to_path_buf);
  }
  Err("no browserslist configuration found: set the `browsers` option or add a \"browserslist\" to package.json".to_string())
}

/// What a feature lacks: browsers (with their versions) it is missing from
/// and only partly supported by, as doiuse words them.
struct Lacking {
  title: &'static str,
  missing: String,
  partial: String,
}

/// doiuse's `formatBrowserName`: `Chrome (76)`, versions in object-key
/// order (whole numbers first, ascending) and joined into ranges.
fn format_browser(agent: &str, versions: &[String]) -> String {
  let name = CANIUSE_AGENTS
    .iter()
    .find(|(id, _, _)| *id == agent)
    .map_or("", |(_, name, _)| *name);
  let (mut integers, others): (Vec<&String>, Vec<&String>) = versions.iter().partition(|v| {
    !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()) && !(v.len() > 1 && v.starts_with('0'))
  });
  integers.sort_by_key(|v| v.parse::<u64>().unwrap_or(0));
  let ordered: Vec<&String> = integers.into_iter().chain(others).collect();
  let mut ranges: Vec<Vec<String>> = Vec::new();
  let (mut start, mut end): (Option<i64>, i64) = (None, -1);
  let integer = |text: &str| {
    text
      .parse::<f64>()
      .ok()
      .filter(|n| n.fract() == 0.0)
      .map(|n| n as i64)
  };
  for (index, version) in ordered.iter().enumerate() {
    let next = ordered.get(index + 1).and_then(|v| integer(v));
    match integer(version) {
      Some(current) => {
        match start {
          None => (start, end) = (Some(current), current),
          Some(first) if current == end + 1 => {
            let _ = first;
            end = current;
          }
          Some(first) => {
            ranges.push(if first == end {
              vec![first.to_string()]
            } else {
              vec![first.to_string(), end.to_string()]
            });
            (start, end) = (Some(current), current);
          }
        }
        if next != Some(current + 1) {
          if let Some(first) = start {
            ranges.push(if first == end {
              vec![first.to_string()]
            } else {
              vec![first.to_string(), end.to_string()]
            });
          }
          (start, end) = (None, -1);
        }
      }
      None => {
        if let Some(first) = start.take() {
          ranges.push(if first == end {
            vec![first.to_string()]
          } else {
            vec![first.to_string(), end.to_string()]
          });
          end = -1;
        }
        ranges.push(vec![(*version).clone()]);
      }
    }
  }
  let joined = ranges
    .iter()
    .map(|range| range.join("-"))
    .collect::<Vec<_>>()
    .join(",");
  format!("{name} ({joined})")
}

/// The support class of `version` in a run-length encoded string.
fn support_at(encoded: &str, index: usize) -> char {
  let mut position = 0usize;
  let bytes = encoded.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    let code = bytes[i] as char;
    i += 1;
    let start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
      i += 1;
    }
    let run: usize = if start == i {
      1
    } else {
      encoded[start..i].parse().unwrap_or(1)
    };
    if index < position + run {
      return code;
    }
    position += run;
  }
  '.'
}

/// doiuse's `BrowserSelection.compileBrowserSupport` for one feature.
fn lacking(feature: usize, selected: &[Selected]) -> Option<Lacking> {
  let (_, title, support) = CANIUSE_FEATURES[feature];
  let mut missing: Vec<(&str, Vec<String>)> = Vec::new();
  let mut partial: Vec<(&str, Vec<String>)> = Vec::new();
  for (agent, encoded) in support {
    let Some(versions) = agent_versions(agent) else {
      continue;
    };
    for (index, version) in versions.iter().enumerate() {
      // `this.test(browser, version)`: a selected version inside the stats
      // key's range, compared as strings.
      let mut bounds = version.split('-');
      let low = bounds.next().unwrap_or("");
      let high = bounds.next().unwrap_or(low);
      let Some((_, chosen)) = selected
        .iter()
        .find(|(a, v)| a == agent && v.as_str() >= low && v.as_str() <= high)
      else {
        continue;
      };
      let list = match support_at(encoded, index) {
        'y' | '.' => continue,
        'a' => &mut partial,
        _ => &mut missing,
      };
      match list.iter_mut().find(|(a, _)| a == agent) {
        Some((_, versions)) => {
          if !versions.contains(chosen) {
            versions.push(chosen.clone());
          }
        }
        None => list.push((agent, vec![chosen.clone()])),
      }
    }
  }
  let describe = |list: &[(&str, Vec<String>)]| {
    list
      .iter()
      .map(|(agent, versions)| format_browser(agent, versions))
      .collect::<Vec<_>>()
      .join(", ")
  };
  let (missing, partial) = (describe(&missing), describe(&partial));
  (!missing.is_empty() || !partial.is_empty()).then_some(Lacking {
    title,
    missing,
    partial,
  })
}

/// `cleanWarningText` over doiuse's message, which the plugin wraps.
fn clean_warning_text(text: &str, ignore_partial: bool) -> String {
  let feature_index = text.rfind('(').unwrap_or(0);
  let feature_id = text[feature_index..].replace(['(', ')'], "\"");
  let support_start = text.find("not").or_else(|| text.find("only")).unwrap_or(0);
  let mut support = text
    .get(support_start..feature_index.saturating_sub(1))
    .unwrap_or("")
    .replace(['(', ')', ':'], "");
  if ignore_partial && let Some(and) = support.find(" and") {
    support.truncate(and);
  }
  format!("{feature_id} is {support}")
}

impl Check for NoUnsupportedBrowserFeaturesCheck {
  /// Flags each use of a feature the target browsers lack, at the node that
  /// uses it, once per feature.  A browser query or a feature this port
  /// cannot handle is reported as a failure of the rule, not skipped.
  fn check(&self, tree: &PostcssTree, ctx: &RuleContext) -> Vec<Diagnostic> {
    let queries = match &self.browsers {
      Some(browsers) => Ok(browsers.clone()),
      None => config_queries(ctx.file_path),
    };
    let selected = queries.and_then(|queries| resolve_queries(&queries));
    let selected = match selected {
      Ok(selected) => selected,
      Err(problem) => return vec![Diagnostic::invalid_option(format!("{NAME}: {problem}"))],
    };
    let mut features: Vec<(usize, Lacking, Detector)> = Vec::new();
    for (index, (key, _, _)) in CANIUSE_FEATURES.iter().enumerate() {
      let Some(found) = lacking(index, &selected) else {
        continue;
      };
      match detector(key) {
        Some(detector) => features.push((index, found, detector)),
        None => {
          return vec![Diagnostic::invalid_option(format!(
            "{NAME}: the selected browsers lack \"{key}\", whose detector this port does not have"
          ))];
        }
      }
    }
    let mut ignored: Vec<String> = Vec::new();
    let mut used: HashMap<String, usize> = HashMap::new();
    let mut diagnostics = Vec::new();
    for node in tree.walk() {
      if let Some(comment) = node.as_comment() {
        apply_comment(comment.text(), &features, &mut ignored);
        continue;
      }
      for (index, found, detector) in &features {
        if !detector.fires(node) {
          continue;
        }
        let key = CANIUSE_FEATURES[*index].0;
        if ignored.iter().any(|name| name == key) || self.ignore.iter().any(|name| name == key) {
          continue;
        }
        let mut parts = Vec::new();
        if !found.missing.is_empty() {
          parts.push(format!("not supported by: {}", found.missing));
        }
        if !found.partial.is_empty() {
          parts.push(format!("only partially supported by: {}", found.partial));
        }
        let text = format!("{} {} ({key})", found.title, parts.join(" and "));
        used.insert(node.source_text().to_string(), *index);
        if self.ignore_partial_support && !found.partial.is_empty() && found.missing.is_empty() {
          continue;
        }
        let details = clean_warning_text(&text, self.ignore_partial_support);
        diagnostics.push(
          Diagnostic::new(NAME, format!("Unexpected browser feature {details}"))
            .message_args([details.as_str()])
            .span(node.span()),
        );
      }
    }
    diagnostics
  }
}

/// doiuse's `Detector.comment`: `doiuse-disable` and `doiuse-enable`.
fn apply_comment(text: &str, features: &[(usize, Lacking, Detector)], ignored: &mut Vec<String>) {
  let lower = text.to_lowercase();
  if !lower.starts_with("doiuse-") {
    return;
  }
  let option = lower.split(' ').next().unwrap_or("");
  let value = lower.replacen(option, "", 1).trim().to_string();
  match option {
    "doiuse-disable" => {
      if value.is_empty() {
        *ignored = features
          .iter()
          .map(|(index, _, _)| CANIUSE_FEATURES[*index].0.to_string())
          .collect();
      } else {
        for feature in value.split(',') {
          let feature = feature.trim().to_string();
          if !ignored.contains(&feature) {
            ignored.push(feature);
          }
        }
      }
    }
    "doiuse-enable" => {
      if value.is_empty() {
        ignored.clear();
      } else {
        let without: Vec<String> = value.split(',').map(|f| f.trim().to_string()).collect();
        ignored.retain(|name| !without.contains(name));
      }
    }
    _ => {}
  }
}
