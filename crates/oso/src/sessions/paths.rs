//! Where a path a native session named is (ADR 0198, ADR 0318): whether it is on another
//! computer, an automounter's or a device's, which is never looked at, and where it leads, each
//! link on the way read by its words and judged before it is followed. Shared by `RET` on a
//! path in a reply and by the files a `SendUserFile` call sends.
//!
//! Must not depend on: the editor, the UI thread or the window; it reads the disk only to
//! follow links, so it belongs off the UI thread.

use std::ffi::OsString;
use std::path::{Component, Path, PathBuf, Prefix};

/// The most links followed in a path, as a system follows at most so many.
const MAX_HOPS: usize = 40;

/// Why a path leads nowhere [`resolve`] would look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unresolved {
    /// A part of it, or of where a link leads, is [`elsewhere`].
    Elsewhere,
    /// A part is not there or could not be read, or too many links lead on.
    Missing,
}

/// `path`, absolute, with each link on the way read by its words and followed, hop by hop, at
/// most [`MAX_HOPS`]: `None` when a part of it, or of where a link leads, is [`elsewhere`],
/// which is judged before it is looked at, or when a part is not there.
pub fn resolved(path: &Path) -> Option<PathBuf> {
    resolve(path).ok()
}

/// [`resolved`], saying why there is none: a part of `path`, or of where a link leads, is
/// [`elsewhere`], or a part is not there, or too many links lead on.
pub fn resolve(path: &Path) -> Result<PathBuf, Unresolved> {
    /// Puts `path`'s start in `done`, and its parts in `left`, the first last.
    fn split(path: &Path, done: &mut PathBuf, left: &mut Vec<OsString>) {
        let mut parts = Vec::new();
        for part in path.components() {
            match part {
                Component::Prefix(_) | Component::RootDir => {
                    done.push(part.as_os_str());
                }
                part => parts.push(part.as_os_str().to_owned()),
            }
        }
        left.extend(parts.into_iter().rev());
    }
    if elsewhere(path) {
        return Err(Unresolved::Elsewhere);
    }
    let (mut done, mut left, mut hops) = (PathBuf::new(), Vec::new(), 0);
    split(path, &mut done, &mut left);
    while let Some(part) = left.pop() {
        if part == ".." {
            done.pop();
            continue;
        }
        if part == "." {
            continue;
        }
        let next = done.join(&part);
        if elsewhere(&next) {
            return Err(Unresolved::Elsewhere);
        }
        let looked = std::fs::symlink_metadata(&next).map_err(|_| Unresolved::Missing)?;
        if !looked.file_type().is_symlink() {
            done = next;
            continue;
        }
        hops += 1;
        let target = std::fs::read_link(&next).map_err(|_| Unresolved::Missing)?;
        if hops > MAX_HOPS {
            return Err(Unresolved::Missing);
        }
        if elsewhere(&target) {
            return Err(Unresolved::Elsewhere);
        }
        if target.has_root() {
            done = PathBuf::new();
        }
        split(&target, &mut done, &mut left);
    }
    Ok(done)
}

/// Whether `path` leads to another computer or a device: `//host`, `\\host`, a prefix other
/// than a drive's, an automounter's `/net` or macOS's `/Network`, on Windows a device's name.
pub fn elsewhere(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    let prefix = match path.components().next() {
        Some(Component::Prefix(prefix)) => Some(prefix.kind()),
        _ => None,
    };
    let mut normal = path.components().filter_map(|part| match part {
        Component::Normal(name) => Some(name.to_string_lossy()),
        _ => None,
    });
    let mounted = path.has_root() && normal.next().is_some_and(|first| automounted(&first));
    let device = cfg!(windows)
        && path.components().any(|part| match part {
            Component::Normal(name) => device_name(&name.to_string_lossy()),
            _ => false,
        });
    far_start(&text, prefix) || mounted || device
}

/// Whether a path that starts with `text`, its prefix `prefix` as Windows parses it, names
/// another computer or a device: any prefix but a drive's, and else `//` or `\\`. A drive's
/// verbatim one, `\\?\C:\`, as `canonicalize` gives on Windows, is this computer's.
pub fn far_start(text: &str, prefix: Option<Prefix<'_>>) -> bool {
    match prefix {
        Some(Prefix::Disk(_) | Prefix::VerbatimDisk(_)) => false,
        Some(_) => true,
        None => text.starts_with("//") || text.starts_with("\\\\"),
    }
}

/// Whether a root directory named `first` is an automounter's, which looks up whatever host
/// the next part names: `/net` on macOS and Linux, `/Network` on macOS.
fn automounted(first: &str) -> bool {
    first == "net" || (cfg!(target_os = "macos") && first == "Network")
}

/// Whether `name` is a Windows device's: `CON`, `PRN`, `AUX`, `NUL`, `COM0`–`COM9` or
/// `LPT0`–`LPT9`, in any case, with any extension.
pub fn device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).trim_end();
    let upper = stem.to_ascii_uppercase();
    matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (upper.len() == 4
            && (upper.starts_with("COM") || upper.starts_with("LPT"))
            && upper.as_bytes()[3].is_ascii_digit())
}
