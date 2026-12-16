use std::collections::HashMap;

use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind};
use gale_diagnostics::{Diagnostic, Span};

use crate::data::is_native_css_function;

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scss/function-unquote-no-unquoted-strings-inside";

declare_rule! {
  /// Disallow unquoted strings inside `unquote()`.
  pub struct ScssFunctionUnquoteNoUnquotedStringsInside => ScssFunctionUnquoteNoUnquotedStringsInsideCheck {
    name: NAME,
    description: "Disallow unquoted strings inside unquote()",
    default_severity: Warning,
  }
}

/// `scss/function-unquote-no-unquoted-strings-inside`, which takes no options.
pub struct ScssFunctionUnquoteNoUnquotedStringsInsideCheck;

impl ScssFunctionUnquoteNoUnquotedStringsInsideCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// The kind of the last node in each `$variable` declaration's value, as
/// stylelint-scss's `vars` table records it.
fn variable_kinds(tree: &PostcssTree) -> HashMap<String, NodeKind> {
  let mut vars = HashMap::new();
  for decl in tree
    .walk_decls()
    .filter(|decl| decl.prop().starts_with('$'))
  {
    let parsed = value_parser::parse(decl.value());
    value_parser::walk(&parsed, &mut |node| {
      vars.insert(decl.prop().to_string(), node.kind);
      true
    });
  }
  vars
}
impl Check for ScssFunctionUnquoteNoUnquotedStringsInsideCheck {
  /// Flags `unquote()` calls whose first argument is not a quoted string
  /// (or a variable holding one), at the function name.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let vars = variable_kinds(tree);
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let parsed = value_parser::parse(decl.value());
      value_parser::walk(&parsed, &mut |node| {
        if node.is_function()
          && node.value == "unquote"
          && !is_native_css_function(node.value)
          && let Some(first) = node.nodes.first()
          && ((first.quote.is_none() && !first.value.starts_with('$'))
            || vars.get(first.value) == Some(&NodeKind::Word))
        {
          let start = decl.value_start() + node.source_index;
          diagnostics.push(
            Diagnostic::new(
              NAME,
              "Unquote function used with an already-unquoted string",
            )
            .span(Span::new(start, node.value.len())),
          );
        }
        true
      });
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, invalid_options, scss_ctx_with_source};

  /// What the rule reports for `source`, in SCSS.
  fn check(source: &str) -> Vec<Diagnostic> {
    let rule = configured(&ScssFunctionUnquoteNoUnquotedStringsInside, None);
    rule.check_source(&scss_ctx_with_source(source))
  }

  #[test]
  fn reports_unquoted_string_inside_unquote() {
    let d = check("$font: unquote(bold);");
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].span.offset, d[0].span.length), (7, 7));
  }

  #[test]
  fn allows_quoted_inside_unquote() {
    assert!(check("$font: unquote(\"bold\");").is_empty());
  }

  #[test]
  fn allows_variable_inside_unquote() {
    assert!(check("$font: unquote($var);").is_empty());
  }

  #[test]
  fn looks_at_every_declaration() {
    assert_eq!(
      check("@mixin m { font-family: unquote(bold); }\na { @media x { b: unquote(c); } }").len(),
      2
    );
    assert_eq!(check("a { font-family: unquote(bold); }").len(), 1);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!(true)).is_empty());
    // Upstream validates no secondary options, so it ignores them all.
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      [
        "Unexpected option value \"always\" for rule \"scss/function-unquote-no-unquoted-strings-inside\""
      ]
    );
  }
}
