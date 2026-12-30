//! Tests of the built-in menus (ADR 0117): every head of their tables is there with the default
//! commands, their ids are stable, `C-c t` opens the toggles, the toggling heads show a state,
//! the theme's note keeps its width, and the Agents menu dims what needs a session (ADR 0143).
//!
//! Must not depend on: `dispatch`, `app` or winit; menus are data.

use std::sync::Arc;

use oso_core::command::Registry;
use oso_core::editor::Editor;
use oso_core::key::KeySequence;
use oso_core::keymap::Binding;
use oso_core::menu::{Definition, HeadAction, Open, Stay};
use oso_core::minibuffer::cells_of;

use super::{
    BROWSER_MENU_KEYS, MENU_KEYS, THEME_LABEL, THEME_NOTE_CELLS, built_in_menus, describe_toggles,
    every_built_in,
};
use crate::commands::agent_sessions::{ARCHIVE_LABEL, PIN_LABEL, agents_menu};
use crate::{bindings, commands};

fn built_in<'m>(menus: &'m oso_core::menu::Menus, name: &str) -> &'m Arc<Definition> {
    menus.get(menus.lookup(name).unwrap()).unwrap()
}

#[test]
fn every_head_of_the_tables_is_there_with_the_default_commands() {
    let registry = commands::registry();
    let menus = built_in_menus(&registry);
    assert_eq!(menus.len(), every_built_in().count());
    for menu in every_built_in() {
        let definition = built_in(&menus, menu.name);
        assert_eq!(definition.title(), menu.title);
        let heads: Vec<_> = menu.groups.iter().flat_map(|(_, heads)| *heads).collect();
        assert_eq!(definition.heads().len(), heads.len(), "{}", menu.name);
        assert_eq!(definition.groups().len(), menu.groups.len());
        for (head, want) in definition.heads().iter().zip(heads) {
            let keys: KeySequence = want.keys.parse().unwrap();
            assert_eq!(head.keys, keys);
            assert_eq!(head.label, want.label);
            match &head.action {
                HeadAction::Command(id) => {
                    assert!(!want.switch && !want.menu, "{} runs no command", want.keys);
                    assert_eq!(registry.get(*id).unwrap().name, want.command);
                }
                // The commit menu's arguments (ADR 0127, step 1b).
                HeadAction::Switch(name) => {
                    assert!(want.switch, "{} runs a command", want.keys);
                    assert_eq!(name, want.command);
                }
                // The Agents menu's space and review menus (ADR 0143).
                HeadAction::Menu(id) => {
                    assert!(want.menu, "{} opens no menu", want.keys);
                    assert_eq!(Some(*id), menus.lookup(want.command));
                }
                HeadAction::Quit => panic!("{} only quits", want.keys),
            }
            assert_eq!(head.stay == Some(Stay::Stay), want.stay);
            assert_eq!(head.count, want.count);
        }
    }
}

#[test]
fn their_ids_follow_the_tables_whatever_the_registry_has() {
    let full = built_in_menus(&commands::registry());
    // A registry without their commands, as some tests bring, keeps the menus and their ids,
    // with no command's heads; switches and heads that open a menu need no command.
    let empty = built_in_menus(&Registry::new());
    for (index, menu) in every_built_in().enumerate() {
        let id = full.lookup(menu.name).unwrap();
        assert_eq!(empty.lookup(menu.name), Some(id));
        assert_eq!(full.iter().nth(index).map(|(id, _)| id), Some(id));
        let heads = built_in(&empty, menu.name).heads();
        assert!(
            heads
                .iter()
                .all(|head| matches!(head.action, HeadAction::Switch(_) | HeadAction::Menu(_)))
        );
    }
}

