//! jejeje, the client of the competitive programming CLI `je` (ADR 0191). The commands only
//! ask: the host finds `je`, runs it and reads `.je-meta.json` on a thread of its own. Until
//! `je` is found, they are hidden: `M-x` leaves them out and `C-c j` is not bound.
//!
//! Must not depend on: processes, the file system or `bindings`; a command asks the host
//! through the editor.

use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
use oso_core::editor::JejejeRequest;

/// The names the host hides while no `je` is found: the commands and their menu.
pub const HIDDEN: [&str; 12] = [
    "jejeje-prepare",
    "jejeje-prepare-contest",
    "jejeje-prepare-query",
    "jejeje-test",
    "jejeje-test-again",
    "jejeje-info",
    "jejeje-browse-problem",
    "jejeje-submit",
    "jejeje-submit-language",
    "jejeje-template",
    "jejeje-version",
    "jejeje",
];

/// The judges `je` knows, as `je contests` names them, in the order `jejeje-prepare` offers.
pub const JUDGES: [&str; 4] = ["atcoder", "codeforces", "yukicoder", "aoj"];
/// The list `jejeje-prepare` completes over: [`JUDGES`], which the host gives at start.
pub const JUDGES_LIST: &str = "jejeje-judges";
/// The list `jejeje-prepare-contest` completes over: the contests `je contests` listed.
pub const CONTESTS_LIST: &str = "jejeje-contests";
/// The prompt the host opens as the judge is read, filled once the contests are listed.
pub const CONTEST_COMMAND: &str = "jejeje-prepare-contest";
/// The prompt the host opens when no contest could be listed and that one could not open.
pub const QUERY_COMMAND: &str = "jejeje-prepare-query";

/// The list `jejeje-submit-language` completes over: the languages the submit page offers.
pub const LANGUAGES_LIST: &str = "jejeje-languages";
/// The prompt the host opens once the submit page's languages are read.
pub const LANGUAGE_COMMAND: &str = "jejeje-submit-language";

/// Whether the prompt over `list`, one of jejeje's, shows its rows in the order given: the
/// judges as jejeje.el offers them, the contests as `je` lists them, newest first, and the
/// languages the last picked first, then those the file's extension suggests.
pub fn listed_in_given_order(list: &str) -> bool {
    list == JUDGES_LIST || list == CONTESTS_LIST || list == LANGUAGES_LIST
}

