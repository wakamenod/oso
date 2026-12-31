//! Scenario tests of the keys of runs, through the [`Dispatcher`] (ADR 0361): the prompt and what
//! it asks the host, the menu on `C-c c`, and the keys of a run's buffer.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on every OS with no
//! window.

use std::path::Path;

#[cfg(unix)]
use oso_core::complete::Candidate;
use oso_core::editor::{DebugRequest, Editor, RunRequest};
use oso_core::kill::FromClipboard;

use super::motion_tests::{at, send};
#[cfg(unix)]
use super::project_tests::in_oso;

fn prompt_label(editor: &Editor) -> Option<String> {
    editor.prompt().map(|prompt| prompt.label().to_owned())
}

#[test]
fn compile_s_prompt_says_where_it_runs_and_a_prefix_changes_it() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/work/shop/src".into());
    let root = Path::new("/work/shop");
    // In the run's own buffer the root is the run's.
    let run = editor.begin_run(root, root, "make", false);
    editor.show(run);
    for keys in ["C-x p c", "C-c c c"] {
        send(&mut d, &mut editor, keys);
        assert_eq!(
            prompt_label(&editor).as_deref(),
            Some("Run in /work/shop: ")
        );
        send(&mut d, &mut editor, "C-g");
    }
    editor.show(buffer);
    send(&mut d, &mut editor, "C-u C-x p c");
    let label = prompt_label(&editor);
    assert_eq!(label.as_deref(), Some("Run in /work/shop/src: "));
}

#[cfg(unix)]
#[test]
fn an_empty_answer_runs_the_last_command() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/w".into());
    let asked = |row: bool| RunRequest::Compile {
        buffer,
        command: "make".into(),
        here: false,
        secret: false,
        row,
    };
    send(&mut d, &mut editor, "C-x p c RET");
    assert_eq!(editor.take_run_requests(), [], "none yet");
    send(&mut d, &mut editor, "C-x p c m a k e RET");
    assert_eq!(editor.take_run_requests(), [asked(false)]);
    editor.begin_run(Path::new("/w"), Path::new("/w"), "make", false);
    send(&mut d, &mut editor, "C-x p c RET");
    assert_eq!(editor.take_run_requests(), [asked(true)]);
}

/// The rows that the open prompt lists, or `None` for one with no list.
fn rows(editor: &Editor) -> Option<Vec<String>> {
    let rows = editor.prompt()?.candidates()?;
    Some((rows.shown(20)).map(|(_, row)| row.text().into()).collect())
}

#[cfg(unix)]
#[test]
fn what_is_typed_runs_and_an_earlier_command_only_once_moved_to() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/w".into());
    let root = Path::new("/w");
    editor.begin_run(Path::new("/other"), root, "make other", false);
    for command in ["just check", "just ci"] {
        editor.begin_run(root, root, command, false);
    }
    let mut ran = |keys: &str| {
        send(&mut d, &mut editor, "C-x p c");
        assert_eq!(rows(&editor).unwrap(), ["just ci", "just check"]);
        send(&mut d, &mut editor, keys);
        match &editor.take_run_requests()[..] {
            [RunRequest::Compile { command, row, .. }] => (command.clone(), *row),
            other => panic!("{other:?}"),
        }
    };
    let (row, typed) = (
        |text: &str| (text.into(), true),
        |text: &str| (text.into(), false),
    );
    assert_eq!(ran("RET"), row("just ci"));
    assert_eq!(ran("C-n RET"), row("just check"));
    // Both rows match, and neither stands in for it.
    assert_eq!(ran("j u s t SPC c RET"), typed("just c"));
    assert_eq!(ran("j u s t SPC c C-n RET"), row("just ci"));
    // The answer's text is the person's own, also when it reads as a row: typed whole, or put
    // there by a key, edited or not.
    assert_eq!(ran("j u s t SPC c i RET"), typed("just ci"));
    assert_eq!(ran("TAB RET"), typed("just ci"));
    assert_eq!(ran("TAB x RET"), typed("just cix"));
}

/// While a file that may hold secrets shows, the prompt has no list, and an empty answer still takes
/// the last command as the one that ran, not as text. What a key puts there is text.
#[cfg(unix)]
#[test]
fn an_empty_answer_with_no_list_is_the_last_command_as_it_ran() {
    let (mut d, mut editor) = in_oso(Some(""));
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    editor.begin_run(&root, &root, "cd web && npm run test", false);
    editor.show(buffer);
    assert!(editor.shows_secret(), "the file was not looked at yet");
    let mut ran = |keys: &str| {
        send(&mut d, &mut editor, "C-x p c");
        assert_eq!(rows(&editor), None);
        send(&mut d, &mut editor, keys);
        match &editor.take_run_requests()[..] {
            [RunRequest::Compile { command, row, .. }] => (command.clone(), *row),
            other => panic!("{other:?}"),
        }
    };
    let last = "cd web && npm run test";
    assert_eq!(ran("RET"), (last.into(), true));
    assert_eq!(ran("M-n RET"), (last.into(), false));
    assert_eq!(ran("m a k e RET"), ("make".into(), false));
}

