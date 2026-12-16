//! A rule's custom `message` option, applied the way Stylelint applies it.
//!
//! Stylelint's `report` fills a custom message from the warning's
//! `messageArgs` (a function message is called with them; a string one has
//! each `%s` / `%d` replaced in turn), then, since Stylelint 16.25, appends
//! ` (rule-name)` unless the message already ends with it.  Older versions
//! print the custom message as is.
//!
//! The config loader turns a one-parameter message function such as
//! `` (name) => `Expected "${name}" to be kebab-case` `` into the string
//! `Expected "${name}" to be kebab-case`; here `${name}` stands for the first
//! message argument.

use std::sync::Arc;

use gale_diagnostics::Diagnostic;
use serde_json::Value;

use crate::pattern::{self, Regex};
use crate::stylelint_version::appends_rule_name_to_custom_messages;

/// The placeholder the config loader writes for a message function's
/// parameter.
const PARAMETER: &str = "${name}";

/// A rule's custom `message`: a text, or the cases a message function
/// chooses between, which a JSON config cannot hold as a function.
///
/// A text fills in `%s` / `%d` from the message arguments in order, and
/// `${name}` (the first argument) and `${0}`, `${1}`, ... (argument by
/// position).  The case form is
/// `{ "cases": [{ "when": ["/regex/", null], "text": "..." }], "default": "..." }`:
/// the first case whose `when` patterns all match their argument (a `null`
/// matches anything) supplies the text, and `default` is used when none does.
#[derive(Debug, Clone)]
pub enum Message {
  Text(String),
  Cases { cases: Vec<Case>, default: String },
}

/// One case of a [`Message::Cases`].
#[derive(Debug, Clone)]
pub struct Case {
  /// One test per message argument, `None` for an argument that is not tested.
  when: Vec<Option<Arc<Regex>>>,
  text: String,
}

impl Message {
  /// The message a config wrote as `value`, or why it is not one.
  pub fn from_value(value: &Value) -> Result<Self, String> {
    if let Some(text) = value.as_str() {
      return Ok(Self::Text(text.to_string()));
    }
    let object = value
      .as_object()
      .ok_or_else(|| "a message is a string or an object with `cases` and `default`".to_string())?;
    if let Some(unknown) = object
      .keys()
      .find(|key| *key != "cases" && *key != "default")
    {
      return Err(format!("unknown key \"{unknown}\" in a message"));
    }
    let default = object
      .get("default")
      .and_then(Value::as_str)
      .ok_or_else(|| "a message with cases needs a string `default`".to_string())?
      .to_string();
    let entries = object
      .get("cases")
      .and_then(Value::as_array)
      .ok_or_else(|| "a message with cases needs a `cases` array".to_string())?;
    let cases = entries
      .iter()
      .map(Case::from_value)
      .collect::<Result<Vec<_>, _>>()?;
    Ok(Self::Cases { cases, default })
  }

  /// The text for a problem with `args`, before the arguments are filled in.
  fn text(&self, args: &[String]) -> &str {
    match self {
      Self::Text(text) => text,
      Self::Cases { cases, default } => cases
        .iter()
        .find(|case| case.matches(args))
        .map_or(default.as_str(), |case| case.text.as_str()),
    }
  }
}

impl Case {
  fn from_value(value: &Value) -> Result<Self, String> {
    let object = value
      .as_object()
      .ok_or_else(|| "a case is an object with `when` and `text`".to_string())?;
    if let Some(unknown) = object.keys().find(|key| *key != "when" && *key != "text") {
      return Err(format!("unknown key \"{unknown}\" in a message case"));
    }
    let text = object
      .get("text")
      .and_then(Value::as_str)
      .ok_or_else(|| "a case needs a string `text`".to_string())?
      .to_string();
    let when = object
      .get("when")
      .and_then(Value::as_array)
      .ok_or_else(|| "a case needs a `when` array".to_string())?
      .iter()
      .map(|test| match test {
        Value::Null => Ok(None),
        Value::String(source) => {
          if pattern::split_literal(source).is_none() {
            return Err(format!("\"{source}\" is not a /regex/ literal"));
          }
          pattern::compile(source).map(Some)
        }
        _ => Err("a `when` entry is a /regex/ literal or null".to_string()),
      })
      .collect::<Result<Vec<_>, _>>()?;
    Ok(Self { when, text })
  }

