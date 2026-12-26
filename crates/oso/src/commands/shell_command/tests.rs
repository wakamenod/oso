//! Tests of the shell commands' commands (ADR 0261): what they ask of the host.
//!
//! Must not depend on: the host's threads or processes; the requests are only looked at.

use std::path::PathBuf;

#[cfg(unix)]
use oso_core::buffer::Mode;
#[cfg(unix)]
use oso_core::command::Prefix;
use oso_core::command::{Args, Ctx, ExecuteError, Invocation};
use oso_core::editor::{Editor, ShellCommandRequest};

#[cfg(unix)]
use super::MAX_COMMAND;
use super::{ASYNC_NAME, OUTPUT_NAME, in_background, prompt_label};
use crate::commands::tests::{editor, run};

/// Runs `name` with `answer` read in its prompt and `args`, and what it said if it failed.
fn answered(editor: &mut Editor, name: &str, answer: &str, args: Args) -> Result<(), String> {
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    (registry.execute(id, &mut ctx, args)).map_err(|e| match e {
        ExecuteError::Failed { error, .. } => error.message().to_owned(),
        other => panic!("{other}"),
    })
}

#[cfg(unix)]
const C_U: Args = Args::with_prefix(Some(Prefix::Universal(4)));

#[test]
fn a_trailing_ampersand_runs_the_command_in_the_background_without_it() {
    assert_eq!(in_background("sleep 9 &"), Some("sleep 9".to_owned()));
    assert_eq!(in_background("make&  \t"), Some("make".to_owned()));
    // Unfinished, not in the background.
    assert_eq!(in_background("make &&"), None);
    assert_eq!(in_background("echo a"), None);
}

#[cfg(unix)]
#[test]
fn m_bang_asks_the_host_to_run_the_command_from_the_buffer() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    assert_eq!(
        answered(&mut editor, "shell-command", "ls -l", Args::NONE),
        Ok(())
    );
    assert_eq!(
        editor.take_shell_command_requests(),
        [ShellCommandRequest::Run {
            buffer,
            command: "ls -l".into(),
            places: None
        }]
    );
    assert_eq!(
        answered(&mut editor, "shell-command", "make &", Args::NONE),
        Ok(())
    );
    assert_eq!(
        editor.take_shell_command_requests(),
        [ShellCommandRequest::Async {
            buffer,
            command: "make".into()
        }]
    );
    assert_eq!(
        answered(
            &mut editor,
            "async-shell-command",
            "tail -f log &",
            Args::NONE
        ),
        Ok(())
    );
    assert_eq!(
        editor.take_shell_command_requests(),
        [ShellCommandRequest::Async {
            buffer,
            command: "tail -f log".into()
        }]
    );
}

#[cfg(unix)]
#[test]
fn an_empty_command_runs_nothing_and_a_long_one_is_refused() {
    let mut editor = editor("text");
    assert_eq!(
        answered(&mut editor, "shell-command", " \t", Args::NONE),
        Ok(())
    );
    let long = "x".repeat(MAX_COMMAND + 1);
    assert_eq!(
        answered(&mut editor, "async-shell-command", &long, Args::NONE),
        Err("A shell command is at most 64 KiB".into())
    );
    assert!(editor.take_shell_command_requests().is_empty());
}

#[cfg(unix)]
#[test]
fn c_u_m_bang_holds_the_places_and_refuses_a_read_only_buffer_before_anything_runs() {
    let mut editor = editor("text");
    assert_eq!(answered(&mut editor, "shell-command", "date", C_U), Ok(()));
    let requests = editor.take_shell_command_requests();
    let [
        ShellCommandRequest::Run {
            places: Some(places),
            ..
        },
    ] = &requests[..]
    else {
        panic!("{requests:?}");
    };
    assert_eq!(places.buffer(), editor.window().buffer());
    let listing = editor.add_internal_buffer("*listing*", Mode::Directory);
    editor.show(listing);
    assert_eq!(
        answered(&mut editor, "shell-command", "date", C_U),
        Err("Buffer is read-only".into())
    );
    assert!(editor.take_shell_command_requests().is_empty());
}

#[cfg(windows)]
#[test]
fn windows_says_it_has_no_shell_commands_yet() {
    let mut editor = editor("text");
    assert_eq!(
        answered(&mut editor, "shell-command", "dir", Args::NONE),
        Err("Shell commands are not supported on Windows yet".into())
    );
    assert!(editor.take_shell_command_requests().is_empty());
}

#[test]
fn the_prompt_names_the_directory_the_command_runs_in() {
    let mut editor = editor("text");
    let buffer = editor.window().buffer();
    editor.set_buffer_directory(buffer, PathBuf::from("/w/notes"));
    let label = prompt_label(&editor, "shell-command").unwrap();
    assert!(label.starts_with("Shell command in /w/notes"), "{label}");
    assert!(label.ends_with(": "), "{label}");
    let label = prompt_label(&editor, "async-shell-command").unwrap();
    assert!(
        label.starts_with("Async shell command in /w/notes"),
        "{label}"
    );
    assert_eq!(prompt_label(&editor, "find-file"), None);
}

#[test]
fn c_c_c_c_interrupts_only_in_an_output_buffer() {
    let mut editor = editor("text");
    let (result, _) = run(&mut editor, "shell-command-interrupt", Args::NONE);
    assert_eq!(result, Err("Not in a shell command's output".into()));
    let output = editor.add_shell_output_buffer(ASYNC_NAME);
    editor.show(output);
    let (result, _) = run(&mut editor, "shell-command-interrupt", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(
        editor.take_shell_command_requests(),
        [ShellCommandRequest::Interrupt { buffer: output }]
    );
}

#[test]
fn c_g_with_nothing_else_to_quit_stops_the_m_bang_that_runs() {
    let mut editor = editor("text");
    let (result, _) = run(&mut editor, "keyboard-quit", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(editor.take_shell_command_requests().is_empty());
    let output = editor.add_shell_output_buffer(OUTPUT_NAME);
    editor.set_shell_running(output, true);
    let (result, _) = run(&mut editor, "keyboard-quit", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(
        editor.take_shell_command_requests(),
        [ShellCommandRequest::Stop]
    );
}

#[test]
fn quitting_names_the_commands_that_run() {
    let mut editor = editor("text");
    let output = editor.add_shell_output_buffer(ASYNC_NAME);
    editor.set_shell_running(output, true);
    let (result, effects) = run(&mut editor, "save-buffers-kill-terminal", Args::NONE);
    assert_eq!(result, Ok(()));
    assert!(!effects.exit);
    let label = editor.prompt().expect("a question").label().to_owned();
    assert!(
        label.contains("1 shell command running in *Async Shell Command*"),
        "{label}"
    );
}

#[test]
fn a_restart_names_the_commands_that_end_with_it() {
    let mut editor = editor("text");
    let output = editor.add_shell_output_buffer(ASYNC_NAME);
    editor.set_shell_running(output, true);
    let (result, _) = run(&mut editor, "oso-restart", Args::NONE);
    assert_eq!(result, Ok(()));
    assert_eq!(
        editor.take_terminal_requests(),
        [oso_core::editor::TerminalRequest::RestartAsks]
    );
    assert_eq!(
        editor.prompt().expect("a question").label(),
        "a shell command runs in *Async Shell Command*; restart anyway? (y or n)"
    );
}
