//! `build.rs`'s environment for `zig build` (`build/zig_git.rs`, ADR 0120): libghostty-vt's
//! build reads git for its version, and must never find oso's repository, which holds the
//! unpacked source under its target folder. A checkout on a tag such as `dist-1` made it panic.
//!
//! Must not depend on: anything but `build.rs` and its `zig_git`.

use std::ffi::OsString;
use std::path::Path;

use super::zig_git::{UNSET, environment};

#[test]
fn git_stops_at_the_source_s_parent_and_points_at_no_repository() {
    let src = Path::new("/w/oso/target/release/build/oso-term-1/out/src/libghostty-vt-1.0.1");
    let environment = environment(src);
    assert_eq!(
        environment.last(),
        Some(&(
            "GIT_CEILING_DIRECTORIES",
            Some(OsString::from(
                "/w/oso/target/release/build/oso-term-1/out/src"
            ))
        ))
    );
    for name in [
        "GIT_DIR",
        "GIT_WORK_TREE",
        "GIT_COMMON_DIR",
        "GIT_INDEX_FILE",
    ] {
        assert!(UNSET.contains(&name), "{name}");
        assert!(environment.contains(&(name, None)), "{name} is removed");
    }
    assert_eq!(environment.len(), UNSET.len() + 1);
}

#[test]
#[should_panic(expected = "GIT_CEILING_DIRECTORIES cannot take")]
fn a_parent_with_a_colon_is_refused() {
    let _ = environment(Path::new("/w/a:b/libghostty-vt-1.0.1"));
}

#[test]
fn the_build_script_gives_zig_build_that_environment() {
    let build = include_str!("../../../../build.rs");
    let zig_build = build
        .split("fn zig_build(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn ").next())
        .expect("build.rs has zig_build");
    assert!(zig_build.contains("zig_git::environment(&real)"));
    assert!(zig_build.contains("command.env_remove(name)"));
    assert!(zig_build.contains("command.env(name, value)"));
}

/// A change to the environment changes the library, so the archive cached for the old one must
/// not be taken (`build/archive_cache.rs`).
#[test]
fn the_archive_s_key_reads_this_module() {
    let build = include_str!("../../../../build.rs");
    let files = build
        .split("const KEY_FILES: ")
        .nth(1)
        .and_then(|rest| rest.split("];").next())
        .expect("build.rs has KEY_FILES");
    assert!(files.contains("\"build/zig_git.rs\""), "{files}");
    let key = build
        .split("fn cache_key(")
        .nth(1)
        .and_then(|rest| rest.split("\nfn ").next())
        .expect("build.rs has cache_key");
    assert!(key.contains("for name in KEY_FILES"));
}
