//! A command's arguments read in a prompt before it runs, and the command a question's
//! answer runs (ADR 0072).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! A command never waits for an answer. When its [`ArgSpec`] reads one and no prefix
//! argument stands for it, the dispatcher opens a prompt and keeps the command, with its
//! prefix argument and the prompt's id. When that prompt is answered, the command runs
//! with the answer, through the same `execute` as a key. A prompt that closes otherwise
//! drops what waited for it. A question's `y` runs the command it names, confirmed, which
//! checks again what is true by then. The slash commands' prompt on a `/model` or `/effort`
//! the composer begins with reads its argument instead (`slash`, ADR 0165, part 3c).

use oso_core::command::{ArgSpec, Args, CommandId, Effects, ExecuteError, Invocation, Prefix};
use oso_core::editor::{CompletionStyle, Editor};
use oso_core::minibuffer::{Kind, Outcome, PromptId};

use super::branches::BasePrompt;
use super::{Dispatcher, Step, extended};
use paths::First;

mod buffer;
mod char;
mod choice;
mod kill;
mod line;
mod mark;
mod note;
mod paths;
mod replace;

use buffer::ReadBuffer;
use line::stands_for_number;
use note::ListedAndNote;
use replace::ReplaceStage;

/// A command waiting for the answer of the prompt `prompt`.
pub(super) struct Reading {
    id: CommandId,
    prefix: Option<Prefix>,
    prompt: PromptId,
    /// The answer is a passphrase.
    pub(super) passphrase: bool,
    /// What the answer is for.
    then: Then,
    /// The switches the menu whose head ran the command had on, for it to read (ADR 0117).
    pub(super) switches: Vec<String>,
}

/// What a prompt's answer is for.
enum Then {
    /// The command, with the answer.
    Run,
    /// The command, with the answer of a prompt that ends as soon as it holds a character
    /// (ADR 0190).
    Char,
    /// The command it names, in the command's place, as `M-x` does (ADR 0076).
    RunAnswer,
    /// One of query-replace's prompts, the first or the second with the first's answer
    /// (ADR 0113).
    Replace(ReplaceStage),
    /// The directory a project's prompt opens on, as `C-u` asks (ADR 0114).
    Directory(ProjectPrompt),
    /// The menu it names, in the command's place, as `open-menu` does (ADR 0117).
    OpenMenu,
    /// The directory a `DirectoryAndTextOnPrefix` command read first, or the session a
    /// `ListedAndNoteUnlessRegion` command read; its text prompt follows (ADR 0121).
    DirectoryThenText(TextPrompt, Option<String>),
    /// The choice a `DirectoryAndTextOnPrefix` command reads first; its directory's prompt, with
    /// this label and history, follows (ADR 0341).
    ChoiceThenDirectory((&'static str, &'static str), TextPrompt),
    /// The text a `DirectoryAndTextOnPrefix` or `ListedAndNoteUnlessRegion` command reads
    /// after this first answer.
    TextAfter(First),
    /// The branch a `BranchAndBaseOnPrefix` command read after a prefix argument; its base
    /// prompt follows (ADR 0121).
    BranchThenBase(BasePrompt),
    /// The base a `BranchAndBaseOnPrefix` command reads after this branch.
    BaseAfter(First),
}

/// The text prompt that follows a directory's (ADR 0121).
#[derive(Clone, Copy)]
struct TextPrompt {
    prompt: &'static str,
    history: &'static str,
}

