//! The three rules of `stylelint-plugin-logical-css` 2.1.1 (MIT, Daniel
//! Yuschick): physical properties, keywords and units that have a logical
//! equivalent.

use std::sync::LazyLock;

use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::Diagnostic;

use crate::lint_env::LintEnv;
use crate::options::{Accept, InvalidOption, Setting};
use crate::pattern::Regex;
use crate::rule::{Check, RuleContext, declare_rule};

const KEYWORDS_NAME: &str = "logical-css/require-logical-keywords";
const PROPERTIES_NAME: &str = "logical-css/require-logical-properties";
const UNITS_NAME: &str = "logical-css/require-logical-units";

/// The options of all three rules: a primary `true` or `false` (which does
/// not switch the rule off), `ignore` (names from `allowed`) and `fix`;
/// `severity` is read by the runner, and any other key is invalid.
fn read_ignore(
  setting: &Setting,
  allowed: &[&'static str],
) -> Result<Vec<String>, Vec<InvalidOption>> {
  let mut options = setting.options();
  options.primary_value(&[
    Accept::True,
    Accept::Test(|value| value == &serde_json::Value::Bool(false)),
  ]);
  options.flag("fix");
  let ignore = options.keywords("ignore", allowed);
  options.finish()?;
  Ok(ignore.into_iter().map(str::to_string).collect())
}

/// The physical properties `require-logical-properties` knows.
const PHYSICAL_PROPERTIES: &[&str] = &[
  "border-bottom",
  "border-bottom-color",
  "border-bottom-left-radius",
  "border-bottom-right-radius",
  "border-bottom-style",
  "border-bottom-width",
  "border-left",
  "border-left-color",
  "border-left-style",
  "border-left-width",
  "border-right",
  "border-right-color",
  "border-right-style",
  "border-right-width",
  "border-top",
  "border-top-color",
  "border-top-left-radius",
  "border-top-right-radius",
  "border-top-style",
  "border-top-width",
  "bottom",
  "contain-intrinsic-height",
  "contain-intrinsic-width",
  "height",
  "left",
  "margin-bottom",
  "margin-left",
  "margin-right",
  "margin-top",
  "max-height",
  "max-width",
  "min-height",
  "min-width",
  "overflow-x",
  "overflow-y",
  "overscroll-behavior-x",
  "overscroll-behavior-y",
  "padding-bottom",
  "padding-left",
  "padding-right",
  "padding-top",
  "right",
  "scroll-margin-bottom",
  "scroll-margin-left",
  "scroll-margin-right",
  "scroll-margin-top",
  "scroll-padding-bottom",
  "scroll-padding-left",
  "scroll-padding-right",
  "scroll-padding-top",
  "top",
  "width",
];

/// The physical units `require-logical-units` knows.
const PHYSICAL_UNITS: &[&str] = &[
  "cqh", "cqw", "dvh", "dvw", "lvh", "lvw", "svh", "svw", "vh", "vw",
];

declare_rule! {
  /// Reports a physical directional keyword where a logical one exists.
  pub struct LogicalCssRequireLogicalKeywords => LogicalKeywordsCheck {
    name: KEYWORDS_NAME,
    description: "Require logical keywords instead of physical ones",
    default_severity: Error,
  }
}

declare_rule! {
  /// Reports a physical property where a logical one exists.
  pub struct LogicalCssRequireLogicalProperties => LogicalPropertiesCheck {
    name: PROPERTIES_NAME,
    description: "Require logical properties instead of physical ones",
    default_severity: Error,
  }
}

declare_rule! {
  /// Reports a physical viewport or container unit where a logical one exists.
  pub struct LogicalCssRequireLogicalUnits => LogicalUnitsCheck {
    name: UNITS_NAME,
    description: "Require logical units instead of physical ones",
    default_severity: Error,
  }
}

/// `require-logical-keywords`.
pub struct LogicalKeywordsCheck {
  ignore: Vec<String>,
}
/// `require-logical-properties`.
pub struct LogicalPropertiesCheck {
  ignore: Vec<String>,
}
/// `require-logical-units`.
pub struct LogicalUnitsCheck {
  ignore: Vec<String>,
}

impl LogicalKeywordsCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    Ok(Self {
      ignore: read_ignore(setting, KEYWORD_PROPERTIES)?,
    })
  }
}
impl LogicalPropertiesCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    Ok(Self {
      ignore: read_ignore(setting, PHYSICAL_PROPERTIES)?,
    })
  }
}
impl LogicalUnitsCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    Ok(Self {
      ignore: read_ignore(setting, PHYSICAL_UNITS)?,
    })
  }
}

