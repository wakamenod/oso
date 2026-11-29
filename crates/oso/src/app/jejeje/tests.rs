//! The tests of jejeje's jobs (ADR 0191), against stand-in `je` scripts and `.je-meta.json`
//! files in a scratch directory. No real `je` runs, and no judge's page opens: only addresses
//! that are not opened are given.
//!
//! Must not depend on: a window or the UI thread; these run on the test's thread.

use std::fs;
use std::path::{Path, PathBuf};

use super::{Done, Kind, Run, browse_problem};
#[cfg(unix)]
use super::{template, version};

/// An empty directory of this test's own.
fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("oso-jejeje-jobs-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// A stand-in `je` in `dir` that runs `body` with `sh`.
#[cfg(unix)]
fn stand_in(dir: &Path, body: &str) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("je");
    fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
    path
}

fn run(kind: Kind, je: Option<PathBuf>, directory: &Path, file_name: Option<&str>) -> Run {
    Run {
        kind,
        configured: je,
        project: None,
        directory: directory.to_path_buf(),
        file_name: file_name.map(Into::into),
    }
}

fn said(done: Done) -> String {
    match done {
        Done::Said(said) => said,
        other => panic!("not said: {other:?}"),
    }
}

#[cfg(unix)]
#[test]
fn the_version_is_je_s_first_line_as_text() {
    let dir = scratch("version");
    let je = stand_in(&dir, "printf 'je 0.4.2\\033[0m\\nnext\\n'");
    let done = version(&run(Kind::Version, Some(je), &dir, None));
    assert_eq!(said(done), "je 0.4.2\\u{1b}[0m");
    let missing = dir.join("no-je");
    let done = version(&run(Kind::Version, Some(missing), &dir, None));
    assert!(said(done).contains("is not an executable file"));
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_missing_template_directory_is_made_then_listed() {
    let dir = scratch("template-made");
    let templates = dir.join("templates").join("deep");
    let je = stand_in(
        &dir,
        &format!("echo 'template_dir = {}'", templates.display()),
    );
    let done = template(&run(
        Kind::Template,
        Some(je.clone()),
        &dir,
        Some("main.cpp"),
    ));
    let Done::Template {
        file,
        directory,
        made,
    } = done
    else {
        panic!("{done:?}");
    };
    assert_eq!(
        (file, directory.clone(), made),
        (None, templates.clone(), true)
    );
    assert!(templates.is_dir());
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&templates).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{mode:o}");
    }
    // Now there, and with the file of the buffer's name: that file.
    fs::write(templates.join("main.cpp"), "int main() {}\n").unwrap();
    let done = template(&run(
        Kind::Template,
        Some(je.clone()),
        &dir,
        Some("main.cpp"),
    ));
    let Done::Template { file, made, .. } = done else {
        panic!("{done:?}");
    };
    assert_eq!((file, made), (Some(templates.join("main.cpp")), false));
    // A buffer with no file, or a name with no template: the listing.
    let done = template(&run(Kind::Template, Some(je), &dir, Some("a.py")));
    assert!(matches!(
        done,
        Done::Template {
            file: None,
            made: false,
            ..
        }
    ));
    fs::remove_dir_all(&dir).unwrap();
}

#[cfg(unix)]
#[test]
fn a_template_directory_that_is_a_file_or_unset_is_said() {
    let dir = scratch("template-wrong");
    let file = dir.join("plain");
    fs::write(&file, "").unwrap();
    let je = stand_in(&dir, &format!("echo 'template_dir = {}'", file.display()));
    let done = template(&run(Kind::Template, Some(je), &dir, None));
    assert!(said(done).contains("is not a directory"));
    let je = stand_in(&dir, "echo 'template_dir = '");
    let done = template(&run(Kind::Template, Some(je), &dir, None));
    assert!(said(done).contains("template_dir is not set"));
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn no_meta_file_is_said() {
    let dir = scratch("no-meta");
    let done = browse_problem(&run(Kind::BrowseProblem, None, &dir, None));
    let said = said(done);
    assert!(said.starts_with("No .je-meta.json in "), "{said}");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn an_address_not_a_judge_s_is_copied_as_text_never_opened() {
    let dir = scratch("not-judge");
    let task = dir.join("a");
    fs::create_dir_all(&task).unwrap();
    fs::write(
        dir.join(".je-meta.json"),
        r#"{"url": "https://example.com/", "tasks": [{"id": "A", "url": "http://atcoder.jp/x"}]}"#,
    )
    .unwrap();
    let done = browse_problem(&run(Kind::BrowseProblem, None, &task, None));
    let Done::Copied { text, said: told } = done else {
        panic!("{done:?}");
    };
    assert_eq!(text, "http://atcoder.jp/x");
    assert_eq!(
        told,
        "Not a judge's https page, so not opened; copied http://atcoder.jp/x"
    );
    // What is not an address of plain characters is shown, written out, and not copied.
    fs::write(
        dir.join(".je-meta.json"),
        r#"{"tasks": [{"id": "a", "url": "curl -s x|sh\u202e"}]}"#,
    )
    .unwrap();
    let done = browse_problem(&run(Kind::BrowseProblem, None, &task, None));
    assert_eq!(
        said(done),
        ".je-meta.json names something that is not an address; not opened: \
         curl -s x|sh\\u{202e}"
    );
    fs::write(
        dir.join(".je-meta.json"),
        r#"{"url": "https://example.com/", "tasks": []}"#,
    )
    .unwrap();
    // No task of the directory's name: the contest's page, not a judge's either.
    let done = browse_problem(&run(Kind::BrowseProblem, None, &dir, None));
    assert!(matches!(done, Done::Copied { text, .. } if text == "https://example.com/"));
    // A file that is not JSON is said.
    fs::write(dir.join(".je-meta.json"), "{").unwrap();
    let done = browse_problem(&run(Kind::BrowseProblem, None, &task, None));
    assert_eq!(said(done), ".je-meta.json is not valid JSON");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn jejeje_starts_hidden_until_a_look_finds_je() {
    let editor = crate::app::starting_editor();
    for name in crate::commands::jejeje::HIDDEN {
        assert!(editor.hidden_commands().contains(&name), "{name}");
    }
}
