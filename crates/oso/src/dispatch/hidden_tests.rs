//! Commands and menus the host hides until their feature is set up, through the
//! [`Dispatcher`] (ADR 0191): `M-x`, `where-is`, `describe-key`, `open-menu` and the agent
//! channel leave them out, their default keys are unbound, and nothing runs them. Stand-in
//! names, so that what is told here holds whichever feature hides them.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU.

use std::sync::Arc;

use oso_core::buffer::Buffer;
use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::{Editor, Status};
use oso_core::keymap::Keymap;

use super::Dispatcher;
use super::Given;
use super::terminal_tests::{keys, send};
use crate::{bindings, channel, commands};

const CAPTURE: &str = "stand-in-capture";
const TASKS: &str = "stand-in-tasks";

fn ran(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    ctx.editor.echo("stand-in ran");
    Ok(())
}

/// The default commands and keys, with two stand-ins on `C-c z c` and `C-c z p`, a prefix
/// of their own as enghi's `C-c n` is (`enghi_tests` has its key). The
/// second only looks, so that the agent channel's refusal of it comes from its being hidden.
fn stand_ins() -> (Dispatcher, Editor) {
    let mut registry = commands::registry();
    for (name, reach) in [(CAPTURE, Reach::Person), (TASKS, Reach::Look)] {
        let command = Command {
            name,
            doc: "A stand-in for a feature's command.",
            args: ArgSpec::None,
            reach,
            run: ran,
            state: None,
        };
        registry.register(command).unwrap();
    }
    let mut global = bindings::global_keymap(&registry);
    for (spelled, name) in [("C-c z c", CAPTURE), ("C-c z p", TASKS)] {
        global
            .bind(&keys(spelled), registry.lookup(name).unwrap())
            .unwrap();
    }
    let editor = Editor::with_buffer(Buffer::from_text("notes.txt", "abc\n"));
    (Dispatcher::with(registry, global), editor)
}

