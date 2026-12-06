//! Tests that Org's check before an edit at a fold here does what Org 9.8 does: every case of
//! `corpus.txt`, which `corpus.el` printed from `emacs -Q --batch` for synthetic documents.
//!
//! Must not depend on: `command` or `keymap`.

use super::*;
use crate::buffer::Buffer;
use crate::org::state_folds;
use crate::rope::Rope;
use crate::selection::SelectionSet;

const CORPUS: &str = include_str!("corpus.txt");

const KINDS: [OrgEdit; 3] = [OrgEdit::Insert, OrgEdit::Delete, OrgEdit::DeleteBackward];

/// An Org buffer of `text` with `folds`, the cursor at `at`.
fn editor(text: &str, folds: &[std::ops::Range<usize>], at: usize) -> Editor {
    let mut buffer = Buffer::from_text("edits.org", text);
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.current().0.buffer();
    editor.refold(id, 0..text.len(), |_| false, folds, ELLIPSIS);
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor
}

/// What hides, as the corpus prints it: runs of hidden text, `START-END`, or `-`.
fn runs(editor: &Editor) -> String {
    let display = editor.current().1.display();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for fold in display.folds_in(0..display.len()) {
        match runs.last_mut() {
            Some(last) if fold.range.start <= last.1 => last.1 = last.1.max(fold.range.end),
            _ => runs.push((fold.range.start, fold.range.end)),
        }
    }
    if runs.is_empty() {
        return "-".to_owned();
    }
    runs.iter()
        .map(|(start, end)| format!("{start}-{end}"))
        .collect::<Vec<_>>()
        .join(" ")
}

/// Every case of the corpus: whether the edit goes on, and what hides after the check.
#[test]
fn the_check_before_an_edit_does_what_org_did_for_every_case_of_the_corpus() {
    let mut doc: Option<(String, Outline)> = None;
    let mut folds = Vec::new();
    let (mut cases, mut wrong) = (0, Vec::new());
    for line in CORPUS.lines().filter(|line| !line.starts_with(';')) {
        let (word, rest) = line.split_once(' ').unwrap_or((line, ""));
        if word == "doc" {
            let text = rest.replace("\\n", "\n");
            let outline = Outline::new(&Rope::from(text.as_str()));
            doc = Some((text, outline));
            continue;
        }
        let (text, outline) = doc.as_ref().expect("a doc line first");
        if word == "state" {
            let (name, runs_then) = rest.split_once(' ').expect("a state's name and runs");
            folds = state_folds(&Rope::from(text.as_str()), outline, name);
            assert_eq!(runs(&editor(text, &folds, 0)), runs_then, "state {name}");
            continue;
        }
        let at: usize = word.parse().expect("an offset");
        for (kind, want) in KINDS.into_iter().zip(rest.split('|')) {
            let mut editor = editor(text, &folds, at);
            let checked = editor.org_check_edit(kind);
            let got = format!(
                "{} {}",
                if checked.is_ok() { "+" } else { "!" },
                runs(&editor)
            );
            cases += 1;
            if got != want {
                wrong.push(format!("{text:?} at {at} {kind:?}: want {want}, got {got}"));
            }
        }
    }
    assert!(cases > 6000, "only {cases} cases");
    assert!(
        wrong.is_empty(),
        "{} of {cases} cases differ:\n{}",
        wrong.len(),
        wrong
            .iter()
            .take(20)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}

/// What Org says: that it shows the fold and goes on, or Org's error; and nothing where no
/// fold is.
#[test]
fn it_says_what_org_says_and_nothing_where_no_fold_is() {
    let text = "* A\nbody\n* B\n";
    let mut shown = editor(text, std::slice::from_ref(&(3..8)), 3);
    assert_eq!(shown.org_check_edit(OrgEdit::Insert), Ok(()));
    assert_eq!(
        shown.echo_text(),
        "Unfolding invisible region around point before editing"
    );
    let mut refused = editor(text, std::slice::from_ref(&(3..8)), 3);
    assert_eq!(
        refused.org_check_edit(OrgEdit::Delete),
        Err("Edit in invisible region aborted, repeat to confirm with text visible".into())
    );
    let mut open = editor(text, &[], 3);
    assert_eq!(open.org_check_edit(OrgEdit::Delete), Ok(()));
}

/// The character before a cursor is read whole: past a fold whose last character takes
/// three bytes, `DEL` is refused and the fold shows.
#[test]
fn the_character_before_the_cursor_is_read_whole() {
    let text = "* A\n本文\n* B\n";
    let end = text.find("\n* B").unwrap();
    let mut editor = editor(text, std::slice::from_ref(&(3..end)), end);
    assert!(editor.org_check_edit(OrgEdit::DeleteBackward).is_err());
    assert_eq!(runs(&editor), "-");
}
