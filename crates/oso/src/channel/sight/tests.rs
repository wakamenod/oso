//! Tests of what an agent may see (ADR 0294): each kind of window withheld, the holds, the
//! modeline's segments and what of a prompt is told.
//!
//! Must not depend on: a window or a GPU; they build editors by hand.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::editor::{Editor, ServerFace, Status, WaitSign};

use super::{Kind, Now, Seen, buffer_seen, held, modeline};

/// Adds a buffer to an editor.
type Make = fn(&mut Editor) -> BufferId;

/// Each kind of buffer whose window the agent may not see, with the kind it is shown as.
fn withheld_kinds() -> Vec<(Kind, Make)> {
    vec![
        (Kind::Secret, |editor| {
            let env = PathBuf::from("/tmp/.env");
            let mut buffer = Buffer::visiting(env.clone());
            buffer.judge_secret(Some(&[env]));
            editor.add_buffer(buffer)
        }),
        (Kind::Opening, |editor| {
            editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/not-judged.txt")))
        }),
        (Kind::Persons, |editor| {
            let mut buffer = Buffer::from_text("*Session explain*", "theirs");
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        (Kind::Transcript, |editor| {
            editor.add_native_session_buffer("*session*")
        }),
        (Kind::Draft, |editor| {
            let mut buffer = Buffer::from_text("*compose: s*", "draft");
            buffer.set_mode(Mode::Composer);
            buffer.withhold_from_agents();
            editor.add_buffer(buffer)
        }),
        (Kind::Opening, |editor| {
            let mut buffer = Buffer::from_text("opening.txt", "text");
            buffer.set_agent_pending(true);
            editor.add_buffer(buffer)
        }),
        (Kind::Terminal, |editor| {
            editor.add_terminal_buffer("*terminal*")
        }),
        (Kind::Terminal, |editor| {
            let id = editor.add_terminal_buffer("*terminal*");
            editor.set_agent_reads(id, true);
            editor.set_echo_off(id, true);
            id
        }),
        (Kind::Page, |editor| editor.add_page_buffer("page")),
    ]
}

#[test]
fn each_window_withheld_says_its_kind_and_text_s_reason() {
    for (kind, make) in withheld_kinds() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
        let id = make(&mut editor);
        let buffer = editor.buffer(id).unwrap();
        let Seen::Withheld { kind: seen, why } = buffer_seen(buffer) else {
            panic!("{kind:?} is seen");
        };
        assert_eq!(seen, kind);
        assert!(!why.is_empty(), "{kind:?}");
    }
}

#[test]
fn a_file_a_terminal_let_read_and_a_picture_are_read() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    let terminal = editor.add_terminal_buffer("*terminal*");
    editor.set_agent_reads(terminal, true);
    let mut picture = Buffer::from_text("a.png", "");
    picture.set_mode(Mode::Image(oso_core::buffer::ImageFormat::Png));
    let picture = editor.add_buffer(picture);
    let file = editor.current().0.buffer();
    for id in [file, terminal, picture] {
        assert_eq!(buffer_seen(editor.buffer(id).unwrap()), Seen::Read);
    }
}

#[test]
fn the_modeline_gives_only_the_segments_named() {
    let mut status = Status::default();
    status.agent = "Agent  ";
    status.dictation = "● REC  ";
    status.sessions = "● 2  ".into();
    // Who waits is another session's name, which the agent did not ask for (ADR 0315, as amended).
    status.sign = WaitSign::new("fix-login", "approval", 2);
    status.space = "work  ".into();
    status.warnings = "[changed on disk] ".into();
    status.name = "a.rs  ".into();
    status.project = "oso  ".into();
    status.restricted = "restricted  ";
    status.lsp = "lsp".into();
    status.lsp_counts = " E1  ".into();
    status.waits = "waits: server  ".into();
    status.state = "3:4  Rust  utf-8 LF".into();
    status.region = "  2L 7c".into();
    status.page = "Page  site  title".into();
    status.echo = "typed".into();
    let file = Buffer::from_text("a.rs", "");
    // A server that starts, which a person sees by its look alone (ADR 0354).
    let starts = modeline(&status, &file);
    assert!(starts.contains("  lsp starting E1  "), "{starts}");
    status.lsp_face = ServerFace::Plain;
    let shown = modeline(&status, &file);
    assert_eq!(
        shown,
        "[changed on disk] a.rs  oso  restricted  lsp E1  waits: server  3:4  Rust  utf-8 LF"
    );
    // The region's size is get-state's, not the agent's (ADR 0300, Q5).
    for left_out in [
        "Agent",
        "REC",
        "● 2",
        "⚠",
        "fix-login",
        "work",
        "2L 7c",
        "Page",
        "typed",
    ] {
        assert!(!shown.contains(left_out), "{left_out}");
    }
}

#[test]
fn a_terminal_s_modeline_says_its_mode_and_not_its_title() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    let id = editor.add_terminal_buffer("*terminal*");
    let mut status = Status::default();
    status.name = "*terminal*  ".into();
    status.state = "Terminal  ssh host: secret-title".into();
    let shown = modeline(&status, editor.buffer(id).unwrap());
    assert_eq!(shown, "*terminal*  Terminal");
}

