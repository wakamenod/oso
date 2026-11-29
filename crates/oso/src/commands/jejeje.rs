//! jejeje, the client of the competitive programming CLI `je` (ADR 0191). The commands only
//! ask: the host finds `je`, runs it and reads `.je-meta.json` on a thread of its own. Until
//! `je` is found, they are hidden: `M-x` leaves them out and `C-c j` is not bound.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::JejejeRequest;

/// The names the host hides while no `je` is found: the commands and their menu.
pub const HIDDEN: [&str; 7] = [
    "jejeje-test",
    "jejeje-test-again",
    "jejeje-info",
    "jejeje-browse-problem",
    "jejeje-template",
    "jejeje-version",
    "jejeje",
];

/// jejeje's commands. Each needs the person: it runs `je` or the system's opener.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "jejeje-test",
        doc: "Build this buffer's file and run je's tests on its samples, in a float.\n\nThe command comes from `[jejeje.run.EXTENSION]` in `config.toml`, else oso's own for C++, C, Rust, Go, Python, JavaScript and Ruby: `compile` runs first, then `je test --command RUN --tle SECONDS` in the file's directory, as argument arrays that no shell sees, each program found by oso on `PATH` without the project. The float shows the output as it comes, with AC, WA, TLE, RE and SKIP in colour, and the echo area says how many passed. The file is tested as saved.\n\nWith `C-u`, the run command is read first, in place of the file's own; an empty answer keeps it.\n\nIn the float, `t` runs the test again and `q` closes it.",
        args: ArgSpec::TextOnPrefix {
            prompt: "Run command (empty for the file's own): ",
            history: "jejeje-run",
        },
        reach: Reach::Person,
        run: test,
        state: None,
    },
    Command {
        name: "jejeje-test-again",
        doc: "Run the last jejeje-test again, with the same command.\n\nWith none yet, test the buffer of the window beneath the float. A test still running is stopped first.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: test_again,
        state: None,
    },
    Command {
        name: "jejeje-info",
        doc: "Show the contest's name, judge, address and tasks in a float.\n\nRuns `je info` in this buffer's directory, which reads the `.je-meta.json` that `je prepare` wrote there or above.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: info,
        state: None,
    },
    Command {
        name: "jejeje-browse-problem",
        doc: "Open the current problem's page in the browser.\n\nReads the `.je-meta.json` that `je prepare` wrote, in this buffer's directory or the nearest one above, and opens the page of the task named as the directory is, told apart from case, else the contest's page. Only a page of AtCoder, Codeforces, yukicoder or AOJ opens, by `https`; any other address the file gives is shown in the echo area and put in the kill ring, for `C-y`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: browse_problem,
        state: None,
    },
    Command {
        name: "jejeje-template",
        doc: "Open je's template directory: the file named as this buffer's, else its listing.\n\nAsks `je config template_dir` where the templates are. A directory that is not there yet is made first, and the echo area says so.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: template,
        state: None,
    },
    Command {
        name: "jejeje-version",
        doc: "Show the version of je in the echo area.\n\nRuns `je -V`: `[jejeje] je` names it by absolute path, else it is found on `PATH`, leaving out the current directory and the project. oso never downloads or updates je.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: version,
        state: None,
    },
];

/// Asks the host for what `request` makes of the selected window's buffer.
fn ask(ctx: &mut Ctx<'_>, request: fn(oso_core::buffer::BufferId) -> JejejeRequest) {
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_jejeje(request(buffer));
    ctx.request_redraw();
}

fn test(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if ctx.answer_secret() {
        return Err(CommandError::new(
            "A run command holding what may be secret is not given to je",
        ));
    }
    let buffer = ctx.editor.window().buffer();
    // In the float, its own buffer: the test again.
    if ctx.editor.buffer_float() == Some(buffer) {
        return test_again(ctx, Args::NONE);
    }
    if ctx.editor.current().1.is_secret() {
        return Err(CommandError::new(
            "A buffer that may hold secrets is not given to je",
        ));
    }
    let command = (ctx.answer().map(str::trim))
        .filter(|typed| !typed.is_empty())
        .map(str::to_owned);
    ctx.editor
        .request_jejeje(JejejeRequest::Test { buffer, command });
    ctx.request_redraw();
    Ok(())
}

fn test_again(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ctx.editor.request_jejeje(JejejeRequest::TestAgain);
    ctx.request_redraw();
    Ok(())
}

fn info(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::Info { buffer });
    Ok(())
}

fn browse_problem(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::BrowseProblem { buffer });
    Ok(())
}

fn template(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::Template { buffer });
    Ok(())
}

fn version(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    ask(ctx, |buffer| JejejeRequest::Version { buffer });
    Ok(())
}

#[cfg(test)]
mod tests {
    use oso_core::command::Args;
    use oso_core::editor::JejejeRequest;

    use crate::commands::tests::{editor, run};

    #[test]
    fn the_commands_ask_the_host_for_the_selected_buffer() {
        let mut editor = editor("text");
        let buffer = editor.window().buffer();
        for name in ["jejeje-browse-problem", "jejeje-template", "jejeje-version"] {
            assert_eq!(run(&mut editor, name, Args::NONE).0, Ok(()), "{name}");
        }
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::BrowseProblem { buffer },
                JejejeRequest::Template { buffer },
                JejejeRequest::Version { buffer },
            ]
        );
    }

    #[test]
    fn a_test_asks_with_the_run_command_typed_and_info_asks_for_the_buffer() {
        use oso_core::command::{Ctx, Invocation};
        let mut editor = editor("text");
        let buffer = editor.window().buffer();
        assert_eq!(run(&mut editor, "jejeje-test", Args::NONE).0, Ok(()));
        assert_eq!(run(&mut editor, "jejeje-info", Args::NONE).0, Ok(()));
        assert_eq!(run(&mut editor, "jejeje-test-again", Args::NONE).0, Ok(()));
        // With `C-u`, what was typed; an empty answer stands for the file's own.
        let registry = crate::commands::registry();
        let id = registry.lookup("jejeje-test").unwrap();
        for typed in ["  python3 {file} ", "  "] {
            let invocation = Invocation {
                answer: Some(typed),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            registry.execute(id, &mut ctx, Args::NONE).unwrap();
        }
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::Test {
                    buffer,
                    command: None
                },
                JejejeRequest::Info { buffer },
                JejejeRequest::TestAgain,
                JejejeRequest::Test {
                    buffer,
                    command: Some("python3 {file}".to_owned())
                },
                JejejeRequest::Test {
                    buffer,
                    command: None
                },
            ]
        );
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_is_not_tested() {
        let path = std::path::PathBuf::from("/p/.env");
        let mut secret = oso_core::buffer::Buffer::visiting(path.clone());
        secret.judge_secret(Some(&[path]));
        let mut editor = oso_core::editor::Editor::with_buffer(secret);
        let refused = run(&mut editor, "jejeje-test", Args::NONE).0;
        assert!(refused.is_err(), "{refused:?}");
        assert!(editor.take_jejeje_requests().is_empty());
    }

    #[test]
    fn every_command_is_hidden_with_its_menu() {
        let registry = crate::commands::registry();
        for name in super::HIDDEN {
            let known = registry.lookup(name).is_some() || name == "jejeje";
            assert!(known, "{name}");
        }
        for command in super::COMMANDS {
            assert!(super::HIDDEN.contains(&command.name), "{}", command.name);
        }
    }
}
