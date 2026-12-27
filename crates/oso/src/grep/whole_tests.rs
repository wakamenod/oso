//! Tests of a list's search (ADR 0368), on scratch directories.
//!
//! Must not depend on: `app`, winit or the GPU.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::Duration;

use oso_core::buffer::{Buffer, Replacement};
use oso_core::editor::{Editor, ResultSource};
use oso_core::project::{LineQuery, MAX_LINE, MAX_ROWS};

use super::*;
use crate::grep::tests::{Scratch, leads};

/// A file's stamp as the loader makes it, which this layer does not name.
fn stamp(metadata: &fs::Metadata) -> io::Result<FileStamp> {
    Ok(FileStamp {
        modified: metadata.modified()?,
        len: metadata.len(),
        mode: 0,
        identity: None,
    })
}

/// The page a search of `root` for `input` sends, as its text, if it is not stopped.
fn listed(root: &Path, input: &str, unsaved: Vec<UnsavedText>, stopped: bool) -> Option<String> {
    let with = |search: &mut ResultsSearch| search.unsaved = unsaved;
    listed_with(root, input, stopped, with)
}

/// The page of the lines of `text`, an open file's, that a search for `input` sends.
fn listed_text(text: &str, input: &str, stopped: bool) -> Option<String> {
    // Nothing is there: only the text is read.
    let with = |search: &mut ResultsSearch| {
        search.file = Some(ListedText {
            name: "a.rs".into(),
            text: Rope::from(text),
            source: ResultSource::Unknown,
        });
        search.query = Arc::new(LineQuery::parse(input));
        search.input = Some(input.to_owned());
    };
    listed_with(Path::new("/nowhere"), "needle", stopped, with)
}

fn listed_with(
    root: &Path,
    input: &str,
    stopped: bool,
    with: impl FnOnce(&mut ResultsSearch),
) -> Option<String> {
    let (send, found) = mpsc::channel();
    let send = Mutex::new(send);
    let grep = Grep::new(None, leads, |_| true).with_results(stamp, move |found| {
        send.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(found)
            .is_ok()
    });
    // A list to put it in, made as a person makes one.
    let mut editor = Editor::with_buffer(Buffer::from_text("t", ""));
    editor
        .open_project_search(root.to_path_buf(), "proj", "project-search")
        .unwrap();
    let prompt = editor.prompt().unwrap().buffer();
    let typed = Replacement {
        range: 0..0,
        text: input,
    };
    editor.apply_edits(prompt, &[typed]).unwrap();
    editor.match_completion();
    editor.list_search_results().unwrap();
    let mut search = editor.take_results_searches().pop().unwrap();
    with(&mut search);
    if stopped {
        search.live = Arc::new(AtomicU64::new(search.generation + 1));
    }
    let buffer = search.buffer;
    grep.list(search);
    drop(grep);
    let found = found.recv_timeout(Duration::from_secs(30)).ok()?;
    editor.results_found(found.buffer, found.generation, found.page);
    Some(editor.buffer(buffer).unwrap().text().to_string())
}

/// The text `text` open for the file at `place` with unsaved edits.
fn unsaved(place: PathBuf, text: &str, secret: bool) -> UnsavedText {
    let buffer = Editor::with_buffer(Buffer::from_text("u", ""))
        .window()
        .buffer();
    UnsavedText {
        place,
        buffer,
        revision: 1,
        text: Rope::from(text),
        secret,
    }
}

#[test]
fn a_project_is_searched_for_whole_lines_under_their_files_in_order() {
    let scratch = Scratch::new("whole");
    let long = "x".repeat(2000) + "needle";
    scratch.file("src/b.rs", format!("one\r\n{long}\r\n"));
    scratch.file("src/a.rs", "needle one\nother\nneedle two\n");
    scratch.file(".env", "KEY=needle\n");
    scratch.file("ignored/x.rs", "needle\n");
    scratch.file(".ignore", "ignored/\n");
    let text = listed(&scratch.0, "needle", Vec::new(), false).unwrap();
    assert_eq!(
        text,
        format!(
            "4 lines in 3 files for \"needle\" in proj\n\n\
             .env\n    1  may hold secrets\n\n\
             src/a.rs\n    1  needle one\n    3  needle two\n\n\
             src/b.rs\n    2  {long}"
        )
    );
}

#[test]
fn a_file_open_with_unsaved_edits_is_searched_as_its_buffer_has_it() {
    let scratch = Scratch::new("whole-unsaved");
    scratch.file("a.rs", "needle on disk\n");
    scratch.file("b.rs", "needle here\n");
    scratch.file("empty.rs", "");
    scratch.file("c.rs", "nothing\n");
    let texts = vec![
        unsaved(scratch.0.join("a.rs"), "typed\nneedle typed\n", false),
        unsaved(scratch.0.join("empty.rs"), "needle filled\n", false),
        unsaved(scratch.0.join("c.rs"), "needle KEY\n", true),
        // One with no file is not walked.
        unsaved(scratch.0.join("new.rs"), "needle new\n", false),
    ];
    let text = listed(&scratch.0, "needle", texts, false).unwrap();
    assert_eq!(
        text,
        "4 lines in 4 files for \"needle\" in proj\n\n\
         a.rs\n    2  needle typed\n\n\
         b.rs\n    1  needle here\n\n\
         c.rs\n    1  may hold secrets\n\n\
         empty.rs\n    1  needle filled"
    );
}