/// The one row that shows a command for tests is what an empty answer runs, not the last command, also
/// while a file that may hold secrets shows.
#[cfg(unix)]
#[test]
fn a_row_shown_alone_is_what_an_empty_answer_runs() {
    let (mut d, mut editor) = in_oso(Some(""));
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    editor.begin_run(&root, &root, "make", false);
    editor.show(buffer);
    assert!(editor.shows_secret(), "the file was not looked at yet");
    for (keys, command, row) in [
        ("RET", "cargo test --lib", true),
        ("m a k e RET", "make", false),
    ] {
        send(&mut d, &mut editor, "C-x p c");
        let prompt = editor.prompt().unwrap().id();
        let shown = Candidate::new("cargo test --lib", "", "Cargo.toml");
        assert!(editor.list_under_text(prompt, [shown].into(), true));
        send(&mut d, &mut editor, keys);
        match &editor.take_run_requests()[..] {
            [
                RunRequest::Compile {
                    command: ran,
                    row: of,
                    ..
                },
            ] => {
                assert_eq!((ran.as_str(), *of), (command, row));
            }
            other => panic!("{other:?}"),
        }
    }
}

/// The prompt asks for what the files offer only in a trusted project, with no secret in view, not
/// with a prefix argument, nor when the last command is one that the prompt cannot list.
#[cfg(unix)]
#[test]
fn what_the_files_offer_is_asked_for_only_in_a_trusted_project() {
    let (mut d, mut editor) = in_oso(Some(""));
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    let mut asked = |editor: &mut Editor, keys: &str| {
        send(&mut d, editor, keys);
        let prompt = editor.prompt().unwrap().id();
        send(&mut d, editor, "C-g");
        match &editor.take_run_requests()[..] {
            [] => false,
            [RunRequest::Offer { prompt: of, .. }] => *of == prompt,
            other => panic!("{other:?}"),
        }
    };
    assert!(!asked(&mut editor, "C-x p c"));
    let id = editor.tiled().1.project().unwrap();
    assert!(editor.trust_project(id, false).is_err(), "it asks first");
    editor.trust_project(id, true).unwrap();
    assert!(
        !asked(&mut editor, "C-x p c"),
        "the file shown may hold secrets yet"
    );
    let file = std::path::PathBuf::from("/home/me/src/oso/a.rs");
    editor
        .buffer_mut(buffer)
        .unwrap()
        .judge_secret(Some(&[file]));
    assert!(asked(&mut editor, "C-x p c"));
    assert!(!asked(&mut editor, "C-u C-x p c"));
    editor.begin_run(&root, &root, "TOKEN=hunter2 make", true);
    editor.show(buffer);
    assert!(!asked(&mut editor, "C-x p c"));
    editor.begin_run(&root, &root, "make", false);
    editor.show(buffer);
    assert!(asked(&mut editor, "C-x p c"));
}

/// The prompt of a project that is not trusted says what would list more, until the next key: not where an empty answer
/// runs a command that the prompt would then not show, in no project, nor once it is trusted.
#[cfg(unix)]
#[test]
fn the_prompt_of_a_restricted_project_says_that_trust_lists_more() {
    let (mut d, mut editor) = in_oso(Some(""));
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    let file = std::path::PathBuf::from("/home/me/src/oso/a.rs");
    (editor.buffer_mut(buffer).unwrap()).judge_secret(Some(&[file]));
    let said = |editor: &Editor| editor.prompt().unwrap().message().map(str::to_owned);
    let mut opened = |editor: &mut Editor| {
        send(&mut d, editor, "C-x p c");
        let at_first = said(editor);
        send(&mut d, editor, "m");
        assert_eq!(said(editor), None, "a key ends it");
        send(&mut d, editor, "C-g");
        at_first
    };
    let hint = Some("M-x trust-project lists more".to_owned());
    assert_eq!(opened(&mut editor), hint);
    editor.begin_run(&root, &root, "make", false);
    editor.show(buffer);
    assert_eq!(opened(&mut editor), hint, "the last command is a row");
    editor.begin_run(&root, &root, "TOKEN=hunter2 make", true);
    editor.show(buffer);
    assert_eq!(opened(&mut editor), None);
    editor.begin_run(&root, &root, "make", false);
    editor.show(buffer);
    let id = editor.tiled().1.project().unwrap();
    assert!(editor.trust_project(id, false).is_err(), "it asks first");
    editor.trust_project(id, true).unwrap();
    assert_eq!(opened(&mut editor), None);
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let alone = editor.window().buffer();
    editor.set_buffer_directory(alone, "/w".into());
    send(&mut d, &mut editor, "C-x p c");
    assert_eq!(said(&editor), None, "no project");
}

