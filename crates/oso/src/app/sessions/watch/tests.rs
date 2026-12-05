//! The tests of what the app makes of sessions' states without a window: the modeline's
//! marks, a time remembered in ms made an instant, and a jump holding `*Spaces*`' spinner.
//!
//! Must not depend on: a window, the worker's thread or the clock's exact value.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{marks, since_ms};
use crate::sessions::list::{Entry, Key};
use crate::sessions::state::{Reason, State};

fn entry(key: u64, state: State, archived: bool) -> Entry {
    Entry {
        key: Key::Hosted(key),
        name: format!("s{key}"),
        space: String::new(),
        space_id: None,
        branch: None,
        state,
        since: Instant::now(),
        recap: String::new(),
        title: String::new(),
        pinned: false,
        archived,
        unasked: false,
        remote: false,
        not_resumed: None,
        stale_screen: false,
        parent: None,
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
    ];
    let shown = marks(&entries, false);
    assert_eq!((shown.needs_input, shown.done, shown.dark), (2, 2, false));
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
