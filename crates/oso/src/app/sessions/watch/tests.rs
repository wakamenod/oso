//! The tests of what the app makes of sessions' states without a window: the modeline's
//! marks, a time remembered in ms made an instant, a jump holding `*Spaces*`' spinner, and
//! where its point and mark go as it is set again, or held while a region shows.
//!
//! Must not depend on: a window, the worker's thread or the clock's exact value.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::view::{Rooms, put_rows};
use super::{Known, Watch, marks, since_ms};
use crate::sessions::list::{Entry, Key};
use crate::sessions::state::{Reason, STARTUP_QUESTION, State};

pub(super) fn entry(key: u64, state: State, archived: bool) -> Entry {
    Entry {
        key: Key::Hosted(key),
        name: format!("s{key}"),
        space: String::new(),
        space_id: None,
        no_space: false,
        branch: None,
        state,
        since: Instant::now(),
        recap: String::new(),
        title: String::new(),
        pinned: false,
        archived,
        remote: false,
        not_resumed: None,
        stale_screen: false,
        doing: None,
        parent: None,
        report: None,
        dir: None,
        repo: None,
    }
}

#[test]
fn the_marks_count_what_waits_on_the_person_archived_ones_aside() {
    let entries = [
        entry(1, State::NeedsInput(Reason::Permission), false),
        entry(2, State::NeedsInput(Reason::Question), false),
        entry(3, State::NeedsInput(Reason::Plan), true),
        entry(4, State::Done, false),
        entry(5, State::ReadyForReview, false),
        entry(6, State::Working, false),
        entry(7, State::Failed, false),
        entry(8, State::Done, true),
        // Its process runs: the end of its turn waits for a look, as one done.
        entry(9, State::TurnFailed, false),
    ];
    let shown = marks(&entries, false);
    assert_eq!((shown.done, shown.dark), (3, false));
    assert_eq!(super::count(&entries, State::needs_input), 2);
    assert!(marks(&entries, true).dark);
    assert_eq!(marks(&[], false), Default::default());
}

#[test]
fn a_change_remembered_in_ms_is_as_far_back_as_it_was() {
    let now = Instant::now();
    let ms = |back: Duration| {
        let at = SystemTime::now() - back;
        u64::try_from(at.duration_since(UNIX_EPOCH).unwrap().as_millis()).unwrap()
    };
    let since = since_ms(ms(Duration::from_secs(90)), now);
    let back = now.duration_since(since);
    assert!(
        back >= Duration::from_secs(89) && back <= Duration::from_secs(91),
        "{back:?}"
    );
    // One in the future, as a clock set back gives, is now.
    assert_eq!(since_ms(u64::MAX, now), now);
}

#[test]
fn a_space_left_from_the_side_window_keeps_the_tree_windows_buffer() {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::FrameSize;
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 120,
    });
    let file = editor.window().buffer();
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 32);
    editor.select_window(side);
    assert_eq!(super::requests::tree_buffer(&mut editor), file);
    assert_ne!(editor.window().id(), side, "the tree's window is selected");
}

/// `M-j` in `*Spaces*` while a session works: its matches, then its labels, stay where they
/// are as the spinner's frames come, as avy's do in Emacs, and a label goes where it showed.
#[test]
fn a_jump_holds_the_spinner_so_its_matches_and_labels_stay_put() {
    use crate::dispatch::Dispatcher;
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::{Editor, JumpCells};
    use oso_core::frame::FrameSize;
    use oso_core::key::KeySequence;
    use oso_core::window::Screen;

    use super::view::jump_holds_sessions;

    // Each frame turns the spinner and an age, which here gains a digit, as `9s` to `10s`.
    let frames = ["⠋ a 9s zq\n⠋ b zq\n", "⠙ a 10s zq\n⠙ b zq\n"];
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 120,
    });
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    editor.set_internal_text(list, frames[0]);
    let side = editor.show_side_window(list, 32);
    editor.select_window(side);
    let mut d = Dispatcher::new();
    let mut send = |editor: &mut Editor, keys: &str| {
        let keys: KeySequence = keys.parse().unwrap();
        d.handle_keys(editor, keys.0);
    };
    // The app's clock: the spinner's next frame, unless a jump holds it.
    let tick = |editor: &mut Editor, frame: &str| {
        if !jump_holds_sessions(editor) {
            editor.set_internal_text(list, frame);
        }
        editor.follow_text();
    };
    let cells = |editor: &Editor| {
        let (mut screen, mut cells) = (Screen::default(), JumpCells::default());
        editor.screen_of(side, &mut screen);
        editor.jump_cells(side, &screen, &mut cells);
        (cells.matches, cells.labels)
    };

    send(&mut editor, "M-j z q");
    let reading = cells(&editor);
    assert_eq!(reading.0.len(), 2, "both matches show");
    tick(&mut editor, frames[1]);
    assert_eq!(
        cells(&editor),
        reading,
        "the matches stay while the string is read"
    );
    send(&mut editor, "RET");
    let labels = cells(&editor);
    assert_eq!(labels.1.len(), 2, "both labels show");
    tick(&mut editor, frames[1]);
    assert_eq!(cells(&editor), labels, "the labels stay");
    assert!(editor.jump().is_some(), "the jump goes on");
    // Nearest first: `a` labels the match on the cursor's row.
    send(&mut editor, "a");
    assert!(editor.jump().is_none());
    assert_eq!(editor.window().selections.primary().cursor, "⠋ a 9s ".len());
    // Once it ended, the next frame comes.
    tick(&mut editor, frames[1]);
    assert_eq!(editor.buffer(list).unwrap().text().to_string(), frames[1]);
}

