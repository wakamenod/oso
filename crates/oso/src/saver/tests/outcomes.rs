//! The tests of how a save ends: what it reports, what it says, and what that means for
//! an exit under way.
//!
//! Must not depend on: `app`, winit or the GPU.

use super::*;

const SECRET: &str = "S3CRET-TEXT\n";

/// Whether the echo area's line is drawn as an error (ADR 0301).
fn says_an_error(editor: &Editor) -> bool {
    let mut status = oso_core::editor::Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo_error
}

#[test]
fn a_report_says_whether_the_text_is_on_disk() {
    let scratch = Scratch::new("failed");
    let path = scratch.file("notes.txt", b"old\n");
    let written = run(job(&path, "new\n"));
    assert!(!written.failed());
    let job = job(&path, "other\n");
    fs::write(&path, b"another program\n").unwrap();
    assert!(run(job).failed());
}

#[test]
fn a_sync_a_file_system_cannot_do_is_said_and_others_fail_the_save() {
    use std::io::{Error, ErrorKind};
    assert!(unless_unsupported(Ok(())).unwrap().is_none());
    let unsupported = Error::from(ErrorKind::Unsupported);
    assert!(unless_unsupported(Err(unsupported)).unwrap().is_some());
    let invalid = Error::from(ErrorKind::InvalidInput);
    assert!(unless_unsupported(Err(invalid)).unwrap().is_some());
    assert!(unless_unsupported(Err(Error::other("the disk failed"))).is_err());
    assert!(unless_unsupported(Err(Error::from(ErrorKind::StorageFull))).is_err());
    #[cfg(unix)]
    {
        use super::super::sync_is_unsupported;
        #[cfg(target_vendor = "apple")]
        assert!(
            sync_is_unsupported(&Error::from_raw_os_error(45)),
            "ENOTSUP"
        );
        assert!(sync_is_unsupported(&Error::from_raw_os_error(22)), "EINVAL");
        assert!(!sync_is_unsupported(&Error::from_raw_os_error(5)), "EIO");
        assert!(
            !sync_is_unsupported(&Error::from_raw_os_error(28)),
            "ENOSPC"
        );
    }
}

#[test]
fn what_the_disk_did_not_confirm_is_said_as_it_is_and_counts_as_written() {
    let scratch = Scratch::new("unsynced");
    let path = scratch.file("notes.txt", b"old\n");
    let cases = [
        (
            Unsynced::File(std::io::Error::other("no sync here")),
            "could lose it, and any file it replaced: no sync here",
        ),
        (
            Unsynced::Directory(std::io::Error::other("no flush here")),
            "could bring back what was there: no flush here",
        ),
    ];
    for (unsynced, said) in cases {
        let mut editor = visit(&path);
        let job = job_of(&mut editor, "new\n");
        let report = SaveReport {
            buffer: job.buffer,
            path: path.clone(),
            elsewhere: false,
            reindented: 0,
            outcome: Ok(Some(super::super::Written {
                content: job.content,
                stamp: stamp_of(&fs::metadata(&path).unwrap()).unwrap(),
                unsynced: Some(unsynced),
                quarantine_lost: None,
                moved: None,
            })),
        };
        let message = applied(&mut editor, report);
        assert!(message.starts_with("Wrote the file, but"), "{message}");
        assert!(message.contains(said), "{message}");
        assert!(message.ends_with(&path.display().to_string()), "{message}");
        assert!(!editor.current().1.is_modified());
    }
}

#[test]
fn a_quarantine_flag_that_was_lost_is_said_and_the_save_counts() {
    let scratch = Scratch::new("quarantine-lost-said");
    let path = scratch.file("notes.txt", b"old\n");
    let mut editor = visit(&path);
    let job = job_of(&mut editor, SECRET);
    let report = SaveReport {
        buffer: job.buffer,
        path: path.clone(),
        elsewhere: false,
        reindented: 0,
        outcome: Ok(Some(super::super::Written {
            content: job.content,
            stamp: stamp_of(&fs::metadata(&path).unwrap()).unwrap(),
            unsynced: None,
            quarantine_lost: Some(std::io::Error::other("no such right")),
            moved: None,
        })),
    };
    let message = applied(&mut editor, report);
    assert!(says_an_error(&editor), "{message}");
    assert!(message.starts_with("Wrote the file, but"), "{message}");
    assert!(message.contains("quarantine flag"), "{message}");
    assert!(message.contains("no such right"), "{message}");
    assert!(message.ends_with(&path.display().to_string()), "{message}");
    assert!(!message.contains("S3CRET"), "{message}");
    assert!(!editor.current().1.is_modified());
}

#[test]
fn what_a_list_stops_is_said_by_path_with_the_reason_first_and_quotes_no_text() {
    let scratch = Scratch::new("list-messages");
    let path = scratch.file("notes.txt", b"old\n");
    for (error, said) in [
        (
            SaveError::AccessList(std::io::Error::other("no such right")),
            "access list could not be kept",
        ),
        (
            SaveError::ListForbidsReplacing(std::io::Error::other("no such right")),
            "denies someone deleting",
        ),
    ] {
        let mut editor = visit(&path);
        let job = job_of(&mut editor, SECRET);
        let report = SaveReport {
            buffer: job.buffer,
            path: path.clone(),
            elsewhere: false,
            reindented: 0,
            outcome: Err(error),
        };
        let message = applied(&mut editor, report);
        assert!(says_an_error(&editor), "{message}");
        assert!(message.starts_with("Not saved:"), "{message}");
        assert!(message.contains(said), "{message}");
        assert!(message.ends_with(&path.display().to_string()), "{message}");
        assert!(!message.contains("S3CRET"), "{message}");
        assert!(editor.current().1.is_modified());
    }
}

