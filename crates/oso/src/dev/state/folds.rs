//! Folds over the control socket (ADR 0229): `fold` and `unfold` on the selected window's
//! buffer, as an Org command will do, and the folds the window shows in `get-state`, so that
//! a flow can fold a buffer and check what it shows. A buffer that may hold secrets gets no
//! fold from here and shows none: whether a range hides anything tells its length. And
//! `set-blocks`, which puts blocks below its lines, each its height in physical pixels (ADR 0250,
//! ADR 0246), as a mode will.
//!
//! Must not depend on: `app`, winit or sockets.

use std::ops::Range;

use oso_core::display_map::Block;
use oso_core::editor::Editor;
use oso_core::window::Screen;
use serde_json::{Value, json};

use super::{Reply, WITHHELD};

/// The most folds `get-state` lists: a fold of every other byte is a crafted input, and a view
/// can hold a long line's worth of them.
const SHOWN_FOLDS: usize = 256;

/// `fold`: hides each of `ranges` of the selected window's buffer behind `placeholder`, in
/// order, as [`Editor::fold`] does, and says how many of them folded anything.
pub fn fold(editor: &mut Editor, ranges: Vec<Range<usize>>, placeholder: &str) -> Reply {
    let id = selected_buffer(editor)?;
    let folded = ranges
        .into_iter()
        .filter(|range| editor.fold(id, range.clone(), placeholder))
        .count();
    Ok(json!({ "folded": folded }))
}

/// `unfold`: shows the outermost folds of the selected window's buffer that meet
/// `start..end`, as [`Editor::unfold`] does, which says whether it showed any.
pub fn unfold(editor: &mut Editor, start: usize, end: usize) -> Reply {
    let id = selected_buffer(editor)?;
    Ok(json!({ "unfolded": editor.unfold(id, start..end) }))
}

/// `set-blocks`: puts `blocks`, each by its line and its height in physical pixels (ADR 0246),
/// its key its line, below buffer lines
/// `lines` of the selected window's buffer in place of theirs, as [`Editor::set_blocks`] does,
/// and says whether they changed.
pub fn set_blocks(editor: &mut Editor, lines: Range<usize>, blocks: &[(usize, u32)]) -> Reply {
    let id = selected_buffer(editor)?;
    let blocks: Vec<Block> = blocks
        .iter()
        .map(|&(line, height)| Block {
            line,
            height,
            key: line as u64,
        })
        .collect();
    Ok(json!({ "changed": editor.set_blocks(id, lines, &blocks) }))
}

fn selected_buffer(editor: &Editor) -> Result<oso_core::buffer::BufferId, String> {
    let (window, buffer) = editor.tiled();
    if buffer.is_secret() {
        return Err(WITHHELD.into());
    }
    Ok(window.buffer())
}

/// The `folds` field of `get-state`: the outermost folds that meet the rows the selected
/// window shows, in order, each by its offsets, its buffer lines and its placeholder, at most
/// [`SHOWN_FOLDS`] of them. Null for a buffer that may hold secrets.
pub(super) fn folds_state(editor: &Editor) -> Value {
    let (_, buffer) = editor.tiled();
    if buffer.is_secret() {
        return Value::Null;
    }
    let mut screen = Screen::default();
    editor.text_screen(&mut screen);
    let (Some(first), Some(last)) = (screen.rows().first(), screen.rows().last()) else {
        return json!({ "shown": [], "truncated": false });
    };
    let display = buffer.display();
    let text = buffer.text();
    let mut folds = display.folds_in(first.start..last.end.max(first.start));
    let shown: Vec<Value> = folds
        .by_ref()
        .take(SHOWN_FOLDS)
        .map(|fold| {
            json!({
                "start": fold.range.start,
                "end": fold.range.end,
                "lines": [
                    text.offset_to_point(fold.range.start).row,
                    text.offset_to_point(fold.range.end).row,
                ],
                "placeholder": fold.placeholder,
            })
        })
        .collect();
    json!({ "shown": shown, "truncated": folds.next().is_some() })
}

