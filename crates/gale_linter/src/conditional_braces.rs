//! The checks `scss/at-if-closing-brace-*` and `scss/at-else-closing-brace-*`
//! share (stylelint-scss's `sassConditionalBraceNLAfterChecker` and
//! `sassConditionalBraceSpaceAfterChecker`): what follows the closing brace
//! of an `@if` or `@else` statement is decided by the whitespace before the
//! next sibling statement, and reported one character after the statement.

use gale_css_parser::postcss_tree::{NodeRef, PostcssTree};
use gale_diagnostics::{Diagnostic, Span};

/// Whether `node` is an at-rule called exactly `name`.
fn is_at_rule_named(node: NodeRef, name: &str) -> bool {
  node.as_at_rule().is_some_and(|at| at.name() == name)
}

/// Where stylelint-scss reports: the character just after the statement.
fn after_statement(node: NodeRef) -> Span {
  Span::new(node.span().end(), 1)
}

/// `always-last-in-chain`: no newline between a statement and an `@else`
/// that follows, and a newline after the last statement of a chain.
pub(crate) fn newline_after(
  tree: &PostcssTree,
  at_rule_name: &str,
  rule_name: &'static str,
  expected: &str,
  rejected: &str,
) -> Vec<Diagnostic> {
  let mut diagnostics = Vec::new();
  for at_rule in tree.walk_at_rules().filter(|at| at.name() == at_rule_name) {
    let node = at_rule.node();
    let Some(next) = node.next() else { continue };
    let has_newline = next.before().contains(['\n', '\r']);
    let span = after_statement(node);
    if is_at_rule_named(next, "else") || is_at_rule_named(next, "elseif") {
      if has_newline {
        diagnostics.push(Diagnostic::new(rule_name, rejected).span(span));
      }
    } else if !has_newline {
      diagnostics.push(Diagnostic::new(rule_name, expected).span(span));
    }
  }
  diagnostics
}

/// `always-intermediate` or `never-intermediate`: the whitespace between a
/// statement and an `@else` that follows.
pub(crate) fn space_after(
  tree: &PostcssTree,
  at_rule_name: &str,
  always: bool,
  rule_name: &'static str,
  expected: &str,
  rejected: &str,
) -> Vec<Diagnostic> {
  let mut diagnostics = Vec::new();
  for at_rule in tree.walk_at_rules().filter(|at| at.name() == at_rule_name) {
    let node = at_rule.node();
    let Some(next) = node.next() else { continue };
    if !is_at_rule_named(next, "else") {
      continue;
    }
    let before = next.before();
    let span = after_statement(node);
    if always && before != " " {
      diagnostics.push(Diagnostic::new(rule_name, expected).span(span));
    } else if !always && !before.is_empty() {
      diagnostics.push(Diagnostic::new(rule_name, rejected).span(span));
    }
  }
  diagnostics
}
