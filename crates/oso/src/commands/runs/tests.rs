//! Tests of the commands of runs (ADR 0361): what they ask of the host, and the moves in a run's
//! buffer.
//!
//! Must not depend on: the host's threads or processes; the requests are only looked at.

use std::path::Path;

#[cfg(unix)]
use oso_core::command::Invocation;
use oso_core::command::Prefix;
use oso_core::editor::{RunFailure, RunPlace, RunSeverity, RunText, RunView, TestsAsked};

use super::*;
use crate::commands::tests::{cursor, editor, run};

#[cfg(unix)]
fn compiled(editor: &mut Editor, answer: &str, args: Args) -> Vec<RunRequest> {
    let registry = crate::commands::registry();
    let id = registry.lookup(COMPILE).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        ..Invocation::default()
    };
    (registry.execute(id, &mut Ctx::invoked(editor, invocation), args)).unwrap();
    editor.take_run_requests()
}

#[cfg(unix)]
#[test]
fn compile_asks_for_the_person_s_words_whole_and_a_prefix_says_where() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    let asked = |here| {
        [RunRequest::Compile {
            buffer,
            command: "just ci && echo 'a b' &".into(),
            here,
            secret: false,
            row: false,
        }]
    };
    let words = "just ci && echo 'a b' &";
    let prefix = Args::with_prefix(Some(Prefix::Universal(4)));
    assert_eq!(compiled(&mut editor, words, Args::NONE), asked(false));
    assert_eq!(compiled(&mut editor, words, prefix), asked(true));
    assert_eq!(compiled(&mut editor, "  ", Args::NONE), []);
}

#[test]
fn the_other_commands_ask_the_host() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    for (name, args, request) in [
        (
            "recompile",
            Args::NONE,
            RunRequest::Again {
                buffer,
                edit: false,
            },
        ),
        (
            "recompile",
            Args::numeric(4),
            RunRequest::Again { buffer, edit: true },
        ),
        (
            "run-test-at-point",
            Args::NONE,
            RunRequest::Test {
                buffer,
                which: TestsAsked::AtPoint,
                show: false,
            },
        ),
        (
            "run-test-file",
            Args::numeric(4),
            RunRequest::Test {
                buffer,
                which: TestsAsked::File,
                show: true,
            },
        ),
        (
            "run-test-all",
            Args::NONE,
            RunRequest::Test {
                buffer,
                which: TestsAsked::All,
                show: false,
            },
        ),
        ("kill-compilation", Args::NONE, RunRequest::Kill { buffer }),
        ("run-show", Args::NONE, RunRequest::Show { buffer }),
        (
            "next-error",
            Args::NONE,
            RunRequest::Step { buffer, count: 1 },
        ),
        (
            "next-error",
            Args::numeric(-2),
            RunRequest::Step { buffer, count: -2 },
        ),
        (
            "previous-error",
            Args::numeric(3),
            RunRequest::Step { buffer, count: -3 },
        ),
        (
            "previous-error",
            Args::numeric(isize::MIN),
            RunRequest::Step {
                buffer,
                count: isize::MAX,
            },
        ),
        ("first-error", Args::NONE, RunRequest::First { buffer }),
        (REPLACE, Args::NONE, RunRequest::Replace),
    ] {
        assert_eq!(run(&mut editor, name, args).0, Ok(()), "{name}");
        assert_eq!(editor.take_run_requests(), [request], "{name}");
    }
}

/// The command that reads the session does nothing of its own: only its prompt gives it an answer.
#[test]
fn a_run_is_sent_by_its_key_and_not_from_the_minibuffer() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    for (args, whole) in [(Args::NONE, false), (Args::numeric(4), true)] {
        assert_eq!(run(&mut editor, "run-send", args).0, Ok(()));
        let asked = RunRequest::Send { buffer, whole };
        assert_eq!(editor.take_run_requests(), [asked]);
    }
    assert!(run(&mut editor, SEND_TO, Args::NONE).0.is_err());
    editor.ask("Sure?", REPLACE).unwrap();
    for name in ["run-send", SEND_TO] {
        assert!(run(&mut editor, name, Args::NONE).0.is_err(), "{name}");
    }
    assert!(editor.take_run_requests().is_empty());
}