#[cfg(test)]
mod tests {
    use super::{SHOWN_FOLDS, fold, unfold};
    use crate::dev::get_state;
    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;
    use oso_core::window::ViewSize;
    use serde_json::json;
    use std::ops::Range;
    use std::path::PathBuf;

    fn editor(text: &str, rows: usize) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        editor.set_view_size(ViewSize::new(rows, 40));
        editor
    }

    fn one(range: Range<usize>) -> Vec<Range<usize>> {
        std::iter::once(range).collect()
    }

    fn folds(editor: &Editor) -> serde_json::Value {
        get_state(editor, &[], None)["folds"].clone()
    }

    // `* A` with its body, `* B` with its own: each body a fold.
    const TEXT: &str = "* A\nbody a\nmore a\n* B\nbody b\n";

    #[test]
    fn fold_hides_a_range_and_get_state_lists_it_by_offsets_and_lines() {
        let mut editor = editor(TEXT, 10);
        assert_eq!(
            fold(&mut editor, one(3..17), "...").unwrap(),
            json!({ "folded": 1 })
        );
        assert_eq!(
            fold(&mut editor, one(21..28), " ▼").unwrap(),
            json!({ "folded": 1 })
        );
        assert_eq!(
            folds(&editor),
            json!({
                "shown": [
                    { "start": 3, "end": 17, "lines": [0, 2], "placeholder": "..." },
                    { "start": 21, "end": 28, "lines": [3, 4], "placeholder": " ▼" },
                ],
                "truncated": false,
            })
        );
        // Each heading with its placeholder, then the empty line after the last break.
        assert_eq!(
            get_state(&editor, &[], None)["text"]["rows"],
            json!(["* A...", "* B ▼", ""])
        );
        // An empty range hides nothing, and the fold is the same.
        assert_eq!(
            fold(&mut editor, one(5..5), "...").unwrap(),
            json!({ "folded": 0 })
        );
        assert_eq!(
            unfold(&mut editor, 4, 4).unwrap(),
            json!({ "unfolded": true })
        );
        assert_eq!(
            unfold(&mut editor, 4, 4).unwrap(),
            json!({ "unfolded": false })
        );
        assert_eq!(folds(&editor)["shown"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn get_state_lists_the_folds_in_view_and_at_most_its_bound() {
        let text = "ab".repeat(SHOWN_FOLDS + 10);
        let mut editor = editor(&text, 1);
        // One request folds them all, each hiding its `b`.
        let ranges: Vec<_> = (1..text.len()).step_by(2).map(|at| at..at + 1).collect();
        let count = ranges.len();
        assert_eq!(
            fold(&mut editor, ranges, "").unwrap()["folded"],
            json!(count)
        );
        let state = folds(&editor);
        assert_eq!(state["shown"].as_array().unwrap().len(), SHOWN_FOLDS);
        assert_eq!(state["truncated"], json!(true));
        // Out of view: a buffer of many lines, the view on the first.
        let text = "x\n".repeat(50);
        let mut lines = super::tests::editor(&text, 3);
        assert_eq!(
            fold(&mut lines, one(80..90), "...").unwrap()["folded"],
            json!(1)
        );
        assert_eq!(folds(&lines), json!({ "shown": [], "truncated": false }));
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_gets_and_shows_no_fold() {
        let mut editor = Editor::default();
        let mut buffer = Buffer::visiting(PathBuf::from("/p/.env"));
        buffer.apply_load(oso_core::load::decode_all(
            b"KEY=value\nOTHER=x\n",
            oso_core::display_map::TabWidth::default(),
        ));
        buffer.judge_secret(None);
        let id = editor.add_buffer(buffer);
        editor.show(id);
        assert!(fold(&mut editor, one(0..5), "...").is_err());
        assert!(unfold(&mut editor, 0, 5).is_err());
        assert_eq!(folds(&editor), json!(null));
        assert!(
            editor
                .current()
                .1
                .display()
                .folds_in(0..20)
                .next()
                .is_none()
        );
    }
}