/// A project's prompt, which `C-u` reads a directory for first (ADR 0114).
#[derive(Clone, Copy)]
enum ProjectPrompt {
    /// Its files, kept in the history `history`, one for each project.
    Files { history: &'static str },
    /// A search of them, kept in the history `history`.
    Search { history: &'static str },
}

impl Reading {
    /// A command waiting to run with the answer of `prompt`.
    pub(super) fn run(id: CommandId, prefix: Option<Prefix>, prompt: PromptId) -> Self {
        Self {
            id,
            prefix,
            prompt,
            passphrase: false,
            then: Then::Run,
            switches: Vec::new(),
        }
    }

    /// The command `id` waiting for the branch `prompt` reads: to run with it, or after a prefix
    /// argument to read `base` next (ADR 0121).
    pub(super) fn branch(
        (id, prefix): (CommandId, Option<Prefix>),
        prompt: PromptId,
        base: Option<BasePrompt>,
    ) -> Self {
        Self {
            then: base.map_or(Then::Run, Then::BranchThenBase),
            ..Self::run(id, prefix, prompt)
        }
    }

    /// The same command, with its prefix argument, waiting for the base `prompt` reads after
    /// `branch`, which a secret was yanked into if `secret`.
    pub(super) fn base_after(&self, prompt: PromptId, (branch, secret): (String, bool)) -> Self {
        Self {
            then: Then::BaseAfter(First {
                text: branch,
                secret,
                chosen: None,
            }),
            ..Self::run(self.id, self.prefix, prompt)
        }
    }
}

/// The most commands one key runs through prompts that end: a question's answer runs
/// one, which may itself end another. Past this, the rest wait for the next key.
const MOST_FOLLOW_UPS: usize = 8;

impl Dispatcher {
    /// Runs the command `id`, or first opens a prompt for what its spec reads, or waits for
    /// the clipboard. Returns what the host should do.
    #[expect(
        clippy::too_many_lines,
        reason = "one arm for each argument spec, each a few lines"
    )]
    pub(super) fn run_or_read(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        args: Args,
        invocation: Invocation<'_>,
    ) -> (Effects, Result<(), ExecuteError>) {
        let id = self.in_place_of(editor, id);
        if let Some(refused) = self.spaces_refused(editor, id) {
            return (Effects::default(), Err(refused));
        }
        let spec = self.registry.get(id).map(|command| command.args);
        if let Some(ArgSpec::Replace { regexp }) = spec {
            return self.read_replace(editor, id, args.raw(), regexp);
        }
        if let Some(ArgSpec::ReplaceSearched { regexp }) = spec {
            return self.read_replace_searched(editor, (id, args), invocation, regexp);
        }
        let kind = match spec {
            Some(ArgSpec::Number { prompt, history }) => {
                if let Some(n) = stands_for_number(args.raw()) {
                    let answer = n.to_string();
                    let invocation = Invocation {
                        answer: Some(&answer),
                        ..invocation
                    };
                    return self.execute(editor, id, Args::NONE, invocation, Step::MayJoin);
                }
                (
                    prompt,
                    Kind::Number {
                        history: Some(history),
                    },
                )
            }
            Some(ArgSpec::Line { prompt, history }) => {
                return self.read_line(editor, (id, args), invocation, (prompt, history));
            }
            Some(ArgSpec::Text { prompt, history }) => (
                prompt,
                Kind::Text {
                    history: Some(history),
                },
            ),
            Some(ArgSpec::DirectoryAndTextOnPrefix {
                choice,
                directory,
                directory_history,
                prompt,
                history,
            }) if args.raw().is_some() => {
                let then = TextPrompt { prompt, history };
                let directory = (directory, directory_history);
                return self.read_choice(editor, (id, args.raw()), choice, directory, then);
            }
            Some(ArgSpec::ListedAndNoteUnlessRegion {
                list,
                prompt,
                history,
                note_prompt,
                note_history,
            }) => {
                let read = ListedAndNote {
                    list,
                    prompt,
                    history,
                    note: TextPrompt {
                        prompt: note_prompt,
                        history: note_history,
                    },
                };
                let effects = self.read_listed_and_note(editor, id, args.raw(), read);
                return (effects, Ok(()));
            }
            // The branches are listed off the UI thread before its prompt opens (ADR 0121).
            Some(ArgSpec::BranchAndBaseOnPrefix { .. }) => {
                return self.wait_for_branches(editor, id, args.raw());
            }
            Some(ArgSpec::TextOnPrefix { prompt, history }) if args.raw().is_some() => (
                prompt,
                Kind::Text {
                    history: Some(history),
                },
            ),
            Some(ArgSpec::Passphrase { prompt }) => (prompt, Kind::Passphrase),
            // Nothing typed gives today, the host's local day as it opens (ADR 0193).
            Some(ArgSpec::Date { prompt }) => {
                let today = crate::commands::calendar::today(editor, std::time::SystemTime::now());
                (
                    prompt,
                    Kind::Date {
                        default: today,
                        today,
                    },
                )
            }
            Some(ArgSpec::CountAndChar { prompt }) => {
                return self.read_char(editor, id, args.raw(), prompt);
            }
            // What the clipboard holds is read off the UI thread, with no prompt (ADR 0074).
            Some(spec) if spec.reads_clipboard(args.raw()) && invocation.clipboard.is_none() => {
                self.wait_unless_refused(editor, (id, spec), args, &invocation);
                return (Effects::default(), Ok(()));
            }
            Some(ArgSpec::Command { prompt, history } | ArgSpec::Theme { prompt, history }) => {
                (prompt, Kind::Complete { history })
            }
            Some(ArgSpec::CommandName { prompt, history }) => (prompt, Kind::Complete { history }),
            Some(ArgSpec::Listed {
                prompt, history, ..
            }) => (prompt, Kind::Complete { history }),
            Some(ArgSpec::ListedOnPrefix {
                prompt, history, ..
            }) if args.raw().is_some() => (prompt, Kind::Complete { history }),
            Some(ArgSpec::Menu { prompt, history }) => (prompt, Kind::Complete { history }),
            Some(ArgSpec::Buffer {
                prompt,
                history,
                purpose,
            }) => {
                let read = ReadBuffer {
                    prompt,
                    history,
                    purpose: Some(purpose),
                };
                return self.read_buffer(editor, id, args.raw(), read);
            }
            Some(ArgSpec::RecentFile { prompt, history }) => {
                let read = ReadBuffer {
                    prompt,
                    history,
                    purpose: None,
                };
                return self.read_buffer(editor, id, args.raw(), read);
            }
            Some(spec @ (ArgSpec::Xref | ArgSpec::CodeAction | ArgSpec::NewName { .. })) => {
                return self.read_listed(editor, id, args.raw(), spec);
            }
            Some(spec) if paths::reads_listed(spec) => {
                return self.read_listed(editor, id, args.raw(), spec);
            }
            _ => return self.execute(editor, id, args, invocation, Step::MayJoin),
        };
        let (prompt, kind) = kind;
        let label = (self.registry.get(id))
            .and_then(|c| crate::commands::prompt_label(editor, c.name, args.raw().is_some()));
        // `M-x` completes over the commands, and runs the one named in its place (ADR 0076);
        // `describe-function` over every command shown, and runs none (ADR 0290).
        let runs_answer = matches!(spec, Some(ArgSpec::Command { .. }));
        let names_one = matches!(spec, Some(ArgSpec::CommandName { .. }));
        // `open-menu` completes over the menus, and opens the one named in its place (ADR 0117).
        let opens_menu = matches!(spec, Some(ArgSpec::Menu { .. }));
        let opened = match kind {
            Kind::Complete { history } if runs_answer || names_one => {
                let items = self.listed_commands(editor, names_one);
                editor.open_completion(extended::with_prefix(prompt, args.raw()), history, items)
            }
            Kind::Complete { history } if opens_menu => {
                let items = self.menu_candidates(editor);
                editor.open_completion(extended::with_prefix(prompt, args.raw()), history, items)
            }
            // `load-theme` completes over the themes, drawing the one selected (ADR 0089, 0291).
            Kind::Complete { history } if matches!(spec, Some(ArgSpec::Theme { .. })) => {
                editor.open_theme_prompt(prompt, history)
            }
            // Sessions and spaces complete over what the host last listed (ADR 0121).
            Kind::Complete { history }
                if let Some(
                    ArgSpec::Listed { list, .. } | ArgSpec::ListedOnPrefix { list, .. },
                ) = spec =>
            {
                let items = editor.listed_candidates(list);
                let style = CompletionStyle {
                    given_order: crate::commands::agent_sessions::listed_in_given_order(list)
                        || crate::commands::vcs::listed_in_given_order(list)
                        || crate::commands::flutter::listed_in_given_order(list)
                        || crate::commands::lists_devices(list)
                        || crate::commands::jejeje::listed_in_given_order(list)
                        || crate::commands::terminal::float::listed_in_given_order(list)
                        || crate::commands::fonts::listed_in_given_order(list)
                        || crate::commands::previews::listed_in_given_order(list)
                        || crate::commands::review::listed_in_given_order(list),
                    takes_input: crate::commands::agent_sessions::listed_takes_input(list)
                        || crate::commands::vcs::listed_takes_input(list)
                        || crate::commands::previews::lists_schemes(list)
                        || crate::commands::review::listed_takes_input(list),
                    ..CompletionStyle::default()
                };
                editor.open_completion_as(prompt, history, items, style)
            }
            // What is typed is the answer, and a row only once it is moved to (ADR 0361).
            Kind::Text {
                history: Some(history),
            } if let Some(rows) = (self.registry.get(id))
                .and_then(|command| crate::commands::prompt_rows(editor, command.name)) =>
            {
                editor.open_text_over(label.unwrap_or_else(|| prompt.to_owned()), history, rows)
            }
            _ => editor.open_prompt(label.unwrap_or_else(|| prompt.to_owned()), kind),
        };
        match opened {
            Ok(prompt) => {
                // `review-filter` opens holding the review's filter, `M-p` giving back an empty
                // prompt (ADR 0122, step 6b), and `C-u s` the listing's switches (ADR 0134).
                let command = self.registry.get(id).map(|command| command.name);
                if let Some(text) =
                    command.and_then(|name| crate::commands::prompt_text(editor, name))
                {
                    editor.fill_prompt(prompt, text);
                } else if let Some(text) =
                    command.and_then(|name| crate::commands::prompt_default(editor, name))
                {
                    editor.offer_prompt_default(prompt, text);
                }
                crate::commands::prompt_opened(editor, command, prompt, args.raw().is_some());
                self.reading.push(Reading {
                    id,
                    prefix: args.raw(),
                    prompt,
                    passphrase: kind == Kind::Passphrase,
                    then: if runs_answer {
                        Then::RunAnswer
                    } else if opens_menu {
                        Then::OpenMenu
                    } else {
                        Then::Run
                    },
                    switches: Vec::new(),
                });
            }
            // The innermost prompt is where the person looks.
            Err(error) => editor.prompt_says(error.to_string()),
        }
        let effects = Effects {
            redraw: true,
            ..Effects::default()
        };
        (effects, Ok(()))
    }

