//! A question's answer input taking the composer's place over a draft, and giving it back, in an
//! editor's windows (ADR 0182, "Questions"; its "Open" on the draft's window).
//!
//! Must not depend on: the app; the tests lay out an editor's windows.

use oso_core::buffer::{BufferId, Mode, Replacement};
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::window::DockSlot;

use super::super::choose::{MAX_OWN, fits, own_refused};
use super::{PARKED, give, keep, shown, take};
use crate::app::sessions::hosting::native::composer::new_docked_composer;
use crate::app::sessions::withheld_draft;
use crate::sessions::native::request::questions::History;

struct Setup {
    editor: Editor,
    transcript: BufferId,
    line: BufferId,
    composer: BufferId,
    answer: BufferId,
    place: Option<super::Place>,
}

/// A transcript with a line and a composer, and an answer input parked under the line.
fn setup() -> Setup {
    let mut editor = Editor::default();
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 60,
    });
    let transcript = editor.add_native_session_buffer("*claude: s*");
    editor.show(transcript);
    let line = editor.add_internal_buffer("*request: s*", Mode::Request);
    editor.set_internal_text(line, "Claude asks   C-c C-j  answers it");
    editor.set_dock(transcript, DockSlot::Card, Some(line));
    let composer = new_docked_composer(&mut editor, transcript, "s");
    let answer = withheld_draft(&mut editor, "*answer: s*", Mode::Answer, "");
    editor.set_wraps(answer, true);
    editor.set_dock(line, PARKED, Some(answer));
    Setup {
        editor,
        transcript,
        line,
        composer,
        answer,
        place: None,
    }
}

impl Setup {
    fn give(&mut self) {
        let docks = (self.transcript, self.line);
        let place = give(&mut self.editor, docks, Some(self.composer), self.answer);
        self.place = self.place.take().or(place);
    }

    fn take(&mut self) {
        let docks = (self.transcript, self.line);
        let place = self.place.take();
        take(
            &mut self.editor,
            docks,
            Some(self.composer),
            self.answer,
            place,
        );
    }

    fn composer_window(&self) -> oso_core::window::WindowId {
        self.editor
            .dock_window(self.transcript, DockSlot::Composer)
            .unwrap()
    }

    /// Whether a person may go to `buffer` by its name, as a list of buffers offers it.
    fn listed(&self, buffer: BufferId) -> bool {
        let name = self.editor.buffer(buffer).unwrap().name().to_owned();
        self.editor.buffer_named(&name).is_some()
    }
}

/// The draft keeps its text, its cursor, its view and its undo under the answer input, which shows
/// in the composer's own window, and neither shows in a list of buffers.
#[test]
fn the_answer_input_stands_over_a_draft_which_keeps_its_place() {
    let mut s = setup();
    assert!(!s.listed(s.answer), "parked, it is listed nowhere");
    let lines: String = (0..40).map(|n| format!("draft line {n}\n")).collect();
    let edit = Replacement {
        range: 0..0,
        text: &lines,
    };
    s.editor.apply_edits(s.composer, &[edit]).unwrap();
    let window = s.composer_window();
    s.editor.select_window(window);
    s.editor
        .current_mut()
        .0
        .selections
        .move_primary(lines.len() - 30);
    s.editor.follow_cursor();
    let (cursor, scroll) = {
        let window = s.editor.window();
        (window.selections.primary().cursor, window.scroll())
    };
    assert!(scroll.start > 0, "the draft is scrolled");
    s.give();
    assert!(shown(&s.editor, s.transcript, s.answer));
    assert_eq!(s.composer_window(), window, "the composer's own window");
    assert!(!s.listed(s.composer), "parked under the line");
    assert!(!s.listed(s.answer), "docked");
    // The person writes an answer there.
    let edit = Replacement {
        range: 0..0,
        text: "my own words",
    };
    s.editor.apply_edits(s.answer, &[edit]).unwrap();
    s.take();
    assert!(!shown(&s.editor, s.transcript, s.answer));
    assert_eq!(s.composer_window(), window);
    let draft = s.editor.window_by_id(window).unwrap();
    assert_eq!(draft.buffer(), s.composer);
    assert_eq!(draft.selections.primary().cursor, cursor, "its cursor");
    assert_eq!(draft.scroll().start, scroll.start, "its view");
    let text = s.editor.buffer(s.composer).unwrap().text().to_string();
    assert_eq!(text, lines, "its text");
    assert!(!s.listed(s.answer), "parked again");
    let held = s.editor.buffer(s.answer).unwrap().text().to_string();
    assert_eq!(held, "my own words", "the answer input keeps its own");
    // Its undo is its own: the draft's edit comes undone.
    s.editor.select_window(window);
    s.editor.undo().unwrap();
    assert!(s.editor.buffer(s.composer).unwrap().text().is_empty());
}

