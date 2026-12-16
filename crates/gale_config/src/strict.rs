//! What a run says about the parts of a config or the command line it leaves
//! out, and the strict mode that turns each of them into a failure.
//!
//! By default Gale warns on stderr and carries on, so that moving a project
//! over from Stylelint does not stop at the first rule Gale has not ported.
//! A project that treats Gale as its gate sets strict mode (`--strict-config`)
//! and every such warning fails the run before any file is linted.

use std::fmt::Display;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{LazyLock, Mutex};

static STRICT: AtomicBool = AtomicBool::new(false);
static WARNINGS: LazyLock<Mutex<Vec<String>>> = LazyLock::new(|| Mutex::new(Vec::new()));

/// Turn strict mode on or off.
pub fn set_strict(on: bool) {
  STRICT.store(on, Ordering::SeqCst);
}

/// Whether strict mode is on.
pub fn is_strict() -> bool {
  STRICT.load(Ordering::SeqCst)
}

/// Say something a run leaves out: print it to stderr, and remember it so
/// strict mode can fail the run.
pub fn warn(message: impl Display) {
  let message = message.to_string();
  eprintln!("{message}");
  WARNINGS
    .lock()
    .unwrap_or_else(|e| e.into_inner())
    .push(message);
}

/// What strict mode refuses: every warning said so far, or nothing when
/// strict mode is off.
pub fn strict_failures() -> Vec<String> {
  if !is_strict() {
    return Vec::new();
  }
  WARNINGS.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
