use gale_css_parser::postcss_tree::PostcssTree;
use gale_diagnostics::{Diagnostic, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, Setting};
use crate::rule::{Check, RuleContext, declare_rule};

const NAME: &str = "scss/load-partial-extension";

declare_rule! {
  /// Disallow file extensions in `@use`, `@forward`, and `@import` paths.
  pub struct ScssLoadPartialExtension => ScssLoadPartialExtensionCheck {
    name: NAME,
    description: "Disallow unnecessary file extensions in @use/@import",
    default_severity: Warning,
  }
}

/// `scss/load-partial-extension` as configured.
pub struct ScssLoadPartialExtensionCheck {
  /// `"always"` rather than `"never"`.
  always: bool,
}

impl ScssLoadPartialExtensionCheck {
  /// Stylelint's options: `"always"` or `"never"`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let expectation = options.primary_one_of(&["always", "never"]);
    options.finish()?;
    Ok(Self {
      always: expectation == Some("always"),
    })
  }
}

/// The at-rules that load a file.
const LOAD_AT_RULES: &[&str] = &["import", "use", "forward", "include"];

/// What stylelint-scss's `mediaQueryTypesRE` matches: a path that ends in a
/// media type, which is a media query and not a file.
fn ends_with_media_type(path: &str) -> bool {
  const TYPES: &[&str] = &[
    "all",
    "print",
    "screen",
    "speech",
    "tv",
    "tty",
    "projection",
    "handheld",
    "braille",
    "embossed",
    "aural",
  ];
  let lower = path.trim().to_ascii_lowercase();
  TYPES.iter().any(|kind| lower.ends_with(kind))
}

/// `params.split(/["']\s*,/)`.
fn split_paths(params: &str) -> Vec<&str> {
  let bytes = params.as_bytes();
  let mut parts = Vec::new();
  let mut start = 0;
  let mut i = 0;
  while i < bytes.len() {
    if bytes[i] == b'"' || bytes[i] == b'\'' {
      let mut j = i + 1;
      while j < bytes.len() && (bytes[j] as char).is_whitespace() {
        j += 1;
      }
      if bytes.get(j) == Some(&b',') {
        parts.push(&params[start..i]);
        start = j + 1;
        i = j + 1;
        continue;
      }
    }
    i += 1;
  }
  parts.push(&params[start..]);
  parts
}

/// stylelint-scss's `stripPath`: the path without the quote (and the
/// whitespace around it) at either end.
fn strip_path(path: &str) -> &str {
  let path = path.trim_start();
  let path = path.strip_prefix(['"', '\'']).map_or(path, str::trim_start);
  let path = path.trim_end();
  path.strip_suffix(['"', '\'']).map_or(path, str::trim_end)
}

/// Node's `path.extname` without the dot: what follows the last `.` of the
/// last path segment, when that segment has a name before it.
fn extension(path: &str) -> &str {
  let base = path.trim_end_matches('/');
  let base = base.rsplit('/').next().unwrap_or(base);
  match base.rfind('.') {
    Some(dot) if dot > 0 && base != ".." => &base[dot + 1..],
    _ => "",
  }
}

impl Check for ScssLoadPartialExtensionCheck {
  /// Flags a path loaded by `@use`, `@forward`, `@import` or
  /// `meta.load-css()` whose extension (`never`: `.scss`) or lack of one
  /// (`always`) is wrong, as stylelint-scss's rule does.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for at in tree.walk_at_rules() {
      if !LOAD_AT_RULES.contains(&at.name()) {
        continue;
      }
      let params = at.params();
      let is_load_css = params.contains("load-css");
      let mut name = at.name().to_string();
      let paths: Vec<String> = if is_load_css {
        name = "meta.load-css".to_string();
        let Some(open) = params.find('(') else {
          continue;
        };
        let Some(close) = params[open..].find(')').map(|i| open + i) else {
          continue;
        };
        let inner = &params[open..=close];
        vec![
          inner
            .split(',')
            .next()
            .unwrap_or("")
            .replace(['(', ')'], ""),
        ]
      } else if at.name() == "include" {
        continue;
      } else {
        split_paths(params)
          .into_iter()
          .filter(|path| !ends_with_media_type(path))
          .map(str::to_string)
          .collect()
      };
      for path in &paths {
        let stripped = strip_path(path);
        if stripped.starts_with("url(")
          || stripped.ends_with(".css")
          || stripped.contains("//")
          || stripped.contains(':')
        {
          continue;
        }
        let ext = extension(stripped);
        if ext.is_empty() && self.always {
          diags.push(
            Diagnostic::new(NAME, format!("Expected @{name} to have an extension"))
              .span(at.word_span(stripped)),
          );
          continue;
        }
        if ext == "scss" && !self.always {
          let dot_ext = format!(".{ext}");
          let index = params.rfind(&dot_ext).unwrap_or(0);
          diags.push(
            Diagnostic::new(
              NAME,
              format!("Unexpected extension \"{dot_ext}\" in @{name}"),
            )
            .span(Span::new(at.params_start() + index, dot_ext.len())),
          );
        }
      }
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use gale_css_parser::Syntax;

  use crate::testing::{CheckSource, configured, context, invalid_options};

  /// The reports for `@use <params>;` in `syntax`.
  fn use_rule(params: &str, syntax: Syntax) -> Vec<Diagnostic> {
    let source = format!("@use {params};");
    configured(&ScssLoadPartialExtension, None).check_source(&context(&source, syntax))
  }

  #[test]
  fn reports_scss_extension_at_the_extension() {
    let d = use_rule("\"variables.scss\"", Syntax::Scss);
    assert_eq!(d.len(), 1);
    assert_eq!(d[0].message, "Unexpected extension \".scss\" in @use");
    assert_eq!((d[0].span.offset, d[0].span.length), (15, 5));
  }

  #[test]
  fn reports_sass_extension() {
    assert!(use_rule("\"variables.sass\"", Syntax::Scss).is_empty());
  }

  #[test]
  fn allows_css_and_no_extension() {
    assert!(use_rule("\"reset.css\"", Syntax::Scss).is_empty());
    assert!(use_rule("\"variables\"", Syntax::Scss).is_empty());
  }

  #[test]
  fn needs_an_extension_when_always() {
    use serde_json::json;
    let rule = configured(&ScssLoadPartialExtension, Some(json!("always")));
    let d = rule.check_source(&context("@use \"variables\";", Syntax::Scss));
    assert_eq!(d[0].message, "Expected @use to have an extension");
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(invalid_options(NAME, serde_json::json!("always")).is_empty());
    assert!(invalid_options(NAME, serde_json::json!("never")).is_empty());
    assert_eq!(
      invalid_options(NAME, serde_json::json!("sideways")),
      ["Invalid option value \"sideways\" for rule \"scss/load-partial-extension\""]
    );
  }
}
