//! A script of oso's own that LLDB loads (ADR 0371): built into oso, and written to a private directory of oso's.
//!
//! Must not depend on: the editor's state, a process or the UI thread: it reads and writes the disk.
//!
//! - It is compared just before each start and put right if it differs. A link there is replaced, not followed.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;

use crate::own_file::{is_right, replace};

/// The formatter that gives the items of Objective-C's lists their text, and its file's name, which is the module's name in
/// LLDB.
const OBJC_ITEMS: &str = include_str!("objc/oso_objc_items.py");
const OBJC_ITEMS_FILE: &str = "oso_objc_items.py";

/// The file of that formatter under `state`, oso's own directory, written if it is not right.
///
/// # Errors
///
/// As [`written`].
pub(super) fn objc_items(state: &Path) -> Result<PathBuf, String> {
    written(state, "objc", (OBJC_ITEMS_FILE, OBJC_ITEMS))
}

/// The file `name` with `text` in the directory `dir` for the debugger's scripts under `state`, oso's own, written if
/// it is not right.
///
/// # Errors
///
/// Why it cannot be used, for a person.
pub(super) fn written(
    state: &Path,
    dir: &str,
    (name, text): (&str, &str),
) -> Result<PathBuf, String> {
    let dir = PrivateDir::open(state.join("debug").join(dir))
        .map_err(|error| format!("the directory of oso's formatter cannot be used: {error}"))?;
    let path = dir.path().join(name);
    if !is_right(&path, text.as_bytes()).unwrap_or(false) {
        replace(dir.path(), name, |file| file.write_all(text.as_bytes()))
            .map_err(|error| format!("{} cannot be written: {error}", path.display()))?;
    }
    Ok(path)
}
