//! The project's files in the list over a session's composer: their place after the names, what one
//! chosen puts in, and what is never shown or taken.
//!
//! Must not depend on: the host; what the walk finds is handed in.

use std::path::Path;

use super::super::ReferenceRow;
use super::{FilePut, ReferenceFiles};
use crate::buffer::{Buffer, BufferId, Mode, Replacement};
use crate::editor::{Editor, Preview, WalkEnd};
use crate::minibuffer::PromptError;
use crate::secret::Verdict;
use crate::window::DockSlot;

/// As a host might: a secret by its name goes as its path, as any file does for a session that reads no
/// `@PATH`, and a name with a line break not at all.
fn put(
    files: &ReferenceFiles,
    path: &str,
    withheld: bool,
    before: Option<char>,
) -> Option<FilePut> {
    let secret =
        withheld || !files.mentions || Buffer::name_may_hold_secrets(&files.root.join(path));
    let gap = if before.is_some_and(|c| !c.is_whitespace()) {
        " "
    } else {
        ""
    };
    let sign = if secret { "" } else { "@" };
    (!path.contains('\n')).then(|| FilePut {
        text: format!("{gap}{sign}{path} "),
        attaches: !secret,
    })
}

/// A composer that holds `text`, with the list open at its end and `found` walked.
fn listing(text: &str, typed: bool, found: &[&str]) -> (Editor, BufferId) {
    let mut buffer = Buffer::from_text("*compose: x*", text);
    buffer.set_mode(Mode::Composer);
    let mut editor = Editor::default();
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.current_mut().0.selections.move_primary(text.len());
    let rows = ["cursor", "region", "diagnostics"].map(|name| ReferenceRow {
        name,
        said: String::new(),
        text: format!("text of {name}"),
        colours: vec![],
        refused: false,
    });
    let files = ReferenceFiles {
        root: "/work".into(),
        directory: "/work".into(),
        mentions: true,
        put,
    };
    editor
        .open_reference_list(rows.into(), typed, Some(files))
        .unwrap();
    let walk = editor.take_walk_request().unwrap();
    assert_eq!(
        (walk.root.as_path(), walk.links),
        (Path::new("/work"), false)
    );
    let paths = found.iter().map(|&path| path.into()).collect();
    editor.files_walked(walk.generation, paths, Some(WalkEnd { cut: false }));
    (editor, id)
}

fn type_in(editor: &mut Editor, text: &str) {
    let prompt = editor.prompt().unwrap().buffer();
    let at = editor.buffer(prompt).unwrap().text().len();
    editor
        .apply_edits(
            prompt,
            &[Replacement {
                range: at..at,
                text,
            }],
        )
        .unwrap();
    editor.match_completion();
}

fn shown(editor: &Editor) -> Vec<String> {
    let candidates = editor.prompt().unwrap().candidates().unwrap();
    candidates
        .shown(20)
        .map(|(_, row)| row.text().to_owned())
        .collect()
}

fn draft(editor: &Editor, id: BufferId) -> String {
    editor.buffer(id).unwrap().text().to_string()
}

#[test]
fn the_names_stay_first_however_short_a_file_is() {
    let (mut editor, _) = listing("@", true, &["src/region.rs", "a", "cursor", "region"]);
    let names = ["cursor", "cursor", "region", "region", "diagnostics"];
    assert_eq!(
        shown(&editor),
        [&names[..], &["a", "src/region.rs"]].concat()
    );
    // The first of two alike is the name.
    assert!(editor.selected_reference_file().is_none());
    type_in(&mut editor, "region");
    assert_eq!(shown(&editor)[0], "region");
    assert!(editor.selected_reference_file().is_none());
}

