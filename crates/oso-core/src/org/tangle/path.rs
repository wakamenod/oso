//! A `:tangle` path made absolute as Org makes it: `~` and `~/…` under the home directory, a
//! relative path joined to the Org file's directory, then normalized lexically, never through
//! symlinks: repeated slashes collapsed, `.` dropped, `..` taking off the component before it.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! A path Org would make differently from that, or one that names a directory, is refused
//! rather than guessed: `~user`, a leading `//`, a `..` above the root, a NUL byte, and a value
//! ending in `/`, `.` or `..`, and on Windows a name holding a `:`. So is a path Emacs 32 hands to a file handler rather than
//! writing the bytes: a compressed or `.gpg` name, which it compresses or encrypts, and a
//! remote or quoted one (`/host:`, `/-:`, `/:`), which TRAMP or its quoting reads. Names are
//! matched ignoring case, which refuses more than Emacs's handlers match, never less.

use std::path::{Component, Path, PathBuf};

/// Why a path cannot be a target.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PathError {
    /// It names a directory.
    Directory,
    /// Org would read it differently from this normalization.
    Unusual,
}

/// The absolute target for the `:tangle` value `value`, for an Org file in `dir`.
pub(super) fn target(value: &str, dir: &Path, home: &Path) -> Result<PathBuf, PathError> {
    if value.contains('\0') || value.starts_with("//") {
        return Err(PathError::Unusual);
    }
    if value == "~" || value.ends_with('/') {
        return Err(PathError::Directory);
    }
    let last = value.rsplit('/').next().unwrap_or(value);
    if last == "." || last == ".." {
        return Err(PathError::Directory);
    }
    let joined = if value == "~" || value.starts_with("~/") {
        home.join(value.trim_start_matches('~').trim_start_matches('/'))
    } else if value.starts_with('~') {
        // Another user's home.
        return Err(PathError::Unusual);
    } else {
        // An absolute value replaces `dir`, and on Windows keeps its drive, as Emacs gives a
        // rooted name the default directory's drive.
        dir.join(value)
    };
    if cfg!(windows) && joined.components().any(|c| stream(&c)) {
        return Err(PathError::Unusual);
    }
    let path = normalize(&joined).ok_or(PathError::Unusual)?;
    if handled(&path) {
        return Err(PathError::Unusual);
    }
    Ok(path)
}

/// Whether `component` holds a `:`, which on Windows makes a name a drive (`a:`) or an NTFS
/// stream (`a:b`, file `a`'s stream `b`), never a file of that name.
fn stream(component: &Component<'_>) -> bool {
    matches!(component, Component::Normal(name) if name.as_encoded_bytes().contains(&b':'))
}

/// The endings of the names Emacs compresses or encrypts as it writes them.
const HANDLED_ENDINGS: [&str; 16] = [
    ".gpg", ".z", ".gz", ".tgz", ".svgz", ".sifz", ".bz2", ".tbz", ".tbz2", ".xz", ".txz", ".lzma",
    ".lz", ".dz", ".zst", ".tzst",
];

/// Whether Emacs hands `path` to a file handler when it writes it: see the module's notes.
fn handled(path: &Path) -> bool {
    // With the forward slashes Emacs writes on Windows too, where the path has backslashes.
    let text = if cfg!(windows) {
        path.to_string_lossy().replace('\\', "/")
    } else {
        path.to_string_lossy().into_owned()
    };
    if let Some(rest) = text.strip_prefix('/')
        && let Some(colon) = rest.find(':')
    {
        let host = &rest[..colon];
        let remote = host == "-" || (host.chars().count() >= 2 && !host.contains(['/', '|']));
        if host.is_empty() || remote {
            return true;
        }
    }
    // Without a backup's version, as Emacs matches.
    let mut name = text.to_lowercase();
    if name.ends_with('~') {
        name.pop();
        if let Some(at) = name.rfind(".~") {
            name.truncate(at);
        }
    }
    HANDLED_ENDINGS.iter().any(|ending| name.ends_with(ending))
}

/// `path` normalized lexically, or `None` when it is relative or its `..` climbs above the
/// root, which Org keeps as written.
pub(super) fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    let mut depth = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if depth == 0 {
                    return None;
                }
                out.pop();
                depth -= 1;
            }
            Component::Normal(name) => {
                out.push(name);
                depth += 1;
            }
        }
    }
    out.has_root().then_some(out)
}
