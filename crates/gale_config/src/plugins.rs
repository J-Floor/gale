//! The Stylelint plugins gale implements as built-in rules, so configs that
//! load them are accepted.

/// Known Stylelint plugins whose rules Gale implements as built-in rules.
/// These plugins are silently accepted when found in the `plugins` config field.
const KNOWN_PLUGINS: &[&str] = &[
  "stylelint-scss",
  "stylelint-order",
  "@stylistic/stylelint-plugin",
  "stylelint-no-unsupported-browser-features",
  "stylelint-declaration-block-no-ignored-properties",
  "stylelint-value-no-unknown-custom-properties",
  "stylelint-plugin-defensive-css",
  "stylelint-plugin-logical-css",
  "stylelint-use-nesting",
  "stylelint-high-performance-animation",
  "stylelint-declaration-strict-value",
];

/// Extract plugin name strings from the raw `plugins` JSON value.
///
/// Stylelint's `plugins` field can be a single string or an array of strings.
/// Some entries may be paths (e.g. `./my-plugin.js`) — we normalise by
/// extracting the last path component without the extension when it looks
/// like a file path.
pub(crate) fn extract_plugin_names(value: &serde_json::Value) -> Vec<String> {
  let mut names = Vec::new();
  match value {
    serde_json::Value::String(s) => {
      names.push(s.clone());
    }
    serde_json::Value::Array(arr) => {
      for item in arr {
        if let serde_json::Value::String(s) = item {
          names.push(s.clone());
        }
      }
    }
    _ => {}
  }
  names
}

/// Check whether a plugin name matches one of the known plugins.
///
/// Uses substring matching so that `./node_modules/stylelint-scss` or
/// `stylelint-scss/lib/index.js` still matches `stylelint-scss`.
pub(crate) fn is_known_plugin(plugin: &str) -> bool {
  KNOWN_PLUGINS.iter().any(|known| plugin.contains(known))
}