    /// Runs what `reading` waited for, now that its prompt answered `text`, from a buffer that
    /// may have held secrets if `secret`, around one shown if `around_secret`.
    fn answered(
        &mut self,
        editor: &mut Editor,
        reading: &Reading,
        text: &str,
        (secret, around_secret): (bool, bool),
    ) -> Effects {
        let args = Args::with_prefix(reading.prefix);
        match &reading.then {
            Then::RunAnswer => self.run_answer(editor, text, args),
            Then::OpenMenu => {
                // The prefix argument typed before goes to its first head.
                self.prefix = reading.prefix;
                self.open_menu_named(editor, text)
            }
            Then::Replace(stage) => self.replace_answered(editor, reading, stage, (text, secret)),
            Then::Directory(project) => self.directory_answered(editor, reading, *project, text),
            Then::ChoiceThenDirectory(directory, then) => {
                let (command, chosen) = ((reading.id, reading.prefix), Some(text.to_owned()));
                self.read_directory(editor, command, *directory, (*then, chosen))
                    .0
            }
            Then::DirectoryThenText(then, chosen) => {
                let first = First {
                    text: text.to_owned(),
                    secret,
                    chosen: chosen.clone(),
                };
                self.open_text_after(editor, reading, *then, first)
            }
            Then::BranchThenBase(base) => {
                self.open_base_after(editor, reading, base, (text.to_owned(), secret))
            }
            Then::TextAfter(first) | Then::BaseAfter(first) => {
                let invocation = Invocation {
                    answer: Some(&first.text),
                    second: Some(text),
                    choice: first.chosen.as_deref(),
                    answer_secret: secret || first.secret,
                    ..Invocation::default()
                };
                self.execute(editor, reading.id, args, invocation, Step::MayJoin)
                    .0
            }
            Then::Run | Then::Char => {
                let switches: Vec<&str> = reading.switches.iter().map(String::as_str).collect();
                let invocation = Invocation {
                    answer: Some(text),
                    answer_secret: secret,
                    answer_around_secret: around_secret,
                    switches: &switches,
                    ..Invocation::default()
                };
                self.execute(editor, reading.id, args, invocation, Step::MayJoin)
                    .0
            }
        }
    }