/// The properties that take directional keywords.
const KEYWORD_PROPERTIES: &[&str] = &[
  "box-orient",
  "caption-side",
  "clear",
  "float",
  "offset-anchor",
  "offset-position",
  "resize",
  "text-align",
  "text-align-last",
];

/// The logical keyword for a physical `keyword` of `property`.
fn logical_keyword(property: &str, keyword: &str) -> Option<&'static str> {
  Some(match (property, keyword) {
    ("box-orient", "horizontal") => "inline-axis",
    ("box-orient", "vertical") => "block-axis",
    ("caption-side" | "offset-anchor" | "offset-position", "bottom") => "block-end",
    ("caption-side" | "offset-anchor" | "offset-position", "left") => "inline-start",
    ("caption-side" | "offset-anchor" | "offset-position", "right") => "inline-end",
    ("caption-side" | "offset-anchor" | "offset-position", "top") => "block-start",
    ("clear" | "float", "left") => "inline-start",
    ("clear" | "float", "right") => "inline-end",
    ("resize", "horizontal") => "inline",
    ("resize", "vertical") => "block",
    ("text-align" | "text-align-last", "left") => "start",
    ("text-align" | "text-align-last", "right") => "end",
    _ => return None,
  })
}

/// `getPhysicalKeywords`: the physical keywords among the words of `value`
/// once function calls are removed, in order, repeats included.
fn physical_keywords(value: &str) -> Vec<String> {
  // `value.replace(/\b\w+\([^)]*\)/g, "")`
  let mut stripped = String::new();
  let bytes = value.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    let word_start = i;
    let mut j = i;
    while j < bytes.len() && (bytes[j].is_ascii_alphanumeric() || bytes[j] == b'_') {
      j += 1;
    }
    let at_boundary = word_start == 0
      || !(bytes[word_start - 1].is_ascii_alphanumeric() || bytes[word_start - 1] == b'_');
    if j > word_start
      && at_boundary
      && bytes.get(j) == Some(&b'(')
      && let Some(close) = value[j..].find(')')
    {
      i = j + close + 1;
      continue;
    }
    let ch_len = value[i..].chars().next().map_or(1, char::len_utf8);
    stripped.push_str(&value[i..i + ch_len]);
    i += ch_len;
  }
  stripped
    .to_lowercase()
    .split(|c: char| c.is_whitespace() || c == ',')
    .filter(|token| !token.is_empty() && token.chars().all(|c| c.is_ascii_lowercase() || c == '-'))
    .filter(|token| {
      [
        "horizontal",
        "vertical",
        "x",
        "y",
        "bottom",
        "left",
        "right",
        "top",
      ]
      .contains(token)
    })
    .map(str::to_string)
    .collect()
}

impl Check for LogicalKeywordsCheck {
  /// Flags a physical keyword in a property that has logical ones, once
  /// per distinct keyword, at the declaration.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let property = decl.prop();
      if !KEYWORD_PROPERTIES.contains(&property) || self.ignore.iter().any(|name| name == property)
      {
        continue;
      }
      let mut reported: Vec<String> = Vec::new();
      for keyword in physical_keywords(decl.value()) {
        if reported.contains(&keyword) {
          continue;
        }
        reported.push(keyword.clone());
        let Some(logical) = logical_keyword(property, &keyword) else {
          continue;
        };
        diagnostics.push(
          Diagnostic::new(
            KEYWORDS_NAME,
            format!(
              "Unexpected physical CSS directional keyword {keyword}. Please use the logical equivalent — {logical}"
            ),
          )
          .message_args([keyword.as_str(), logical])
          .span(decl.span()),
        );
      }
    }
    diagnostics
  }
}

