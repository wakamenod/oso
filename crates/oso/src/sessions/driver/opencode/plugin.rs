//! oso's plugin for opencode (ADR 0341, section 10): its text, and the file opencode loads it from,
//! `opencode-plugin/NAME/index.js` in oso's state directory. NAME is the text's own, so another
//! text is another directory, and no session's plugin is replaced by another version's.
//!
//! Must not depend on: `app`, threads or processes. It reads and writes the disk, so its callers
//! run it off the UI thread.

pub mod lines;
pub mod state;

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use oso_platform::file_meta::{create_private, open_regular_here};
use oso_platform::privacy::{PrivateDir, has_one_name, is_this_users, others_can_write};

/// The plugin. The author approves each change of it by its SHA-256, [`SHA256`].
const TEXT: &str = include_str!("plugin/index.js");
/// [`TEXT`]'s SHA-256, which a test holds it to.
const SHA256: &str = "d7fd2deb066a8994c939ca744c0e4e139a5e30767c9541758ec668f7d7ab74ce";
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
    let done = match is_right(&path) {
        Ok(true) => Ok(()),
        // What cannot be read is replaced, or the rename says why not.
        Ok(false) | Err(_) => replace(directory.path(), &path, fill),
    };
    done.map_err(|e| io::Error::new(e.kind(), format!("cannot write {}: {e}", path.display())))?;
    Ok(directory.path().to_owned())
}

/// Whether the file at `path` holds [`TEXT`] and only this user can change it. A link there is not
/// followed, and a file with a second name is not right, as it could be changed by that one.
fn is_right(path: &Path) -> io::Result<bool> {
    let Some((file, metadata)) = open_regular_here(path)? else {
        return Ok(false);
    };
    if metadata.len() != TEXT.len() as u64
        || !is_this_users(&metadata)
        || others_can_write(&metadata)
        || !has_one_name(&metadata)
    {
        return Ok(false);
    }
    let mut bytes = Vec::with_capacity(TEXT.len());
    file.take(TEXT.len() as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes == TEXT.as_bytes())
}

/// Puts a new file in place of whatever is at `path`, whole or not at all. A link there is
/// replaced, and what it leads to is not touched.
fn replace(
    directory: &Path,
    path: &Path,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut random = [0; 8];
    oso_platform::random::fill(&mut random)?;
    let part = directory.join(format!("{FILE}.{:016x}.part", u64::from_ne_bytes(random)));
    let mut file = create_private(&part)?;
    let written = fill(&mut file)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&part, path));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}

#[cfg(test)]
mod tests;