/// The debugger's prompt asks for the project's programs as `compile`'s does (ADR 0371).
#[cfg(unix)]
#[test]
fn the_project_s_programs_are_asked_for_only_in_a_trusted_project() {
    let (mut d, mut editor) = in_oso(Some(""));
    let buffer = editor.window().buffer();
    let mut asked = |editor: &mut Editor| {
        send(&mut d, editor, "C-c b d");
        let prompt = editor.prompt().unwrap().id();
        send(&mut d, editor, "C-g");
        match &editor.take_debug_requests()[..] {
            [] => false,
            [DebugRequest::Offer { prompt: of, .. }] => *of == prompt,
            other => panic!("{other:?}"),
        }
    };
    let id = editor.tiled().1.project().unwrap();
    let file = std::path::PathBuf::from("/home/me/src/oso/a.rs");
    let judge = |editor: &mut Editor| {
        let shown = editor.buffer_mut(buffer).unwrap();
        shown.judge_secret(Some(std::slice::from_ref(&file)));
    };
    judge(&mut editor);
    assert!(!asked(&mut editor));
    assert!(editor.trust_project(id, false).is_err(), "it asks first");
    editor.trust_project(id, true).unwrap();
    judge(&mut editor);
    assert!(asked(&mut editor));
}

#[test]
fn a_command_with_a_secret_leaves_the_prompt_with_no_rows_and_no_default() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/w".into());
    let root = Path::new("/w");
    editor.begin_run(root, root, "make", false);
    editor.begin_run(root, root, "TOKEN=hunter2 make", true);
    // An empty answer never runs the one before it in its place.
    send(&mut d, &mut editor, "C-x p c");
    assert_eq!(rows(&editor), None);
    send(&mut d, &mut editor, "RET");
    assert_eq!(editor.take_run_requests(), []);
    editor.begin_run(root, root, "make", false);
    send(&mut d, &mut editor, "C-x p c");
    assert_eq!(rows(&editor).unwrap(), ["make"]);
}

#[test]
fn the_keys_of_errors_and_of_a_run_s_buffer_ask_the_host() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    let step = |count| RunRequest::Step { buffer, count };
    send(&mut d, &mut editor, "C-x ` C-c c n C-c c p C-u 3 C-x `");
    let asked = editor.take_run_requests();
    assert_eq!(asked, [step(1), step(1), step(-1), step(3)]);
    send(&mut d, &mut editor, "C-c c 1 C-c c r C-c c k C-c c v");
    assert_eq!(
        editor.take_run_requests(),
        [
            RunRequest::First { buffer },
            RunRequest::Again {
                buffer,
                edit: false
            },
            RunRequest::Kill { buffer },
            RunRequest::Show { buffer },
        ]
    );
    let run = editor.begin_run(Path::new("/w"), Path::new("/w"), "make", false);
    editor.show(run);
    send(&mut d, &mut editor, "g C-c C-k");
    assert_eq!(
        editor.take_run_requests(),
        [
            RunRequest::Again {
                buffer: run,
                edit: false
            },
            RunRequest::Kill { buffer: run },
        ]
    );
    send(&mut d, &mut editor, "q");
    assert_eq!(editor.window().buffer(), buffer);
}

/// `C-c b e` and `C-c b x`, and in the debugger's window `e`, `g` and `d` with the cursor's row (ADR 0371).
#[test]
fn the_keys_of_values_ask_the_host_and_an_expression_goes_as_typed_or_not_at_all() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    let buffer = editor.window().buffer();
    send(&mut d, &mut editor, "C-c b e C-c b x n * 2 RET");
    let work_out = DebugRequest::WorkOut {
        buffer,
        text: "n*2".into(),
    };
    assert_eq!(
        editor.take_debug_requests(),
        [DebugRequest::Look { buffer }, work_out]
    );
    send(&mut d, &mut editor, "C-c b x SPC RET");
    assert_eq!(editor.take_debug_requests(), [], "an empty one");
    let window = editor.add_debug_window(Path::new("/w"));
    editor.write_debug_window(window, "stopped\nAsked\n  n  5\n", &[]);
    editor.show(window);
    send(&mut d, &mut editor, "M-< C-n C-n e g d");
    let (buffer, row) = (window, 2);
    assert_eq!(
        editor.take_debug_requests(),
        [
            DebugRequest::Look { buffer },
            DebugRequest::AskAgain { buffer, row },
            DebugRequest::Forget { buffer, row },
        ]
    );
}

/// What was cut out of a file that may hold secrets is given to no debugger.
#[test]
fn an_expression_from_a_secret_file_is_not_sent() {
    let (mut d, mut editor) = at("alpha\n", &[0]);
    for secret in [false, true] {
        editor.kill_new("hunter", secret);
        send(&mut d, &mut editor, "C-c b x C-y");
        assert!(d.take_clipboard_request().is_some());
        d.clipboard_answered(&mut editor, &FromClipboard::Own);
        send(&mut d, &mut editor, "RET");
        assert_eq!(editor.take_debug_requests().len(), usize::from(!secret));
    }
    // By this name a restart leaves out what was typed there.
    let history = editor
        .histories()
        .find(|(name, _)| *name == "debug-work-out");
    let typed: Vec<&str> = history
        .map(|(_, typed)| typed.collect())
        .unwrap_or_default();
    assert_eq!(typed, ["hunter"], "the first one alone");
}