  fn matches(&self, args: &[String]) -> bool {
    self
      .when
      .iter()
      .enumerate()
      .all(|(index, test)| match test {
        None => true,
        Some(regex) => args
          .get(index)
          .is_some_and(|arg| pattern::is_match(regex, arg)),
      })
  }
}

/// Replace `diag`'s message with the custom `message`, filled in from its
/// message arguments.
pub fn apply(diag: &mut Diagnostic, message: &Message) {
  diag.message = render(message.text(&diag.message_args), &diag.message_args);
  diag.bare_message = !appends_rule_name_to_custom_messages();
}

/// `message` filled in from `args`: a function message has its `${name}`
/// replaced by the first argument and `${N}` by the Nth; a string message has
/// each `%s` or `%d` replaced by the next argument, as Stylelint's
/// `printfLike` does.  Without arguments the message is left as written.
pub fn render(message: &str, args: &[String]) -> String {
  let Some(first) = args.first() else {
    return message.to_string();
  };
  if message.contains(PARAMETER) || message.contains("${0}") || message.contains("${1}") {
    let mut out = message.replace(PARAMETER, first);
    for (index, arg) in args.iter().enumerate() {
      out = out.replace(&format!("${{{index}}}"), arg);
    }
    return out;
  }
  let mut out = message.to_string();
  for arg in args {
    let next = ["%s", "%d"].iter().filter_map(|spec| out.find(spec)).min();
    match next {
      Some(at) => out.replace_range(at..at + 2, arg),
      None => break,
    }
  }
  out
}

#[cfg(test)]
mod tests {
  use super::*;

  /// `values` as owned message arguments.
  fn args(values: &[&str]) -> Vec<String> {
    values.iter().map(|v| v.to_string()).collect()
  }

  #[test]
  fn function_messages_take_the_first_argument() {
    assert_eq!(
      render(
        "Expected container name \"${name}\" to be kebab-case",
        &args(&["myBox", "^[a-z-]+$"])
      ),
      "Expected container name \"myBox\" to be kebab-case"
    );
  }

  #[test]
  fn string_messages_are_filled_like_printf() {
    assert_eq!(
      render("Bad %s, want %d", &args(&["x", "^y$"])),
      "Bad x, want ^y$"
    );
    assert_eq!(render("Only %s", &args(&["a", "b"])), "Only a");
    assert_eq!(render("Plain", &args(&["a"])), "Plain");
  }

  #[test]
  fn messages_without_arguments_stay_as_written() {
    assert_eq!(render("Use \"${name}\" %s", &[]), "Use \"${name}\" %s");
  }

  #[test]
  fn the_runner_fills_custom_messages_from_the_rule() {
    use gale_css_parser::Syntax;

    use crate::{RuleSet, RuleSetSpec, RuleSetting};

    // stylelint-config-standard's message function, as the config loader
    // converts it.
    let set = RuleSet::new(RuleSetSpec {
      rules: vec![
        RuleSetting::new("keyframes-name-pattern").with_options(serde_json::json!([
          "^([a-z][a-z0-9]*)(-[a-z0-9]+)*$",
          { "message": "Expected keyframe name \"${name}\" to be kebab-case" }
        ])),
      ],
      ..RuleSetSpec::default()
    });
    let result = set.lint("@keyframes slideIn { }", "t.css", Syntax::Css);
    assert_eq!(result.diagnostics.len(), 1);
    assert_eq!(
      result.diagnostics[0].message,
      "Expected keyframe name \"slideIn\" to be kebab-case"
    );
  }
}
