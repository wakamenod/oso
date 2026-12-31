//! The commands a session whose space is away may run there (ADR 0292, step 2): each is
//! registered for the channel, and each, run in a visit, leaves the front as it was and opens
//! nothing.
//!
//! Must not depend on: the channel's socket, threads or a window; these drive an editor, its
//! spaces and the dispatcher alone.

use std::path::{Path, PathBuf};

use oso_core::buffer::Buffer;
use oso_core::command::Reach;
use oso_core::display_map::Preedit;
use oso_core::editor::Editor;
use oso_core::frame::{FrameSize, Way};
use oso_core::window::WindowId;

use super::AWAY;
use crate::dispatch::{Dispatcher, Given};
use crate::sessions::spaces::{Member, SpaceId, Spaces, Stored};

/// Each window's buffer name and primary cursor, in the tree's order, and the one selected.
fn layout(editor: &Editor) -> (Vec<(WindowId, String, usize)>, WindowId) {
    let windows = (editor.frame().windows().iter())
        .map(|(id, _)| {
            let window = editor.window_by_id(*id).unwrap();
            let name = editor.shown(window).name().to_owned();
            (*id, name, window.selections.primary().cursor)
        })
        .collect();
    (windows, editor.window().id())
}

/// An editor whose front shows `a.rs` in two windows, and spaces with `two` away, its tree
/// showing `b.rs`.
fn away() -> (Editor, Spaces, usize) {
    let text: String = (0..60).map(|i| format!("alpha beta {i}\n")).collect();
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", &text));
    editor.set_frame_size(FrameSize {
        rows: 40,
        columns: 120,
    });
    let mut spaces = Spaces::default();
    for (n, root) in [(1, "/src/one"), (2, "/src/two")] {
        let name = root.rsplit('/').next().unwrap().to_owned();
        let id = SpaceId::from_random([n; 16]);
        let stored = Stored::of_repository(id, name, Member::at(Path::new(root)), 1);
        spaces.recall(vec![stored], Vec::new(), false);
    }
    spaces.enter(&mut editor, 0).unwrap();
    let b = editor.add_buffer(Buffer::from_text("b.rs", &text));
    spaces.showed(1, None, Some(b));
    spaces.enter(&mut editor, 1).unwrap();
    spaces.enter(&mut editor, 0).unwrap();
    editor.split_window(Way::Down, false).unwrap();
    (editor, spaces, 1)
}

/// What `name` is given, for the commands that need something.
fn given(name: &str) -> Given<'static> {
    match name {
        "insert" => Given::Text("x"),
        "zap-to-char" | "zap-up-to-char" => Given::Text("e"),
        "switch-to-buffer" => Given::Text("b.rs"),
        "goto-line" | "goto-char" | "move-to-column" => Given::Count(3),
        _ => Given::Nothing,
    }
}

#[test]
fn the_commands_run_away_are_sorted_once_each_and_registered_for_the_channel() {
    assert!(
        AWAY.windows(2).all(|pair| pair[0] < pair[1]),
        "sorted, once each"
    );
    let dispatcher = Dispatcher::new();
    let editor = Editor::default();
    for name in AWAY {
        let command = (dispatcher.commands(&editor))
            .find(|command| command.name == *name)
            .unwrap_or_else(|| panic!("{name} is not registered"));
        assert_ne!(command.reach, Reach::Person, "{name}");
    }
}

#[test]
fn each_command_run_away_leaves_the_front_as_it_was_and_opens_nothing() {
    for name in AWAY {
        let (mut editor, mut spaces, two) = away();
        let mut dispatcher = Dispatcher::new();
        let front_text = editor.current().1.text().to_string();
        let before = (layout(&editor), editor.buffers_by_recency());
        let kept = editor.keep_echo();
        let visit = spaces.visit(&mut editor, two).unwrap();
        let reach = (dispatcher.commands(&editor))
            .find(|command| command.name == *name)
            .map(|command| command.reach)
            .unwrap();
        let ran = dispatcher.run_for_agent(&mut editor, name, given(name), reach);
        assert!(ran.is_ok(), "{name} was refused: {ran:?}");
        assert!(editor.prompt().is_none(), "{name} opened a prompt");
        assert!(editor.buffer_float().is_none(), "{name} opened a float");
        assert!(!dispatcher.menu_open(), "{name} opened a menu");
        assert!(editor.isearch().is_none(), "{name} began a search");
        spaces.end_visit(&mut editor, visit);
        let _ = editor.put_back_echo(kept);
        assert_eq!(
            (layout(&editor), editor.buffers_by_recency()),
            before,
            "{name} moved the front"
        );
        let front = editor.shown(editor.window());
        assert_eq!(front.name(), "a.rs");
        assert_eq!(front.text().to_string(), front_text, "{name} changed a.rs");
    }
}

/// `screen` in a visit, as `agent_screen` makes it, with no terminal's rows.
fn screen_away(editor: &mut Editor, spaces: &mut Spaces, two: usize) -> String {
    let kept = editor.keep_echo();
    let visit = spaces.visit(editor, two).unwrap();
    let screen = crate::channel::screen::screen(editor, None, &|_, _| None);
    spaces.end_visit(editor, visit);
    let _ = editor.put_back_echo(kept);
    screen["text"].as_str().unwrap().to_owned()
}

#[test]
fn a_screen_read_away_shows_the_spaces_own_windows_by_sights_rule() {
    let (mut editor, mut spaces, two) = away();
    editor.echo("the person's line");
    let text = screen_away(&mut editor, &mut spaces, two);
    assert!(
        text.contains("\"b.rs\"") && text.contains("alpha beta 0"),
        "{text}"
    );
    assert!(
        !text.contains("\"a.rs\"") && !text.contains("withheld"),
        "{text}"
    );
    assert!(!text.contains("the person's line"), "{text}");

    // A composition open in front withholds the rows, as in front.
    editor.set_preedit(Some(Preedit::new("かな".to_owned(), None)));
    let text = screen_away(&mut editor, &mut spaces, two);
    assert!(
        text.contains("rows withheld: the person is composing"),
        "{text}"
    );
    assert!(!text.contains("alpha beta 0"), "{text}");
    editor.set_preedit(None);

    // So does a buffer that may hold secrets the space shows.
    let path = PathBuf::from("/src/two/.env");
    let mut secret = Buffer::visiting(path.clone());
    secret.judge_secret(Some(&[path]));
    let secret = editor.add_buffer(secret);
    spaces.enter(&mut editor, two).unwrap();
    editor.split_window(Way::Down, false).unwrap();
    editor.show(secret);
    spaces.enter(&mut editor, 0).unwrap();
    assert!(!editor.shows_secret());
    let text = screen_away(&mut editor, &mut spaces, two);
    assert!(
        text.contains("rows withheld: a buffer that may hold secrets"),
        "{text}"
    );
    assert!(!text.contains("alpha beta 0"), "{text}");
}

#[test]
fn a_command_refused_while_spaces_are_off_says_to_turn_them_on() {
    let said = |off| super::refused("grep", Some("docs"), off);
    assert!(said(false).ends_with("ask the person to go to space docs"));
    assert!(said(true).ends_with("ask the person to go to space docs and turn spaces on"));
    let none = super::refused("grep", None, false);
    assert!(
        none.ends_with("ask the person to show your session"),
        "{none}"
    );
}
