//! Tests of a composer that holds a shell command, as it is drawn (ADR 0374).
//!
//! Must not depend on: the window or the renderer; a frame's panes are read.

use oso_core::editor::Editor;
use oso_core::minibuffer::cells_of;
use oso_core::window::WindowId;
use oso_render::{Face, PaneContent};

use super::super::said::tests::{composing, drawn, drawn_in, footer, text};
use crate::app::draw::tiled::{Part, pane_id};
use crate::app::draw::{Cells, with_frame};
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::sessions::native::sends::Outcome;
use crate::terminal::hosted::Terminals;

/// The labels over composer `window`'s text: each one's column from the text's start, text and face.
fn labels(
    editor: &Editor,
    natives: &NativeSessions,
    window: WindowId,
) -> Vec<(usize, String, Face)> {
    let (terminals, bands) = (Terminals::default(), SpaceBands::default());
    let shown = (editor, &terminals, &bands, Some(natives));
    with_frame(shown, None, &[], &mut Cells::default(), |panes| {
        let pane = (panes
            .iter()
            .find(|pane| pane.id == pane_id(window, Part::Text)))
        .unwrap();
        let PaneContent::Text(view) = &pane.content else {
            panic!("no text");
        };
        (view.labels.iter())
            .map(|(cells, span)| {
                let column = cells.column - pane.region.column;
                (column, span.text.to_owned(), span.face)
            })
            .collect()
    })
}

#[test]
fn a_command_says_shell_and_where_it_runs_in_place_of_the_mode() {
    let (mut editor, host, composer, window) = composing(100, "! cargo test");
    let natives =
        NativeSessions::sending((host, composer), Outcome::Runs, Some(footer("acceptEdits")));
    let seen = drawn(&editor, &natives, window);
    let (_, left) = seen.left.expect("the word");
    assert_eq!(text(&left), "  shell");
    assert_eq!(left[1].1, Face::ComposerShell);
    let (_, right) = seen.right.expect("the key");
    assert_eq!(text(&right), "C-c C-c runs in ~/src/tidepool");
    assert_eq!(right[0].1, Face::Key);
    assert!(seen.mark.is_empty(), "the text's own sign says it");
    // The edge is its own while the keys go there, and else as any composer's.
    let edge = |editor: &Editor, focus| drawn_in(editor, &natives, window, focus).edge;
    assert_eq!(edge(&editor, true), Face::PaneEdge);
    editor.select_window(window);
    assert_eq!(edge(&editor, true), Face::ComposerShell);
    assert_eq!(edge(&editor, false), Face::PaneEdge);
    editor.ask("Exit?", "keyboard-quit").unwrap();
    assert_eq!(edge(&editor, true), Face::PaneEdge);
}

/// The place is cut before it goes, and goes before the key: nothing is ever over the word.
#[test]
fn a_narrow_row_cuts_the_place_then_leaves_it_out() {
    let mut seen = Vec::new();
    for columns in (12..70).rev() {
        let (editor, host, composer, window) = composing(columns, "! ls");
        let natives =
            NativeSessions::sending((host, composer), Outcome::Runs, Some(footer("default")));
        let drawn = drawn(&editor, &natives, window);
        let Some((left, word)) = drawn.left else {
            continue;
        };
        assert_eq!(text(&word), "  shell", "{columns}");
        let said = drawn.right.map_or(String::new(), |(cells, right)| {
            assert!(
                left.column + cells_of("  shell") < cells.column,
                "{columns}"
            );
            assert_eq!(cells.columns, cells_of(&text(&right)), "{columns}");
            text(&right)
        });
        seen.push(match said.as_str() {
            "" => "nothing",
            "C-c C-c runs" => "the key",
            "C-c C-c runs in ~/src/tidepool" => "all",
            cut => {
                assert!(cut.starts_with("C-c C-c runs in ~"), "{cut}");
                assert!(cut.contains('…') && cut.ends_with("ol"), "{cut}");
                "cut"
            }
        });
    }
    seen.dedup();
    assert!(
        ["all", "cut", "the key", "nothing"].starts_with(&seen) && seen.len() >= 3,
        "{seen:?}"
    );
}

#[test]
fn the_sign_has_its_colour_while_no_cursor_is_on_it() {
    let (mut editor, host, composer, window) = composing(80, "! ls");
    let runs = NativeSessions::sending((host, composer), Outcome::Runs, None);
    let sends = NativeSessions::sending((host, composer), Outcome::Sends, None);
    editor.select_window(window);
    editor.current_mut().0.selections.move_primary(4);
    let sign = (0, "!".to_owned(), Face::ComposerShell);
    assert_eq!(labels(&editor, &runs, window), [sign]);
    assert!(labels(&editor, &sends, window).is_empty(), "no command");
    editor.current_mut().0.selections.move_primary(0);
    assert!(labels(&editor, &runs, window).is_empty(), "the cursor's");
}
