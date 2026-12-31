//! oso's plugin for opencode (ADR 0341, section 10): its text, and the file opencode loads it from,
//! `opencode-plugin/NAME/index.js` in oso's state directory. NAME is the text's own, so another
//! text is another directory, and no session's plugin is replaced by another version's.
//!
//! Must not depend on: `app`, threads or processes. It reads and writes the disk, so its callers
//! run it off the UI thread.

pub mod lines;
pub mod state;

use std::fs::File;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;

use crate::own_file::{is_right, replace};

/// The plugin. The author approves each change of it by its SHA-256, [`SHA256`].
const TEXT: &str = include_str!("plugin/index.js");
/// [`TEXT`]'s SHA-256, which a test holds it to.
const SHA256: &str = "e2249a8a5169cd0c4d5ba99f85873a0f12193d3c073e0cc2fef9af916fa05c08";
/// How much of [`SHA256`] names the directory.
const NAME: usize = 16;
/// The directory of the plugins' directories, in oso's state directory.
const DIRECTORY: &str = "opencode-plugin";
/// The name opencode looks for in a plugin's directory.
const FILE: &str = "index.js";

/// Makes sure that the plugin's file under `state`, oso's state directory, holds oso's text, and
/// gives the directory that opencode is told.
///
/// A file that is right already is left alone: opencode loads a plugin again when its file's time
/// changes, in the sessions that run too.
///
/// The directory is checked and the file then written by path. Another user can change nothing on the
/// checked way. Another process of this user could put something else there in between, as it could
/// at any time after, or in opencode's own files: this does not guard against it.
///
/// # Errors
///
/// If another user could change the directory or the way to it, or the file cannot be written. The
/// message names the path and why, and what was there stays.
pub fn ready(state: &Path) -> io::Result<PathBuf> {
    ready_with(state, |file| file.write_all(TEXT.as_bytes()))
}

/// [`ready`], with `fill` to write the text.
fn ready_with(state: &Path, fill: impl FnOnce(&mut File) -> io::Result<()>) -> io::Result<PathBuf> {
    let directory = PrivateDir::open(state.join(DIRECTORY).join(&SHA256[..NAME]))?;
    let path = directory.path().join(FILE);
    let done = match is_right(&path, TEXT.as_bytes()) {
        Ok(true) => Ok(()),
        // What cannot be read is replaced, or the rename says why not.
        Ok(false) | Err(_) => replace(directory.path(), FILE, fill),
    };
    done.map_err(|e| io::Error::new(e.kind(), format!("cannot write {}: {e}", path.display())))?;
    Ok(directory.path().to_owned())
}

#[cfg(test)]
mod tests;
