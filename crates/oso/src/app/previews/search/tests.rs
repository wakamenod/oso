//! Tests of the look through a project for its preview annotations (ADR 0360).
//!
//! Must not depend on: the editor.

use std::fs;
use std::path::Path;
use std::time::Duration;

use super::{MAX_FILE, all, these, within};
use crate::saver::tests::Scratch;

const CLASS: &str = "package a\n@Preview annotation class A\n";
const LONG: Duration = Duration::from_secs(300);

/// The files with annotation classes, as paths: their text has another separator on Windows.
fn names<'a>(root: &Path, found: &'a super::Found) -> Vec<&'a Path> {
    (found.files.keys())
        .map(|path| path.strip_prefix(root).unwrap())
        .collect()
}

/// Kotlin files with annotation classes are found, whatever folder they are in. Ignored ones, links,
/// other files, too large ones and those that may hold secrets are not read.
#[test]
fn the_projects_annotation_classes_are_found() {
    let scratch = Scratch::new("preview-search-found");
    let root = scratch.path();
    fs::create_dir_all(root.join("app/build")).unwrap();
    fs::create_dir_all(root.join(".git")).unwrap();
    let write = |name: &str, text: &str| fs::write(root.join(name), text).unwrap();
    write(".gitignore", "build\n");
    write("app/A.kt", CLASS);
    write("app/B.kt", "package a\r\n@A annotation class B\r\n");
    write("app/build/C.kt", CLASS);
    write("app/D.java", CLASS);
    write("app/E.kt", "fun e() {}\n");
    write("app/F.kt", "// annotation class of Preview\n");
    let large = CLASS.to_owned() + &" ".repeat(usize::try_from(MAX_FILE).unwrap());
    write("app/G.kt", &large);
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("app/A.kt"), root.join("app/H.kt")).unwrap();
    let found = all(root, &|| false).unwrap();
    assert_eq!(
        names(root, &found),
        [Path::new("app/A.kt"), Path::new("app/B.kt")]
    );
    assert!(!found.cut);
    assert!(all(root, &|| true).is_none());
}

/// Past the most files, the most parsed or the time, the look ends and says so.
#[test]
fn a_limit_cuts_the_look() {
    let scratch = Scratch::new("preview-search-cut");
    let root = scratch.path();
    for name in ["A.kt", "B.kt", "C.kt"] {
        fs::write(root.join(name), CLASS).unwrap();
    }
    let look = |files, parsed, time| {
        let found = within(root, &|| false, (files, parsed, time)).unwrap();
        (found.files.len(), found.cut)
    };
    assert_eq!(look(3, 3, LONG), (3, false));
    assert_eq!(look(2, 3, LONG), (2, true));
    assert_eq!(look(3, 2, LONG), (2, true));
    assert_eq!(look(3, 3, Duration::ZERO), (0, true));
}

/// A file read again gives what it has now, or that it has none.
#[test]
fn a_file_is_read_again() {
    let scratch = Scratch::new("preview-search-again");
    let path = |name| scratch.path().join(name);
    fs::write(path("A.kt"), CLASS).unwrap();
    fs::write(path("B.kt"), "fun b() {}\n").unwrap();
    let paths = ["A.kt", "B.kt", "Gone.kt"].map(path);
    let found = these(&paths, &|| false);
    let has: Vec<bool> = found.iter().map(|(_, classes)| classes.is_some()).collect();
    assert_eq!(has, [true, false, false]);
}

/// Classes past the most that are kept are left out, and the look says so.
#[test]
fn only_so_many_classes_are_kept() {
    let scratch = Scratch::new("preview-search-kept");
    let root = scratch.path();
    let one = |file: &str, at: usize| format!("@Preview annotation class {file}{at}\n");
    for file in ["A", "B", "C"] {
        let text: String = (0..400).map(|at| one(file, at)).collect();
        fs::write(root.join(format!("{file}.kt")), text).unwrap();
    }
    let found = all(root, &|| false).unwrap();
    assert_eq!((found.files.len(), found.cut), (2, true));
}
