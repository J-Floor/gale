//! The six rules of `stylelint-plugin-defensive-css` 2.10.0 (MIT, Daniel
//! Yuschick) that J-OS enables.

use gale_css_parser::postcss_tree::{DeclRef, NodeRef, PostcssTree};
use gale_diagnostics::Diagnostic;
use serde_json::Value;

use crate::lint_env::LintEnv;
use crate::options::{Accept, InvalidOption, Setting};
use crate::pattern::Regex;
use crate::rule::{Check, RuleContext, declare_rule};

const HOVER: &str = "defensive-css/no-accidental-hover";
const MIXED_PREFIXES: &str = "defensive-css/no-mixed-vendor-prefixes";
const BACKGROUND_REPEAT: &str = "defensive-css/require-background-repeat";
const FLEX_WRAP: &str = "defensive-css/require-flex-wrap";
const OVERSCROLL: &str = "defensive-css/require-overscroll-behavior";
const SCROLLBAR_GUTTER: &str = "defensive-css/require-scrollbar-gutter";

/// A primary option that is `true` or `false` (neither turns the rule off).
fn read_primary(options: &mut crate::options::Options) {
  options.primary_value(&[
    Accept::True,
    Accept::Test(|value| value == &Value::Bool(false)),
  ]);
}

/// The plugin's `validateBasicOption`: a boolean, an object with a valid
/// `severity` or none, or a pair of a boolean and such an object.
fn is_basic_option(value: &Value) -> bool {
  let severity_ok = |object: &serde_json::Map<String, Value>| match object.get("severity") {
    Some(severity) => matches!(severity.as_str(), Some("error" | "warning")),
    None => true,
  };
  match value {
    Value::Bool(_) => true,
    Value::Object(object) => match object.get("severity") {
      Some(_) => severity_ok(object),
      None => object.is_empty(),
    },
    Value::Array(items) if items.len() == 2 => {
      items[0].is_boolean() && items[1].as_object().is_some_and(severity_ok)
    }
    _ => false,
  }
}

/// Whether the axis option `key` is switched off (`false`, or `[false, ...]`).
fn axis_enabled(options: &mut crate::options::Options, key: &'static str) -> bool {
  let value = options.value(key, &[Accept::Test(is_basic_option)]);
  !matches!(value, Some(Value::Bool(false)))
}

declare_rule! {
  /// Reports `:hover` outside a `(hover: hover)` media query.
  pub struct DefensiveCssNoAccidentalHover => NoAccidentalHoverCheck {
    name: HOVER,
    description: "Require :hover styles to sit inside a (hover: hover) media query",
    default_severity: Error,
  }
}
declare_rule! {
  /// Reports a selector that groups several vendor prefixes.
  pub struct DefensiveCssNoMixedVendorPrefixes => NoMixedVendorPrefixesCheck {
    name: MIXED_PREFIXES,
    description: "Disallow grouping vendor prefixes in one selector",
    default_severity: Error,
  }
}
declare_rule! {
  /// Reports a background or mask image without a repeat.
  pub struct DefensiveCssRequireBackgroundRepeat => RequireBackgroundRepeatCheck {
    name: BACKGROUND_REPEAT,
    description: "Require background-repeat (and mask-repeat) next to an image",
    default_severity: Error,
  }
}
declare_rule! {
  /// Reports `display: flex` without a wrap.
  pub struct DefensiveCssRequireFlexWrap => RequireFlexWrapCheck {
    name: FLEX_WRAP,
    description: "Require flex-wrap on flex containers",
    default_severity: Error,
  }
}
declare_rule! {
  /// Reports scrollable overflow without overscroll-behavior.
  pub struct DefensiveCssRequireOverscrollBehavior => RequireOverscrollBehaviorCheck {
    name: OVERSCROLL,
    description: "Require overscroll-behavior with scrollable overflow",
    default_severity: Error,
  }
}
declare_rule! {
  /// Reports scrollable overflow without scrollbar-gutter.
  pub struct DefensiveCssRequireScrollbarGutter => RequireScrollbarGutterCheck {
    name: SCROLLBAR_GUTTER,
    description: "Require scrollbar-gutter with scrollable overflow",
    default_severity: Error,
  }
}

