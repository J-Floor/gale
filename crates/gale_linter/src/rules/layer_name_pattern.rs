use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind, ValueNode};
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Pattern, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const DEFAULT_PATTERN: &str = "^([a-z][a-z0-9]*)(-[a-z0-9]+)*$";

const NAME: &str = "layer-name-pattern";

declare_rule! {
  /// Enforces a naming pattern for CSS layer names.
  ///
  /// Checks `@layer` at-rules. Layer names can be dotted (`base.utilities`)
  /// and comma-separated (`@layer reset, base`). Each segment of a dotted
  /// name is validated individually.
  ///
  /// Accepts a regex string as the primary option.
  /// Defaults to kebab-case pattern if no option is provided.
  ///
  /// Equivalent to Stylelint's `layer-name-pattern` rule.
  pub struct LayerNamePattern => LayerNamePatternCheck {
    name: NAME,
    description: "Specify a pattern for layer names",
    default_severity: Warning,
  }
}

/// `layer-name-pattern` as configured.
pub struct LayerNamePatternCheck {
  /// The pattern every segment of a layer name must match.
  pattern: Pattern,
}

impl LayerNamePatternCheck {
  /// Stylelint's options: a regular expression, as a string or `/regex/`.
  /// Gale reads no option as kebab-case, and a pattern that does not
  /// compile is an invalid option.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let pattern = options.primary_pattern_or(DEFAULT_PATTERN);
    options.finish()?;
    Ok(Self { pattern })
  }
}

impl Check for LayerNamePatternCheck {
  /// Flags `@layer` names (and the names in `@import ... layer(...)`) that
  /// do not match the configured regex, defaulting to kebab-case, each name
  /// as a whole (a dotted name is one word) and at the name.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for at in tree.walk_at_rules() {
      let params = at.raw_params();
      let base = at.params_start();
      if at.name().eq_ignore_ascii_case("layer") && !params.is_empty() {
        let parsed = value_parser::parse(&params);
        value_parser::walk(&parsed, &mut |node| {
          self.check_word(node, base, &mut diags);
          true
        });
      } else if at.name().eq_ignore_ascii_case("import")
        && params.to_ascii_lowercase().contains("layer(")
      {
        let parsed = value_parser::parse(&params);
        value_parser::walk(&parsed, &mut |node| {
          if node.is_function() && node.value.eq_ignore_ascii_case("layer") {
            for child in &node.nodes {
              self.check_word(child, base, &mut diags);
            }
          }
          true
        });
      }
    }
    diags
  }
}

impl LayerNamePatternCheck {
  /// Report `node` if it is a word that does not match the pattern.
  fn check_word(&self, node: &ValueNode, base: usize, diags: &mut Vec<Diagnostic>) {
    if node.kind != NodeKind::Word || self.pattern.is_match(node.value) {
      return;
    }
    let pattern_str = self.pattern.source.as_str();
    diags.push(
      Diagnostic::new(
        NAME,
        format!(
          "Expected \"{}\" to match pattern \"{pattern_str}\"",
          node.value
        ),
      )
      .span(Span::new(base + node.source_index, node.value.len()))
      .message_args([node.value, pattern_str]),
    );
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;
  use serde_json::{Value, json};

  use crate::testing::lint;

  /// The reports for `@layer <params>;` with the default pattern.
  fn layer(params: &str) -> Vec<Diagnostic> {
    check(json!(DEFAULT_PATTERN), &format!("@layer {params};"))
  }

  fn check(options: Value, css: &str) -> Vec<Diagnostic> {
    lint(NAME, options, css, Syntax::Css)
  }

  #[test]
  fn reports_camel_case_layer_name_at_the_name() {
    let d = layer("myLayer");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("myLayer"));
    assert_eq!((d[0].span.offset, d[0].span.length), (7, 7));
  }

  #[test]
  fn allows_kebab_case_layer_name() {
    assert!(layer("my-layer").is_empty());
    let block = "@LAYER my-layer { a { color: red } }";
    assert!(check(json!(DEFAULT_PATTERN), block).is_empty());
  }

  #[test]
  fn reports_a_dotted_name_as_one_word() {
    let d = layer("base.myUtils");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("base.myUtils"));
    assert_eq!((d[0].span.offset, d[0].span.length), (7, 12));
  }

  #[test]
  fn allows_kebab_case_dotted_name_with_the_standard_pattern() {
    let standard = "^([a-z][a-z0-9]*)([.-][a-z0-9]+)*$";
    assert!(check(json!(standard), "@layer base.utilities;").is_empty());
  }

  #[test]
  fn reports_bad_names_in_comma_list() {
    let d = layer("reset, myBase, utilities");
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("myBase"));
    assert_eq!((d[0].span.offset, d[0].span.length), (14, 6));
  }

  #[test]
  fn allows_all_kebab_case_comma_list_and_anonymous_layers() {
    assert!(layer("reset, base, utilities").is_empty());
    assert!(layer("\"Quoted\"").is_empty());
    assert!(check(json!(DEFAULT_PATTERN), "@layer { a {} }").is_empty());
  }

  #[test]
  fn ignores_non_layer_at_rule() {
    assert!(check(json!(DEFAULT_PATTERN), "@media (min-width: 768px) {}").is_empty());
  }

  #[test]
  fn custom_pattern() {
    let opts = json!("^[A-Z][a-zA-Z0-9]+$");
    // PascalCase should pass
    assert!(check(opts.clone(), "@layer MyLayer;").is_empty());
    // kebab-case should fail
    assert_eq!(check(opts, "@layer my-layer;").len(), 1);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    use crate::testing::invalid_options;
    assert!(
      invalid_options(NAME, serde_json::json!(["/^[a-z]+$/i", { "message": "x" }])).is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!(5)),
      ["Invalid option value \"5\" for rule \"layer-name-pattern\""]
    );
    let broken = invalid_options(NAME, serde_json::json!("^[a-z"));
    assert_eq!(broken.len(), 1);
    assert!(
      broken[0].starts_with("Invalid option value \"^[a-z\" for rule \"layer-name-pattern\": "),
      "{broken:?}"
    );
  }
}
