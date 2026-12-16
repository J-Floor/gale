use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind};
use gale_diagnostics::{Diagnostic, Span};

use crate::autoprefixable;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "plugin/no-low-performance-animation-properties";

declare_rule! {
  /// Reports animating a property that causes layout or paint, in
  /// `transition`, `transition-property` and `@keyframes`.
  ///
  /// A port of `stylelint-high-performance-animation` 2.1.0 (MIT,
  /// kristerkari).
  pub struct PluginNoLowPerformanceAnimationProperties => PluginNoLowPerformanceAnimationPropertiesCheck {
    name: NAME,
    description: "Disallow animating properties that cause layout or paint",
    default_severity: Warning,
  }
}

/// `plugin/no-low-performance-animation-properties` as configured.
pub struct PluginNoLowPerformanceAnimationPropertiesCheck {
  /// `ignore: "paint-properties"`: only layout properties are rejected.
  layout_only: bool,
  /// `ignoreProperties`: properties (and `all`) left alone.
  ignored: Vec<String>,
}

impl PluginNoLowPerformanceAnimationPropertiesCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    let ignore = options.keywords("ignore", &["paint-properties"]);
    let ignored = options.strings("ignoreProperties");
    options.finish()?;
    Ok(Self {
      layout_only: ignore.contains(&"paint-properties"),
      ignored,
    })
  }
}

const LAYOUT: &[&str] = &[
  "position",
  "top",
  "bottom",
  "left",
  "right",
  "inset-block-start",
  "inset-block-end",
  "inset-inline-start",
  "inset-inline-end",
  "width",
  "height",
  "inline-size",
  "block-size",
  "min-height",
  "max-height",
  "max-width",
  "min-width",
  "min-block-size",
  "max-block-size",
  "min-inline-size",
  "max-inline-size",
  "padding",
  "padding-bottom",
  "padding-left",
  "padding-right",
  "padding-top",
  "padding-block-end",
  "padding-inline-start",
  "padding-inline-end",
  "padding-block-start",
  "margin",
  "margin-bottom",
  "margin-left",
  "margin-right",
  "margin-top",
  "margin-block-end",
  "margin-inline-start",
  "margin-inline-end",
  "margin-block-start",
  "display",
  "border-width",
  "border-spacing",
  "border-collapse",
  "border",
  "font",
  "font-size",
  "font-family",
  "font-weight",
  "font-style",
  "float",
  "overflow-y",
  "overflow-x",
  "overflow",
  "overflow-block",
  "overflow-inline",
  "line-height",
  "vertical-align",
  "clear",
  "white-space",
  "list-style",
  "list-style-type",
  "zoom",
  "content",
  "box-sizing",
  "text-shadow",
  "text-align",
  "text-indent",
  "text-transform",
  "text-overflow",
  "word-wrap",
  "letter-spacing",
  "appearance",
  "direction",
];

const PAINT: &[&str] = &[
  "color",
  "border-color",
  "border-style",
  "border-radius",
  "visibility",
  "text-decoration",
  "background",
  "background-color",
  "background-size",
  "background-image",
  "background-position",
  "background-repeat",
  "outline",
  "outline-style",
  "outline-width",
  "outline-color",
  "box-shadow",
];

/// `cssTimingFunctionsRE`: `^linear|ease|ease-in|...|frames.*`, which is a
/// prefix test for `linear` and a substring test for the rest.
fn is_timing_function(value: &str) -> bool {
  value.starts_with("linear")
    || [
      "ease",
      "ease-in",
      "ease-out",
      "ease-in-out",
      "cubic-bezier",
      "step-start",
      "step-end",
      "steps",
      "frames",
    ]
    .iter()
    .any(|name| value.contains(name))
}

/// `valueParser.unit(value)` being truthy: the text starts with a number.
fn starts_with_number(value: &str) -> bool {
  let rest = value.strip_prefix(['+', '-']).unwrap_or(value);
  let mut chars = rest.chars();
  match chars.next() {
    Some(c) if c.is_ascii_digit() => true,
    Some('.') => chars.next().is_some_and(|c| c.is_ascii_digit()),
    _ => false,
  }
}

impl PluginNoLowPerformanceAnimationPropertiesCheck {
  /// Whether `value` (unprefixed) is a property to reject.
  fn rejects(&self, value: &str, allow_all: bool) -> bool {
    !self.ignored.iter().any(|name| name == value)
      && (LAYOUT.contains(&value)
        || (!self.layout_only && PAINT.contains(&value))
        || (allow_all && value == "all"))
  }
}

fn message(kind: &str, property: &str) -> String {
  format!("Unexpected use of low performance {kind} property ({property}).")
}

impl Check for PluginNoLowPerformanceAnimationPropertiesCheck {
  /// Flags layout and paint properties named in `transition-property`, in
  /// the `transition` shorthand (all of it, when it names none), and
  /// declared inside `@keyframes`.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let start = decl.value_start();
      if decl.prop() == "transition-property" {
        let parsed = value_parser::parse(decl.value());
        value_parser::walk(&parsed, &mut |node| {
          let value = autoprefixable::unprefixed(node.value);
          if node.kind == NodeKind::Word && self.rejects(value, true) {
            diagnostics.push(
              Diagnostic::new(NAME, message("transition", node.value))
                .message_args(["transition", node.value])
                .span(Span::new(start + node.source_index, node.value.len())),
            );
          }
          true
        });
      }
      if decl.prop() == "transition" {
        // A later `transition-property` in the same block wins.
        let mut next = decl.node().next();
        let mut overridden = false;
        while let Some(node) = next {
          if node
            .as_decl()
            .is_some_and(|sibling| sibling.prop() == "transition-property")
          {
            overridden = true;
            break;
          }
          next = node.next();
        }
        if overridden {
          continue;
        }
        let parsed = value_parser::parse(decl.value());
        let nodes: Vec<(usize, &str)> = parsed
          .iter()
          .filter(|node| node.kind == NodeKind::Word || node.kind == NodeKind::Function)
          .map(|node| (node.source_index, node.value))
          .collect();
        if !self.ignored.iter().any(|name| name == "all") {
          let named = nodes
            .iter()
            .filter(|(_, value)| !starts_with_number(value) && !is_timing_function(value))
            .count();
          if !nodes.is_empty() && named == 0 {
            let (index, value) = nodes[0];
            diagnostics.push(
              Diagnostic::new(NAME, message("transition", "all"))
                .message_args(["transition", "all"])
                .span(Span::new(start + index, value.len())),
            );
            continue;
          }
        }
        for (index, value) in nodes {
          if self.rejects(autoprefixable::unprefixed(value), true) {
            diagnostics.push(
              Diagnostic::new(NAME, message("transition", value))
                .message_args(["transition", value])
                .span(Span::new(start + index, value.len())),
            );
          }
        }
      }
    }
    for at_rule in tree
      .walk_at_rules()
      .filter(|at| at.name().eq_ignore_ascii_case("keyframes"))
    {
      for decl in at_rule.node().walk_decls() {
        if self.rejects(autoprefixable::unprefixed(decl.prop()), false) {
          diagnostics.push(
            Diagnostic::new(NAME, message("animation", decl.prop()))
              .message_args(["animation", decl.prop()])
              .span(decl.span()),
          );
        }
      }
    }
    diagnostics.sort_by_key(|diagnostic| diagnostic.span.offset);
    diagnostics
  }
}