#[test]
fn the_default_keys_open_their_built_in_menus() {
    let registry = commands::registry();
    let keymap = bindings::global_keymap(&registry);
    let menus = built_in_menus(&registry);
    for (keys, name) in MENU_KEYS.iter().chain(BROWSER_MENU_KEYS) {
        let keys: KeySequence = keys.parse().unwrap();
        assert_eq!(
            keymap.lookup(&keys.0),
            Some(Binding::Menu(menus.lookup(name).unwrap()))
        );
    }
    let mut bound = Vec::new();
    keymap.menu_bindings(|keys, id| bound.push((keys.to_vec(), id)));
    assert_eq!(
        bound.len(),
        MENU_KEYS.len() + BROWSER_MENU_KEYS.len(),
        "only the toggles, the Agents, the jejeje, the Flutter, the run, the debug and the web menus have a key"
    );
}

#[test]
fn the_toggling_heads_show_a_state_and_the_others_none() {
    let registry = commands::registry();
    let menus = built_in_menus(&registry);
    let without = ["delete-trailing-whitespace", "toggle-theme"];
    for head in built_in(&menus, "toggles").heads() {
        let HeadAction::Command(id) = head.action else {
            unreachable!()
        };
        let command = registry.get(id).unwrap();
        assert_eq!(
            command.state.is_some(),
            !without.contains(&command.name),
            "{}",
            command.name
        );
    }
}

#[test]
fn the_theme_note_names_the_theme_in_the_same_width_for_every_theme() {
    let themes = oso_render::theme::sources();
    let names: Vec<(&'static str, &'static str)> =
        themes.iter().map(|theme| (theme.name(), "dark")).collect();
    let longest = names.iter().map(|(name, _)| cells_of(name)).max();
    assert_eq!(longest, Some(THEME_NOTE_CELLS));
    let menus = built_in_menus(&commands::registry());
    let toggles = built_in(&menus, "toggles");
    let theme_head = toggles
        .heads()
        .iter()
        .position(|head| head.label == THEME_LABEL)
        .unwrap();
    let open = Open::new(Arc::clone(toggles));
    for index in 0..names.len() {
        let mut editor = Editor::default();
        editor.set_themes(names.clone(), index);
        let notes = describe_toggles(&editor, &open);
        assert_eq!(notes.heads.len(), 1);
        let note = notes.get(theme_head).unwrap();
        assert_eq!(note.text.trim_end(), names[index].0);
        assert_eq!(cells_of(&note.text), THEME_NOTE_CELLS);
        assert!(note.unavailable.is_none() && !note.hidden);
    }
    // With no themes there is nothing to say.
    assert!(describe_toggles(&Editor::default(), &open).heads.is_empty());
}

#[test]
fn no_head_names_a_dev_command() {
    // Dev commands are named `dev-…` (`commands/dev_tools.rs`), and a menu a release build
    // ships must not differ in a dev build.
    for menu in every_built_in() {
        for (_, heads) in menu.groups {
            for head in *heads {
                assert!(!head.command.starts_with("dev-"), "{}", head.command);
            }
        }
    }
}

/// Outside a session's terminal, the Agents menu dims pinning and archiving, which act on the
/// session in front, and leaves stopping, which also acts on a row of the pane (ADR 0143).
#[test]
fn the_agents_menu_dims_the_session_s_own_heads_with_no_session_in_front() {
    let registry = commands::registry();
    let menus = built_in_menus(&registry);
    let open = Open::new(Arc::clone(built_in(&menus, "agents")));
    let notes = agents_menu(&Editor::default(), &open);
    let dim: Vec<&str> = open
        .definition()
        .heads()
        .iter()
        .enumerate()
        .filter(|(index, _)| {
            notes
                .get(*index)
                .is_some_and(|note| note.unavailable.is_some())
        })
        .map(|(_, head)| head.label.as_str())
        .collect();
    assert_eq!(dim, [PIN_LABEL, ARCHIVE_LABEL]);
}

