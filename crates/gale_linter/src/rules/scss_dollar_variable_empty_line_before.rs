use gale_css_parser::postcss_tree::{NodeRef, PostcssTree};
use gale_diagnostics::Diagnostic;

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scss/dollar-variable-empty-line-before";

declare_rule! {
  /// Require or disallow an empty line before `$`-variable declarations.
  ///
  /// Primary option: `"always"` or `"never"`.
  ///
  /// Secondary options:
  /// - `except: ["after-comment", "after-dollar-variable", "first-nested"]`
  /// - `ignore: ["after-comment", "inside-single-line-block"]`
  ///
  /// Equivalent to `scss/dollar-variable-empty-line-before`.
  pub struct ScssDollarVariableEmptyLineBefore => ScssDollarVariableEmptyLineBeforeCheck {
    name: NAME,
    description: "Require or disallow an empty line before $-variable declarations",
    default_severity: Warning,
  }
}

/// `scss/dollar-variable-empty-line-before` as configured.
pub struct ScssDollarVariableEmptyLineBeforeCheck {
  /// The primary option: `"always"` or `"never"`.
  expectation: &'static str,
  /// `except: ["after-comment"]`.
  except_after_comment: bool,
  /// `except: ["after-dollar-variable"]`.
  except_after_dollar_variable: bool,
  /// `except: ["first-nested"]`.
  except_first_nested: bool,
  /// `ignore: ["after-comment"]`.
  ignore_after_comment: bool,
  /// `ignore: ["after-dollar-variable"]`.
  ignore_after_dollar_variable: bool,
  /// `ignore: ["inside-single-line-block"]`.
  ignore_inside_single_line_block: bool,
}

impl ScssDollarVariableEmptyLineBeforeCheck {
  /// Stylelint's options: `"always"` or `"never"` (`"always"` when not
  /// given), then `except`, `ignore` and `disableFix`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let expectation = options
      .primary_one_of(&["always", "never"])
      .unwrap_or("always");
    let except = options.keywords(
      "except",
      &["first-nested", "after-comment", "after-dollar-variable"],
    );
    let ignore = options.keywords(
      "ignore",
      &[
        "after-comment",
        "inside-single-line-block",
        "after-dollar-variable",
      ],
    );
    options.disable_fix();
    options.finish()?;
    Ok(Self {
      expectation,
      except_after_comment: except.contains(&"after-comment"),
      except_after_dollar_variable: except.contains(&"after-dollar-variable"),
      except_first_nested: except.contains(&"first-nested"),
      ignore_after_comment: ignore.contains(&"after-comment"),
      ignore_after_dollar_variable: ignore.contains(&"after-dollar-variable"),
      ignore_inside_single_line_block: ignore.contains(&"inside-single-line-block"),
    })
  }
}

/// Whether `node` is a `$variable` declaration.
fn is_dollar_var(node: Option<NodeRef>) -> bool {
  node
    .and_then(NodeRef::as_decl)
    .is_some_and(|decl| decl.prop().starts_with('$'))
}

