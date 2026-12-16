use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser::{self, NodeKind};
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};
use crate::standard_syntax::is_standard_syntax_value;

const NAME: &str = "named-grid-areas-no-invalid";

declare_rule! {
  /// Disallow invalid named grid areas in `grid-template-areas`.
  ///
  /// Validates that:
  /// - Each row string has the same number of cell tokens
  /// - Named areas form contiguous rectangles
  ///
  /// Equivalent to Stylelint's `named-grid-areas-no-invalid` rule.
  pub struct NamedGridAreasNoInvalid => NamedGridAreasNoInvalidCheck {
    name: NAME,
    description: "Disallow invalid named grid areas",
    default_severity: Error,
  }
}

/// `named-grid-areas-no-invalid`, which takes no options.
pub struct NamedGridAreasNoInvalidCheck;

impl NamedGridAreasNoInvalidCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// One string of a grid template: its cells and where it sits in the value.
struct Area<'a> {
  values: Vec<&'a str>,
  index: usize,
  end_index: usize,
}

/// Stylelint's `isContiguousAndRectangular`: every pair of rows that both
/// hold `name` hold it in the same columns.
fn is_contiguous_and_rectangular(areas: &[Vec<&str>], name: &str) -> bool {
  let columns: Vec<Vec<usize>> = areas
    .iter()
    .map(|row| {
      row
        .iter()
        .enumerate()
        .filter(|(_, cell)| **cell == name)
        .map(|(column, _)| column)
        .collect()
    })
    .collect();
  for (i, x) in columns.iter().enumerate() {
    for y in &columns[i + 1..] {
      if !x.is_empty() && !y.is_empty() && x != y {
        return false;
      }
    }
  }
  true
}

impl Check for NamedGridAreasNoInvalidCheck {
  /// Flags `grid`, `grid-template` and `grid-template-areas` values whose
  /// strings are empty, differ in their number of cells, or name an area
  /// that is not one rectangle, at the offending string.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for decl in tree.walk_decls() {
      let prop = decl.prop().to_ascii_lowercase();
      if !matches!(
        prop.as_str(),
        "grid" | "grid-template" | "grid-template-areas"
      ) {
        continue;
      }
      let value = decl.value();
      if !is_standard_syntax_value(value) || value.trim().eq_ignore_ascii_case("none") {
        continue;
      }
      let start = decl.value_start();
      let complain = |message: String, args: &[&str], area: (usize, usize)| {
        Diagnostic::new(NAME, message)
          .message_args(args.iter().copied())
          .span(Span::new(start + area.0, area.1 - area.0))
      };
      let parsed = value_parser::parse(value);
      let mut areas: Vec<Area> = Vec::new();
      let mut reported = false;
      value_parser::walk(&parsed, &mut |node| {
        if node.kind != NodeKind::String {
          return true;
        }
        if node.value.is_empty() {
          diagnostics.push(complain(
            "Expected cell token within string".to_string(),
            &[],
            (node.source_index, node.source_end_index),
          ));
          reported = true;
          return true;
        }
        areas.push(Area {
          values: node.value.split_whitespace().collect(),
          index: node.source_index,
          end_index: node.source_end_index,
        });
        true
      });
      if reported {
        continue;
      }
      let Some(first) = areas.first() else { continue };
      if let Some(uneven) = areas
        .iter()
        .find(|area| area.values.len() != first.values.len())
      {
        diagnostics.push(complain(
          "Expected same number of cell tokens in each string".to_string(),
          &[],
          (uneven.index, uneven.end_index),
        ));
        continue;
      }
      let rows: Vec<Vec<&str>> = areas.iter().map(|area| area.values.clone()).collect();
      let mut names: Vec<&str> = Vec::new();
      for cell in rows.iter().flatten() {
        if *cell != "." && !names.contains(cell) {
          names.push(cell);
        }
      }
      let mut broken: Vec<&str> = names
        .into_iter()
        .filter(|name| !is_contiguous_and_rectangular(&rows, name))
        .collect();
      broken.sort_unstable();
      for name in broken {
        if let Some(area) = areas.iter().find(|area| area.values.contains(&name)) {
          diagnostics.push(complain(
            format!("Expected single filled-in rectangle for \"{name}\""),
            &[name],
            (area.index, area.end_index),
          ));
        }
      }
    }
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, ctx_with_source};

  fn decl(property: &str, value: &str) -> String {
    format!("a {{ {property}: {value}; }}")
  }

  #[test]
  fn allows_valid_rectangle_areas() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", r#""a a" "a a""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_valid_multiple_named_areas() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", r#""a b" "a b""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_valid_with_null_cells() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", r#""a . b" "a . b""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn reports_non_rectangle_area() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    // "a" occupies (0,0), (0,1), (1,1) — not a rectangle
    let node = decl("grid-template-areas", r#""a a" "b a""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert_eq!(d.len(), 1);
    assert_eq!(
      d[0].message,
      "Expected single filled-in rectangle for \"a\""
    );
  }

  #[test]
  fn reports_l_shaped_area() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    // "a" occupies (0,0), (1,0), (1,1) — L-shape, not a rectangle
    let node = decl("grid-template-areas", r#""a b" "a a""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert_eq!(d.len(), 1);
    assert_eq!(
      d[0].message,
      "Expected single filled-in rectangle for \"a\""
    );
  }

  #[test]
  fn reports_unequal_row_lengths() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", r#""a a" "b b b""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("cell tokens"));
  }

  #[test]
  fn allows_none_value() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", "none");
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn ignores_other_properties() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("display", "grid");
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_single_row() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl("grid-template-areas", r#""header header sidebar""#);
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn allows_complex_valid_grid() {
    let rule = configured(&NamedGridAreasNoInvalid, None);
    let node = decl(
      "grid-template-areas",
      r#""header header header" "nav content sidebar" "footer footer footer""#,
    );
    let d = rule.check_source(&ctx_with_source(&node));
    assert!(d.is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    use crate::testing::invalid_options;
    assert!(invalid_options("named-grid-areas-no-invalid", serde_json::json!(true)).is_empty());
    // The rule takes nothing but `true`, and ignores secondary options.
    assert!(
      invalid_options(
        "named-grid-areas-no-invalid",
        serde_json::json!([true, { "foo": 1 }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options("named-grid-areas-no-invalid", serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"named-grid-areas-no-invalid\""]
    );
  }
}