/// `no-accidental-hover`.
pub struct NoAccidentalHoverCheck;
/// `no-mixed-vendor-prefixes`.
pub struct NoMixedVendorPrefixesCheck;
/// `require-flex-wrap`.
pub struct RequireFlexWrapCheck;
/// `require-background-repeat`.
pub struct RequireBackgroundRepeatCheck {
  background: bool,
  mask: bool,
}
/// `require-overscroll-behavior`.
pub struct RequireOverscrollBehaviorCheck {
  x: bool,
  y: bool,
}
/// `require-scrollbar-gutter`.
pub struct RequireScrollbarGutterCheck {
  x: bool,
  y: bool,
}

/// A rule that takes only `severity` as a secondary option.
fn severity_only(setting: &Setting) -> Result<(), Vec<InvalidOption>> {
  let mut options = setting.options();
  read_primary(&mut options);
  options.framework_keys_only();
  options.finish()
}

impl NoAccidentalHoverCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    severity_only(setting).map(|()| Self)
  }
}
impl NoMixedVendorPrefixesCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    severity_only(setting).map(|()| Self)
  }
}
impl RequireFlexWrapCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    severity_only(setting).map(|()| Self)
  }
}
impl RequireBackgroundRepeatCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    read_primary(&mut options);
    let background = axis_enabled(&mut options, "background-repeat");
    let mask = axis_enabled(&mut options, "mask-repeat");
    options.finish()?;
    Ok(Self { background, mask })
  }
}
impl RequireOverscrollBehaviorCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    read_primary(&mut options);
    let (x, y) = (
      axis_enabled(&mut options, "x"),
      axis_enabled(&mut options, "y"),
    );
    options.finish()?;
    Ok(Self { x, y })
  }
}
impl RequireScrollbarGutterCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    read_primary(&mut options);
    let (x, y) = (
      axis_enabled(&mut options, "x"),
      axis_enabled(&mut options, "y"),
    );
    options.finish()?;
    Ok(Self { x, y })
  }
}

/// `hasMatchingAncestor` for the `@media` test of `no-accidental-hover`.
fn in_hover_media(node: NodeRef) -> bool {
  node.ancestors().any(|ancestor| {
    ancestor
      .as_at_rule()
      .is_some_and(|at| at.name() == "media" && at.params().contains("hover"))
  })
}

impl Check for NoAccidentalHoverCheck {
  /// Flags a rule whose selector has `:hover` (outside `:not(...)`) and
  /// that sits in no `@media` mentioning `hover`, at the selector.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let selector = rule.selector();
      if !selector.contains(":hover") || has_not_with_hover(selector) || in_hover_media(rule.node())
      {
        continue;
      }
      diagnostics.push(
        Diagnostic::new(
          HOVER,
          format!(
            "Unexpected :hover selector \"{selector}\" not wrapped in a \"(hover: hover)\" media query. Learn more: https://defensivecss.dev/tip/hover-media/"
          ),
        )
        .message_args([selector])
        .span(rule.node().word_span(selector)),
      );
    }
    diagnostics
  }
}

/// `/:not\(([^)]*:hover[^)]*)\)/.test(selector)`.
fn has_not_with_hover(selector: &str) -> bool {
  selector.match_indices(":not(").any(|(at, _)| {
    let rest = &selector[at + 5..];
    rest
      .find(')')
      .is_some_and(|close| rest[..close].contains(":hover"))
  })
}

impl Check for NoMixedVendorPrefixesCheck {
  /// Flags a selector that holds prefixes of more than one vendor.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let selector = rule.selector();
      let mut vendors: Vec<&str> = Vec::new();
      for vendor in ["moz", "ms", "o", "webkit"] {
        let marker = format!("-{vendor}-");
        let found = selector.contains(marker.as_str());
        if found {
          vendors.push(vendor);
        }
      }
      if vendors.len() > 1 {
        diagnostics.push(
          Diagnostic::new(
            MIXED_PREFIXES,
            format!(
              "Multiple vendor prefixes found in selector \"{selector}\". Split each vendor prefix into its own, individual rule. Learn more: https://defensivecss.dev/tip/grouping-selectors"
            ),
          )
          .message_args([selector])
          .span(rule.node().word_span(selector)),
        );
      }
    }
    diagnostics
  }
}

