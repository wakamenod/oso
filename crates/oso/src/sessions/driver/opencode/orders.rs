//! What a space's orchestrator on opencode is told, in two files that opencode reads as its instructions
//! (ADR 0341, step 9.5): `opencode-space/ID/orders.md` and `space.md` in oso's state directory. opencode
//! tells a changed file whole again, so what changes often, the space's repositories, is apart from the long text.
//!
//! Must not depend on: `app`, threads or processes. It reads and writes the disk, so its callers
//! run it off the UI thread.
//!
//! opencode starts without a word where a file is missing. So oso reads both back, and a start whose files are
//! not as they should be is refused.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

use oso_platform::privacy::PrivateDir;

use crate::own_file::{is_right, replace};

/// The directory of the spaces' directories, in oso's state directory.
const DIRECTORY: &str = "opencode-space";
/// The files, in the order opencode is told them: what every orchestrator is told with the space's
/// instructions, and the space's header.
const FILES: [&str; 2] = ["orders.md", "space.md"];

/// What an orchestrator is told, for each of [`FILES`].
#[derive(Debug, Clone, Copy)]
pub struct Orders<'a> {
    pub text: &'a str,
    pub space: &'a str,
}

/// The directory of space `id`'s files under `state`, oso's state directory, made or not.
pub fn directory(state: &Path, id: &str) -> PathBuf {
    state.join(DIRECTORY).join(id)
}

/// Takes away the files in `directory`, one that [`directory`] names, and it with them: the space is deleted. Only what
/// [`ready`] made goes, so with anything else in it the directory stays.
pub fn forget(directory: &Path) {
    for name in FILES {
        let _ = fs::remove_file(directory.join(name));
    }
    let _ = fs::remove_dir(directory);
}

/// Makes sure that the files of space `id` under `state` hold `orders`, and gives their paths. One that is
/// right already is left alone.
///
/// # Errors
///
/// If another user could change the directory or the way to it, something else than a file is in a file's place, a
/// link among it, a file cannot be written, or does not read back as it was written. The message names the
/// path and why.
pub fn ready(state: &Path, id: &str, orders: &Orders<'_>) -> io::Result<[PathBuf; 2]> {
    ready_with(state, id, orders, |file, text| file.write_all(text))
}

/// [`ready`], with `fill` to write a text.
fn ready_with(
    state: &Path,
    id: &str,
    orders: &Orders<'_>,
    mut fill: impl FnMut(&mut File, &[u8]) -> io::Result<()>,
) -> io::Result<[PathBuf; 2]> {
    let directory = PrivateDir::open(directory(state, id))?;
    let paths = FILES.map(|name| directory.path().join(name));
    for ((path, name), text) in paths.iter().zip(FILES).zip([orders.text, orders.space]) {
        let text = text.as_bytes();
        let named = |e: io::Error| {
            io::Error::new(e.kind(), format!("cannot write {}: {e}", path.display()))
        };
        match fs::symlink_metadata(path) {
            Ok(there) if !there.is_file() => {
                return Err(named(io::Error::other("something else is in its place")));
            }
            Ok(_) if is_right(path, text).unwrap_or(false) => continue,
            _ => {}
        }
        replace(directory.path(), name, |file| fill(file, text)).map_err(named)?;
        if !is_right(path, text).map_err(named)? {
            return Err(named(io::Error::other("it does not read back as written")));
        }
    }
    Ok(paths)
}

#[cfg(all(test, unix))]
mod tests;