    /// Runs what the prompts that ended call for: a command waiting for an answer, or the
    /// command a question's answer names. Drops what waited for a prompt that closed with
    /// no answer.
    pub(super) fn after_prompts(&mut self, editor: &mut Editor) -> Effects {
        self.end_char_prompt(editor);
        let mut effects = Effects::default();
        for _ in 0..MOST_FOLLOW_UPS {
            let ran = match editor.take_prompt_outcome() {
                Some(Outcome::Answered {
                    prompt,
                    text,
                    secret,
                    around_secret: around,
                }) => {
                    let waiting = self
                        .reading
                        .iter()
                        .position(|reading| reading.prompt == prompt)
                        .map(|index| self.reading.remove(index));
                    // What a command does with a passphrase stays out of the log (ADR 0072).
                    self.passphrase_next =
                        waiting.as_ref().is_some_and(|reading| reading.passphrase);
                    self.forget_closed(editor);
                    waiting.map(|reading| self.answered(editor, &reading, &text, (secret, around)))
                }
                Some(Outcome::Run(name)) => self.run_answered(editor, name, None),
                Some(Outcome::RunKey(name, key)) => self.run_answered(editor, name, Some(key)),
                None => {
                    self.forget_closed(editor);
                    None
                }
            };
            match ran {
                Some(ran) => effects = effects.union(ran),
                None => break,
            }
            if effects.exit {
                break;
            }
        }
        // What is left past the bound must not run, confirmed, after some later key.
        if let Some(left) = editor.take_prompt_outcome() {
            log::error!("a prompt's outcome was left past {MOST_FOLLOW_UPS} commands: {left:?}");
        }
        effects
    }

