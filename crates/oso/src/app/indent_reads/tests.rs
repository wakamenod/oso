//! That the prompt of `set-indentation` and the editor agree, mode by mode (ADR 0392).
//!
//! Must not depend on: a window or the GPU. It stands here, as only the app sees both the
//! configuration's list of modes and the commands.

use oso_core::buffer::Buffer;
use oso_core::editor::{Editor, IndentByHand};

#[test]
fn the_prompt_lists_in_no_mode_what_the_editor_refuses() {
    for (name, mode) in crate::config::MODES {
        let mut editor = Editor::with_buffer(Buffer::from_text("a", "x\n"));
        let id = editor.window().buffer();
        assert!(editor.set_buffer_mode(id, mode));
        let rows = crate::commands::prompt_rows(&editor, "set-indentation").unwrap();
        for row in rows.iter() {
            let given = match row.text() {
                "auto" => IndentByHand::Unset,
                "tab" => IndentByHand::Tabs,
                size => IndentByHand::Spaces(size.parse().unwrap()),
            };
            let set = editor.set_indent_by_hand(id, given);
            assert_eq!(set, Ok(()), "{name}, {}", row.text());
        }
    }
}
