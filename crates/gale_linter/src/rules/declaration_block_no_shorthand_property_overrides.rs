use std::collections::HashMap;

use gale_css_parser::postcss_tree::{DeclRef, NodeRef, PostcssTree};
use gale_diagnostics::Diagnostic;

use crate::autoprefixable;
use crate::data::SHORTHANDS;
use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "declaration-block-no-shorthand-property-overrides";

declare_rule! {
  /// Reports when a shorthand property overrides a previously declared longhand property
  /// in the same declaration block.
  ///
  /// Equivalent to Stylelint's `declaration-block-no-shorthand-property-overrides` rule.
  pub struct DeclarationBlockNoShorthandPropertyOverrides => DeclarationBlockNoShorthandPropertyOverridesCheck {
    name: NAME,
    description: "Disallow shorthand properties that override related longhand properties",
    default_severity: Warning,
  }
}

/// `declaration-block-no-shorthand-property-overrides`, which takes no options.
pub struct DeclarationBlockNoShorthandPropertyOverridesCheck;

impl DeclarationBlockNoShorthandPropertyOverridesCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// Stylelint's `shorthandToResetToInitialProperty`: properties a shorthand
/// also resets without listing them among its longhands.
const RESETTABLES: &[(&str, &[&str])] = &[
  (
    "border",
    &[
      "border-image",
      "border-image-outset",
      "border-image-repeat",
      "border-image-slice",
      "border-image-source",
      "border-image-width",
    ],
  ),
  (
    "font",
    &[
      "font-feature-settings",
      "font-kerning",
      "font-language-override",
      "font-optical-sizing",
      "font-size-adjust",
      "font-variant-alternates",
      "font-variant-caps",
      "font-variant-east-asian",
      "font-variant-emoji",
      "font-variant-ligatures",
      "font-variant-numeric",
      "font-variant-position",
      "font-variation-settings",
    ],
  ),
];

/// The properties a shorthand sets: its longhands, then the properties it
/// resets without naming them.
fn reset_by(shorthand: &str) -> impl Iterator<Item = &'static str> {
  let longhands = SHORTHANDS
    .iter()
    .find(|(name, _)| *name == shorthand)
    .map_or(&[][..], |(_, longhands)| *longhands);
  let resettables = RESETTABLES
    .iter()
    .find(|(name, _)| *name == shorthand)
    .map_or(&[][..], |(_, resettables)| *resettables);
  let mut seen: Vec<&'static str> = Vec::new();
  longhands
    .iter()
    .chain(resettables)
    .copied()
    .filter(move |property| {
      let new = !seen.contains(property);
      seen.push(property);
      new
    })
}

impl Check for DeclarationBlockNoShorthandPropertyOverridesCheck {
  /// Flags a shorthand declared after a longhand it overrides, once for each
  /// such longhand.  Names match ignoring case and print as written, and a
  /// vendor-prefixed shorthand only overrides longhands with the same prefix,
  /// as in Stylelint.
  fn check(&self, tree: &PostcssTree, _context: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    let mut blocks: Vec<Vec<DeclRef>> =
      vec![tree.root_nodes().filter_map(NodeRef::as_decl).collect()];
    blocks.extend(
      tree
        .walk()
        .filter(|node| node.as_rule().is_some() || node.as_at_rule().is_some())
        .map(|node| node.child_decls().collect()),
    );
    for block in blocks {
      let mut declarations: HashMap<String, &str> = HashMap::new();
      for decl in block {
        let prop = decl.prop();
        let lower = prop.to_ascii_lowercase();
        let unprefixed = autoprefixable::unprefixed(&lower);
        let prefix = autoprefixable::vendor_prefix(&lower);
        declarations.insert(lower.clone(), prop);
        for property in reset_by(unprefixed) {
          let Some(overridden) = declarations.get(&format!("{prefix}{property}")) else {
            continue;
          };
          diagnostics.push(
            Diagnostic::new(
              NAME,
              format!("Overridden property \"{overridden}\" by shorthand \"{prop}\""),
            )
            .message_args([prop, overridden])
            .span(decl.node().word_span(prop)),
          );
        }
      }
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;

  use crate::testing::{CheckSource, configured, context, invalid_options};

  /// The messages reported for `source` in `syntax`.
  fn messages(source: &str, syntax: Syntax) -> Vec<String> {
    configured(&DeclarationBlockNoShorthandPropertyOverrides, None)
      .check_source(&context(source, syntax))
      .into_iter()
      .map(|d| d.message)
      .collect()
  }

  #[test]
  fn reports_shorthand_overriding_longhand() {
    assert_eq!(
      messages("a { border-color: red; border: 1px solid; }", Syntax::Css),
      ["Overridden property \"border-color\" by shorthand \"border\""]
    );
  }

  #[test]
  fn ignores_longhand_after_shorthand() {
    assert!(messages("a { margin: 10px; margin-top: 20px; }", Syntax::Css).is_empty());
  }

  #[test]
  fn reports_font_shorthand_overriding_font_weight() {
    assert_eq!(
      messages(
        "h1 { font-weight: bold; font: 16px/1.5 Arial; }",
        Syntax::Css
      ),
      ["Overridden property \"font-weight\" by shorthand \"font\""]
    );
  }

  #[test]
  fn reports_every_overridden_longhand() {
    assert_eq!(
      messages(
        "a { margin-left: 0; margin-top: 0; margin: 1px; }",
        Syntax::Css
      ),
      [
        "Overridden property \"margin-top\" by shorthand \"margin\"",
        "Overridden property \"margin-left\" by shorthand \"margin\""
      ]
    );
  }

  #[test]
  fn names_match_ignoring_case_and_print_as_written() {
    let expected = ["Overridden property \"Margin-Top\" by shorthand \"MARGIN\""];
    let source = "a { Margin-Top: 0; MARGIN: 1px; }";
    assert_eq!(messages(source, Syntax::Css), expected);
    assert_eq!(messages(source, Syntax::Scss), expected);
  }

  #[test]
  fn each_rule_is_its_own_block() {
    assert!(messages("a { margin-top: 0; b { margin: 0; } }", Syntax::Scss).is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      [
        "Unexpected option value \"always\" for rule \"declaration-block-no-shorthand-property-overrides\""
      ]
    );
  }
}