#[test]
fn the_prompt_names_the_root_and_offers_the_last_command_but_no_secret_one() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, "/work/shop".into());
    assert_eq!(
        prompt_label(&editor, COMPILE, false).as_deref(),
        Some("Run in /work/shop: ")
    );
    assert_eq!(prompt_label(&editor, "recompile", false), None);
    assert_eq!(prompt_default(&editor, COMPILE), None);
    let root = Path::new("/work/shop");
    editor.begin_run(root, root, "just ci", false);
    assert_eq!(prompt_default(&editor, COMPILE).as_deref(), Some("just ci"));
    editor.begin_run(root, root, "TOKEN=x just ci", true);
    assert_eq!(prompt_default(&editor, COMPILE), None);
}

#[test]
fn a_run_s_lines_are_gone_by_and_opened() {
    let mut editor = editor("text");
    for name in ["compile-goto-error", "compilation-next-error"] {
        let said = Err("Not in a run's output".to_owned());
        assert_eq!(run(&mut editor, name, Args::NONE).0, said);
    }
    let root = Path::new("/w");
    let id = editor.begin_run(root, root, "make", false);
    let text = "$ make\na.c:1: error\nok\n";
    editor.append_run_text(
        id,
        RunText {
            text: text.into(),
            places: vec![RunPlace {
                directory: None,
                trace: None,
                range: Some(7..12),
                severity: RunSeverity::Error,
                path: "a.c".into(),
                line: 1,
                column: None,
            }],
            words: Vec::new(),
        },
    );
    editor.show(id);
    editor.current_mut().0.selections = SelectionSet::new(0);
    let said = Err("This line names no place in a file".to_owned());
    assert_eq!(run(&mut editor, "compile-goto-error", Args::NONE).0, said);
    let (went, effects) = run(&mut editor, "compilation-next-error", Args::NONE);
    assert_eq!((went, effects.redraw), (Ok(()), true));
    assert_eq!(cursor(&editor), 7);
    let (went, effects) = run(&mut editor, "compilation-next-error", Args::NONE);
    assert_eq!(
        (went, effects.redraw),
        (Err("No later place".into()), false)
    );
    assert_eq!(run(&mut editor, "compile-goto-error", Args::NONE).0, Ok(()));
    let visit = |again| RunRequest::Visit {
        run: id,
        place: 0,
        again,
    };
    assert_eq!(editor.take_run_requests(), [visit(false)]);
    let prefix = Args::with_prefix(Some(Prefix::Universal(4)));
    assert_eq!(run(&mut editor, "compile-goto-error", prefix).0, Ok(()));
    assert_eq!(editor.take_run_requests(), [visit(true)]);
    editor.current_mut().0.selections = SelectionSet::new(text.len());
    let (went, _) = run(&mut editor, "compilation-previous-error", Args::NONE);
    assert_eq!((went, cursor(&editor)), (Ok(()), 7));
}

#[test]
fn a_pick_asks_the_host_only_with_the_prompt_s_answer() {
    let mut editor = editor("text");
    let registry = crate::commands::registry();
    let id = registry.lookup(super::PICK).unwrap();
    let invocation = oso_core::command::Invocation {
        answer: Some("src/a.c"),
        ..oso_core::command::Invocation::default()
    };
    let mut ctx = Ctx::invoked(&mut editor, invocation);
    registry.execute(id, &mut ctx, Args::NONE).unwrap();
    let pick = RunRequest::Pick("src/a.c".to_owned());
    assert_eq!(editor.take_run_requests(), [pick]);
    let refused = run(&mut editor, super::PICK, Args::NONE).0;
    assert_eq!(refused, Err("No file picked".to_owned()));
    assert!(editor.take_run_requests().is_empty());
}