#[test]
fn a_file_drawn_goes_in_for_the_sign_in_one_step_and_is_no_chosen_name() {
    for (text, typed, whole) in [
        ("see @", true, "see @src/a.rs "),
        ("これを＠", true, "これを @src/a.rs "),
        ("see ", false, "see @src/a.rs "),
        ("", false, "@src/a.rs "),
    ] {
        let (mut editor, id) = listing(text, typed, &["src/a.rs"]);
        type_in(&mut editor, "a.rs");
        editor.submit_prompt().unwrap();
        assert!(editor.lists_references(), "never drawn");
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        assert_eq!(draft(&editor, id), whole);
        assert_eq!(editor.window().selections.primary().cursor, whole.len());
        assert!(!editor.is_chosen(id, &(0..whole.len())));
        assert_eq!(editor.chosen_files(id), [Path::new("/work/src/a.rs")]);
        editor.undo().unwrap();
        assert_eq!(draft(&editor, id), text, "one step");
        assert!(editor.chosen_files(id).is_empty());
    }
}

#[test]
fn a_file_that_may_hold_secrets_goes_as_its_path_and_is_not_shown() {
    let (mut editor, id) = listing("see @", true, &[".env"]);
    type_in(&mut editor, ".env");
    assert_eq!(editor.preview(), Some(Preview::Withheld));
    assert!(
        editor.take_preview_request().is_none(),
        "nothing of it is read"
    );
    editor.note_references_drawn();
    editor.submit_prompt().unwrap();
    assert_eq!(draft(&editor, id), "see .env ");
}

/// Its name says nothing, but an open buffer of it was given a secret, which the disk may hold too.
#[test]
fn a_file_whose_open_buffer_holds_a_secret_goes_as_its_path_and_is_not_shown() {
    for secret in [false, true] {
        let (mut editor, id) = listing("see @", true, &["src/a.rs", "src/b.rs"]);
        let mut open = Buffer::visiting("/work/src/a.rs".into());
        open.judge_secret(Some(&["/work/src/a.rs".into()]));
        assert_eq!(open.verdict(), Verdict::Ordinary);
        if secret {
            open.treat_as_secret();
        }
        editor.add_buffer(open);
        type_in(&mut editor, "a.rs");
        assert_eq!(editor.preview() == Some(Preview::Withheld), secret);
        assert!(editor.take_preview_request().is_none());
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        let put = if secret {
            "see src/a.rs "
        } else {
            "see @src/a.rs "
        };
        assert_eq!(draft(&editor, id), put);
        assert_eq!(editor.chosen_files(id).len(), usize::from(!secret));
    }
}

#[test]
fn a_file_not_offered_is_faint_and_never_taken() {
    let (mut editor, id) = listing("@", true, &["a\nb"]);
    while editor.selected_reference_file().is_none() {
        editor.move_completion(1).unwrap();
    }
    assert_eq!(editor.reference_refused(3), Some(true));
    editor.note_references_drawn();
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
    assert_eq!(draft(&editor, id), "@");
}

/// Nothing matches yet, but a file may: the list is not left for that.
#[test]
fn a_list_still_being_filled_may_match() {
    let mut editor = Editor::default();
    let files = ReferenceFiles {
        root: "/work".into(),
        directory: "/work".into(),
        mentions: true,
        put,
    };
    editor
        .open_reference_list(vec![], true, Some(files))
        .unwrap();
    type_in(&mut editor, "a b");
    assert_eq!(editor.typed_reference(), Some(("a b".into(), true)));
    let walk = editor.take_walk_request().unwrap();
    editor.files_walked(walk.generation, vec![], Some(WalkEnd { cut: false }));
    assert_eq!(editor.typed_reference(), Some(("a b".into(), false)));
}

