use std::collections::HashMap;

use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind};
use gale_diagnostics::{Diagnostic, Span};

use crate::data::is_native_css_function;

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scss/function-quote-no-quoted-strings-inside";

declare_rule! {
  /// Disallow quoted strings inside `quote()`.
  pub struct ScssFunctionQuoteNoQuotedStringsInside => ScssFunctionQuoteNoQuotedStringsInsideCheck {
    name: NAME,
    description: "Disallow quoted strings inside quote()",
    default_severity: Warning,
  }
}

/// `scss/function-quote-no-quoted-strings-inside`, which takes no options.
pub struct ScssFunctionQuoteNoQuotedStringsInsideCheck;

impl ScssFunctionQuoteNoQuotedStringsInsideCheck {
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
impl Check for ScssFunctionQuoteNoQuotedStringsInsideCheck {
  /// Flags `quote()` calls whose first argument is already a quoted string
  /// (or a variable holding one), at the function name.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let vars = variable_kinds(tree);
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let parsed = value_parser::parse(decl.value());
      value_parser::walk(&parsed, &mut |node| {
        if node.is_function()
          && node.value == "quote"
          && !is_native_css_function(node.value)
          && let Some(first) = node.nodes.first()
          && (first.quote.is_some() || vars.get(first.value) == Some(&NodeKind::String))
        {
          let start = decl.value_start() + node.source_index;
          diagnostics.push(
            Diagnostic::new(NAME, "Quote function used with an already-quoted string")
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

  /// A top-level `$content` variable set to `value`.
  fn decl(value: &str) -> String {
    format!("$content: {value};")
  }

  #[test]
  fn reports_quoted_string_inside_quote() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    let d = rule.check_source(&scss_ctx_with_source(&decl("quote(\"hello\")")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn allows_unquoted_inside_quote() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    let d = rule.check_source(&scss_ctx_with_source(&decl("quote($var)")));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_unquote_with_quoted_string() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    // `unquote("hello")` should NOT be flagged — it's unquote, not quote
    let d = rule.check_source(&scss_ctx_with_source(&decl("unquote(\"hello\")")));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_str_quote_variant() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    // Function names ending in `-quote` should not be flagged
    let d = rule.check_source(&scss_ctx_with_source(&decl("str-quote(\"hello\")")));
    assert!(d.is_empty());
  }

  #[test]
  fn reports_standalone_quote_with_quoted() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    // Standalone `quote("hello")` should still be flagged
    let d = rule.check_source(&scss_ctx_with_source(&decl("quote(\"hello\")")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn reports_quote_after_space() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    // `foo quote("hello")` — quote after space is standalone
    let d = rule.check_source(&scss_ctx_with_source(&decl("foo quote(\"hello\")")));
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn looks_at_every_declaration() {
    let rule = configured(&ScssFunctionQuoteNoQuotedStringsInside, None);
    let source = "@mixin m { content: quote(\"x\"); }\na { content: quote(\"x\"); }";
    let d = rule.check_source(&scss_ctx_with_source(source));
    let spans: Vec<(usize, usize)> = d.iter().map(|d| (d.span.offset, d.span.length)).collect();
    assert_eq!(spans, [(20, 5), (47, 5)]);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!(true)).is_empty());
    // Upstream validates no secondary options, so it ignores them all.
    assert!(invalid_options(NAME, serde_json::json!([true, { "anything": 1 }])).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("always")),
      [
        "Unexpected option value \"always\" for rule \"scss/function-quote-no-quoted-strings-inside\""
      ]
    );
  }
}
