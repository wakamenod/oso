//! Scenario tests of a listing's keys through the [`Dispatcher`] (ADR 0134): the keymap a
//! listing has, the prompts its commands read and what they ask of the host.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::PathBuf;

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, Listing, ListingOrder, ListingRequest, ListingShown};
use oso_core::load::decode_all;
use oso_core::syntax::Highlights;
use oso_core::window::ViewSize;

use super::Dispatcher;
use super::motion_tests::send;

const TEXT: &str = "  ~/d/:\n  drwx  .\n  drwx  ..\n  -rw-  a.md\n  -rw-  b.md\n";

/// A dispatcher and an editor showing a listing of `/tmp/d` with four rows, point on `a.md`.
fn listed() -> (Dispatcher, Editor, BufferId) {
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(10, 40));
    let id = editor.add_listing(PathBuf::from("/tmp/d"));
    editor.show(id);
    let shown = ListingShown {
        record: Listing {
            directory: PathBuf::from("/tmp/d"),
            header_lines: 1,
            name_column: 8,
            rows: 4,
            details: true,
            order: ListingOrder::Name,
            note: String::new(),
            switches: String::new(),
            marked: 0,
            flagged: 0,
        },
        highlights: Highlights::new(TEXT.len()),
        resolved: Some(vec![PathBuf::from("/tmp/d")]),
        line: 3,
        lines: Vec::new(),
    };
    editor.set_listing_text(id, decode_all(TEXT.as_bytes(), Default::default()), shown);
    (Dispatcher::new(), editor, id)
}

fn cursor(editor: &Editor) -> usize {
    editor.window().selections.primary().cursor
}

#[test]
fn m_del_reads_one_mark_and_ret_means_every_mark() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "M-DEL");
    let prompt = editor.prompt().expect("M-DEL reads a mark");
    assert_eq!(prompt.label(), "Remove marks (RET means all):");
    send(&mut d, &mut editor, "RET");
    assert!(editor.prompt().is_none());
    send(&mut d, &mut editor, "M-DEL *");
    assert!(editor.prompt().is_none(), "one character ends it");
    send(&mut d, &mut editor, "* ? D");
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::UnmarkAll {
                buffer: id,
                mark: None
            },
            ListingRequest::UnmarkAll {
                buffer: id,
                mark: Some('*')
            },
            ListingRequest::UnmarkAll {
                buffer: id,
                mark: Some('D')
            },
        ]
    );
}

#[test]
fn d_flags_and_moves_down_and_x_asks_to_delete_the_flagged() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "d");
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap());
    send(&mut d, &mut editor, "x");
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::Flag {
                buffer: id,
                lines: vec![3]
            },
            ListingRequest::DeleteFlagged { buffer: id },
        ]
    );
}

#[test]
fn percent_m_reads_a_regexp_and_c_u_unmarks() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "% m");
    let prompt = editor.prompt().expect("% m reads a regexp");
    assert_eq!(prompt.label(), "Mark files (regexp):");
    send(&mut d, &mut editor, "\\ . m d $ RET");
    send(&mut d, &mut editor, "C-u * % a RET");
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::MarkRegexp {
                buffer: id,
                pattern: r"\.md$".to_owned(),
                lines: None,
                on: true
            },
            ListingRequest::MarkRegexp {
                buffer: id,
                pattern: "a".to_owned(),
                lines: None,
                on: false
            },
        ]
    );
}

#[test]
fn c_n_and_down_go_by_rows_to_the_names() {
    let (mut d, mut editor, _) = listed();
    send(&mut d, &mut editor, "C-n");
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap());
    send(&mut d, &mut editor, "<up>");
    assert_eq!(cursor(&editor), TEXT.find("a.md").unwrap());
}

#[test]
fn w_asks_to_show_the_row_in_the_browser() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "W");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Browse {
            buffer: id,
            line: 3
        }]
    );
}

#[test]
fn e_asks_to_open_the_row_in_the_system_s_app_and_a_count_takes_more() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "E");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::OpenExternally {
            buffer: id,
            lines: vec![3]
        }]
    );
    send(&mut d, &mut editor, "2");
    send(&mut d, &mut editor, "E");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::OpenExternally {
            buffer: id,
            lines: vec![3, 4]
        }]
    );
}