/// The host says as it draws a frame whether the session reads an `@PATH`: a list opened before the
/// composer's first goes by it too, and one over another session's composer does not.
#[test]
fn a_list_opened_before_the_host_said_what_the_session_reads_goes_by_it() {
    for (its_own, put_in) in [(true, "@src/a.rs "), (false, "src/a.rs ")] {
        let mut editor = Editor::with_buffer(Buffer::from_text("*claude: x*", ""));
        let host = editor.window().buffer();
        let other = editor.add_buffer(Buffer::from_text("*claude: y*", ""));
        let mut buffer = Buffer::from_text("*compose: x*", "");
        buffer.set_mode(Mode::Composer);
        let id = editor.add_buffer(buffer);
        editor.set_dock(host, DockSlot::Composer, Some(id));
        editor.select_window(editor.dock_window(host, DockSlot::Composer).unwrap());
        let files = ReferenceFiles {
            root: "/work".into(),
            directory: "/work".into(),
            mentions: editor.reads_mentions(host),
            put,
        };
        assert!(!files.mentions, "nothing said yet");
        editor
            .open_reference_list(vec![], false, Some(files))
            .unwrap();
        let walk = editor.take_walk_request().unwrap().generation;
        editor.files_walked(walk, vec!["src/a.rs".into()], Some(WalkEnd { cut: false }));
        editor.set_reads_mentions(if its_own { host } else { other }, true);
        editor.note_references_drawn();
        editor.submit_prompt().unwrap();
        assert_eq!(draft(&editor, id), put_in);
    }
}

/// A composer that holds `see @`, with `walker` typed in its list, whose files are being found: the
/// composer and the walk.
fn finding() -> (Editor, BufferId, u64) {
    let mut buffer = Buffer::from_text("*compose: x*", "see @");
    buffer.set_mode(Mode::Composer);
    let mut editor = Editor::default();
    let id = editor.add_buffer(buffer);
    editor.show(id);
    editor.current_mut().0.selections.move_primary(5);
    let files = ReferenceFiles {
        root: "/work".into(),
        directory: "/work".into(),
        mentions: true,
        put,
    };
    editor
        .open_reference_list(vec![], true, Some(files))
        .unwrap();
    let walk = editor.take_walk_request().unwrap().generation;
    type_in(&mut editor, "walker");
    editor.note_references_drawn();
    (editor, id, walk)
}

fn said(editor: &Editor) -> Option<&str> {
    editor.prompt().unwrap().message()
}

/// Left there, `@walker` would stay as text, with the file not attached and nothing said.
#[test]
fn an_answer_before_the_files_are_found_says_so_and_takes_the_row_once_drawn() {
    let (mut editor, id, walk) = finding();
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
    assert!(editor.lists_references());
    assert_eq!(draft(&editor, id), "see @");
    // A frame, and files that do not match, change nothing.
    editor.note_references_drawn();
    editor.files_walked(walk, vec!["src/a.rs".into()], None);
    editor.note_references_drawn();
    assert_eq!(said(&editor), Some("Still finding files"));

    editor.files_walked(walk, vec!["src/walker.txt".into()], None);
    editor.submit_prompt().unwrap();
    assert!(editor.lists_references(), "never drawn");
    editor.note_references_drawn();
    assert_eq!(said(&editor), None, "beside a row that can be taken");
    editor.submit_prompt().unwrap();
    assert_eq!(draft(&editor, id), "see @src/walker.txt ");
}

#[test]
fn an_answer_with_no_match_leaves_the_list_once_all_files_were_found() {
    let (mut editor, id, walk) = finding();
    assert_eq!(editor.submit_prompt(), Err(PromptError::Invalid));
    editor.files_walked(walk, vec!["src/a.rs".into()], Some(WalkEnd { cut: false }));
    editor.note_references_drawn();
    assert_eq!(said(&editor), None, "nothing is being found");
    editor.submit_prompt().unwrap();
    assert!(editor.prompt().is_none());
    assert_eq!(draft(&editor, id), "see @walker");
}

/// `M-RET` asks for what is typed as it is, whatever may be found.
#[test]
fn what_is_typed_is_given_as_it_is_while_files_are_found() {
    let (mut editor, id, _) = finding();
    editor.submit_typed().unwrap();
    assert!(editor.prompt().is_none());
    assert_eq!(draft(&editor, id), "see @walker");
}
