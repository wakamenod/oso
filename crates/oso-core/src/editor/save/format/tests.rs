//! The tests of a save that waits for its formatting (ADR 0343): which saves wait, the order of
//! the server's edits, the reindent, the cleanup and the final newline, and their one undo step.
//!
//! Must not depend on: threads or the file system; a test answers for the server, and runs the
//! cleanup's scan itself.

use std::ops::Range;

use crate::buffer::{Acted, Baseline, BufferId, Mode, Start, Starts};
use crate::editor::trim_tests::{edit, put_cursor, save, stamp, text, visiting};
use crate::editor::{
    BufferEdit, Editor, FormattedSave, IndentOnSave, SaveRefused, ServerRequest,
    TRIM_ON_THE_UI_THREAD, TrimOnSave,
};

const WENT: FormattedSave = FormattedSave {
    unapplied: None,
    refused: None,
};

/// An editor visiting `content` in a file named `name`, whose saves format Rust.
fn formatting(name: &str, content: &str) -> (Editor, BufferId) {
    let mut editor = visiting(name, content);
    editor.set_format_on_save(vec![Mode::Rust]);
    put_cursor(&mut editor, 0);
    let id = editor.window().buffer();
    // Judged by its name for secrets, as when it is read from the disk.
    let place = std::path::PathBuf::from("/nowhere").join(name);
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.judge_secret(Some(std::slice::from_ref(&place)));
    buffer.set_baseline(Baseline {
        location: place,
        file: Some(stamp()),
    });
    (editor, id)
}

/// The server's `edits` of `id` as it is now.
fn answer(editor: &Editor, id: BufferId, edits: &[(Range<usize>, &str)]) -> Option<BufferEdit> {
    Some(BufferEdit {
        buffer: id,
        revision: editor.buffer(id).unwrap().revision(),
        edits: (edits.iter())
            .map(|(range, text)| (range.clone(), (*text).to_owned()))
            .collect(),
    })
}

/// The texts of the jobs queued.
fn jobs(editor: &mut Editor) -> Vec<String> {
    (editor.take_save_jobs().iter())
        .map(|job| job.text.to_string())
        .collect()
}

#[test]
fn a_save_waits_then_formats_cleans_and_ends_the_file_as_one_undo_step() {
    let (mut editor, id) = formatting("lib.rs", "fn f(){}");
    edit(&mut editor, 0..0, "  \n");
    assert_eq!(save(&mut editor), Ok(false));
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::FormatForSave(id)]
    );
    assert!(jobs(&mut editor).is_empty(), "nothing is written yet");
    assert_eq!(save(&mut editor), Err(SaveRefused::AlreadySaving));

    let edits = answer(&editor, id, &[(9..9, " ")]);
    assert_eq!(editor.save_formatted(id, edits), Some(WENT));
    assert_eq!(text(&editor), "\nfn f() {}\n");
    assert_eq!(jobs(&mut editor), ["\nfn f() {}\n"]);
    assert!(
        editor.buffer(id).unwrap().is_saving(),
        "until it is written"
    );
    // One step, and the edit before it another.
    editor.undo().unwrap();
    assert_eq!(text(&editor), "  \nfn f(){}");
    editor.undo().unwrap();
    assert_eq!(text(&editor), "fn f(){}");
    assert_eq!(editor.save_formatted(id, None), None, "only once");
}

#[test]
fn a_cleanup_on_a_thread_joins_the_formattings_step() {
    let (mut editor, id) = formatting("lib.rs", "");
    let typed = "x; \n".repeat(TRIM_ON_THE_UI_THREAD / 4 + 1);
    edit(&mut editor, 0..0, &typed);
    save(&mut editor).unwrap();
    let edits = answer(&editor, id, &[(0..1, "yy")]);
    assert_eq!(editor.save_formatted(id, edits), Some(WENT));
    assert!(jobs(&mut editor).is_empty(), "the scan comes first");
    assert_eq!(save(&mut editor), Err(SaveRefused::AlreadySaving));
    let job = editor.take_trim_jobs().pop().unwrap();
    assert_eq!(editor.trim_reported(job.run()).unwrap().refused, None);
    let saved = jobs(&mut editor);
    assert!(saved[0].starts_with("yy;\nx;\n"));
    editor.undo().unwrap();
    assert_eq!(text(&editor), typed);
}