/// `/(^|\\s)(no-repeat|repeat(-[xy])?|space|round)(\\s|$)/i`.
fn has_shorthand_repeat(value: &str) -> bool {
  let lower = value.to_ascii_lowercase();
  [
    "no-repeat",
    "repeat-x",
    "repeat-y",
    "repeat",
    "space",
    "round",
  ]
  .iter()
  .any(|word| {
    lower.match_indices(word).any(|(at, _)| {
      let before = lower[..at].chars().next_back();
      let after = lower[at + word.len()..].chars().next();
      before.is_none_or(char::is_whitespace) && after.is_none_or(char::is_whitespace)
    })
  })
}

impl Check for RequireBackgroundRepeatCheck {
  /// Flags a rule with a background or mask image and no repeat, at the
  /// image declaration (the selector's text when it appears in it).
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let (mut has_image, mut has_repeat, mut image_node): (bool, bool, Option<DeclRef>) =
        (false, false, None);
      let (mut has_mask, mut has_mask_repeat, mut mask_node): (bool, bool, Option<DeclRef>) =
        (false, false, None);
      for decl in rule.node().walk_decls() {
        let (prop, value) = (decl.prop(), decl.value());
        if self.background {
          if prop == "background-image" || (prop == "background" && value.contains("url(")) {
            has_image = true;
            if prop == "background" && has_shorthand_repeat(value) {
              has_repeat = true;
            } else {
              image_node = Some(decl);
            }
          }
          if prop == "background-repeat" {
            has_repeat = true;
          }
        }
        if self.mask {
          if prop == "mask-image" || (prop == "mask" && value.contains("url(")) {
            has_mask = true;
            if prop == "mask" && has_shorthand_repeat(value) {
              has_mask_repeat = true;
            } else {
              mask_node = Some(decl);
            }
          }
          if prop == "mask-repeat" {
            has_mask_repeat = true;
          }
        }
      }
      let selector = rule.selector();
      if self.background
        && has_image
        && !has_repeat
        && let Some(node) = image_node
      {
        diagnostics.push(
          Diagnostic::new(
            BACKGROUND_REPEAT,
            format!(
              "Expected background-repeat when using background-image with selector \"{selector}\". Learn more: https://defensivecss.dev/tip/bg-repeat"
            ),
          )
          .message_args([selector])
          .span(node.node().word_span(selector)),
        );
      }
      if self.mask
        && has_mask
        && !has_mask_repeat
        && let Some(node) = mask_node
      {
        diagnostics.push(
          Diagnostic::new(
            BACKGROUND_REPEAT,
            format!(
              "Expected mask-repeat when using mask-image with selector \"{selector}\". Learn more: https://defensivecss.dev/tip/bg-repeat"
            ),
          )
          .message_args([selector])
          .span(node.node().word_span(selector)),
        );
      }
    }
    diagnostics
  }
}

impl Check for RequireFlexWrapCheck {
  /// Flags `display: flex` in a rule that wraps nothing and is no column.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let (mut flex, mut wrap, mut column) = (false, false, false);
      let mut display: Option<DeclRef> = None;
      for decl in rule.node().walk_decls() {
        let (prop, value) = (decl.prop(), decl.value());
        if prop == "display" && value.contains("flex") {
          flex = true;
          display = Some(decl);
        }
        if prop == "flex-direction" && value.contains("column") {
          column = true;
        }
        if prop == "flex-flow" {
          if value.contains("column") {
            column = true;
          }
          if has_wrap_value(value) {
            wrap = true;
          }
        }
        if prop == "flex-wrap" {
          wrap = true;
        }
      }
      let (true, false, false, Some(node)) = (flex, wrap, column, display) else {
        continue;
      };
      let selector = rule.selector();
      diagnostics.push(
        Diagnostic::new(
          FLEX_WRAP,
          format!(
            "Expected flex-wrap or flex-flow with wrap value when using display: flex at selector \"{selector}\". Learn more: https://defensivecss.dev/tip/flexbox-wrapping"
          ),
        )
        .message_args([selector])
        .span(node.node().word_span(selector)),
      );
    }
    diagnostics
  }
}