/// The logical property for a physical one.
fn logical_property(property: &str) -> Option<&'static str> {
  Some(match property {
    "border-bottom" => "border-block-end",
    "border-bottom-color" => "border-block-end-color",
    "border-bottom-left-radius" => "border-end-start-radius",
    "border-bottom-right-radius" => "border-end-end-radius",
    "border-bottom-style" => "border-block-end-style",
    "border-bottom-width" => "border-block-end-width",
    "border-left" => "border-inline-start",
    "border-left-color" => "border-inline-start-color",
    "border-left-style" => "border-inline-start-style",
    "border-left-width" => "border-inline-start-width",
    "border-right" => "border-inline-end",
    "border-right-color" => "border-inline-end-color",
    "border-right-style" => "border-inline-end-style",
    "border-right-width" => "border-inline-end-width",
    "border-top" => "border-block-start",
    "border-top-color" => "border-block-start-color",
    "border-top-left-radius" => "border-start-start-radius",
    "border-top-right-radius" => "border-start-end-radius",
    "border-top-style" => "border-block-start-style",
    "border-top-width" => "border-block-start-width",
    "bottom" => "inset-block-end",
    "contain-intrinsic-height" => "contain-intrinsic-block-size",
    "contain-intrinsic-width" => "contain-intrinsic-inline-size",
    "height" => "block-size",
    "left" => "inset-inline-start",
    "margin-bottom" => "margin-block-end",
    "margin-left" => "margin-inline-start",
    "margin-right" => "margin-inline-end",
    "margin-top" => "margin-block-start",
    "max-height" => "max-block-size",
    "max-width" => "max-inline-size",
    "min-height" => "min-block-size",
    "min-width" => "min-inline-size",
    "overflow-x" => "overflow-inline",
    "overflow-y" => "overflow-block",
    "overscroll-behavior-x" => "overscroll-behavior-inline",
    "overscroll-behavior-y" => "overscroll-behavior-block",
    "padding-bottom" => "padding-block-end",
    "padding-left" => "padding-inline-start",
    "padding-right" => "padding-inline-end",
    "padding-top" => "padding-block-start",
    "right" => "inset-inline-end",
    "scroll-margin-bottom" => "scroll-margin-block-end",
    "scroll-margin-left" => "scroll-margin-inline-start",
    "scroll-margin-right" => "scroll-margin-inline-end",
    "scroll-margin-top" => "scroll-margin-block-start",
    "scroll-padding-bottom" => "scroll-padding-block-end",
    "scroll-padding-left" => "scroll-padding-inline-start",
    "scroll-padding-right" => "scroll-padding-inline-end",
    "scroll-padding-top" => "scroll-padding-block-start",
    "top" => "inset-block-start",
    "width" => "inline-size",
    _ => return None,
  })
}

impl Check for LogicalPropertiesCheck {
  /// Flags a physical property, at the declaration.  Vendor prefixes are
  /// looked through, as the plugin does by removing the first occurrence
  /// of each from the name.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let raw = decl.prop();
      let mut sanitized = raw.to_lowercase();
      for prefix in ["-webkit-", "-moz-", "-o-", "-ms-"] {
        sanitized = sanitized.replacen(prefix, "", 1);
      }
      let Some(logical) = logical_property(&sanitized) else {
        continue;
      };
      if self
        .ignore
        .iter()
        .any(|name| *name == sanitized || name == raw)
      {
        continue;
      }
      diagnostics.push(
        Diagnostic::new(
          PROPERTIES_NAME,
          format!(
            "Unexpected physical CSS property {raw}. Please use the logical equivalent — {logical}"
          ),
        )
        .message_args([raw, logical])
        .span(decl.span()),
      );
    }
    diagnostics
  }
}

/// `/\b\d+(\.\d+)?\s*(cqh|cqw|dvh|dvw|lvh|lvw|svh|svw|vh|vw)\b/g`.
static PHYSICAL_UNIT: LazyLock<Regex> = LazyLock::new(|| {
  Regex::new(r"\b\d+(\.\d+)?\s*(cqh|cqw|dvh|dvw|lvh|lvw|svh|svw|vh|vw)\b").expect("a valid pattern")
});

/// The logical unit for a physical one.
fn logical_unit(unit: &str) -> Option<&'static str> {
  Some(match unit {
    "cqh" => "cqb",
    "cqw" => "cqi",
    "dvh" => "dvb",
    "dvw" => "dvi",
    "lvh" => "lvb",
    "lvw" => "lvi",
    "svh" => "svb",
    "svw" => "svi",
    "vh" => "vb",
    "vw" => "vi",
    _ => return None,
  })
}

impl Check for LogicalUnitsCheck {
  /// Flags each physical viewport or container unit in a value, at the
  /// declaration, once per occurrence.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      for found in PHYSICAL_UNIT.captures_iter(decl.value()).flatten() {
        let Some(unit) = found.get(2).map(|unit| unit.as_str()) else {
          continue;
        };
        if self.ignore.iter().any(|name| name == unit) {
          continue;
        }
        let Some(logical) = logical_unit(unit) else {
          continue;
        };
        diagnostics.push(
          Diagnostic::new(
            UNITS_NAME,
            format!(
              "Unexpected physical CSS unit {unit}. Please use the logical equivalent — {logical}"
            ),
          )
          .message_args([unit, logical])
          .span(decl.span()),
        );
      }
    }
    diagnostics
  }
}
