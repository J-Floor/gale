use std::collections::HashMap;

use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::Diagnostic;

use crate::autoprefixable;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::pattern;
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "plugin/declaration-block-no-ignored-properties";

declare_rule! {
  /// Reports a declaration that a sibling declaration makes ignored, such as
  /// `width` next to `display: inline`.
  ///
  /// A port of `stylelint-declaration-block-no-ignored-properties` 3.1.0
  /// (MIT, kristerkari), quirks included.
  pub struct PluginDeclarationBlockNoIgnoredProperties => PluginDeclarationBlockNoIgnoredPropertiesCheck {
    name: NAME,
    description: "Disallow property values that are ignored due to another property value in the same rule",
    default_severity: Warning,
  }
}

/// `plugin/declaration-block-no-ignored-properties`, which takes no options.
pub struct PluginDeclarationBlockNoIgnoredPropertiesCheck;

impl PluginDeclarationBlockNoIgnoredPropertiesCheck {
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// A property and value pair, and the properties it makes ignored.
struct Ignore {
  property: &'static str,
  value: &'static str,
  ignored: &'static [&'static str],
}

const IGNORES: &[Ignore] = &[
  Ignore {
    property: "display",
    value: "inline",
    ignored: &[
      "width",
      "min-width",
      "max-width",
      "height",
      "min-height",
      "max-height",
      "margin",
      "margin-top",
      "margin-bottom",
      "overflow",
      "overflow-x",
      "overflow-y",
      "inline-size",
      "min-inline-size",
      "max-inline-size",
      "block-size",
      "min-block-size",
      "max-block-size",
      "margin-block-start",
      "margin-block-end",
      "overflow-block",
      "overflow-inline",
    ],
  },
  Ignore {
    property: "display",
    value: "list-item",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "display",
    value: "block",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "display",
    value: "flex",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "display",
    value: "table",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "display",
    value: "/^table-(row|row-group|column|column-group|header-group|footer-group|cell)$/",
    ignored: &[
      "margin",
      "margin-top",
      "margin-right",
      "margin-bottom",
      "margin-left",
      "margin-block-start",
      "margin-inline-end",
      "margin-block-end",
      "margin-inline-start",
    ],
  },
  Ignore {
    property: "display",
    value: "/^table-(row|row-group|column|column-group|header-group|footer-group)$/",
    ignored: &[
      "padding",
      "padding-top",
      "padding-right",
      "padding-bottom",
      "padding-left",
      "padding-block-start",
      "padding-inline-end",
      "padding-block-end",
      "padding-inline-start",
    ],
  },
  Ignore {
    property: "display",
    value: "/^table-(row|row-group|column|column-group|header-group|footer-group|caption)$/",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "display",
    value: "/^table-(row|row-group)$/",
    ignored: &[
      "width",
      "min-width",
      "max-width",
      "inline-size",
      "min-inline-size",
      "max-inline-size",
    ],
  },
  Ignore {
    property: "display",
    value: "/^table-(column|column-group)$/",
    ignored: &[
      "height",
      "min-height",
      "max-height",
      "block-size",
      "min-block-size",
      "max-block-size",
    ],
  },
  Ignore {
    property: "float",
    value: "left",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "float",
    value: "right",
    ignored: &["vertical-align"],
  },
  Ignore {
    property: "position",
    value: "static",
    ignored: &[
      "top",
      "right",
      "bottom",
      "left",
      "z-index",
      "inset-block-start",
      "inset-inline-end",
      "inset-block-end",
      "inset-inline-start",
    ],
  },
  Ignore {
    property: "position",
    value: "absolute",
    ignored: &["float", "clear", "vertical-align"],
  },
  Ignore {
    property: "position",
    value: "fixed",
    ignored: &["float", "clear", "vertical-align"],
  },
  Ignore {
    property: "list-style-type",
    value: "none",
    ignored: &["list-style-image"],
  },
  Ignore {
    property: "overflow",
    value: "visible",
    ignored: &["resize"],
  },
];

/// The plugin's `matchesStringOrRegExp`: `/regex/` (or `/regex/i`) or an
/// exact string.
fn matches(input: &str, comparison: &str) -> bool {
  let is_regex =
    comparison.starts_with('/') && (comparison.ends_with('/') || comparison.ends_with("/i"));
  if !is_regex {
    return input == comparison;
  }
  let insensitive = comparison.ends_with('i');
  let source = &comparison[1..comparison.len() - if insensitive { 2 } else { 1 }];
  let literal = format!("/{source}/{}", if insensitive { "i" } else { "" });
  pattern::compile(&literal).is_ok_and(|regex| pattern::is_match(&regex, input))
}

impl Check for PluginDeclarationBlockNoIgnoredPropertiesCheck {
  /// Flags a declaration that another declaration in the same rule makes
  /// ignored, at the ignored declaration.  The plugin reads every
  /// declaration inside a rule, nested rules included, keeps the last one
  /// per property, and skips the sibling whose position equals the
  /// position of the property in that map; all of that is kept.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for rule in tree.walk_rules() {
      let mut order: Vec<&str> = Vec::new();
      let mut unique: HashMap<&str, gale_css_parser::postcss_tree::DeclRef> = HashMap::new();
      for decl in rule.node().walk_decls() {
        if !unique.contains_key(decl.prop()) {
          order.push(decl.prop());
        }
        unique.insert(decl.prop(), decl);
      }
      for (index, prop) in order.iter().enumerate() {
        let decl = unique[prop];
        let value = decl.value();
        let unprefixed_prop = autoprefixable::unprefixed(prop).to_lowercase();
        let unprefixed_value = autoprefixable::unprefixed(value).to_lowercase();
        for ignore in IGNORES {
          if !matches(&unprefixed_prop, ignore.property)
            || !matches(&unprefixed_value, ignore.value)
          {
            continue;
          }
          let Some(parent) = decl.node().parent() else {
            continue;
          };
          let declared = decl.source_text().trim_end_matches(';');
          for (node_index, node) in parent.children().enumerate() {
            let Some(sibling) = node.as_decl() else {
              continue;
            };
            if !ignore
              .ignored
              .contains(&sibling.prop().to_lowercase().as_str())
              || index == node_index
            {
              continue;
            }
            diagnostics.push(
              Diagnostic::new(
                NAME,
                format!("Unexpected \"{}\" with \"{declared}\"", sibling.prop()),
              )
              .message_args([sibling.prop(), declared])
              .span(sibling.span()),
            );
          }
        }
      }
    }
    diagnostics
  }
}