impl Check for ScssDollarVariableEmptyLineBeforeCheck {
  /// Flags a `$variable` declaration whose blank line before it does not
  /// match the option, at the declaration, as stylelint-scss's rule does.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let first_root = tree.root_nodes().next().map(NodeRef::id);
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls().filter(|decl| decl.prop().starts_with('$')) {
      let node = decl.node();
      // The first node of the stylesheet is never checked.
      if Some(node.id()) == first_root {
        continue;
      }
      let prev = node.prev();
      let after_comment = prev.is_some_and(|prev| prev.as_comment().is_some());
      if self.ignore_after_comment && after_comment {
        continue;
      }
      if self.ignore_inside_single_line_block
        && node.parent().is_some_and(|parent| !parent.source_text().contains('\n'))
      {
        continue;
      }
      let after_dollar_variable = is_dollar_var(prev);
      if self.ignore_after_dollar_variable && after_dollar_variable {
        continue;
      }
      let mut expect_empty_line = self.expectation == "always";
      let first_child = match node.parent() {
        Some(parent) => parent.children().next().map(NodeRef::id) == Some(node.id()),
        None => first_root == Some(node.id()),
      };
      if self.except_first_nested && first_child {
        expect_empty_line = !expect_empty_line;
      }
      if self.except_after_comment && after_comment {
        expect_empty_line = !expect_empty_line;
      }
      if self.except_after_dollar_variable && after_dollar_variable {
        expect_empty_line = !expect_empty_line;
      }
      let before = node.before();
      let has_empty_line = before.contains("\n\n") || before.contains("\n\r\n");
      if expect_empty_line == has_empty_line {
        continue;
      }
      let message = if expect_empty_line {
        "Expected an empty line before $-variable"
      } else {
        "Unexpected empty line before $-variable"
      };
      diagnostics.push(Diagnostic::new(NAME, message).span(decl.span()));
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{
    CheckSource, configured, ctx_with_source, invalid_options, scss_ctx_with_source,
  };

  #[test]
  fn always_reports_missing_empty_line() {
    let src = ".foo {\n  color: red;\n  $var: 1;\n}";
    let opts = serde_json::json!(["always"]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("Expected an empty line"));
  }

  #[test]
  fn always_allows_empty_line_before() {
    let src = ".foo {\n  color: red;\n\n  $var: 1;\n}";
    let opts = serde_json::json!(["always"]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert!(d.is_empty());
  }

  #[test]
  fn never_reports_empty_line() {
    let src = ".foo {\n  color: red;\n\n  $var: 1;\n}";
    let opts = serde_json::json!(["never"]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(
      d[0]
        .message
        .contains("Unexpected empty line before $-variable")
    );
  }

  #[test]
  fn never_allows_no_empty_line() {
    let src = ".foo {\n  color: red;\n  $var: 1;\n}";
    let opts = serde_json::json!(["never"]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert!(d.is_empty());
  }

  #[test]
  fn except_after_dollar_variable() {
    // "always" + except after-dollar-variable => no empty line needed between $vars
    let src = ".foo {\n\n  $var1: 1;\n  $var2: 2;\n}";
    let opts = serde_json::json!(["always", { "except": ["after-dollar-variable"] }]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert!(d.is_empty());
  }

  #[test]
  fn except_first_nested() {
    // "always" + except first-nested => no empty line needed for first child
    let src = ".foo {\n  $var: 1;\n}";
    let opts = serde_json::json!(["always", { "except": ["first-nested"] }]);
    let rule = configured(&ScssDollarVariableEmptyLineBefore, opts.clone());
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert!(d.is_empty());
  }

  #[test]
  fn skips_non_scss() {
    let rule = configured(&ScssDollarVariableEmptyLineBefore, None);
    let ctx = ctx_with_source(".foo {\n  color: red;\n  $var: 1;\n}");
    assert!(rule.check_source(&ctx).is_empty());
  }

  #[test]
  fn default_is_always() {
    let rule = configured(&ScssDollarVariableEmptyLineBefore, None);
    // No options => defaults to "always"
    let src = ".foo {\n  color: red;\n  $var: 1;\n}";
    let ctx = scss_ctx_with_source(src);
    let d = rule.check_source(&ctx);
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!("always")).is_empty());
    assert!(invalid_options(NAME, serde_json::json!("never")).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("sideways")),
      ["Invalid option value \"sideways\" for rule \"scss/dollar-variable-empty-line-before\""]
    );
    assert!(
      invalid_options(
        NAME,
        serde_json::json!(["always", {
          "except": ["first-nested", "after-comment", "after-dollar-variable"],
          "ignore": ["after-comment", "inside-single-line-block", "after-dollar-variable"],
          "disableFix": true
        }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!(["always", { "ignore": ["first-nested"] }])
      ),
      [
        "Invalid value \"first-nested\" for option \"ignore\" of rule \"scss/dollar-variable-empty-line-before\""
      ]
    );
    assert_eq!(
      invalid_options(
        NAME,
        serde_json::json!(["always", { "ignoreProperties": ["x"] }])
      ),
      [
        "Invalid option name \"ignoreProperties\" for rule \"scss/dollar-variable-empty-line-before\""
      ]
    );
  }

  #[test]
  fn ignore_after_dollar_variable_skips_consecutive_variables() {
    let source = "a {\n  color: red;\n\n  $a: 1;\n  $b: 2;\n}\n";
    let lint = |options: serde_json::Value| {
      crate::testing::lint(NAME, options, source, gale_css_parser::Syntax::Scss).len()
    };
    assert_eq!(lint(serde_json::json!("always")), 1);
    assert_eq!(
      lint(serde_json::json!(["always", { "ignore": ["after-dollar-variable"] }])),
      0
    );
  }
}
