//! Tests of the items chosen before showing first (ADR 0295): the score by recency and
//! frequency, one history per mode, the bounds, what is recorded, and what the host hands over.
//!
//! Must not depend on: the host or its threads; these drive the editor alone.

use super::super::super::super::Editor;
use super::{
    COMPLETION_HISTORY_LENGTH, COMPLETION_HISTORY_MODES, CompletionChosen, CompletionHistories,
    scores_of,
};
use crate::buffer::{Buffer, Mode, Replacement};
use crate::editor::{CompletionPopupAnswer, CompletionPopupItem};
use crate::frame::FrameSize;
use crate::selection::SelectionSet;

fn editing(path: &str, text: &str) -> Editor {
    let mut buffer = Buffer::from_text(path, text);
    buffer.set_mode(Mode::for_path(std::path::Path::new(path)));
    let mut editor = Editor::with_buffer(buffer);
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.current_mut().0.selections = SelectionSet::new(text.len());
    editor
}

fn item(label: &str) -> CompletionPopupItem {
    CompletionPopupItem {
        label: label.into(),
        annotation: "".into(),
        filter: None,
        text: label.into(),
        stops: Box::default(),
        choices: Box::default(),
        kind: Default::default(),
        as_is: true,
        own: false,
        range: None,
        extra: Vec::new(),
    }
}

fn open(editor: &mut Editor, labels: &[&str]) {
    let at = editor.ask_at();
    let answer = CompletionPopupAnswer {
        serial: 1,
        incomplete: false,
        invoked: false,
        at,
        revision: at.revision,
        items: labels.iter().map(|label| item(label)).collect(),
    };
    editor.open_completion_popup(answer).unwrap();
}

/// The popup's rows, as they show.
fn rows(editor: &Editor) -> Vec<String> {
    let popup = editor.completion_popup().expect("a popup");
    popup.rows().map(|(_, row)| row.text().to_owned()).collect()
}

/// Opens the popup over `labels` after `x.`, and inserts the row at `place`.
fn choose(editor: &mut Editor, labels: &[&str], place: isize) {
    open(editor, labels);
    editor.completion_popup_move(place);
    editor.completion_popup_insert().unwrap();
    // On a new line, `x.` again, the cursor after it.
    let id = editor.window().buffer();
    let end = editor.current().1.text().to_string().len();
    let typed = Replacement {
        range: end..end,
        text: "\nx.",
    };
    editor.apply_edits(id, &[typed]).unwrap();
    editor.current_mut().0.selections = SelectionSet::new(end + 3);
}

fn labels(labels: &[&str]) -> Vec<Box<str>> {
    labels.iter().map(|label| (*label).into()).collect()
}

#[test]
fn the_newest_comes_first_then_repeats_count_more_and_fade_with_age() {
    let scores = scores_of(&labels(&["a", "b", "c", "b", "b"]));
    assert_eq!(scores["a"], i64::MIN, "the newest is always first");
    // `b` at 1, less 10 for each of its repeats at 3 and 4.
    assert_eq!(scores["b"], 1 - 10 - 10);
    assert_eq!(scores["c"], 2);
    // A repeat 99 places back counts round(10 * e^-0.99) = 4.
    let mut old = labels(&["z", "a"]);
    old.extend(std::iter::repeat_n("q".into(), 97));
    old.push("a".into());
    let scores = scores_of(&old);
    assert_eq!(scores["a"], 1 - 4);
}

#[test]
fn an_item_chosen_before_shows_first_in_the_next_popup_of_its_mode() {
    let mut editor = editing("a.rs", "x.");
    choose(&mut editor, &["len", "abcdef", "new"], 2);
    assert_eq!(
        editor.take_completion_chosen(),
        [CompletionChosen {
            mode: "Rust".into(),
            label: "new".into(),
        }]
    );
    assert!(editor.take_completion_chosen().is_empty(), "taken once");
    open(&mut editor, &["len", "abcdef", "new"]);
    assert_eq!(rows(&editor), ["new", "len", "abcdef"]);
}

#[test]
fn a_popup_closed_with_nothing_inserted_records_nothing() {
    let mut editor = editing("a.rs", "x.");
    open(&mut editor, &["len", "new"]);
    editor.completion_popup_move(1);
    editor.close_completion_popup();
    assert!(editor.take_completion_chosen().is_empty());
    open(&mut editor, &["len", "new"]);
    assert_eq!(rows(&editor), ["len", "new"]);
}

#[test]
fn each_mode_has_its_own_history() {
    let mut editor = editing("a.rb", "x.");
    choose(&mut editor, &["len", "new"], 1);
    let mut rust = editing("a.rs", "x.");
    rust.set_completion_history(vec![("Ruby".into(), labels(&["new"]))]);
    open(&mut rust, &["len", "new"]);
    assert_eq!(
        rows(&rust),
        ["len", "new"],
        "Ruby's choice does not lead in Rust"
    );
    open(&mut editor, &["len", "new"]);
    assert_eq!(rows(&editor), ["new", "len"]);
}

#[test]
fn a_mode_keeps_its_last_choices_and_the_modes_chosen_in_least_recently_go() {
    let mut history = CompletionHistories::default();
    for n in 0..=COMPLETION_HISTORY_LENGTH {
        history.record("Rust", &format!("item{n}"));
    }
    let scores = history.scores("Rust").unwrap();
    assert_eq!(scores.len(), COMPLETION_HISTORY_LENGTH);
    assert!(!scores.contains_key("item0"), "the oldest went");
    for n in 0..=COMPLETION_HISTORY_MODES {
        history.record(&format!("Mode{n}"), "x");
    }
    assert!(history.scores("Rust").is_none(), "chosen in least recently");
    assert!(
        history
            .scores(&format!("Mode{COMPLETION_HISTORY_MODES}"))
            .is_some()
    );
}

#[test]
fn a_label_or_mode_that_may_not_be_kept_is_not_recorded_nor_set() {
    let mut history = CompletionHistories::default();
    history.record("Rust", &"x".repeat(129));
    history.record("Rust", "a\tb");
    history.record("Rust", "");
    history.record(&"M".repeat(33), "x");
    assert!(history.chosen.is_empty());
    let mut editor = editing("a.rs", "x.");
    editor.set_completion_history(vec![
        ("Rust".into(), labels(&["new", "bad\nlabel", "len"])),
        ("Rust".into(), labels(&["again"])),
        ("Bad\u{7}".into(), labels(&["x"])),
    ]);
    open(&mut editor, &["again", "len", "x", "new"]);
    assert_eq!(rows(&editor), ["new", "len", "again", "x"]);
}

#[test]
fn choices_not_taken_yet_stay_when_the_host_sets_the_histories() {
    let mut editor = editing("a.rs", "x.");
    choose(&mut editor, &["len", "new"], 1);
    editor.set_completion_history(vec![("Rust".into(), labels(&["len"]))]);
    assert_eq!(editor.take_completion_chosen().len(), 1);
    open(&mut editor, &["new", "len"]);
    assert_eq!(rows(&editor), ["len", "new"], "the host's histories hold");
}