/// `/\\b(no)?wrap(-reverse)?\\b/.test(value)`.
fn has_wrap_value(value: &str) -> bool {
  static WRAP: std::sync::LazyLock<Regex> =
    std::sync::LazyLock::new(|| Regex::new(r"\b(no)?wrap(-reverse)?\b").expect("a valid pattern"));
  WRAP.is_match(value).unwrap_or(false)
}

/// The axis an overflow property sets: `x`, `y` or both (`b`).
fn overflow_axis(prop: &str) -> Option<char> {
  match prop {
    "overflow-x" | "overflow-inline" => Some('x'),
    "overflow-y" | "overflow-block" => Some('y'),
    "overflow" => Some('b'),
    _ => None,
  }
}

fn is_scrollable(value: &str) -> bool {
  value.contains("auto") || value.contains("scroll")
}

/// The report for the scroll rules: `message` for `selector`, at `node`.
fn scroll_report(name: &'static str, node: DeclRef, selector: &str, template: &str) -> Diagnostic {
  Diagnostic::new(name, template.replace("{selector}", selector))
    .message_args([selector])
    .span(node.node().word_span(selector))
}

impl Check for RequireOverscrollBehaviorCheck {
  /// Flags scrollable overflow (on the checked axes) with no
  /// `overscroll-behavior` for that axis, at the last overflow declaration;
  /// one report per rule.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let (mut scroll_x, mut scroll_y, mut behave_x, mut behave_y) = (false, false, false, false);
      let mut overflow: Option<DeclRef> = None;
      for decl in rule.node().walk_decls() {
        let (prop, value) = (decl.prop(), decl.value());
        if let Some(axis) = overflow_axis(prop)
          && is_scrollable(value)
        {
          overflow = Some(decl);
          scroll_x |= axis != 'y';
          scroll_y |= axis != 'x';
        }
        match prop {
          "overscroll-behavior-x" | "overscroll-behavior-inline" => behave_x = true,
          "overscroll-behavior-y" | "overscroll-behavior-block" => behave_y = true,
          "overscroll-behavior" => {
            behave_x = true;
            behave_y = true;
          }
          _ => {}
        }
      }
      let Some(node) = overflow else { continue };
      let template = "Expected overscroll-behavior property when using scrollable overflow at selector \"{selector}\". Learn more: https://defensivecss.dev/tip/scroll-chain";
      if (self.x && scroll_x && !behave_x) || (self.y && scroll_y && !behave_y) {
        diagnostics.push(scroll_report(OVERSCROLL, node, rule.selector(), template));
      }
    }
    diagnostics
  }
}

impl Check for RequireScrollbarGutterCheck {
  /// Flags scrollable overflow (on the checked axes) with no
  /// `scrollbar-gutter`, at the last overflow declaration; one report per
  /// rule.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let (mut scroll_x, mut scroll_y, mut gutter) = (false, false, false);
      let mut overflow: Option<DeclRef> = None;
      for decl in rule.node().walk_decls() {
        if let Some(axis) = overflow_axis(decl.prop())
          && is_scrollable(decl.value())
        {
          overflow = Some(decl);
          scroll_x |= axis != 'y';
          scroll_y |= axis != 'x';
        }
        if decl.prop() == "scrollbar-gutter" {
          gutter = true;
        }
      }
      let Some(node) = overflow else { continue };
      let template = "Expected scrollbar-gutter property when using scrollable overflow at selector \"{selector}\". Learn more: https://defensivecss.dev/tip/scrollbar-gutter";
      if (self.x && scroll_x && !gutter) || (self.y && scroll_y && !gutter) {
        diagnostics.push(scroll_report(
          SCROLLBAR_GUTTER,
          node,
          rule.selector(),
          template,
        ));
      }
    }
    diagnostics
  }
}
