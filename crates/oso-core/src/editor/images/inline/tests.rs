//! Tests of inline images in the editor (ADR 0246, PR 8): off at start, the toggle and its
//! refusals, the links read and those code, blocks and folds hide, the lines edits touched, a
//! mode change and a revert; and, through random edits, that a host which sets the blocks of
//! the lines it is given ends with the blocks a reading from scratch gives.
//!
//! Must not depend on: the host or a window system.

use proptest::prelude::*;

use super::*;
use crate::buffer::{Buffer, Replacement};
use crate::display_map::Block;

/// An editor on `text` in `mode`, opened as a file of it opens.
fn opened(name: &str, mode: Mode, text: &str) -> (Editor, BufferId) {
    let mut buffer = Buffer::from_text(name, text);
    assert!(buffer.set_mode(mode));
    let mut editor = Editor::with_buffer(buffer);
    editor.settle_org_startup();
    let id = editor.window().buffer();
    editor.org_opened(id);
    (editor, id)
}

fn org(text: &str) -> (Editor, BufferId) {
    opened("notes.org", Mode::Org, text)
}

/// Replaces `range` with `text`, as a command.
fn edit(editor: &mut Editor, id: BufferId, range: Range<usize>, text: &str) {
    editor.begin_command();
    editor
        .apply_edits(id, &[Replacement { range, text }])
        .unwrap();
    editor.end_command();
}

/// Each link's line and path.
fn links(editor: &Editor, id: BufferId) -> Vec<(usize, String)> {
    (editor.image_links(id, 0..usize::MAX).into_iter())
        .map(|link| (link.line, link.target))
        .collect()
}

#[test]
fn images_are_off_at_start_and_the_toggle_turns_them_on_and_off() {
    let (mut editor, id) = org("[[file:a.png]]\n");
    assert!(!editor.inline_images(id));
    assert!(links(&editor, id).is_empty());
    assert!(editor.take_image_lines(id).is_empty());
    assert_eq!(editor.toggle_inline_images(), Ok(true));
    assert!(editor.inline_images(id));
    assert_eq!(links(&editor, id), [(0, "a.png".to_owned())]);
    let all = 0..2;
    assert_eq!(editor.take_image_lines(id), [all], "all of it, once");
    assert!(editor.take_image_lines(id).is_empty());
    let block = Block {
        line: 0,
        height: 30,
        key: 7,
    };
    editor.set_blocks(id, 0..1, &[block]);
    assert_eq!(editor.toggle_inline_images(), Ok(false));
    assert!(!editor.inline_images(id));
    assert!(links(&editor, id).is_empty());
    assert!(
        !editor.buffer(id).unwrap().display().has_blocks(),
        "turned off, the blocks go"
    );
}

#[test]
fn the_toggle_refuses_other_modes_and_buffers_that_may_hold_secrets() {
    let (mut editor, _) = opened("notes.txt", Mode::Fundamental, "[[file:a.png]]\n");
    assert_eq!(
        editor.toggle_inline_images(),
        Err("Not an Org or Markdown buffer".into())
    );
    let (mut editor, id) = org("x\n");
    let piece = crate::kill::Piece::from(crate::rope::Rope::from("KEY"));
    editor.kills.ring.push(vec![piece], true);
    editor.begin_undo_group();
    editor.yank(0, false).unwrap();
    editor.end_undo_group();
    assert!(editor.buffer(id).unwrap().is_secret());
    assert_eq!(
        editor.toggle_inline_images(),
        Err("No inline images in a buffer that may hold secrets".into())
    );
}

#[test]
fn a_file_still_loading_says_so_and_shows_no_links() {
    let mut editor = Editor::with_buffer(Buffer::visiting("/w/notes.md".into()));
    assert_eq!(
        editor.toggle_inline_images(),
        Err("The file is still loading".into())
    );
    assert!(!editor.inline_images(editor.window().buffer()));
}

#[test]
fn a_buffer_that_turns_secret_shows_no_links() {
    let (mut editor, id) = org("[[file:a.png]]\n");
    editor.toggle_inline_images().unwrap();
    let piece = crate::kill::Piece::from(crate::rope::Rope::from("KEY"));
    editor.kills.ring.push(vec![piece], true);
    editor.begin_undo_group();
    editor.yank(0, false).unwrap();
    editor.end_undo_group();
    assert!(!editor.inline_images(id));
    assert!(links(&editor, id).is_empty());
    assert!(editor.take_image_lines(id).is_empty());
}

#[test]
fn no_link_is_read_in_org_blocks_or_inside_a_fold() {
    let text = "* A\n[[file:a.png]]\n#+begin_src org\n[[file:code.png]]\n#+end_src\n\
                * B\nfile:b.png\n";
    let (mut editor, id) = org(text);
    // Org opens it showing the headings only, its bodies folded.
    editor.unfold(id, 0..text.len());
    editor.toggle_inline_images().unwrap();
    assert_eq!(
        links(&editor, id),
        [(1, "a.png".to_owned()), (6, "b.png".to_owned())]
    );
    // B's body folded behind its heading.
    let start = text.find("* B").unwrap() + "* B".len();
    assert!(editor.fold(id, start..text.len() - 1, "..."));
    assert_eq!(links(&editor, id), [(1, "a.png".to_owned())]);
}

#[test]
fn markdown_reads_images_outside_fenced_code() {
    let text = "# T\n![a](a.png)\n```\n![c](code.png)\n```\n![b](b.png)\n";
    let (mut editor, id) = opened("notes.md", Mode::Markdown, text);
    editor.toggle_inline_images().unwrap();
    assert_eq!(
        links(&editor, id),
        [(1, "a.png".to_owned()), (5, "b.png".to_owned())]
    );
}

