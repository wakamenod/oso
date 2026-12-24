//! The tests of finding and running `je` (ADR 0191), against stand-in scripts in a scratch
//! directory: no real `je` runs.
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use super::run;
use super::{find_named, first_line, template_dir};
#[cfg(unix)]
use crate::app::jejeje::stream::tests::PATIENCE;

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-jejeje-je-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stand-in `je` in `dir` that runs `body` with `sh`.
#[cfg(unix)]
fn stand_in(dir: &Path, body: &str) -> oso_platform::process::Executable {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("je");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    oso_platform::process::Executable::absolute(path).unwrap()
}

#[test]
fn a_configured_je_must_be_an_executable_file() {
    let dir = scratch("configured");
    let missing = dir.join("je");
    let refused = find_named("je", Some(&missing), None).unwrap_err();
    assert!(refused.contains("is not an executable file"), "{refused}");
    #[cfg(unix)]
    {
        let found = stand_in(&dir, "exit 0");
        assert_eq!(find_named("je", Some(&missing), None), Ok(found));
    }
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn je_on_path_leaves_out_the_project() {
    // `sh` is on every Unix PATH, and nowhere outside `/`.
    assert!(find_named("sh", None, None).is_ok());
    assert!(find_named("sh", None, Some(Path::new("/tmp"))).is_ok());
    let refused = find_named("sh", None, Some(Path::new("/"))).unwrap_err();
    assert!(
        refused.contains("leaving out the current directory and the project"),
        "{refused}"
    );
    assert!(find_named("oso-no-such-je", None, None).is_err());
}

#[cfg(unix)]
#[test]
fn a_run_gives_what_je_wrote_with_no_colour_asked() {
    let dir = scratch("run");
    let je = stand_in(&dir, "echo \"je 0.4.2 NO_COLOR=$NO_COLOR $1\"");
    let ran = run(&je, &["-V"], None, PATIENCE).unwrap();
    assert_eq!(ran, "je 0.4.2 NO_COLOR=1 -V\n");
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_failed_slow_or_long_run_is_said() {
    let dir = scratch("fails");
    let je = stand_in(&dir, "echo 'no config\u{1b}[31m' >&2; exit 3");
    let failed = run(&je, &[], None, PATIENCE).unwrap_err();
    assert_eq!(failed, "je failed (exit status 3): no config\\u{1b}[31m");
    let je = stand_in(&dir, "sleep 5");
    let slow = run(&je, &[], None, Duration::from_millis(200)).unwrap_err();
    assert_eq!(slow, "je took more than 0.2 s and was stopped");
    // More than 1 MiB is refused, as je writes no such answer.
    let je = stand_in(&dir, "head -c 1100000 /dev/zero | tr '\\0' a");
    let long = run(&je, &[], None, PATIENCE).unwrap_err();
    assert_eq!(long, "je wrote more than 1 MiB");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_first_line_is_shown_as_text() {
    assert_eq!(first_line("je 0.4.2\nmore\n"), "je 0.4.2");
    assert_eq!(first_line("\n\n  je 1.0  \n"), "je 1.0");
    assert_eq!(
        first_line("je \u{1b}[31m1.0\u{202e}x\u{200b}"),
        "je \\u{1b}[31m1.0\\u{202e}x\\u{200b}"
    );
    assert_eq!(first_line(""), "");
    let long = "v".repeat(500);
    assert_eq!(first_line(&long).chars().count(), 201);
}

#[test]
fn the_template_directory_is_read_from_its_line() {
    let home = if cfg!(windows) {
        "C:/Users/p"
    } else {
        "/home/p"
    };
    let at = |path: &str| PathBuf::from(format!("{home}{path}"));
    let home = Some(Path::new(home));
    assert_eq!(
        template_dir(&format!("template_dir = {}/t\n", at("").display()), home),
        Ok(at("/t"))
    );
    assert_eq!(
        template_dir(&format!("{}/t\n", at("").display()), home),
        Ok(at("/t"))
    );
    assert_eq!(template_dir("template_dir = ~/t\n", home), Ok(at("/t")));
    for (said, why) in [
        ("", "template_dir is not set"),
        ("template_dir = \n", "template_dir is not set"),
        ("template_dir = t\n", "not an absolute path"),
        ("template_dir = /a\u{7}b\n", "a character oso does not open"),
        (
            "template_dir = /a\u{202e}b\n",
            "a character oso does not open",
        ),
    ] {
        let refused = template_dir(said, home).unwrap_err();
        assert!(refused.contains(why), "{said:?}: {refused}");
    }
}
