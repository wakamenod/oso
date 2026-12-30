//! `M->` in a native session's composer, past the end of its draft (ADR 0308).
//!
//! Must not depend on: `app` or winit; these drive the default dispatcher.

use oso_core::buffer::{Buffer, Mode};
use oso_core::editor::Editor;
use oso_core::frame::FrameSize;
use oso_core::window::DockSlot;

use super::Dispatcher;
use super::motion_tests::send;

/// `M->` in the composer goes to the draft's end, and from there to the conversation's, whose window
/// follows its end again: at the first press with no draft. Point stays in the draft (ADR 0308).
#[test]
fn m_greater_past_the_drafts_end_goes_to_the_conversations() {
    for draft in ["", "a draft"] {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        editor.set_frame_size(FrameSize {
            rows: 30,
            columns: 80,
        });
        let host = editor.add_native_session_buffer("*claude: s*");
        editor.show(host);
        let row = |editor: &mut Editor, row: &str| {
            let end = editor.buffer(host).unwrap().text().len();
            editor.replace_native_rows(host, end..end, row, &[]);
        };
        for n in 0..80 {
            row(&mut editor, &format!("row {n}\n"));
        }
        let mut input = Buffer::from_text("*compose: s*", draft);
        input.set_mode(Mode::Composer);
        let input = editor.add_buffer(input);
        editor.set_dock(host, DockSlot::Composer, Some(input));
        let conversation = editor.window().id();
        let composer = editor.dock_window(host, DockSlot::Composer).unwrap();
        editor.scroll_view(conversation, -20);
        editor.select_window(composer);
        let ends = |editor: &Editor| {
            let window = editor.window_by_id(conversation).unwrap();
            window.selections.primary().cursor == editor.buffer(host).unwrap().text().len()
        };
        if !draft.is_empty() {
            send(&mut d, &mut editor, "M-< M->");
            assert_eq!(editor.window().selections.primary().cursor, draft.len());
            assert!(!ends(&editor), "the draft's end alone");
        }
        send(&mut d, &mut editor, "M->");
        assert!(ends(&editor), "{draft:?}");
        assert_eq!(editor.window().id(), composer);
        assert_eq!(editor.window().selections.primary().cursor, draft.len());
        row(&mut editor, "one more\n");
        assert!(ends(&editor), "it follows");
    }
}
