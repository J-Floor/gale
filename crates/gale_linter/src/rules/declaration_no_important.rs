use gale_css_parser::postcss_tree::{DeclRef, PostcssTree};
use gale_diagnostics::{Diagnostic, Edit, Fix, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "declaration-no-important";

declare_rule! {
  /// Reports use of `!important` in declarations.
  ///
  /// Equivalent to Stylelint's `declaration-no-important` rule.
  pub struct DeclarationNoImportant => DeclarationNoImportantCheck {
    name: NAME,
    description: "Disallow !important within declarations",
    default_severity: Warning,
  }
}

/// `declaration-no-important`, which takes no options.
pub struct DeclarationNoImportantCheck;

impl DeclarationNoImportantCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

impl Check for DeclarationNoImportantCheck {
  /// Flags every `!important` declaration, at the `!important` token
  /// (`! important` included) as Stylelint's `getImportantPosition` finds
  /// it; the fix removes the token along with the whitespace in front of it.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    tree
      .walk_decls()
      .filter(|decl| decl.important())
      .map(|decl| {
        let message = "Disallowed !important".to_string();
        let Some(span) = important_span(decl) else {
          return Diagnostic::new(NAME, message).span(decl.span());
        };
        let source = decl.source_text();
        let decl_start = decl.span().offset;
        let pos = span.offset - decl_start;
        // Remove the whitespace before the `!` too.
        let leading_ws = source[..pos]
          .bytes()
          .rev()
          .take_while(|b| *b == b' ' || *b == b'\t')
          .count();
        let fix = Fix::new(
          "Remove !important",
          vec![Edit::new(
            Span::new(span.offset - leading_ws, span.length + leading_ws),
            "",
          )],
        );
        Diagnostic::new(NAME, message).span(span).fix(fix)
      })
      .collect()
  }
}

/// Where `decl` writes its `!important`: the first `!\s*important` that is
/// not followed by a word character, as Stylelint's `getImportantPosition`
/// finds it in the declaration's source.
pub(crate) fn important_span(decl: DeclRef) -> Option<Span> {
  let source = decl.source_text();
  let bytes = source.as_bytes();
  for (start, _) in source.match_indices('!') {
    let mut at = start + 1;
    while source[at..].starts_with(|c: char| c.is_whitespace()) {
      at += source[at..].chars().next().map_or(1, char::len_utf8);
    }
    let end = at + "important".len();
    let word = source.get(at..end)?;
    if word.eq_ignore_ascii_case("important")
      && bytes
        .get(end)
        .is_none_or(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
    {
      return Some(Span::new(decl.span().offset + start, end - start));
    }
  }
  None
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;

  use crate::testing::{CheckSource, configured, ctx_with_source, fix};

  #[test]
  fn reports_important() {
    let src = "a { color: red !important; }";
    let d = configured(&DeclarationNoImportant, None).check_source(&ctx_with_source(src));
    assert_eq!(d.len(), 1);
    assert_eq!(
      d[0].message,
      "Unexpected !important in declaration \"color\""
    );
    assert_eq!((d[0].span.offset, d[0].span.length), (15, 10));
    assert!(d[0].fix.is_some());
  }

  #[test]
  fn allows_no_important() {
    let src = "a { color: red; }";
    let d = configured(&DeclarationNoImportant, None).check_source(&ctx_with_source(src));
    assert!(d.is_empty());
  }

  #[test]
  fn checks_style_rule_declarations_only() {
    let src = "@font-face { font-family: x !important; }";
    let d = configured(&DeclarationNoImportant, None).check_source(&ctx_with_source(src));
    assert!(d.is_empty());
  }

  #[test]
  fn fix_removes_the_flag_and_the_space_before_it() {
    let options = serde_json::json!(true);
    for syntax in [Syntax::Css, Syntax::Scss] {
      assert_eq!(
        fix(
          "declaration-no-important",
          options.clone(),
          "a { color: red !IMPORTANT; top: 0 !important }",
          syntax
        ),
        "a { color: red; top: 0 }"
      );
    }
  }

  #[test]
  fn spaced_flag_reports_the_declaration_without_a_fix() {
    let src = "a { color: red ! important; }";
    let d = configured(&DeclarationNoImportant, None).check_source(&ctx_with_source(src));
    assert_eq!(d.len(), 1);
    assert_eq!((d[0].span.offset, d[0].span.length), (4, 23));
    assert!(d[0].fix.is_none());
  }
}