#[test]
fn only_a_save_the_server_did_not_format_reindents() {
    for (formats, expected) in [
        (true, "fn f() {\n  a();\n}\n"),
        (false, "fn f() {\n    a();\n}\n"),
    ] {
        let (mut editor, id) = formatting("lib.rs", "fn f() {\n a();\n}\n");
        editor.set_indent_on_save(IndentOnSave::All);
        edit(&mut editor, 16..16, " ");
        save(&mut editor).unwrap();
        let edits = answer(&editor, id, &[(9..9, " ")]).filter(|_| formats);
        editor.save_formatted(id, edits).unwrap();
        assert_eq!(text(&editor), expected, "{formats}");
    }
    // Already formatted counts as formatted.
    let (mut editor, id) = formatting("lib.rs", "fn f() {\n a();\n}\n");
    editor.set_indent_on_save(IndentOnSave::All);
    edit(&mut editor, 0..0, "\n");
    save(&mut editor).unwrap();
    let edits = answer(&editor, id, &[]);
    assert_eq!(editor.save_formatted(id, edits), Some(WENT));
    assert_eq!(jobs(&mut editor), ["\nfn f() {\n a();\n}\n"]);
}

#[test]
fn an_edit_meanwhile_is_written_with_the_text_unformatted() {
    let (mut editor, id) = formatting("lib.rs", "a\n");
    edit(&mut editor, 0..0, "b");
    save(&mut editor).unwrap();
    let edits = answer(&editor, id, &[(0..1, "formatted")]);
    edit(&mut editor, 0..0, "c");
    let went = editor.save_formatted(id, edits).unwrap();
    assert!(went.unapplied.is_some() && went.refused.is_none());
    assert_eq!(jobs(&mut editor), ["cba\n"]);
}

#[test]
fn a_save_that_does_not_format_waits_for_nothing() {
    // A mode not listed, and a buffer that may hold secrets.
    for (name, listed) in [
        ("notes.txt", Mode::Rust),
        (".env", Mode::for_path(".env".as_ref())),
    ] {
        let (mut editor, _) = formatting(name, "a\n");
        editor.set_format_on_save(vec![listed]);
        assert_eq!(editor.current().1.is_secret(), name == ".env");
        edit(&mut editor, 0..0, "b");
        save(&mut editor).unwrap();
        assert!(editor.take_server_requests().is_empty(), "{name}");
        assert_eq!(jobs(&mut editor), ["ba\n"], "{name}");
    }
    // A review's reject, and the agent's save.
    let (mut editor, id) = formatting("lib.rs", "a\n");
    edit(&mut editor, 0..0, "b");
    editor.start_save_of(id).unwrap();
    assert!(editor.take_server_requests().is_empty());
    assert_eq!(jobs(&mut editor), ["ba\n"]);
    let (mut editor, _) = formatting("lib.rs", "a\n");
    edit(&mut editor, 0..0, "b");
    editor.for_agent(save).unwrap();
    assert!(editor.take_server_requests().is_empty());
    assert_eq!(jobs(&mut editor), ["ba\n"]);
}

#[test]
fn an_agents_mark_makes_the_persons_save_of_an_unmodified_buffer_format() {
    let (mut editor, id) = formatting("lib.rs", "a\n");
    edit(&mut editor, 0..0, "b");
    editor.for_agent(save).unwrap();
    let content = editor.take_save_jobs()[0].content;
    editor.save_finished(id, content, stamp());
    // With nothing waiting, an unmodified buffer's save formats nothing.
    save(&mut editor).unwrap();
    assert!(editor.take_server_requests().is_empty());
    editor.take_save_jobs();
    editor.save_unneeded(id);

    let format = Starts::of(Start::Format);
    let buffer = editor.buffer_mut(id).unwrap();
    buffer.carry_waits(Starts::NONE, format);
    save(&mut editor).unwrap();
    assert_eq!(
        editor.take_server_requests(),
        [ServerRequest::FormatForSave(id)]
    );
    let edits = answer(&editor, id, &[(0..1, "B")]);
    assert_eq!(editor.save_formatted(id, edits), Some(WENT));
    let job = editor.take_save_jobs().pop().unwrap();
    assert!(!job.only_if_gone);
    assert_eq!(job.text.to_string(), "Ba\n");
    editor.starts_on_save(id, Starts::NONE, Acted::Person);
    assert!(editor.buffer(id).unwrap().save_waits().is_empty());
}

#[test]
fn a_save_over_a_changed_file_keeps_the_persons_agreement_through_the_wait() {
    let (mut editor, id) = formatting("lib.rs", "a\n");
    editor.set_trim_whitespace(TrimOnSave::Off);
    edit(&mut editor, 0..0, "b");
    editor.file_changed_on_disk(id);
    editor.may_save_over(id, stamp());
    assert_eq!(save(&mut editor), Err(SaveRefused::ChangedOnDisk));
    assert!(editor.take_server_requests().is_empty(), "asked first");
    editor.start_save_over().unwrap();
    assert_eq!(editor.save_formatted(id, None), Some(WENT));
    assert_eq!(jobs(&mut editor), ["ba\n"]);
}