#[cfg(unix)]
#[test]
fn a_file_with_unsaved_edits_is_found_through_a_link_to_the_root_and_from_its_real_place() {
    let scratch = Scratch::new("whole-linked");
    scratch.file("real/a.rs", "needle on disk\n");
    let (real, link) = (scratch.0.join("real"), scratch.0.join("link"));
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let real = fs::canonicalize(real).unwrap();
    // The root by either name, and the file by its real place or, with none known, by the root's.
    for (root, place) in [(&link, &real), (&real, &real), (&link, &link)] {
        let texts = vec![unsaved(place.join("a.rs"), "needle typed\n", false)];
        let text = listed(root, "needle", texts, false).unwrap();
        assert!(
            text.ends_with("a.rs\n    1  needle typed"),
            "{root:?} {place:?}: {text}"
        );
    }
}

#[test]
fn a_list_stops_at_its_rows_and_at_its_bytes_and_says_so() {
    let scratch = Scratch::new("whole-rows");
    scratch.file("a.txt", "needle\n".repeat(MAX_ROWS + 5));
    let text = listed(&scratch.0, "needle", Vec::new(), false).unwrap();
    let first = text.lines().next().unwrap();
    assert_eq!(
        first,
        "10000 lines in 1 file for \"needle\" in proj; not everything was searched"
    );
    let scratch = Scratch::new("whole-bytes");
    let line = "needle".to_owned() + &"x".repeat(3994) + "\n";
    scratch.file("a.txt", line.repeat(5000));
    let text = listed(&scratch.0, "needle", Vec::new(), false).unwrap();
    let first = text.lines().next().unwrap();
    // 4,000 bytes a line, of 16 MiB.
    assert_eq!(
        first,
        "4194 lines in 1 file for \"needle\" in proj; not everything was searched"
    );
}

#[test]
fn a_list_whose_search_another_took_the_place_of_sends_nothing() {
    let scratch = Scratch::new("whole-stopped");
    scratch.file("a.txt", "needle\n");
    assert_eq!(listed(&scratch.0, "needle", Vec::new(), true), None);
}

#[test]
fn an_open_files_lines_are_listed_from_its_text_by_their_numbers() {
    let text = "one\n\n  needle\r\nneedle two\n";
    assert_eq!(
        listed_text(text, "needle", false).unwrap(),
        "2 lines in 1 file for \"needle\" in proj\n\n\
         a.rs\n    3    needle\n    4  needle two"
    );
    // Nothing typed, or only what a line must not hold, lists the lines that are not empty.
    let all = listed_text(text, "", false).unwrap();
    assert!(all.starts_with("3 lines in 1 file") && all.contains("    1  one\n"));
    let without = listed_text(text, "!two", false).unwrap();
    assert!(without.starts_with("2 lines in 1 file"), "{without}");
    assert_eq!(listed_text(text, "needle", true), None);
}

#[test]
fn a_list_of_a_files_lines_says_so_where_it_leaves_some_out() {
    let cut = |text: &str, input| {
        let shown = listed_text(text, input, false).unwrap();
        let first = shown.lines().next().unwrap().to_owned();
        (first.ends_with("; not everything was searched"), first)
    };
    let (said, first) = cut(&"x\n".repeat(MAX_ROWS + 5), "");
    assert!(said && first.starts_with("10000 lines"), "{first}");
    assert!(!cut(&"x\n".repeat(MAX_ROWS), "").0);
    // What stops a file's search: a NUL, and a line longer than is read.
    let long = "x".repeat(MAX_LINE + 1);
    for text in ["needle\na\0needle\n", &format!("needle\n{long}\nneedle\n")] {
        let (said, first) = cut(text, "needle");
        assert!(said && first.starts_with("1 line "), "{first}");
    }
}

#[test]
fn a_rope_reads_as_its_text_whatever_the_room_it_is_read_into() {
    let text = "é needle\n".repeat(3000);
    let rope = Rope::from(text.as_str());
    for room in [1, 7, 4096] {
        let mut reader = RopeReader::new(&rope);
        let (mut read, mut into) = (Vec::new(), vec![0; room]);
        loop {
            match reader.read(&mut into).unwrap() {
                0 => break,
                count => read.extend_from_slice(&into[..count]),
            }
        }
        assert!(read == text.as_bytes(), "room {room}");
    }
}

#[test]
fn only_a_file_that_can_be_saved_may_have_its_lines_edited() {
    let broken = |bytes: &[u8], room: usize| {
        let mut bytes = bytes;
        let mut watched = Watched::new(&mut bytes);
        let mut out = vec![0; room];
        while watched.read(&mut out).unwrap() > 0 {}
        watched.broken()
    };
    for room in [1, 2, 3, 64] {
        assert!(!broken("aé漢😀z".as_bytes(), room), "{room}");
        assert!(broken(b"a\xffz", room), "{room}");
        assert!(
            broken("ab漢".as_bytes().split_last().unwrap().1, room),
            "{room}"
        );
        assert!(broken(b"\xe6\xbcz", room), "{room}");
        assert!(broken(b"a\0z", room), "{room}");
    }
}
