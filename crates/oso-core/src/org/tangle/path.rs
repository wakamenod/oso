//! A `:tangle` path made absolute as Org makes it: `~` and `~/…` under the home directory, a
//! relative path joined to the Org file's directory, then normalized lexically, never through
//! symlinks: repeated slashes collapsed, `.` dropped, `..` taking off the component before it.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! A path Org would make differently from that, or one that names a directory, is refused
//! rather than guessed: `~user`, a leading `//`, a `..` above the root, a NUL byte, and a value
//! ending in `/`, `.` or `..`.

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
    } else if value.starts_with('/') {
        PathBuf::from(value)
    } else {
        dir.join(value)
    };
    normalize(&joined).ok_or(PathError::Unusual)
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
