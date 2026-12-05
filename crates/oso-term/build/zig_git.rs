//! Keeps libghostty-vt's own build from reading oso's git (ADR 0120). Given no
//! `-Dversion-string`, ghostty's `build.zig` asks git, from the unpacked source, for the branch,
//! the commit and the tags at HEAD. The source lies under oso's target folder, so git finds
//! oso's repository: a checkout on a tag such as `dist-1` makes ghostty's build panic ("tagged
//! releases must be in vX.Y.Z format matching build.zig"), and any other checkout puts oso's
//! branch and commit into the library's app version. So `zig build` runs with git's ceiling at
//! the source's parent, where git stops looking, and without the variables that would point git
//! at a repository whatever folder it runs in: git finds none, and ghostty takes its versions
//! from the release itself (`LIB_VERSION`, and `build.zig.zon`'s marked `dev`), the same for
//! every checkout. `build.rs` includes this file, and its text is in the built archive's cache key
//! (`KEY_FILES`), as it changes the library; `manifest_tests` tests it.
//!
//! Must not depend on: anything; it gives a command's environment.

use std::ffi::OsString;
use std::path::Path;

/// git's variables that point it at a repository, or across file systems, whatever folder it
/// runs in, as a git hook running cargo sets some: `zig build` does not inherit them.
pub const UNSET: [&str; 8] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
];

/// The environment `zig build` gets for the source at `src` (an absolute path, links
/// resolved): each variable set to its value, or removed if `None`.
///
/// # Panics
///
/// If `src` has no parent, or one with a `:`, which `GIT_CEILING_DIRECTORIES` reads as two.
#[must_use]
pub fn environment(src: &Path) -> Vec<(&'static str, Option<OsString>)> {
    let parent = src.parent().expect("the source has a parent folder");
    assert!(
        !parent.as_os_str().to_string_lossy().contains(':'),
        "{} holds a `:`, which GIT_CEILING_DIRECTORIES cannot take",
        parent.display()
    );
    let mut environment: Vec<(&'static str, Option<OsString>)> =
        UNSET.iter().map(|name| (*name, None)).collect();
    environment.push((
        "GIT_CEILING_DIRECTORIES",
        Some(parent.as_os_str().to_owned()),
    ));
    environment
}
