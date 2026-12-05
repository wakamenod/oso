//! The check that keeps the agent channel's saves off the files the person keeps.
//!
//! Must not depend on: the editor; these make files and ask the check.

use std::fs;

use super::is_file;
use crate::saver::tests::Scratch;

#[test]
fn the_file_itself_and_its_part_not_there_yet_are_matched_and_others_are_not() {
    let scratch = Scratch::new("kept-file");
    let browser = scratch.path().join("browser");
    fs::create_dir(&browser).unwrap();
    let list = browser.join("show-sites");
    fs::write(&list, b"").unwrap();
    assert!(is_file(&list, &list).unwrap());
    let part = browser.join("show-sites.part");
    assert!(is_file(&part, &part).unwrap(), "a file not there yet");
    // Other letters on a disk that ignores case.
    assert!(is_file(&browser.join("Show-Sites"), &list).unwrap());
    assert!(is_file(&browser.join("\u{17f}how-sites"), &list).unwrap());
    assert!(!is_file(&browser.join("agent-sites"), &list).unwrap());
    let beside = scratch.file("show-sites", b"");
    assert!(!is_file(&beside, &list).unwrap(), "the same name elsewhere");
}

#[cfg(unix)]
#[test]
fn a_link_to_the_file_or_to_its_directory_under_another_name_is_matched() {
    let scratch = Scratch::new("kept-links");
    let browser = scratch.path().join("browser");
    fs::create_dir(&browser).unwrap();
    let list = browser.join("show-sites");
    fs::write(&list, b"").unwrap();
    let to_file = scratch.path().join("hosts.txt");
    std::os::unix::fs::symlink(&list, &to_file).unwrap();
    assert!(is_file(&to_file, &list).unwrap());
    let to_dir = scratch.path().join("b");
    std::os::unix::fs::symlink(&browser, &to_dir).unwrap();
    assert!(is_file(&to_dir.join("show-sites"), &list).unwrap());
    assert!(
        is_file(
            &to_dir.join("show-sites.part"),
            &browser.join("show-sites.part")
        )
        .unwrap()
    );
    let hard = scratch.path().join("copy.txt");
    fs::hard_link(&list, &hard).unwrap();
    assert!(is_file(&hard, &list).unwrap());
}