/// From a window docked under a session's transcript, as its composer is, the session in front
/// is the transcript's: no head is dim (ADR 0170, "Session commands from a docked window").
#[test]
fn the_agents_menu_dims_nothing_in_a_window_docked_under_a_session() {
    use oso_core::buffer::Buffer;
    use oso_core::frame::FrameSize;
    use oso_core::window::DockSlot;

    let registry = commands::registry();
    let menus = built_in_menus(&registry);
    let open = Open::new(Arc::clone(built_in(&menus, "agents")));
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", ""));
    editor.set_frame_size(FrameSize {
        rows: 30,
        columns: 80,
    });
    let host = editor.add_native_session_buffer("*claude: s*");
    editor.show(host);
    editor.set_hosts_session(host, true);
    let composer = editor.add_buffer(Buffer::from_text("*compose: s*", ""));
    editor.set_dock(host, DockSlot::Composer, Some(composer));
    let window = editor.dock_window(host, DockSlot::Composer).unwrap();
    editor.select_window(window);
    let notes = agents_menu(&editor, &open);
    let dim = (0..open.definition().heads().len())
        .filter(|index| {
            notes
                .get(*index)
                .is_some_and(|note| note.unavailable.is_some())
        })
        .count();
    assert_eq!(dim, 0);
}

#[test]
fn the_graph_filter_menu_names_each_value_set() {
    use crate::commands::vcs::graph::filters::{MESSAGE_LABEL, SINCE_LABEL, describe};
    use oso_core::editor::GraphFilters;
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let buffer = editor.add_git_graph(project, "*graph: p*");
    editor.show(buffer);
    let menus = built_in_menus(&commands::registry());
    let menu = built_in(&menus, "graph-filter");
    let open = Open::new(Arc::clone(menu));
    assert!(describe(&editor, &open).heads.is_empty());
    let set = GraphFilters {
        message: Some("x".repeat(30)),
        since: Some("3 days ago".into()),
        no_merges: true,
        ..GraphFilters::default()
    };
    assert!(editor.set_git_graph_filters(buffer, set));
    let notes = describe(&editor, &open);
    let head = |label: &str| (menu.heads().iter()).position(|head| head.label == label);
    let message = notes.get(head(MESSAGE_LABEL).unwrap()).unwrap();
    assert_eq!(message.text, format!("{}…", "x".repeat(24)));
    let since = notes.get(head(SINCE_LABEL).unwrap()).unwrap();
    assert_eq!(since.text, "3 days ago");
    assert_eq!(notes.heads.len(), 2, "a switch shows its state, not a note");
}

/// The page menu, the key card (ADR 0313), in a build with the browser.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod page {
    use oso_core::buffer::{PageLine, PageSecurity};
    use oso_core::editor::Editor;
    use oso_core::key::KeySequence;
    use oso_core::keymap::Binding;
    use oso_core::menu::Open;

    use super::super::web::{PAGE, describe_page};
    use super::super::{PAGE_MENU_KEYS, built_in_menus};
    use super::built_in;
    use crate::{bindings, commands};

    #[test]
    fn the_key_card_s_heads_are_the_page_s_own_keys_and_question_mark_opens_it() {
        for head in PAGE.groups.iter().flat_map(|(_, heads)| *heads) {
            assert!(
                commands::browser::page::KEYS.contains(&(head.keys, head.command)),
                "{} {} is not a page key",
                head.keys,
                head.command
            );
        }
        let registry = commands::registry();
        let keymap = bindings::browser::page_keymap(&registry);
        let menus = built_in_menus(&registry);
        for (keys, name) in PAGE_MENU_KEYS {
            let keys: KeySequence = keys.parse().unwrap();
            assert_eq!(
                keymap.lookup(&keys.0),
                Some(Binding::Menu(menus.lookup(name).unwrap()))
            );
        }
    }

    #[test]
    fn the_key_card_says_the_page_s_security_site_and_path() {
        let registry = commands::registry();
        let menus = built_in_menus(&registry);
        let open = Open::new(built_in(&menus, "page").clone());
        let mut editor = Editor::default();
        assert_eq!(describe_page(&editor, &open).line, None, "not a page");
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        assert_eq!(describe_page(&editor, &open).line, None, "no line yet");
        editor.set_page_line(
            page,
            PageLine {
                security: PageSecurity::Https,
                origin: "example.com".into(),
                path: "/a/b?c".into(),
                title: "A title".into(),
                ..PageLine::default()
            },
        );
        assert_eq!(
            describe_page(&editor, &open).line.as_deref(),
            Some("https  example.com/a/b?c")
        );
    }
}