/// `*Spaces*` with `text`, its lines `lines`, in the side window, selected, point on the row
/// below its title.
fn spaces_shown(
    text: &str,
    lines: &[crate::sessions::list::Line],
) -> (
    oso_core::editor::Editor,
    oso_core::buffer::BufferId,
    oso_core::window::WindowId,
) {
    use oso_core::buffer::{Buffer, Mode};
    use oso_core::editor::Editor;
    use oso_core::frame::FrameSize;
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a"));
    editor.set_frame_size(FrameSize {
        rows: 24,
        columns: 120,
    });
    let list = editor.add_internal_buffer("*Spaces*", Mode::Sessions);
    let side = editor.show_side_window(list, 32);
    let rendered = crate::sessions::list::Rendered {
        text: text.to_owned(),
        lines: lines.to_vec(),
        ..Default::default()
    };
    let scroll = editor.window_by_id(side).unwrap().scroll();
    put_rows(
        &mut editor,
        (side, list),
        &[],
        (&rendered, &Rooms::default()),
        scroll,
    );
    editor.select_window(side);
    (editor, list, side)
}

/// The list rendered again: the row of session 2 above session 1's, a spinner frame on.
fn spaces_again(
    editor: &mut oso_core::editor::Editor,
    (side, list): (oso_core::window::WindowId, oso_core::buffer::BufferId),
    was: &[crate::sessions::list::Line],
) {
    use crate::sessions::list::{Line, Rendered};
    let rendered = Rendered {
        text: "Spaces\n⠙ two\n⠙ one\n".to_owned(),
        lines: vec![
            Line::Blank,
            Line::Session(Key::Hosted(2)),
            Line::Session(Key::Hosted(1)),
        ],
        ..Default::default()
    };
    let scroll = editor.window_by_id(side).unwrap().scroll();
    put_rows(
        editor,
        (side, list),
        was,
        (&rendered, &Rooms::default()),
        scroll,
    );
}

/// A region in `*Spaces*` holds its text, which a spinner's frame or a state would set again,
/// until `M-w` copies it; then the list is set again with point and the mark on their rows.
#[test]
fn a_region_in_spaces_holds_the_list_until_m_w_copies_it() {
    use crate::sessions::list::Line;
    use oso_core::key::KeySequence;
    let lines = [
        Line::Blank,
        Line::Session(Key::Hosted(1)),
        Line::Session(Key::Hosted(2)),
    ];
    let (mut editor, list, side) = spaces_shown("Spaces\n⠋ one\n⠋ two\n", &lines);
    let mut dispatcher = crate::dispatch::Dispatcher::new();
    let mut send = |editor: &mut oso_core::editor::Editor, keys: &str| {
        dispatcher.handle_keys(editor, keys.parse::<KeySequence>().unwrap().0);
    };
    send(&mut editor, "C-SPC C-n C-e");
    let region = editor.window().selections.primary().range();
    assert_eq!(region, 7..22, "from one's row to the end of two's");
    // What the app asks before it renders the list again: it waits.
    assert!(super::view::region_shown(&editor, side, list));
    send(&mut editor, "M-w");
    let newest = editor
        .kill_ring()
        .get(0)
        .map(oso_core::kill::KillEntry::joined);
    assert_eq!(newest.as_deref(), Some("⠋ one\n⠋ two"));
    assert!(!super::view::region_shown(&editor, side, list));
    // The region ended: the list is set again, point and the mark kept on their rows.
    spaces_again(&mut editor, (side, list), &lines);
    let at = *editor.window().selections.primary();
    assert_eq!(
        editor.current().1.text().to_string(),
        "Spaces\n⠙ two\n⠙ one\n"
    );
    assert_eq!(
        (at.cursor, at.mark),
        (7, Some(15)),
        "on two's row, the mark on one's"
    );
}

