use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "no-irregular-whitespace";

declare_rule! {
  /// Reports irregular whitespace characters such as non-breaking spaces,
  /// zero-width spaces, and other Unicode whitespace oddities.
  ///
  /// Equivalent to Stylelint's `no-irregular-whitespace` rule.
  pub struct NoIrregularWhitespace => NoIrregularWhitespaceCheck {
    name: NAME,
    description: "Disallow irregular whitespace characters",
    default_severity: Warning,
  }
}

/// `no-irregular-whitespace`, which takes no options.
pub struct NoIrregularWhitespaceCheck;

impl NoIrregularWhitespaceCheck {
  /// Stylelint validates `{ actual: primary }` with nothing possible: the
  /// rule takes nothing but `true`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    options.no_primary();
    options.finish()?;
    Ok(Self)
  }
}

/// The characters Stylelint's `IRREGULAR_WHITESPACES` lists.
const IRREGULAR_WHITESPACE_CHARS: &[char] = &[
  '\u{000B}', '\u{000C}', '\u{00A0}', '\u{0085}', '\u{1680}', '\u{180E}', '\u{FEFF}', '\u{2000}',
  '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}', '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}',
  '\u{2009}', '\u{200A}', '\u{200B}', '\u{2028}', '\u{2029}', '\u{202F}', '\u{205F}', '\u{3000}',
];

/// The declarations whose strings Stylelint still checks, because grid
/// templates write their cells as strings.
const GRID_STRING_PROPS: &[&str] = &["grid", "grid-template", "grid-template-areas"];

/// What Stylelint skips inside a piece of source it validates.
#[derive(Clone, Copy)]
struct Skips {
  strings: bool,
  comments: bool,
  attributes: bool,
}

/// The byte ranges of `text` (which starts at `base`) that Stylelint
/// normalizes away before it looks for irregular whitespace: the quoted
/// strings, comments and attribute selectors `skips` names.
fn skipped_ranges(text: &str, base: usize, skips: Skips, out: &mut Vec<(usize, usize)>) {
  let bytes = text.as_bytes();
  let mut i = 0;
  while i < bytes.len() {
    match bytes[i] {
      b'\\' => i += 2,
      quote @ (b'"' | b'\'') => {
        let start = i;
        i += 1;
        while i < bytes.len() && bytes[i] != quote {
          i += if bytes[i] == b'\\' { 2 } else { 1 };
        }
        i = (i + 1).min(bytes.len());
        if skips.strings {
          out.push((base + start, base + i));
        }
      }
      b'/' if bytes.get(i + 1) == Some(&b'*') => {
        let start = i;
        i = text[i + 2..]
          .find("*/")
          .map_or(bytes.len(), |end| i + 2 + end + 2);
        if skips.comments {
          out.push((base + start, base + i));
        }
      }
      b'[' if skips.attributes => {
        let start = i;
        let mut quote = None;
        while i < bytes.len() {
          match (quote, bytes[i]) {
            (None, b']') => break,
            (None, q @ (b'"' | b'\'')) => quote = Some(q),
            (Some(q), c) if c == q => quote = None,
            (_, b'\\') => i += 1,
            _ => {}
          }
          i += 1;
        }
        i = (i + 1).min(bytes.len());
        out.push((base + start, base + i));
      }
      _ => i += 1,
    }
  }
}

