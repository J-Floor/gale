use std::sync::OnceLock;

static STYLELINT_VERSION: OnceLock<Option<(u32, u32, u32)>> = OnceLock::new();
static PINNED: OnceLock<(u32, u32, u32)> = OnceLock::new();

/// Follow `version` instead of an installed Stylelint, for the rest of the
/// process.  Call it before anything is linted; a second call is ignored.
pub fn pin(version: (u32, u32, u32)) {
  let _ = PINNED.set(version);
}

/// Whether a version was pinned: the run follows Stylelint exactly, with no
/// directives or behavior of gale's own.
pub fn is_pinned() -> bool {
  PINNED.get().is_some()
}

/// Returns the major version of the locally-installed Stylelint package by
/// reading `node_modules/stylelint/package.json` from the current working
/// directory (walking up until found).  Returns 16 if not found, matching the
/// behaviour of modern Stylelint.
pub fn stylelint_major_version() -> u32 {
  installed_version().map_or(16, |(major, _, _)| major)
}

/// Whether the installed Stylelint appends ` (rule-name)` to a rule's
/// custom `message`, as every Stylelint since 16.25 does.  Older versions
/// print a custom message as written.  Without an installed Stylelint the
/// current behaviour is assumed.
pub fn appends_rule_name_to_custom_messages() -> bool {
  installed_version().is_none_or(|version| version >= (16, 25, 0))
}

/// Whether the installed Stylelint is `major.minor` or newer.  Without an
/// installed Stylelint the current behaviour is assumed.
pub fn installed_at_least(major: u32, minor: u32) -> bool {
  installed_at_least_patch(major, minor, 0)
}

/// Whether the installed Stylelint is `major.minor.patch` or newer.
/// Without an installed Stylelint the current behaviour is assumed.
pub fn installed_at_least_patch(major: u32, minor: u32, patch: u32) -> bool {
  installed_version().is_none_or(|version| version >= (major, minor, patch))
}

/// The `(major, minor, patch)` version of the installed Stylelint, found
/// once per process, or `None` when there is none.
fn installed_version() -> Option<(u32, u32, u32)> {
  if let Some(pinned) = PINNED.get() {
    return Some(*pinned);
  }
  *STYLELINT_VERSION.get_or_init(detect)
}

/// Walks up from the current directory looking for an installed Stylelint
/// and parses its version.
fn detect() -> Option<(u32, u32, u32)> {
  installed_version_from(&std::env::current_dir().ok()?)
}

/// The `(major, minor, patch)` version of the Stylelint installed in `start`
/// or the closest of its ancestors that has one, or `None` when there is
/// none.
pub fn installed_version_from(start: &std::path::Path) -> Option<(u32, u32, u32)> {
  if let Some(pinned) = PINNED.get() {
    return Some(*pinned);
  }
  let mut dir = start;
  loop {
    let pkg = dir.join("node_modules/stylelint/package.json");
    if let Some(version) = std::fs::read_to_string(&pkg)
      .ok()
      .and_then(|content| serde_json::from_str::<serde_json::Value>(&content).ok())
      .and_then(|json| json.get("version")?.as_str().and_then(parse_version))
    {
      return Some(version);
    }
    dir = dir.parent()?;
  }
}

/// `(major, minor, patch)` from a version string such as `16.26.1`; a
/// missing (or pre-release, `0-beta`) part counts as 0.
pub fn parse_version(version: &str) -> Option<(u32, u32, u32)> {
  let mut parts = version.split('.');
  let major = parts.next()?.parse().ok()?;
  let mut next = || parts.next().and_then(|part| part.parse().ok()).unwrap_or(0);
  let minor = next();
  let patch = next();
  Some((major, minor, patch))
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn parses_major_minor_and_patch() {
    assert_eq!(parse_version("16.26.1"), Some((16, 26, 1)));
    assert_eq!(parse_version("17.0.0-beta.1"), Some((17, 0, 0)));
    assert_eq!(parse_version("13"), Some((13, 0, 0)));
    assert_eq!(parse_version("x.1"), None);
  }
}