/// jejeje's commands. Each needs the person: it runs `je` or the system's opener, or fills a
/// judge's page with the person's code.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "jejeje-prepare",
        doc: "Fetch a contest's samples with je prepare, picking the judge and then the contest.\n\nThe judge is read first: AtCoder, Codeforces, yukicoder or AOJ. Then a prompt opens at once and completes over its contests, by id or by a word of the name, once `je contests` has listed them: what is typed meanwhile stays, and `RET` waits for them. When none can be listed, the same prompt takes what is typed as text: a contest's or a problem's address, an id or a query.\n\n`je prepare` runs in this buffer's directory, where it makes the contest's directory with a directory and samples for each task. The echo area says when it is done; only a failure shows what je wrote, in a float.",
        args: ArgSpec::Listed {
            list: JUDGES_LIST,
            prompt: "Judge: ",
            history: "jejeje-judge",
        },
        reach: Reach::Person,
        run: prepare,
        state: None,
    },
    Command {
        name: "jejeje-prepare-contest",
        doc: "Run je prepare on the contest read in a prompt: what jejeje-prepare asks once the judge's contests are listed.\n\nA contest goes to je by its address on the judge, else by its id.",
        args: ArgSpec::Listed {
            list: CONTESTS_LIST,
            prompt: "Contest: ",
            history: "jejeje-contest",
        },
        reach: Reach::Person,
        run: prepare_named,
        state: None,
    },
    Command {
        name: "jejeje-prepare-query",
        doc: "Run je prepare in this buffer's directory on what is read in a prompt: a contest's or a problem's address, an id such as abc300, or a query.\n\nWhat jejeje-prepare asks when no contest can be listed and its contest prompt could not open at once. The text goes to je as one argument, never read as an option.",
        args: ArgSpec::Text {
            prompt: "je prepare (address, id or query): ",
            history: "jejeje-query",
        },
        reach: Reach::Person,
        run: prepare_named,
        state: None,
    },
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
        doc: "Open the current problem's page in the browser.\n\nReads the `.je-meta.json` that `je prepare` wrote, in this buffer's directory or the nearest one above, and opens the page of the task named as the directory is, told apart from case, else the contest's page. Only a page of AtCoder, Codeforces, yukicoder or AOJ opens, by `https`: in oso's browser, in the other window, split off at the right of a lone window at least 80 columns wide, else below, when oso has one, else in the system's; any other address the file gives is shown in the echo area and put in the kill ring, for `C-y`.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: browse_problem,
        state: None,
    },
    Command {
        name: "jejeje-submit",
        doc: "Fill the AtCoder task's submit page in oso's browser with this buffer's code; the submit button is left to you.\n\nReads the `.je-meta.json` that `je prepare` wrote, in this buffer's directory or the nearest one above, for the task named as the directory is, and opens its submit page on https://atcoder.jp in the other window, or takes the page already there. Once it has loaded, a prompt completes over the languages the page offers, the one picked last for this file's extension first, then those the extension suggests. The language and the buffer's text, saved or not, at most 512 KiB, go in the page's form, and the page scrolls to the code.\n\nNothing is clicked or sent: check the form and press its submit button yourself. oso never signs in: if the page asks you to, sign in there and run this again. Only AtCoder is filled, and not from a buffer that may hold secrets.",
        args: ArgSpec::None,
        reach: Reach::Person,
        run: submit,
        state: None,
    },
    Command {
        name: LANGUAGE_COMMAND,
        doc: "Fill the submit page jejeje-submit opened with the language read in a prompt: what jejeje-submit asks once the page's languages are read.\n\nOnly a language the page offers is taken.",
        args: ArgSpec::Listed {
            list: LANGUAGES_LIST,
            prompt: "Language: ",
            history: "jejeje-language",
        },
        reach: Reach::Person,
        run: submit_language,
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

fn prepare(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.is_secret() {
        return Err(CommandError::new(
            "Not prepared from a buffer that may hold secrets",
        ));
    }
    let answer = ctx.answer().unwrap_or_default().trim();
    let Some(judge) = JUDGES.iter().find(|judge| **judge == answer) else {
        return Err(CommandError::new(
            "Name one of the judges: atcoder, codeforces, yukicoder or aoj",
        ));
    };
    let buffer = ctx.editor.window().buffer();
    ctx.editor.request_jejeje(JejejeRequest::Contests {
        buffer,
        judge: (*judge).to_owned(),
    });
    ctx.request_redraw();
    Ok(())
}

/// The contest picked, or the text typed, for `je prepare`.
fn prepare_named(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not given to je")?;
    let query = ctx.answer().unwrap_or_default().trim().to_owned();
    if query.is_empty() {
        return Err(CommandError::new("Nothing to prepare was named"));
    }
    let buffer = ctx.editor.window().buffer();
    ctx.editor
        .request_jejeje(JejejeRequest::Prepare { buffer, query });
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

fn submit(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::not_in_prompt(ctx)?;
    if ctx.editor.current().1.is_secret() {
        return Err(CommandError::new(
            "A buffer that may hold secrets is not put in a page",
        ));
    }
    ask(ctx, |buffer| JejejeRequest::Submit { buffer });
    Ok(())
}

/// The language picked for the submit page under way.
fn submit_language(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
    super::refuse_secret_answer(ctx, "What may be secret is not put in a page")?;
    let language = ctx.answer().unwrap_or_default().to_owned();
    if language.is_empty() {
        return Err(CommandError::new("No language was picked"));
    }
    ctx.editor
        .request_jejeje(JejejeRequest::SubmitLanguage { language });
    ctx.request_redraw();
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
    fn a_submit_asks_for_the_buffer_and_then_with_the_language_picked() {
        use oso_core::command::{Ctx, Invocation};
        let mut editor = editor("int main() {}");
        let buffer = editor.window().buffer();
        assert_eq!(run(&mut editor, "jejeje-submit", Args::NONE).0, Ok(()));
        let registry = crate::commands::registry();
        let id = registry.lookup(super::LANGUAGE_COMMAND).unwrap();
        for typed in ["Rust (rustc 1.70.0)", ""] {
            let invocation = Invocation {
                answer: Some(typed),
                ..Invocation::default()
            };
            let mut ctx = Ctx::invoked(&mut editor, invocation);
            let ran = registry.execute(id, &mut ctx, Args::NONE);
            assert_eq!(ran.is_ok(), !typed.is_empty(), "{typed:?}");
        }
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::Submit { buffer },
                JejejeRequest::SubmitLanguage {
                    language: "Rust (rustc 1.70.0)".into()
                },
            ]
        );
        assert!(super::listed_in_given_order(super::LANGUAGES_LIST));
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

    /// Runs `name` with `answer` read, and what it said if it failed.
    fn answered(
        editor: &mut oso_core::editor::Editor,
        name: &str,
        answer: &str,
    ) -> Result<(), String> {
        use oso_core::command::{Ctx, ExecuteError, Invocation};
        let registry = crate::commands::registry();
        let id = registry.lookup(name).unwrap();
        let invocation = Invocation {
            answer: Some(answer),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(editor, invocation);
        (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
            ExecuteError::Failed { error, .. } => error.message().to_owned(),
            other => panic!("{other}"),
        })
    }

    #[test]
    fn prepare_asks_for_a_judge_s_contests_then_for_the_contest_named() {
        let mut editor = editor("text");
        let buffer = editor.window().buffer();
        assert_eq!(
            answered(&mut editor, "jejeje-prepare", " codeforces "),
            Ok(())
        );
        let refused = answered(&mut editor, "jejeje-prepare", "topcoder");
        assert!(refused.unwrap_err().starts_with("Name one of the judges"));
        assert_eq!(
            answered(&mut editor, "jejeje-prepare-contest", "abc300 "),
            Ok(())
        );
        assert_eq!(
            answered(
                &mut editor,
                "jejeje-prepare-query",
                " https://atcoder.jp/contests/abc1"
            ),
            Ok(())
        );
        let refused = answered(&mut editor, "jejeje-prepare-query", "  ");
        assert_eq!(refused.unwrap_err(), "Nothing to prepare was named");
        assert_eq!(
            editor.take_jejeje_requests(),
            [
                JejejeRequest::Contests {
                    buffer,
                    judge: "codeforces".to_owned()
                },
                JejejeRequest::Prepare {
                    buffer,
                    query: "abc300".to_owned()
                },
                JejejeRequest::Prepare {
                    buffer,
                    query: "https://atcoder.jp/contests/abc1".to_owned()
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
