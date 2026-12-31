//! `E`'s choice of rows, its question and what it says, with the opener a recorder: no test
//! here starts an opener.
//!
//! Must not depend on: winit.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use oso_platform::process::External;

use super::super::Listing;
use super::{Done, Job, MOST, Waited, chosen, question, run, said_of};
use crate::dired::{Options, Row};

fn row(name: &str) -> Row {
    Row {
        name: name.into(),
        enters: false,
        modified: None,
        len: 0,
        face: None,
        name_len: name.len(),
        target_len: None,
    }
}

/// A listing of `/d` with one header line and the rows `names`, those of `marked` marked.
fn listing(names: &[&str], marked: &[&str]) -> Listing {
    Listing {
        directory: PathBuf::from("/d"),
        options: Options::default(),
        generation: 1,
        rows: names.iter().map(|name| row(name)).collect(),
        rows_of: PathBuf::from("/d"),
        header_lines: 1,
        icon_column: None,
        icons: true,
        point: None,
        line: None,
        stamp: None,
        seen: None,
        identity: None,
        real: None,
        whole: true,
        marked: Arc::new(marked.iter().map(OsString::from).collect::<HashSet<_>>()),
        flagged: Arc::default(),
        remarks: Vec::new(),
        listed_after_editing: false,
    }
}

#[test]
fn e_takes_the_marked_rows_or_the_rows_named_with_dot_and_dot_dot_and_at_most_ten() {
    let names = [".", "..", "a.pdf", "b.zip", "c.txt"];
    let plain = listing(&names, &[]);
    assert_eq!(chosen(&plain, &[3]).unwrap(), ["a.pdf"]);
    assert_eq!(chosen(&plain, &[1, 2, 3, 3]).unwrap(), [".", "..", "a.pdf"]);
    assert_eq!(chosen(&plain, &[0]).unwrap_err(), "No file on this line");
    let marked = listing(&names, &["c.txt", "a.pdf"]);
    assert_eq!(chosen(&marked, &[1]).unwrap(), ["a.pdf", "c.txt"]);
    let many: Vec<String> = (0..=MOST).map(|n| format!("{n}.pdf")).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    let all = listing(&many, &many);
    assert_eq!(
        chosen(&all, &[1]).unwrap_err(),
        "E opens at most 10 files at once; 11 are marked"
    );
    let lines: Vec<usize> = (1..=many.len()).collect();
    assert_eq!(
        chosen(&listing(&many, &[]), &lines).unwrap_err(),
        "E opens at most 10 files at once; 11 are chosen"
    );
    let mut listing_other = listing(&names, &[]);
    listing_other.rows_of = PathBuf::from("/elsewhere");
    assert_eq!(
        chosen(&listing_other, &[3]).unwrap_err(),
        "Still listing the directory"
    );
}

/// A new directory of its own under the temporary directory, with `files` in it.
fn scratch(name: &str, files: &[&str]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    for file in files {
        std::fs::write(root.join(file), b"x").unwrap();
    }
    root
}

fn job(directory: &std::path::Path, names: &[&str]) -> Job {
    Job {
        buffer: oso_core::editor::Editor::default().tiled().0.buffer(),
        directory: directory.to_path_buf(),
        identity: None,
        names: names.iter().map(OsString::from).collect(),
        project: None,
    }
}

#[test]
fn a_listed_row_opens_at_once_and_an_unlisted_one_only_after_the_question() {
    let root = scratch("osoopen-ask", &["a.pdf", "b.zip", "notes", "c.command"]);
    let mut opened: Vec<String> = Vec::new();
    let mut recorder = |external: &External| {
        opened.push(external.name().to_owned());
        Err(std::io::Error::other("recorded"))
    };
    // A listed row alone opens with no question.
    let Done::Said(said) = run(job(&root, &["a.pdf"]), None, &mut recorder) else {
        panic!("asked about a listed row");
    };
    assert_eq!(said, "Cannot open a.pdf: recorded");
    // An unlisted one makes it ask, and nothing opens until the answer.
    let Done::Ask { job: asked, judged } = run(
        job(&root, &["a.pdf", "b.zip", "c.command"]),
        None,
        &mut recorder,
    ) else {
        panic!("opened an unlisted row with no question");
    };
    assert_eq!(
        question(&judged),
        "Open b.zip in the system's app? oso does not know .zip as a document, picture, sound \
         or video, and its app may run code from it."
    );
    // `y` opens the listed and the asked rows, and names the refused one.
    let Done::Said(said) = run(asked.clone(), Some(&judged), &mut recorder) else {
        panic!("asked again about the same rows");
    };
    assert_eq!(said, "Opened 0 of 3; Cannot open a.pdf: recorded");
    // A row the question did not name, as it is now, asks again.
    let mut more = asked;
    more.names.push("notes".into());
    let Done::Ask { judged: again, .. } = run(more, Some(&judged), &mut recorder) else {
        panic!("opened a row the question did not name");
    };
    assert_eq!(
        question(&again),
        "Open 2 files of types oso does not know (b.zip, notes)? Their apps may run code from them."
    );
    assert_eq!(opened, ["a.pdf", "a.pdf", "b.zip"]);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_refused_row_is_never_asked_about_and_a_gone_directory_opens_nothing() {
    let root = scratch("osoopen-refused", &["c.command"]);
    let mut recorder = |_: &External| -> std::io::Result<oso_platform::process::Child> {
        panic!("an opener was started")
    };
    let Done::Said(said) = run(job(&root, &["c.command"]), None, &mut recorder) else {
        panic!("asked about a refused row");
    };
    assert_eq!(said, "E does not open a program or launcher: c.command");
    std::fs::remove_dir_all(&root).unwrap();
    let Done::Said(said) = run(job(&root, &["c.command"]), None, &mut recorder) else {
        panic!("asked with the directory gone");
    };
    assert!(said.starts_with("Cannot read the directory: "), "{said}");
}

#[test]
fn what_it_says_names_one_row_or_counts_them_and_names_the_first_failure() {
    let ok = |shown: &str, end: Waited| (shown.to_owned(), Ok(end));
    assert_eq!(said_of(&[ok("a.pdf", Waited::Opened)]), "Opened a.pdf");
    assert_eq!(said_of(&[ok("a.pdf", Waited::Opening)]), "Opening a.pdf");
    assert_eq!(
        said_of(&[ok("a.pdf", Waited::Opened), ok("b.png", Waited::Opened)]),
        "Opened 2 files"
    );
    assert_eq!(
        said_of(&[ok("a.pdf", Waited::Opened), ok("b.png", Waited::Opening)]),
        "Opening 2 files"
    );
    let refused = (
        "setup.command".to_owned(),
        Err("E does not open a program or launcher: setup.command".to_owned()),
    );
    assert_eq!(
        said_of(&[
            ok("a.pdf", Waited::Opened),
            ok("b.png", Waited::Opened),
            refused.clone()
        ]),
        "Opened 2 of 3; E does not open a program or launcher: setup.command"
    );
    assert_eq!(
        said_of(&[refused]),
        "E does not open a program or launcher: setup.command"
    );
    assert_eq!(
        said_of(&[ok("clip.mkv", Waited::Failed("exit status: 1".into()))]),
        "The system's opener failed (exit status: 1) for clip.mkv"
    );
}
