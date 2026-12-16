use gale_css_parser::postcss_tree::PostcssTree;
use gale_css_parser::value_parser;
use gale_diagnostics::{Diagnostic, Edit, Fix, Span};

use crate::lint_env::LintEnv;
use crate::options::{InvalidOption, LetterCase, Matchers, Setting};
use crate::rule::{Check, RuleContext, declare_rule};
use crate::standard_syntax::{is_standard_syntax_function, is_standard_syntax_value};

const NAME: &str = "function-name-case";

declare_rule! {
  /// Enforces consistent case for function names.
  ///
  /// Equivalent to Stylelint's `function-name-case` rule.
  /// Supports `"lower"` (default) and `"upper"` primary options.
  ///
  /// Secondary options:
  /// - `ignoreFunctions`: array of function name strings or regex patterns
  ///   (e.g. `"/^get.*$/"`) to ignore.
  pub struct FunctionNameCase => FunctionNameCaseCheck {
    name: NAME,
    description: "Specify lowercase or uppercase for function names",
    default_severity: Warning,
  }
}

/// `function-name-case` as configured.
pub struct FunctionNameCaseCheck {
  /// The case function names are written in.
  case: LetterCase,
  /// `ignoreFunctions`: names (any case) and `/regex/` entries.
  ignore_functions: Matchers,
}

impl FunctionNameCaseCheck {
  /// Stylelint's options: `"lower"` or `"upper"`, then `ignoreFunctions`.
  /// Gale reads no option as `"lower"`.
  fn from_setting(setting: &Setting, _env: &LintEnv) -> Result<Self, Vec<InvalidOption>> {
    let mut options = setting.options();
    let case = options.primary_case();
    let ignore_functions = options.strings("ignoreFunctions");
    options.finish()?;
    Ok(Self {
      case,
      ignore_functions: Matchers::new(&ignore_functions),
    })
  }
}

/// The camelCase functions of Stylelint's `camelCaseFunctions`: written
/// lowercase when the case is `lower`, they keep their canonical form.
const CAMEL_CASE_FUNCTIONS: &[&str] = &[
  "translateX",
  "translateY",
  "translateZ",
  "scaleX",
  "scaleY",
  "scaleZ",
  "rotateX",
  "rotateY",
  "rotateZ",
  "skewX",
  "skewY",
];

/// The name `function_name` is expected to be written as.
fn expected_name(function_name: &str, case: LetterCase) -> String {
  let lower = function_name.to_lowercase();
  if case == LetterCase::Lower {
    return CAMEL_CASE_FUNCTIONS
      .iter()
      .find(|camel| camel.to_lowercase() == lower)
      .map_or(lower, |camel| (*camel).to_string());
  }
  function_name.to_uppercase()
}

impl Check for FunctionNameCaseCheck {
  /// Flags function names not in the configured case, skipping any matched by
  /// `ignoreFunctions`; every declaration is read, whatever holds it.
  fn check(&self, tree: &PostcssTree, _ctx: &RuleContext) -> Vec<Diagnostic> {
    let mut diags = Vec::new();
    for decl in tree.walk_decls() {
      if !decl.value().contains('(') || !is_standard_syntax_value(decl.value()) {
        continue;
      }
      let raw = decl.raw_value();
      let parsed = value_parser::parse(&raw);
      let fixable = decl.value_fixable();
      value_parser::walk(&parsed, &mut |node| {
        if !node.is_function() || !is_standard_syntax_function(node) {
          return true;
        }
        let name = node.value;
        if self.ignore_functions.matches(name) {
          return true;
        }
        let expected = expected_name(name, self.case);
        if name == expected {
          return true;
        }
        let span = Span::new(decl.value_start() + node.source_index, name.len());
        let mut diag = Diagnostic::new(NAME, format!("Expected \"{name}\" to be \"{expected}\""))
          .message_args([name, expected.as_str()])
          .span(span);
        if fixable {
          diag = diag.fix(Fix::new(
            format!("Change function name to \"{expected}\""),
            vec![Edit::new(span, &expected)],
          ));
        }
        diags.push(diag);
        true
      });
    }
    diags
  }
}