#[test]
fn each_outcome_says_so_by_path_and_quotes_no_text() {
    let scratch = Scratch::new("messages");
    let path = scratch.file("notes.txt", b"old\n");
    let shown = path.display().to_string();

    let mut editor = visit(&path);
    let job = job_of(&mut editor, SECRET);
    assert_eq!(applied(&mut editor, run(job)), format!("Wrote {shown}"));
    assert!(!says_an_error(&editor));
    assert!(!editor.current().1.is_modified());

    let mut editor = visit(&path);
    let job = job_of(&mut editor, "other\n");
    fs::write(&path, b"changed\n").unwrap();
    let message = applied(&mut editor, run(job));
    assert!(
        message.ends_with(&shown) && message.starts_with("Not saved: the file changed on disk"),
        "{message}"
    );
    assert!(editor.current().1.is_modified());

    let mut editor = visit(&path);
    let job = job_of(&mut editor, SECRET);
    let buffer = job.buffer;
    let report = SaveReport::not_started(buffer, path.clone(), std::io::Error::other("no threads"));
    let message = applied(&mut editor, report);
    assert_eq!(message, format!("Not saved: no threads: {shown}"));
    assert!(says_an_error(&editor));
    assert!(editor.current().1.is_modified());
    for message in crate::commands::kept_messages(&editor) {
        assert!(!message.contains(SECRET.trim()), "{message}");
    }
}

#[test]
fn a_path_past_the_cap_leaves_what_happened_in_the_message() {
    let scratch = Scratch::new("long-path");
    let path = scratch.file("notes.txt", b"old\n");
    let mut editor = visit(&path);
    let job = job_of(&mut editor, "new\n");
    let long = PathBuf::from(format!("/{}", "long/".repeat(2000)));
    let error = std::io::Error::other("no threads");
    let report = SaveReport::not_started(job.buffer, long, error);
    let message = applied(&mut editor, report);
    assert!(
        message.starts_with("Not saved: no threads: /long/"),
        "{message}"
    );
    assert!(message.ends_with('…'), "{message}");
}

#[test]
fn a_panic_ends_the_save_with_a_report() {
    let scratch = Scratch::new("panic-report");
    let path = scratch.file("notes.txt", b"old\n");
    let mut editor = visit(&path);
    let job = job_of(&mut editor, "new\n");
    let report = run_with(job, |_| panic!("a bug"));
    assert!(matches!(report.outcome, Err(SaveError::Panicked)));
    apply(&mut editor, report);
    let buffer = editor.current().1;
    assert!(!buffer.is_saving(), "not stuck");
    assert!(buffer.is_modified());
    assert_eq!(fs::read(&path).unwrap(), b"old\n");
}

#[test]
fn a_buffer_with_no_baseline_says_so_and_does_not_call_it_a_change() {
    let scratch = Scratch::new("no-baseline-message");
    let path = scratch.file("notes.txt", b"old\n");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.apply_load(decode_all(b"old\n", TabWidth::default()));
    let mut editor = Editor::with_buffer(buffer);
    let job = job_of(&mut editor, "new\n");
    let report = run(job);
    assert!(
        matches!(report.outcome, Err(SaveError::UnknownLocation)),
        "{report:?}"
    );
    let message = applied(&mut editor, report);
    assert!(!message.contains("changed on disk"), "{message}");
    assert!(message.contains("could not be told"), "{message}");
    assert_eq!(fs::read(&path).unwrap(), b"old\n");
}

#[test]
fn a_save_says_how_many_lines_it_reindented() {
    use oso_core::editor::IndentOnSave;
    let scratch = Scratch::new("reindented-said");
    let said = |name: &str, text: &str| {
        let path = scratch.file(name, b"\n");
        let mut editor = visit(&path);
        editor.set_indent_on_save(IndentOnSave::All);
        let job = job_of(&mut editor, text);
        let message = applied(&mut editor, run(job));
        assert!(!says_an_error(&editor));
        let rest = message.strip_prefix(&format!("Wrote {}", path.display()));
        rest.unwrap().to_owned()
    };
    assert_eq!(
        said("two.rs", "fn f() {\na();\nb();\n}\n"),
        " (2 lines reindented)"
    );
    assert_eq!(
        said("one.rs", "fn f() {\na();\n}\n"),
        " (1 line reindented)"
    );
    assert_eq!(said("none.rs", "fn f() {\n    a();\n}\n"), "");
    // Agents may read `*Messages*`, and the count says something of the text.
    assert_eq!(said("credentials.rs", "fn f() {\na();\n}\n"), "");
}

#[test]
fn a_write_to_a_new_place_says_the_lines_it_reindented() {
    use oso_core::editor::IndentOnSave;
    let scratch = Scratch::new("reindented-elsewhere");
    let path = scratch.file("one.rs", b"\n");
    for (name, end) in [("two.rs", " (1 line reindented)"), ("credentials.rs", "")] {
        let mut editor = visit(&path);
        editor.set_indent_on_save(IndentOnSave::All);
        let id = editor.window().buffer();
        let edit = Replacement {
            range: 0..usize::MAX,
            text: "fn f() {\na();\n}\n",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        let to = scratch.0.join(name);
        editor.start_write(to.clone(), false).unwrap();
        let job = editor.take_save_jobs().pop().unwrap();
        let message = applied(&mut editor, run(job));
        assert_eq!(message, format!("Wrote {}{end}", to.display()));
    }
}