/// Given and taken again, the docks are as they were: the composer under the transcript, the answer
/// input under the line, and nothing else docked.
#[test]
fn giving_and_taking_twice_leaves_the_docks_as_they_were() {
    let mut s = setup();
    for _ in 0..2 {
        s.give();
        s.give();
        assert!(shown(&s.editor, s.transcript, s.answer));
        s.take();
        s.take();
        assert!(!shown(&s.editor, s.transcript, s.answer));
        let parked = s.editor.dock_window(s.line, PARKED);
        assert!(parked.is_some(), "the answer input is parked");
        assert!(s.editor.dock_window(s.line, DockSlot::Composer).is_none());
        let composer = s.editor.window_by_id(s.composer_window()).unwrap();
        assert_eq!(composer.buffer(), s.composer);
    }
}

/// An own answer a yank made secret is refused, and kept in no history, even once cleared; a long
/// one is refused too, and a plain one is kept (ADR 0182, "Questions").
#[test]
fn a_secret_or_long_own_answer_is_refused_and_a_secret_one_kept_nowhere() {
    let mut s = setup();
    s.give();
    let window = s.composer_window();
    s.editor.select_window(window);
    s.editor.kill_new("sk-live-0000", true);
    s.editor.yank(0, false).unwrap();
    let buffer = s.editor.buffer(s.answer).unwrap();
    assert!(buffer.text().to_string().contains("sk-live-0000"));
    assert!(buffer.is_secret(), "a yank of a secret makes it secret");
    assert!(own_refused(buffer.text().len(), buffer.is_secret()).is_some());
    let mut history = History::default();
    assert!(!keep(&mut history, buffer), "kept nowhere");
    assert_eq!(history.len(), 0);
    // Cleared, it is still the yank's: `C-g` keeps nothing of it.
    let len = buffer.text().len();
    let edit = Replacement {
        range: 0..len,
        text: "",
    };
    s.editor.apply_edits(s.answer, &[edit]).unwrap();
    assert!(!keep(&mut history, s.editor.buffer(s.answer).unwrap()));
    assert_eq!(history.len(), 0);
    // A plain one is kept, and a long one refused.
    let plain = withheld_draft(&mut s.editor, "*answer: t*", Mode::Answer, "the second");
    assert!(keep(&mut history, s.editor.buffer(plain).unwrap()));
    assert_eq!(history.back(0), Some("the second"));
    assert!(own_refused("the second".len(), false).is_none());
    assert!(own_refused(MAX_OWN + 1, false).is_some());
    assert!(own_refused(MAX_OWN, false).is_none());
    // Control characters are six bytes each as JSON: within the raw bound, not as it goes.
    let controls = "\u{1}".repeat(MAX_OWN / 2);
    assert!(own_refused(controls.len(), false).is_none());
    assert!(!fits(&controls), "escaped, it is over");
    assert!(fits(&"x".repeat(MAX_OWN - 2)), "with its quotes");
}