#[test]
fn the_keys_of_the_question_about_unsaved_files_answer_it_and_nothing_else_does() {
    let mut editor = editor("text");
    let registry = crate::commands::registry();
    let id = registry.lookup(super::UNSAVED).unwrap();
    let keys: Vec<char> = super::UNSAVED_ANSWERS.iter().map(|a| a.key).collect();
    assert_eq!(keys, ['y', 'n']);
    for (key_char, confirmed, asked) in [
        (Some('y'), true, vec![RunRequest::Unsaved { save: true }]),
        (Some('n'), true, vec![RunRequest::Unsaved { save: false }]),
        // `M-x` with no question, and a key it is bound to.
        (None, false, vec![]),
        (Some('y'), false, vec![]),
    ] {
        let invocation = oso_core::command::Invocation {
            confirmed,
            key_char,
            ..oso_core::command::Invocation::default()
        };
        let mut ctx = Ctx::invoked(&mut editor, invocation);
        registry.execute(id, &mut ctx, Args::NONE).unwrap();
        assert_eq!(editor.take_run_requests(), asked, "{key_char:?}");
    }
}

#[test]
fn in_the_failed_tests_the_keys_go_by_them_and_ask_for_their_place_or_the_output() {
    let mut editor = editor("text");
    let root = Path::new("/work/shop");
    let run_buffer = editor.begin_run(root, root, "cargo test", false);
    let failure = |start, place| RunFailure {
        start,
        place,
        line: String::new(),
    };
    let view = RunView {
        text: "2 failed\n\na\nwhy\n\nb\nwhy\n".into(),
        marks: Vec::new(),
        failures: vec![failure(10, Some(3)), failure(17, None)],
    };
    let view = editor.write_run_view(run_buffer, view).unwrap();
    editor.show(view);
    let mut go = |name, said: Result<(), &str>, at| {
        let (result, _) = run(&mut editor, name, Args::NONE);
        assert_eq!(
            result.map_err(|e| e.to_string()),
            said.map_err(str::to_owned)
        );
        assert_eq!(cursor(&editor), at, "{name}");
        editor.take_run_requests()
    };
    go(
        "compilation-previous-error",
        Err("No earlier test that failed"),
        0,
    );
    let asked = go("compile-goto-error", Ok(()), 0);
    let visit = RunRequest::Visit {
        run: run_buffer,
        place: 3,
        again: false,
    };
    assert_eq!(asked, [visit]);
    go("compilation-next-error", Ok(()), 10);
    go("compilation-next-error", Ok(()), 17);
    go(
        "compilation-next-error",
        Err("No later test that failed"),
        17,
    );
    go(
        "compile-goto-error",
        Err("This test told no place in a file"),
        17,
    );
    let asked = go("run-toggle-output", Ok(()), 17);
    assert!(matches!(asked[..], [RunRequest::Turn { .. }]));
    go("compilation-previous-error", Ok(()), 10);
}

/// As Emacs's minor modes: with no argument it toggles, and one that is not positive turns it off.
#[test]
fn the_tests_at_each_save_are_asked_for_on_or_off() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    let root = editor.run_root(buffer);
    let mut asks = |was, args| {
        editor.set_tests_on_save(&root, was);
        run(&mut editor, "run-on-save-mode", args).0.unwrap();
        editor.take_run_requests()
    };
    let to = |on| [RunRequest::OnSave { buffer, on }];
    assert_eq!(asks(false, Args::NONE), to(true));
    assert_eq!(asks(true, Args::NONE), to(false));
    assert_eq!(asks(true, Args::numeric(1)), to(true));
    assert_eq!(asks(false, Args::numeric(0)), to(false));
}
