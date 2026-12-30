//! A file of oso's own that another program reads by its path, in a private directory: whether it is right, and a new
//! one in its place, whole or not at all. opencode's plugin and orders (ADR 0341), the debugger's (ADR 0371) and Gradle's
//! script (ADR 0361) are such.
//!
//! Must not depend on: `app`, `sessions`, threads or processes. It reads and writes the disk, so its callers
//! run it off the UI thread.

use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

use oso_platform::file_meta::{create_private, open_regular_here};
use oso_platform::privacy::{has_one_name, is_this_users, others_can_write};

/// Whether the file at `path` holds `text` and only this user can change it. A link there is not
/// followed, and a file with a second name is not right, as it could be changed by that one.
pub(crate) fn is_right(path: &Path, text: &[u8]) -> io::Result<bool> {
    let Some((file, metadata)) = open_regular_here(path)? else {
        return Ok(false);
    };
    if metadata.len() != text.len() as u64
        || !is_this_users(&metadata)
        || others_can_write(&metadata)
        || !has_one_name(&metadata)
    {
        return Ok(false);
    }
    let mut bytes = Vec::with_capacity(text.len());
    file.take(text.len() as u64 + 1).read_to_end(&mut bytes)?;
    Ok(bytes == text)
}

/// Puts a new file, which `fill` writes, in place of whatever is `name` in `directory`, whole or not at all.
/// A link there is replaced, and what it leads to is not touched.
pub(crate) fn replace(
    directory: &Path,
    name: &str,
    fill: impl FnOnce(&mut File) -> io::Result<()>,
) -> io::Result<()> {
    let mut random = [0; 8];
    oso_platform::random::fill(&mut random)?;
    let part = directory.join(format!("{name}.{:016x}.part", u64::from_ne_bytes(random)));
    let mut file = create_private(&part)?;
    let written = fill(&mut file)
        .and_then(|()| file.sync_all())
        .and_then(|()| fs::rename(&part, directory.join(name)));
    if written.is_err() {
        let _ = fs::remove_file(&part);
    }
    written
}