#[cfg(test)]
mod tests {
  use super::*;
  use crate::testing::{CheckSource, configured, invalid_options};
  use gale_css_parser::Syntax;

  fn make_ctx(source: &str) -> RuleContext<'_> {
    RuleContext {
      env: Default::default(),
      file_path: "t.css",
      source,
      syntax: Syntax::Css,
      embedded: None,
    }
  }

  #[test]
  fn reports_uppercase_function() {
    let source = "a { color: RGB(0, 0, 0); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("rgb"));
  }

  #[test]
  fn allows_lowercase_function() {
    let source = "a { color: rgb(0, 0, 0); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, None)
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn reports_mixed_case_calc() {
    let source = "a { margin: Calc(100% - 20px); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("calc"));
  }

  #[test]
  fn allows_camel_case_function_in_canonical_form() {
    let source = "a { transform: translateX(0); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, None)
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn reports_wrong_case_camel_case_function() {
    let source = "a { transform: TranslateX(0); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("translateX"));
  }

  #[test]
  fn upper_mode_reports_lowercase() {
    use serde_json::json;
    let opts: serde_json::Value = json!(["upper"]);
    let source = "a { margin: calc(5%); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, opts.clone()).check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].message.contains("CALC"));
  }

  #[test]
  fn upper_mode_allows_uppercase() {
    use serde_json::json;
    let opts: serde_json::Value = json!(["upper"]);
    let source = "a { margin: CALC(5%); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, opts.clone())
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn upper_mode_allows_translatex_uppercase() {
    use serde_json::json;
    let opts: serde_json::Value = json!(["upper"]);
    let source = "a { transform: TRANSLATEX(0); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, opts.clone())
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn ignore_functions_exact_match() {
    use serde_json::json;
    let opts: serde_json::Value = json!(["lower", {"ignoreFunctions": ["someFunction"]}]);
    let source = "a { color: someFunction(); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, opts.clone())
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn ignore_functions_regex_pattern() {
    use serde_json::json;
    let opts: serde_json::Value = json!(["lower", {"ignoreFunctions": ["/^get.*$/"]}]);
    let source = "a { color: getDefaultColor(); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, opts.clone())
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn vendor_prefix_lowercase_mode() {
    let source = "a { background: -webkit-radial-gradient(red, green, blue); }";
    let ctx = make_ctx(source);
    assert!(
      configured(&FunctionNameCase, None)
        .check_source(&ctx)
        .is_empty()
    );
  }

  #[test]
  fn vendor_prefix_uppercase_detected() {
    let source = "a { background: -WEBKIT-radial-gradient(red, green, blue); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
  }

  #[test]
  fn correct_column_for_function_name() {
    let source = "a { padding: Some-function(5px); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
    // "Some-function" starts at column 14 (1-indexed), byte offset 13
    assert_eq!(d[0].span.offset, 13);
  }

  #[test]
  fn emits_fix_for_uppercase_function() {
    let source = "a { color: RGB(0, 0, 0); }";
    let ctx = make_ctx(source);
    let d = configured(&FunctionNameCase, None).check_source(&ctx);
    assert_eq!(d.len(), 1);
    assert!(d[0].fix.is_some());
    let fix = d[0].fix.as_ref().unwrap();
    assert_eq!(fix.edits.len(), 1);
    assert_eq!(fix.edits[0].new_text, "rgb");
  }

  #[test]
  fn options_are_validated_like_stylelint() {
    assert!(
      invalid_options(
        NAME,
        serde_json::json!(["upper", { "ignoreFunctions": "someFunction" }])
      )
      .is_empty()
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!("camel")),
      ["Invalid option value \"camel\" for rule \"function-name-case\""]
    );
    assert_eq!(
      invalid_options(NAME, serde_json::json!(["lower", { "ignore": ["x"] }])),
      ["Invalid option name \"ignore\" for rule \"function-name-case\""]
    );
  }
}