#[test]
fn the_lines_edits_touch_are_read_again_once() {
    let (mut editor, id) = org("a\nb\nc\nd\n");
    editor.toggle_inline_images().unwrap();
    editor.take_image_lines(id);
    edit(&mut editor, id, 2..2, "[[file:x.png]]");
    edit(&mut editor, id, 6..6, "\n");
    let line_1_split = 1..3;
    assert_eq!(
        editor.take_image_lines(id),
        [line_1_split],
        "both edits on line 1, then split"
    );
    assert!(editor.take_image_lines(id).is_empty());
}

#[test]
fn a_mode_change_turns_them_off_and_a_revert_keeps_them_on_all_to_read() {
    let (mut editor, id) = org("[[file:a.png]]\n");
    editor.toggle_inline_images().unwrap();
    editor.take_image_lines(id);
    editor.org_opened(id);
    assert!(editor.inline_images(id), "reopened in the same mode");
    let all = 0..2;
    assert_eq!(editor.take_image_lines(id), [all]);
    let block = Block {
        line: 0,
        height: 30,
        key: 7,
    };
    editor.set_blocks(id, 0..1, &[block]);
    assert!(editor.buffer_mut(id).unwrap().set_mode(Mode::Markdown));
    editor.org_opened(id);
    assert!(!editor.inline_images(id));
    assert!(!editor.buffer(id).unwrap().display().has_blocks());
}

/// Text made of a few pieces, links among them.
fn piece() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "[[file:a.png]]",
        "[[file:bb.gif]]",
        "file:ccc.svg ",
        "x",
        "\n",
        "\n",
        "[[",
        "]]",
    ])
}

/// The block a host would set below each line from its links: its first link's, as tall as
/// its path is long, which no line's number goes into.
fn blocks_of(links: &[ImageLink]) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    for link in links {
        if blocks.last().is_none_or(|block| block.line != link.line) {
            blocks.push(Block {
                line: link.line,
                height: u32::try_from(link.target.len()).unwrap(),
                key: 1,
            });
        }
    }
    blocks
}

/// The height of the block below each buffer line, with no fold.
fn heights(editor: &Editor, id: BufferId) -> Vec<u32> {
    let buffer = editor.buffer(id).unwrap();
    let display = buffer.display();
    (0..buffer.text().line_count())
        .map(|line| display.block_height_below(line))
        .collect()
}

proptest! {
    #[test]
    fn a_host_that_sets_the_lines_it_is_given_ends_with_the_blocks_from_scratch(
        start in prop::collection::vec(piece(), 0..12),
        edits in prop::collection::vec(
            (0.0f64..=1.0, 0usize..20, prop::collection::vec(piece(), 0..3)),
            1..12,
        ),
    ) {
        let (mut editor, id) = org(&start.concat());
        editor.toggle_inline_images().unwrap();
        let sync = |editor: &mut Editor| {
            for lines in editor.take_image_lines(id) {
                let blocks = blocks_of(&editor.image_links(id, lines.clone()));
                editor.set_blocks(id, lines, &blocks);
            }
        };
        sync(&mut editor);
        for (at, delete, insert) in edits {
            let len = editor.buffer(id).unwrap().text().len();
            #[expect(
                clippy::cast_precision_loss,
                clippy::cast_possible_truncation,
                clippy::cast_sign_loss,
                reason = "a test's text is short"
            )]
            let mut start = (at * len as f64) as usize;
            let text = editor.buffer(id).unwrap().text().to_string();
            while !text.is_char_boundary(start) {
                start -= 1;
            }
            let end = (start + delete).min(len);
            edit(&mut editor, id, start..end, &insert.concat());
            sync(&mut editor);
        }
        let all = editor.buffer(id).unwrap().text().line_count();
        let fresh = blocks_of(&editor.image_links(id, 0..all));
        let mut expected = vec![0; all];
        for block in fresh {
            expected[block.line] = block.height;
        }
        prop_assert_eq!(heights(&editor, id), expected);
    }
}

/// An edit, its text, and the lines a host sets again after it with their blocks.
type Step = (Range<usize>, &'static str, Range<usize>, Vec<Block>);

/// Rows a window that does not wrap held for a block an edit took away went with it: a later
/// edit of the same command, with no frame between to bring the window along, spliced rows
/// the buffer no longer wanted, and Org's concealed links made them disagree with the text.
#[test]
fn an_edit_that_takes_the_last_block_away_takes_the_rows_held_for_it() {
    let text = "\n[[file:a.png]][[file:bb.gif]][[file:bb.gif]][[file:a.png]]\n[[file:bb.gif]]";
    let (mut editor, id) = org(text);
    let block = |line, height| Block {
        line,
        height,
        key: 1,
    };
    editor.set_blocks(id, 0..3, &[block(1, 5), block(2, 6)]);
    let steps: [Step; 6] = [
        (70..70, "file:ccc.svg ", 2..3, vec![]),
        (81..82, "", 2..3, vec![]),
        (0..15, "\n", 0..2, vec![block(1, 6)]),
        (15..33, "", 1..2, vec![block(1, 6)]),
        // Takes line 1's break, and its block, away.
        (10..28, "\n", 1..3, vec![]),
        (0..11, "", 0..0, vec![]),
    ];
    for (range, text, lines, blocks) in steps {
        edit(&mut editor, id, range, text);
        editor.set_blocks(id, lines, &blocks);
    }
    let (window, buffer) = editor.current();
    assert!(!buffer.display().has_blocks());
    assert!(window.wrap_map().is_none(), "no rows held for no block");
}