#[test]
fn a_person_s_prompt_tells_its_kind_alone() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    editor
        .open_prompt(
            "Find file: ",
            oso_core::minibuffer::Kind::Text { history: None },
        )
        .unwrap();
    let prompt = &editor.prompts()[0];
    let seen = super::prompt(prompt);
    assert!(!seen.by_agent);
    assert_eq!(seen.label, super::Label::Untold);
}

#[test]
fn windows_wait_for_each_thing_whose_text_the_state_never_gives() {
    assert_eq!(held(Now::default()), None);
    let cases = [
        (
            Now {
                secret: true,
                ..Now::default()
            },
            "may hold secrets",
        ),
        (
            Now {
                prompt: true,
                ..Now::default()
            },
            "answering a prompt",
        ),
        (
            Now {
                composing: true,
                ..Now::default()
            },
            "composing",
        ),
        (
            Now {
                kills: true,
                ..Now::default()
            },
            "kills or past prompts",
        ),
    ];
    for (now, said) in cases {
        let why = held(now).unwrap();
        assert!(why.contains(said), "{now:?}: {why}");
    }
}

/// A search in a float of text to read may hold its words, by `C-w`, so its line is not told
/// (ADR 0193).
#[test]
fn a_search_in_a_withheld_float_is_not_told() {
    use oso_core::frame::FloatPlace;
    let mut editor = Editor::default();
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 24,
        columns: 80,
    });
    editor.isearch_begin(false, false);
    editor.isearch_add("typed");
    assert!(super::echo(&editor).unwrap().contains("typed"));
    editor.isearch_exit();
    let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
    editor.set_internal_text(id, "word by word\n");
    editor
        .open_buffer_float(id, FloatPlace::CompletionPlace { rows: 5 })
        .unwrap();
    editor.isearch_begin(false, false);
    editor.isearch_add("word");
    assert_eq!(super::echo(&editor), None);
    editor.isearch_exit();
    assert!(!super::echo(&editor).unwrap().contains("word"));
}

/// A device that has the person's keys reads as at any other time, and holds nothing by itself
/// (ADR 0357, step 4).
#[test]
fn a_device_is_the_persons_whoever_has_the_keys_and_does_not_hide_the_other_windows() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.show(id);
    let seen = |editor: &Editor| match buffer_seen(editor.buffer(id).unwrap()) {
        Seen::Withheld { kind, why } => (kind, why),
        _ => panic!("a device is seen"),
    };
    let before = seen(&editor);
    assert_eq!(before.0, Kind::Persons);
    editor.give_device_keys();
    assert!(editor.shows_secret());
    assert_eq!(seen(&editor), before);
    assert!(!Now::of(&editor).secret);
}

#[test]
fn a_device_with_the_keys_beside_a_buffer_that_may_hold_secrets_holds_the_windows() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    editor.set_frame_size(oso_core::frame::FrameSize {
        rows: 20,
        columns: 80,
    });
    let env = PathBuf::from("/tmp/.env");
    let mut secret = Buffer::visiting(env.clone());
    secret.judge_secret(Some(&[env]));
    let secret = editor.add_buffer(secret);
    editor.show(secret);
    editor
        .split_window(oso_core::frame::Way::Across, false)
        .unwrap();
    let id = editor.add_device("*device: iPhone 17*", "iPhone 17");
    editor.show(id);
    assert!(editor.give_device_keys());
    assert!(held(Now::of(&editor)).is_some());
}

/// A command from a session's composer (ADR 0374): neither it nor what it wrote is in the state, its list
/// of buffers or a picture, which shows only a window that is read; the person's question alone names it.
#[test]
fn a_composers_command_and_its_output_are_told_to_no_agent() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.txt", "a"));
    let id = editor.add_shell_output_buffer("*! s*");
    editor.set_shell_run_command(id, "deploy --now");
    editor.set_shell_running(id, true);
    editor.append_shell_output(id, "wrote this\n");
    editor.echo_withheld_text("deploy --now: finished.");
    let composer = editor.add_internal_buffer("*compose: s*", Mode::Composer);
    editor.buffer_mut(composer).unwrap().withhold_from_agents();
    for shown in [None, Some(id)] {
        if let Some(id) = shown {
            editor.show(id);
        }
        let state = crate::channel::state::state(&editor, None, 0, (&|_| None, None));
        let told = state.to_string();
        assert!(
            !told.contains("deploy") && !told.contains("wrote this"),
            "{told}"
        );
        let listed = state["buffers"].as_array().unwrap();
        assert!(
            listed.iter().all(|buffer| buffer["name"] != "*! s*"),
            "{told}"
        );
    }
    assert!(super::buffers(&editor).all(|(listed, _)| listed != id));
    let seen = buffer_seen(editor.buffer(id).unwrap());
    assert!(matches!(seen, Seen::Withheld { .. }), "{seen:?}");
    assert_eq!(super::echo(&editor), None);
    assert_eq!(editor.shell_run_command(id), Some("deploy --now"));
    editor.set_shell_running(id, false);
    assert_eq!(editor.shell_run_command(id), None);
}