fn hide(editor: &mut Editor, names: &[&'static str]) {
    editor.set_hidden_commands(Arc::from(names));
}

fn echo(editor: &Editor) -> String {
    let mut status = Status::default();
    editor.status_into(editor.tiled().0.id(), &mut status);
    status.echo
}

fn m_x_lists(dispatcher: &Dispatcher, editor: &Editor, name: &str) -> Option<String> {
    let items = dispatcher.command_candidates(editor);
    let found = items.iter().find(|item| item.text() == name);
    found.map(|item| item.binding().to_owned())
}

#[test]
fn m_x_leaves_out_a_hidden_command_and_lists_it_with_its_key_once_shown() {
    let (mut dispatcher, mut editor) = stand_ins();
    hide(&mut editor, &[CAPTURE, TASKS]);
    // Before any input, and after one.
    assert_eq!(m_x_lists(&dispatcher, &editor, CAPTURE), None);
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(m_x_lists(&dispatcher, &editor, CAPTURE), None);
    assert_eq!(m_x_lists(&dispatcher, &editor, TASKS), None);
    assert!(m_x_lists(&dispatcher, &editor, "save-buffer").is_some());
    hide(&mut editor, &[TASKS]);
    send(&mut dispatcher, &mut editor, "C-b");
    assert_eq!(
        m_x_lists(&dispatcher, &editor, CAPTURE).as_deref(),
        Some("C-c z c")
    );
    assert_eq!(m_x_lists(&dispatcher, &editor, TASKS), None);
}

#[test]
fn a_hidden_commands_default_keys_are_unbound_until_it_is_shown() {
    let (mut dispatcher, mut editor) = stand_ins();
    hide(&mut editor, &[CAPTURE, TASKS]);
    // With both hidden, `C-c z` binds nothing, so it is no prefix.
    send(&mut dispatcher, &mut editor, "C-c z");
    assert_eq!(echo(&editor), "C-c z is undefined");
    assert!(dispatcher.pending().is_empty());
    send(&mut dispatcher, &mut editor, "c");
    assert_ne!(echo(&editor), "stand-in ran");
    // One shown binds its key again, and only its own.
    hide(&mut editor, &[TASKS]);
    send(&mut dispatcher, &mut editor, "C-c z c");
    assert_eq!(echo(&editor), "stand-in ran");
    send(&mut dispatcher, &mut editor, "C-c z p");
    assert_eq!(echo(&editor), "C-c z p is undefined");
    hide(&mut editor, &[]);
    send(&mut dispatcher, &mut editor, "C-c z p");
    assert_eq!(echo(&editor), "stand-in ran");
}

#[test]
fn a_key_already_pending_when_its_command_is_hidden_runs_nothing() {
    let (mut dispatcher, mut editor) = stand_ins();
    send(&mut dispatcher, &mut editor, "C-c z");
    assert!(!dispatcher.pending().is_empty());
    hide(&mut editor, &[CAPTURE]);
    // The keymap is built again as the key comes, so it is the key that is undefined.
    send(&mut dispatcher, &mut editor, "c");
    assert_eq!(echo(&editor), "C-c z c is undefined");
    assert!(dispatcher.pending().is_empty());
}

#[test]
fn where_is_names_no_key_of_a_hidden_command() {
    let (mut dispatcher, mut editor) = stand_ins();
    assert_eq!(dispatcher.where_is(&editor, CAPTURE), "C-c z c");
    hide(&mut editor, &[CAPTURE]);
    // At once, before an input has unbound the key.
    assert_eq!(
        dispatcher.where_is(&editor, CAPTURE),
        format!("M-x {CAPTURE}")
    );
    send(&mut dispatcher, &mut editor, "C-f");
    assert_eq!(
        dispatcher.where_is(&editor, CAPTURE),
        format!("M-x {CAPTURE}")
    );
    assert_eq!(
        dispatcher.where_is_anywhere(CAPTURE),
        format!("M-x {CAPTURE}")
    );
    assert_eq!(
        dispatcher.where_is_in_composer(CAPTURE),
        format!("M-x {CAPTURE}")
    );
    assert_eq!(dispatcher.where_is(&editor, TASKS), "C-c z p");
}

#[test]
fn a_users_key_to_a_hidden_command_is_undefined_and_describe_key_says_so() {
    let (mut dispatcher, mut editor) = stand_ins();
    let mut user = Keymap::new();
    let capture = dispatcher.registry.lookup(CAPTURE).unwrap();
    user.bind(&keys("C-c z"), capture).unwrap();
    dispatcher.set_user_keymap(user);
    hide(&mut editor, &[CAPTURE]);
    send(&mut dispatcher, &mut editor, "C-c z");
    assert_eq!(echo(&editor), "That key is undefined");
    send(&mut dispatcher, &mut editor, "C-h k C-c z");
    assert_eq!(echo(&editor), "C-c z is undefined");
    // Shown, it runs, and `describe-key` names it.
    hide(&mut editor, &[]);
    send(&mut dispatcher, &mut editor, "C-c z");
    assert_eq!(echo(&editor), "stand-in ran");
    send(&mut dispatcher, &mut editor, "C-h k C-c z");
    let help = editor.current().1.text().to_string();
    assert!(help.starts_with(&format!("C-c z runs the command {CAPTURE}")));
}

#[test]
fn run_command_refuses_a_hidden_command_as_one_that_is_not_there() {
    let (mut dispatcher, mut editor) = stand_ins();
    hide(&mut editor, &[TASKS]);
    let (_, ran) = dispatcher.run_command(&mut editor, TASKS, None);
    assert_eq!(ran, Err(format!("no command named {TASKS:?}")));
    assert_ne!(echo(&editor), "stand-in ran");
    hide(&mut editor, &[]);
    let (_, ran) = dispatcher.run_command(&mut editor, TASKS, None);
    assert_eq!(ran, Ok(()));
}

#[test]
fn the_agent_channel_neither_lists_nor_runs_a_hidden_command() {
    let (mut dispatcher, mut editor) = stand_ins();
    let listed = |dispatcher: &Dispatcher, editor: &Editor| {
        let commands = channel::state::commands(dispatcher.commands(editor));
        let mut names = commands.as_array().unwrap().iter();
        names.any(|command| command["name"] == TASKS)
    };
    assert!(listed(&dispatcher, &editor));
    hide(&mut editor, &[TASKS]);
    assert!(!listed(&dispatcher, &editor));
    let refused = dispatcher.by_reach(&editor, TASKS, Reach::Look).err();
    assert_eq!(
        refused.map(|refused| refused.0),
        Some("no command by that name".to_owned())
    );
    let ran = dispatcher.run_for_agent(&mut editor, TASKS, Given::Nothing, Reach::Look);
    assert_eq!(
        ran.err().map(|refused| refused.0),
        Some("no command by that name".to_owned())
    );
    assert_ne!(echo(&editor), "stand-in ran");
    hide(&mut editor, &[]);
    assert!(dispatcher.by_reach(&editor, TASKS, Reach::Look).is_ok());
}

#[test]
fn a_hidden_menu_is_not_listed_or_opened_and_its_key_is_unbound() {
    let (mut dispatcher, mut editor) = stand_ins();
    let menus = |dispatcher: &Dispatcher, editor: &Editor| {
        let items = dispatcher.menu_candidates(editor);
        items.iter().any(|item| item.text() == "toggles")
    };
    assert!(menus(&dispatcher, &editor));
    hide(&mut editor, &["toggles"]);
    assert!(!menus(&dispatcher, &editor));
    send(&mut dispatcher, &mut editor, "C-c t");
    assert_eq!(echo(&editor), "C-c t is undefined");
    assert!(!dispatcher.menu_open());
    dispatcher.open_menu_named(&mut editor, "toggles");
    assert!(!dispatcher.menu_open());
    // Shown again, its key opens it.
    hide(&mut editor, &[]);
    send(&mut dispatcher, &mut editor, "C-c t");
    assert!(dispatcher.menu_open());
}

#[test]
fn nothing_runs_a_hidden_command_past_the_keys_either() {
    let (mut dispatcher, mut editor) = stand_ins();
    hide(&mut editor, &[CAPTURE]);
    let capture = dispatcher.registry.lookup(CAPTURE).unwrap();
    let invocation = oso_core::command::Invocation::default();
    let (_, ran) = dispatcher.execute(
        &mut editor,
        capture,
        Args::default(),
        invocation,
        super::Step::MayJoin,
    );
    assert_eq!(
        ran.map_err(|e| e.to_string()),
        Err(format!("{CAPTURE}: not set up"))
    );
    assert_ne!(echo(&editor), "stand-in ran");
}

#[test]
fn a_users_key_to_a_hidden_menu_opens_nothing() {
    let (mut dispatcher, mut editor) = stand_ins();
    let toggles = bindings::built_in_menus(&dispatcher.registry)
        .lookup("toggles")
        .unwrap();
    let mut user = Keymap::new();
    user.bind_menu(&keys("C-c z"), toggles).unwrap();
    dispatcher.set_user_keymap(user);
    hide(&mut editor, &["toggles"]);
    send(&mut dispatcher, &mut editor, "C-c z");
    assert!(!dispatcher.menu_open());
    assert_eq!(echo(&editor), "That key is undefined");
    send(&mut dispatcher, &mut editor, "C-h k C-c z");
    assert_eq!(echo(&editor), "C-c z is undefined");
    hide(&mut editor, &[]);
    send(&mut dispatcher, &mut editor, "C-h k C-c z");
    assert_eq!(echo(&editor), "C-c z opens a menu");
}

#[test]
fn enghi_s_task_list_key_is_undefined_until_enghi_is_set_up() {
    let mut dispatcher = Dispatcher::new();
    let mut editor = Editor::with_buffer(Buffer::from_text("notes.txt", "abc\n"));
    hide(&mut editor, &commands::enghi::HIDDEN);
    // With enghi hidden, `C-c n` binds nothing, so it is no prefix.
    send(&mut dispatcher, &mut editor, "C-c n");
    assert_eq!(echo(&editor), "C-c n is undefined");
    assert!(editor.take_enghi_requests().is_empty());
    hide(&mut editor, &[]);
    send(&mut dispatcher, &mut editor, "C-c n p");
    assert_eq!(
        editor.take_enghi_requests(),
        [oso_core::editor::EnghiRequest::TaskList(
            oso_core::editor::TaskListAct::Open
        )]
    );
}