/// A region left in `*Spaces*` while another window is selected does not hold the list, which
/// may show a state that asks for the person: it keeps to its rows, and still shows.
#[test]
fn a_region_left_in_spaces_keeps_to_its_rows_as_the_list_changes() {
    use crate::sessions::list::Line;
    use oso_core::key::KeySequence;
    let lines = [
        Line::Blank,
        Line::Session(Key::Hosted(1)),
        Line::Session(Key::Hosted(2)),
    ];
    let (mut editor, list, side) = spaces_shown("Spaces\n⠋ one\n⠋ two\n", &lines);
    let mut dispatcher = crate::dispatch::Dispatcher::new();
    dispatcher.handle_keys(
        &mut editor,
        "C-SPC C-n C-x o".parse::<KeySequence>().unwrap().0,
    );
    assert_ne!(editor.window().id(), side);
    assert!(!super::view::region_shown(&editor, side, list));
    spaces_again(&mut editor, (side, list), &lines);
    let window = editor.window_by_id(side).unwrap();
    let at = *window.selections.primary();
    assert_eq!((at.cursor, at.mark), (7, Some(15)));
    assert!(window.selections.mark_active().is_active());
}

/// The mark whose row goes, as its session is archived, goes too: the region does not come to
/// hold the row that took its line.
#[test]
fn a_mark_whose_row_went_goes() {
    use crate::sessions::list::{Line, Rendered};
    use oso_core::key::KeySequence;
    let one = Line::Session(Key::Hosted(1));
    let lines = [Line::Blank, one.clone(), Line::Session(Key::Hosted(2))];
    let (mut editor, list, side) = spaces_shown("Spaces\n⠋ one\n⠋ two\n", &lines);
    let mut dispatcher = crate::dispatch::Dispatcher::new();
    dispatcher.handle_keys(
        &mut editor,
        "C-SPC C-n C-x o".parse::<KeySequence>().unwrap().0,
    );
    let rendered = Rendered {
        text: "Spaces\n⠋ three\n⠋ two\n".to_owned(),
        lines: vec![Line::Blank, Line::Session(Key::Hosted(3)), lines[2].clone()],
        ..Default::default()
    };
    let scroll = editor.window_by_id(side).unwrap().scroll();
    put_rows(
        &mut editor,
        (side, list),
        &lines,
        (&rendered, &Rooms::default()),
        scroll,
    );
    let window = editor.window_by_id(side).unwrap();
    let at = *window.selections.primary();
    assert_eq!(
        (at.cursor, at.mark),
        (17, None),
        "point on two's row, no mark on three's"
    );
    assert!(!window.selections.mark_active().is_active());
}

/// An agent's `question`: a start's fixed text, or a recognised dialog's own recap, and only
/// while the session needs input; never the title a recap falls back to.
#[test]
fn a_question_is_a_dialogs_own_recap_or_a_starts_fixed_text() {
    let mut watch = Watch::default();
    let mut know = |key, state, recap: &str, asked| {
        let known = Known {
            state,
            since: Instant::now(),
            recap: recap.to_owned(),
            asked,
        };
        watch.known.insert(key, known);
    };
    know(
        1,
        State::NeedsInput(Reason::Permission),
        "Do you want to proceed?",
        true,
    );
    know(
        2,
        State::NeedsInput(Reason::Dialog),
        "✳ Fix the parser",
        false,
    );
    know(
        3,
        State::NeedsInput(Reason::Startup),
        "✳ Claude Code",
        false,
    );
    know(4, State::Working, "Do you want to proceed?", true);
    know(5, State::NeedsInput(Reason::Dialog), "", true);
    assert_eq!(
        watch.question(1).as_deref(),
        Some("Do you want to proceed?")
    );
    assert_eq!(watch.question(2), None, "the title is no question");
    assert_eq!(watch.question(3).as_deref(), Some(STARTUP_QUESTION));
    assert_eq!(watch.question(4), None, "only while it needs input");
    assert_eq!(watch.question(5), None);
    assert_eq!(watch.question(6), None, "not known");
    assert!(!STARTUP_QUESTION.contains('\n'));
    assert!(STARTUP_QUESTION.chars().count() <= crate::sessions::recap::MAX_CHARS);
}