#[test]
fn c_o_asks_to_show_the_row_in_another_window() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "C-o");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::Display {
            buffer: id,
            line: 3
        }]
    );
}

/// `C-x C-q` asks to edit the names; while they are edited, letters type into a name, a detail
/// is read-only, `m` is no mark, `C-n` goes to the next name and `C-c C-k` asks to give them
/// back.
#[test]
fn c_x_c_q_edits_names_and_letters_type_into_them_only() {
    let (mut d, mut editor, id) = listed();
    send(&mut d, &mut editor, "C-x C-q");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::EditNames { buffer: id }]
    );
    // What the host does once asked: `a.md` and `b.md` may change.
    let fields = [
        oso_core::editor::NameField {
            line: 3,
            len: 4,
            target: None,
        },
        oso_core::editor::NameField {
            line: 4,
            len: 4,
            target: None,
        },
    ];
    assert!(editor.edit_listing_names(id, &fields));
    send(&mut d, &mut editor, "m");
    let text = editor.buffer(id).unwrap().text().to_string();
    assert!(text.contains("  -rw-  ma.md\n"), "{text}");
    assert!(editor.take_listing_requests().is_empty(), "no mark");
    send(&mut d, &mut editor, "C-a x");
    assert_eq!(
        editor.buffer(id).unwrap().text().to_string(),
        text,
        "a detail"
    );
    let said = crate::commands::kept_messages(&editor).pop();
    assert_eq!(said.as_deref(), Some("Text is read-only"));
    send(&mut d, &mut editor, "C-n");
    assert_eq!(cursor(&editor), TEXT.find("b.md").unwrap() + 1);
    assert_eq!(
        editor.listing_names_edited(id),
        vec![oso_core::editor::EditedName {
            line: 3,
            name: Some("ma.md".to_owned()),
            target: None,
        }]
    );
    // A name changed: `C-x C-q` asks, as Emacs's `wdired-exit`; `y` renames, `n` gives back.
    send(&mut d, &mut editor, "C-x C-q");
    assert!(editor.take_listing_requests().is_empty());
    let prompt = editor.prompt().expect("C-x C-q asks");
    assert!(prompt.label().starts_with("Buffer "), "{}", prompt.label());
    assert!(prompt.label().contains("modified; save changes?"));
    send(&mut d, &mut editor, "y");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::RenameNames { buffer: id }]
    );
    send(&mut d, &mut editor, "C-x C-q n");
    assert_eq!(
        editor.take_listing_requests(),
        [ListingRequest::AbortNames { buffer: id }]
    );
    send(&mut d, &mut editor, "C-c C-c C-x C-s C-c C-k");
    assert_eq!(
        editor.take_listing_requests(),
        [
            ListingRequest::RenameNames { buffer: id },
            ListingRequest::RenameNames { buffer: id },
            ListingRequest::AbortNames { buffer: id },
        ]
    );
}

/// Digits typed in a listing while a list is on its way are a prefix argument: the prompt the
/// host would open then opens nothing, so it never reads them as one, and the prefix stays the
/// person's. Once it is done with, the prompt opens and digits go in as text (ADR 0191).
#[test]
fn a_late_prompt_opens_nothing_over_digits_a_listing_read_as_a_prefix() {
    use crate::commands::jejeje::{CONTEST_COMMAND, CONTESTS_LIST};
    use oso_core::complete::Candidate;
    let (mut d, mut editor, _) = listed();
    let rows = [Candidate::new("ABC 430  [abc430]", "", "")];
    editor.set_listed(CONTESTS_LIST, rows.into_iter().collect());
    // Typed after `atcoder RET`, before `je contests` answered.
    send(&mut d, &mut editor, "4 3");
    assert!(d.keys_in_progress());
    let _ = d.run_from_host(&mut editor, CONTEST_COMMAND);
    assert!(
        editor.prompt().is_none(),
        "no prompt over a prefix argument"
    );
    assert!(d.keys_in_progress(), "the prefix stays the person's");
    send(&mut d, &mut editor, "C-g");
    let _ = d.run_from_host(&mut editor, CONTEST_COMMAND);
    assert!(editor.prompt().is_some());
    send(&mut d, &mut editor, "4 3 0 a");
    let prompt = editor.prompt().expect("still open").buffer();
    let typed = editor.buffer(prompt).unwrap().text().to_string();
    assert_eq!(typed, "430a");
}
