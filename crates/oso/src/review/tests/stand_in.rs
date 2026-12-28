//! Stand-ins for other programs, as `gh`, that tests run: each a hard link to one script written
//! once while any test holds them. macOS checks a new executable at its first start, which a
//! loaded machine can take seconds over; a link to one that already ran costs nothing.
//!
//! Must not depend on: anything but the file system and what writes a script; a script names no
//! test's directory, and finds its own files beside the link it runs as, `${0%/*}`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use super::scratch_dir;

/// A shell function, for a stand-in's script, that writes what it reads to its output byte for
/// byte as `cat` would, a last line with no newline too, with the shell's builtins alone: a
/// stand-in then runs as one process.
pub(crate) const SH_CAT: &str =
    "out() { while IFS= read -r l; do printf '%s\\n' \"$l\"; done; printf '%s' \"$l\"; }\n";

/// How many [`StandIns`] are held: the scripts' directory goes with the last.
// `cfg(test)` again, as this file is a test module only through `tests.rs`: the architecture
// test sees each file alone, and lets a `static` be only in a test item (ADR 0038).
#[cfg(test)]
static HELD: Mutex<usize> = Mutex::new(0);

/// A hold on the scripts' directory, shared by the tests that run at once.
pub(crate) struct StandIns {
    dir: PathBuf,
}

impl StandIns {
    pub(crate) fn hold() -> StandIns {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let dir = if *held == 0 {
            scratch_dir("stand-ins")
        } else {
            dir()
        };
        *held += 1;
        StandIns { dir }
    }

    /// Links the script `name`, of `text`, at `to`; the script is written the first time.
    pub(crate) fn link(&self, name: &str, text: &str, to: &Path) {
        let _held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        let script = self.dir.join(name);
        match fs::read_to_string(&script) {
            Ok(was) => {
                let same = crate::loopback::script::as_written(text);
                assert_eq!(was, same, "two scripts named {name}");
            }
            Err(_) => {
                crate::loopback::script::write(&script, text);
            }
        }
        fs::hard_link(&script, to).unwrap();
    }
}

impl Drop for StandIns {
    fn drop(&mut self) {
        let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
        *held -= 1;
        if *held == 0 {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
}

/// The scripts' directory, as [`scratch_dir`] names it.
fn dir() -> PathBuf {
    fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!("oso-review-test-{}-stand-ins", std::process::id()))
}