impl Check for NoIrregularWhitespaceCheck {
  /// Flags each run of irregular whitespace in the parts of a statement
  /// Stylelint validates: names, selectors, values, at-rule parameters and
  /// the whitespace between them.  Comments are not validated, and neither
  /// are quoted strings (except in grid templates) or attribute selectors.
  fn check(&self, tree: &PostcssTree, context: &RuleContext) -> Vec<Diagnostic> {
    let source = context.source;
    if !source.contains(IRREGULAR_WHITESPACE_CHARS) {
      return Vec::new();
    }
    let mut skipped: Vec<(usize, usize)> = Vec::new();
    let mut comment_starts: Vec<usize> = Vec::new();
    for comment in tree.walk_comments() {
      let span = comment.span();
      skipped.push((span.offset, span.end()));
      comment_starts.push(span.offset);
    }
    for rule in tree.walk_rules() {
      let text = rule.raw_selector();
      let skips = Skips {
        strings: false,
        comments: true,
        attributes: true,
      };
      skipped_ranges(&text, rule.selector_start(), skips, &mut skipped);
    }
    for decl in tree.walk_decls() {
      let grid = GRID_STRING_PROPS.contains(&decl.prop().to_ascii_lowercase().as_str());
      let skips = Skips {
        strings: !grid,
        comments: true,
        attributes: false,
      };
      skipped_ranges(&decl.raw_value(), decl.value_start(), skips, &mut skipped);
    }
    for at_rule in tree.walk_at_rules() {
      let skips = Skips {
        strings: true,
        comments: false,
        attributes: false,
      };
      skipped_ranges(
        &at_rule.raw_params(),
        at_rule.params_start(),
        skips,
        &mut skipped,
      );
    }
    let skipped_at = |offset: usize| {
      skipped
        .iter()
        .any(|&(start, end)| offset >= start && offset < end)
    };

    let mut diagnostics = Vec::new();
    let mut run: Option<(usize, usize)> = None;
    let flush = |run: &mut Option<(usize, usize)>, diagnostics: &mut Vec<Diagnostic>| {
      if let Some((start, end)) = run.take() {
        diagnostics
          .push(Diagnostic::new(NAME, "Irregular whitespace").span(Span::new(start, end - start)));
      }
    };
    for (offset, ch) in source.char_indices() {
      if IRREGULAR_WHITESPACE_CHARS.contains(&ch) && !skipped_at(offset) {
        // The whitespace before a comment statement, and at the end of the
        // source, belongs to nothing Stylelint validates.
        let tail = &source[offset..];
        let rest = tail.trim_start();
        let offset_after = source.len() - rest.len();
        if rest.is_empty() || comment_starts.contains(&offset_after) {
          flush(&mut run, &mut diagnostics);
          continue;
        }
        match &mut run {
          Some((_, end)) if *end == offset => *end = offset + ch.len_utf8(),
          _ => {
            flush(&mut run, &mut diagnostics);
            run = Some((offset, offset + ch.len_utf8()));
          }
        }
      } else {
        flush(&mut run, &mut diagnostics);
      }
    }
    flush(&mut run, &mut diagnostics);
    diagnostics
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  use crate::testing::{CheckSource, configured, ctx_with_source};

  #[test]
  fn reports_non_breaking_space() {
    let rule = configured(&NoIrregularWhitespace, None);
    let source = "a {\u{00A0}color: red; }";
    let context = ctx_with_source(source);
    let diags = rule.check_source(&context);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].message, "Irregular whitespace");
  }

  #[test]
  fn reports_zero_width_space() {
    let rule = configured(&NoIrregularWhitespace, None);
    let source = "a { color:\u{200B}red; }";
    let context = ctx_with_source(source);
    let diags = rule.check_source(&context);
    assert_eq!(diags.len(), 1);
    assert_eq!(diags[0].message, "Irregular whitespace");
  }

  #[test]
  fn ignores_normal_whitespace() {
    let rule = configured(&NoIrregularWhitespace, None);
    let context = ctx_with_source("a { color: red; }");
    let diags = rule.check_source(&context);
    assert!(diags.is_empty());
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    use crate::testing::invalid_options;
    assert!(invalid_options("no-irregular-whitespace", serde_json::json!(true)).is_empty());
    // The rule takes nothing but `true`, and ignores secondary options.
    assert!(
      invalid_options(
        "no-irregular-whitespace",
        serde_json::json!([true, { "foo": 1 }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options("no-irregular-whitespace", serde_json::json!("always")),
      ["Unexpected option value \"always\" for rule \"no-irregular-whitespace\""]
    );
  }
}