    /// Runs the command `name` a question's answer names, confirmed, telling it the `key` of a
    /// question with keys of its own.
    fn run_answered(
        &mut self,
        editor: &mut Editor,
        name: &'static str,
        key: Option<char>,
    ) -> Option<Effects> {
        // What the person's `y` to the agent's question runs is the agent's, so that a prompt it
        // opens says so too (ADR 0085).
        let agents = editor.take_agents_answer();
        self.ran_for_agent |= agents;
        self.forget_closed(editor);
        let Some(id) = self.registry.lookup(name) else {
            // A bug: a question named a command that does not exist.
            log::error!("a question's answer names no command: {name}");
            editor.message(format!("No command named {name}"));
            return None;
        };
        let invocation = Invocation {
            confirmed: true,
            key_char: key,
            ..Invocation::default()
        };
        let mut run = |editor: &mut Editor| {
            self.execute(editor, id, Args::NONE, invocation, Step::MayJoin)
                .0
        };
        Some(if agents {
            editor.for_agent(|editor| run(editor))
        } else {
            run(editor)
        })
    }

    /// Runs `save-buffers-kill-terminal` for the window's close button, as `C-x C-c` does,
    /// so that both ask the same question (ADR 0059, ADR 0072). Pressed while a question is
    /// open, it does nothing more.
    pub fn close_requested(&mut self, editor: &mut Editor) -> Effects {
        // It waits with the keys while `!` or an undo goes on (ADR 0119).
        if let Some(done) = self.hold_during_all(editor, super::hold_all::Held::Close) {
            return done;
        }
        if editor
            .prompt()
            .is_some_and(|prompt| prompt.kind().is_question())
        {
            return Effects::default();
        }
        let Some(id) = self.registry.lookup("save-buffers-kill-terminal") else {
            return Effects::default();
        };
        // As a key would: a prefix key or argument in progress is dropped, not carried under
        // the question.
        self.resolver.reset();
        self.forget_keys(editor);
        self.show_keys_in_progress(editor);
        // Any process may ask the window to close, so it lets no mark go (ADR 0118).
        let effects = self
            .not_as_input(|this| {
                this.execute(editor, id, Args::NONE, Invocation::default(), Step::MayJoin)
            })
            .0;
        let effects = effects.union(self.after_prompts(editor));
        // The question takes the keys from an open menu, which closes, as it would from a key
        // (ADR 0117). This runs outside an input, so nothing else closes it.
        if self.close_menus_if_taken(editor) {
            return effects.union(Effects {
                redraw: true,
                ..Effects::default()
            });
        }
        effects
    }

    /// Runs the command named `name`, given to `M-x`, with `M-x`'s prefix argument, reading
    /// first what it reads (ADR 0076).
    fn run_answer(&mut self, editor: &mut Editor, name: &str, args: Args) -> Effects {
        let Some(id) = self.registry.lookup(name) else {
            // The prompt gives only a candidate, and every candidate is a command.
            log::error!("M-x gave no command's name");
            editor.message(format!("No command named {name}"));
            return Effects::default();
        };
        // Given in a float of text to read, it runs there only if it reads (ADR 0193).
        if let Some(effects) = self.reading_takes(editor, id, name) {
            return effects;
        }
        let (effects, _) = self.run_or_read(editor, id, args, Invocation::default());
        effects
    }

    /// Drops the commands that waited for a prompt now closed with no answer, for the host.
    fn forget_closed(&mut self, editor: &Editor) {
        let open =
            |reading: &Reading| (editor.prompts().iter()).any(|it| it.id() == reading.prompt);
        let room = super::host::GIVEN_UP_MAX.saturating_sub(self.given_up.len());
        let closed = self.reading.iter().filter(|reading| !open(reading));
        (self.given_up).extend(closed.map(|reading| reading.id).take(room));
        self.reading.retain(open);
    }
}
