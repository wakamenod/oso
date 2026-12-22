//! query-replace's two prompts, before it begins (ADR 0113): the string to replace, showing
//! the last pair dim as what an empty answer takes (ADR 0315), then its replacement.
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{Args, CommandId, Effects, ExecuteError, Invocation, Prefix};
use oso_core::editor::Editor;
use oso_core::minibuffer::{self, Kind, PromptId};

use crate::commands::replace::refuse_secret;

use super::super::{Dispatcher, Step};
use super::{Reading, Then};

/// Which of query-replace's two prompts a command waits for (ADR 0113).
#[derive(Clone)]
pub(super) enum ReplaceStage {
    /// The string to replace.
    From { regexp: bool },
    /// Its replacement, after this string, which a secret was yanked into if `secret`.
    To {
        regexp: bool,
        from: String,
        secret: bool,
    },
}

/// The most cells of the string to replace that the second prompt's label shows, and of each
/// string of the last pair the first shows dim.
const REPLACE_LABEL_CELLS: usize = 40;

/// The history query-replace's prompts share, one for each kind.
fn replace_history(regexp: bool) -> &'static str {
    if regexp {
        "query-replace-regexp"
    } else {
        "query-replace"
    }
}

/// What the prompt for the replacement of `from`, a regexp if `regexp`, says.
fn replacement_label(from: &str, regexp: bool) -> String {
    let kind = if regexp { " regexp" } else { "" };
    let (shown, cut) = minibuffer::cut_to(from, REPLACE_LABEL_CELLS);
    format!("Query replace{kind} {shown}{cut} with: ")
}

/// The command `id` waiting for the answer of `prompt`, one of query-replace's.
fn replace_reading(
    id: CommandId,
    prefix: Option<Prefix>,
    prompt: PromptId,
    stage: ReplaceStage,
) -> Reading {
    Reading {
        then: Then::Replace(stage),
        ..Reading::run(id, prefix, prompt)
    }
}

impl Dispatcher {
    /// Opens query-replace's first prompt, showing the last pair as its default, unless the
    /// selected buffer is read-only, which it says before anything is read (ADR 0113).
    pub(super) fn read_replace(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        prefix: Option<Prefix>,
        regexp: bool,
    ) -> (Effects, Result<(), ExecuteError>) {
        let redraw = Effects {
            redraw: true,
            ..Effects::default()
        };
        if let Err(refused) = editor.replace_may_begin() {
            editor.message(refused.to_string());
            return (redraw, Ok(()));
        }
        let kind = if regexp { " regexp" } else { "" };
        // The last pair shows dim at the answer's right, which an empty answer takes (ADR 0315).
        let said = editor.last_replace(regexp).map(|(from, to)| {
            let (from, from_cut) = minibuffer::cut_to(from, REPLACE_LABEL_CELLS);
            let (to, to_cut) = minibuffer::cut_to(to, REPLACE_LABEL_CELLS);
            format!("{from}{from_cut} → {to}{to_cut}")
        });
        let label = format!("Query replace{kind}: ");
        let stage = ReplaceStage::From { regexp };
        let opened = self.open_replace_prompt(editor, id, prefix, label, stage);
        if let (Some(prompt), Some(said)) = (opened, said) {
            editor.say_prompt_default(prompt, said);
        }
        if regexp {
            // A regexp that does not compile keeps the prompt open, saying why (ADR 0113).
            editor.prompt_takes_regexp();
        }
        (redraw, Ok(()))
    }

    /// Ends the search and opens the prompt for the replacement of its string (ADR 0082). With
    /// no string yet it reads both, as `query-replace`; with no search the command says so.
    pub(super) fn read_replace_searched(
        &mut self,
        editor: &mut Editor,
        (id, args): (CommandId, Args),
        invocation: Invocation<'_>,
        regexp: bool,
    ) -> (Effects, Result<(), ExecuteError>) {
        let Some(search) = editor.isearch() else {
            return self.execute(editor, id, args, invocation, Step::MayJoin);
        };
        let regexp = regexp || search.regexp();
        let from = search.string().to_owned();
        if from.is_empty() {
            let name = if regexp {
                "query-replace-regexp"
            } else {
                "query-replace"
            };
            editor.isearch_exit();
            let global = self.registry.lookup(name).unwrap_or(id);
            return self.read_replace(editor, global, args.raw(), regexp);
        }
        let label = replacement_label(&from, regexp);
        match editor.isearch_query_replace(regexp, label, replace_history(regexp)) {
            Ok(Some(prompt)) => {
                let stage = ReplaceStage::To {
                    regexp,
                    from,
                    // A secret yanked into the search marked its buffer (ADR 0082).
                    secret: false,
                };
                self.reading
                    .push(replace_reading(id, args.raw(), prompt, stage));
            }
            Ok(None) => {}
            Err(refused) => {
                editor.error(refused.to_string());
                self.macro_ran(id, true, editor);
            }
        }
        let redraw = Effects {
            redraw: true,
            ..Effects::default()
        };
        (redraw, Ok(()))
    }

    fn open_replace_prompt(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        prefix: Option<Prefix>,
        label: String,
        stage: ReplaceStage,
    ) -> Option<PromptId> {
        let regexp = match &stage {
            ReplaceStage::From { regexp } | ReplaceStage::To { regexp, .. } => *regexp,
        };
        let kind = Kind::Text {
            history: Some(replace_history(regexp)),
        };
        match editor.open_prompt(label, kind) {
            Ok(prompt) => {
                self.reading
                    .push(replace_reading(id, prefix, prompt, stage));
                Some(prompt)
            }
            Err(error) => {
                editor.prompt_says(error.to_string());
                None
            }
        }
    }

    /// Takes the answer of one of query-replace's prompts: the string opens the second, and
    /// the replacement, or an empty string, runs the command. An answer a secret was yanked
    /// into is refused unless the buffer counts as secret, the string before the second
    /// prompt's label shows it.
    pub(super) fn replace_answered(
        &mut self,
        editor: &mut Editor,
        reading: &Reading,
        stage: &ReplaceStage,
        (text, secret): (&str, bool),
    ) -> Effects {
        let (from, to, secret) = match stage {
            ReplaceStage::From { regexp } if !text.is_empty() => {
                let redraw = Effects {
                    redraw: true,
                    ..Effects::default()
                };
                if let Err(refused) = refuse_secret(editor, secret) {
                    editor.message(refused.to_string());
                    return redraw;
                }
                let label = replacement_label(text, *regexp);
                let stage = ReplaceStage::To {
                    regexp: *regexp,
                    from: text.to_owned(),
                    secret,
                };
                self.open_replace_prompt(editor, reading.id, reading.prefix, label, stage);
                return redraw;
            }
            ReplaceStage::From { .. } => ("", "", secret),
            ReplaceStage::To {
                from,
                secret: before,
                ..
            } => (from.as_str(), text, secret || *before),
        };
        let invocation = Invocation {
            answer: Some(from),
            second: Some(to),
            answer_secret: secret,
            ..Invocation::default()
        };
        let args = Args::with_prefix(reading.prefix);
        self.execute(editor, reading.id, args, invocation, Step::MayJoin)
            .0
    }
}
