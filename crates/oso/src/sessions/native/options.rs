//! What a session can be set to while it runs, and its slash commands, where its backend says them in its
//! own events, as opencode does (ADR 0341, steps 8.1 and 8.2): what the composer completes over, what a sent
//! `/model` or `/effort` comes to, and what is said once a change is over. Claude Code's are `choice`'s
//! and `slash`'s.
//!
//! Must not depend on: a backend's lines, threads or the UI; the caller gives the events and sends the change.
//!
//! - `/model` and `/effort` are oso's own here, never a message, whatever the backend lists by those names.
//! - Only a value the backend listed is asked for, as it wrote it. One that is not one word of plain
//!   characters is not offered, as it could not be typed.
//! - What is in force is what the backend said last: nothing changes as a change is asked.
//! - The next agent is the one after that in force, in the backend's order, and round. Only its name is ever
//!   shown: opencode describes its agent `plan` as read-only, and its shell is not.
//! - `/clear`, `/new` and `/reset` go only where the backend lists them: it would else give them to the model
//!   as words, and who types one means a new conversation.

use super::slash::{CLEARS, ends_word, first_word};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::options::{Choice, Command, Of, Options};
use crate::sessions::titles::shown;

/// The most bytes of a description that are read to show it: more than [`shown`] leaves.
const MAX_LINE: usize = 128;

/// The level a backend names for the model's own.
const DEFAULT: &str = "default";

/// A `/model` or `/effort` in the composer, with its argument, if any.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Typed<'a> {
    pub of: Of,
    pub value: Option<&'a str>,
}

/// `text`, if it is a `/model` or an `/effort`.
pub fn typed(text: &str) -> Option<Typed<'_>> {
    let word = first_word(text)?;
    let of = match word {
        "model" => Of::Model,
        "effort" => Of::Effort,
        _ => return None,
    };
    let rest = text[1 + word.len()..].trim_matches(ends_word);
    let value = Some(rest).filter(|rest| !rest.is_empty());
    Some(Typed { of, value })
}

/// Why a `/clear`, a `/new` or a `/reset` is not sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unsent<'a> {
    /// The backend lists no command of this name.
    Unlisted(&'a str),
    /// It has not said its commands yet.
    Unknown,
}

/// What one session's backend said it can be set to, and what oso asked.
#[derive(Debug, Default)]
pub struct Offered {
    options: Options,
    commands: Option<Vec<Command>>,
    /// Counts each change of a list that completion is made of.
    version: u64,
    asked: Option<Asked>,
}

/// A change that oso asked and that has no answer yet.
#[derive(Debug)]
struct Asked {
    of: Of,
    /// The effort in force before.
    effort: Option<String>,
}

impl Offered {
    /// Notes what `event` says: what the person is to be told, once a change they asked is over.
    pub fn event(&mut self, event: &Event) -> Option<String> {
        match event {
            Event::Options(options) => {
                let lists = |options: &Options| {
                    [&options.model, &options.effort]
                        .map(|setting| setting.as_ref().map(|setting| setting.choices.clone()))
                };
                if lists(options) != lists(&self.options) {
                    self.version += 1;
                }
                self.options = (**options).clone();
                None
            }
            Event::Commands(commands) => {
                self.commands = Some(commands.clone());
                self.version += 1;
                None
            }
            Event::WasSet { refused } => {
                let asked = self.asked.take()?;
                Some(match refused {
                    None => self.changed(&asked),
                    Some(why) if why.is_empty() => {
                        format!("opencode did not change the {}", name(asked.of))
                    }
                    Some(why) => format!(
                        "opencode did not change the {}: {}",
                        name(asked.of),
                        shown(why)
                    ),
                })
            }
            _ => None,
        }
    }

    fn changed(&self, asked: &Asked) -> String {
        let now = shown(self.now(asked.of).unwrap_or("not known"));
        let mut said = format!("The {} is now {now}", name(asked.of));
        let effort = self.now(Of::Effort);
        if asked.of == Of::Model && asked.effort.as_deref().is_some_and(|was| was != DEFAULT) {
            match effort {
                Some(DEFAULT) => said.push_str(", with the effort default"),
                None => said.push_str(", which has no effort levels"),
                Some(_) => {}
            }
        }
        said
    }

    /// What a sent `typed` asks to be set: the value, as the backend wrote it.
    ///
    /// # Errors
    ///
    /// What the person is told in its place.
    pub fn wanted(&self, typed: Typed<'_>) -> Result<String, String> {
        let of = typed.of;
        let Some(setting) = self.options.of(of) else {
            return Err(match of {
                Of::Effort if self.options.model.is_some() => {
                    "This model has no effort levels".into()
                }
                _ => format!("opencode has not said its {}s", name(of)),
            });
        };
        let Some(value) = typed.value else {
            let now = shown(setting.now.as_deref().unwrap_or("not known"));
            return Err(format!("The {} is {now}: C-c / lists the others", name(of)));
        };
        if setting.choices.iter().any(|choice| choice.value == value) {
            return Ok(value.to_owned());
        }
        let of_what = if of == Of::Effort {
            " for this model"
        } else {
            ""
        };
        Err(format!(
            "opencode lists no {} {}{of_what}",
            name(of),
            shown(value)
        ))
    }

    /// The agent the person's key goes to: the one after that in force, as the backend lists them, and round.
    ///
    /// # Errors
    ///
    /// What the person is told in its place.
    pub fn next_agent(&self) -> Result<String, String> {
        let Some(agent) = &self.options.agent else {
            return Err("opencode has not said its agents".into());
        };
        let now = agent.now.as_deref();
        let is_now = |choice: &Choice| Some(&*choice.value) == now;
        let after = (agent.choices.iter().position(is_now)).map_or(0, |at| at + 1);
        (agent.choices[after..].iter().chain(&agent.choices[..after]))
            .find(|choice| !is_now(choice))
            .map(|choice| choice.value.clone())
            .ok_or_else(|| "opencode lists no other agent".into())
    }

    /// The agent in force, escaped, and whether there is another to go to.
    pub fn agent(&self) -> Option<(String, bool)> {
        Some((shown(self.now(Of::Agent)?), self.next_agent().is_ok()))
    }

    /// The change `of` was handed on.
    pub fn asked(&mut self, of: Of) {
        let effort = self.now(Of::Effort).map(str::to_owned);
        self.asked = Some(Asked { of, effort });
    }

    /// What `of` is now.
    fn now(&self, of: Of) -> Option<&str> {
        self.options.of(of)?.now.as_deref()
    }

    /// The effort to show beside the model: none while it is the model's own.
    pub fn effort(&self) -> Option<&str> {
        self.now(Of::Effort).filter(|effort| *effort != DEFAULT)
    }

    /// Counts each change of what [`Self::values`] and [`Self::commands`] give.
    pub fn version(&self) -> u64 {
        self.version
    }

    /// The values `of` can have, each with what is said of it.
    pub fn values(&self, of: Of) -> impl Iterator<Item = (&str, String)> {
        let choices = self.options.of(of).map(|setting| &setting.choices[..]);
        (choices.unwrap_or_default().iter())
            .filter(|choice| one_word(&choice.value))
            .map(|choice| {
                let mut said = first_line(&choice.name);
                let description = first_line(&choice.description);
                if !description.is_empty() {
                    said.push_str("  ");
                    said.push_str(&description);
                }
                (&*choice.value, said)
            })
    }

    /// The slash commands completion offers, each with what is said of it: oso's own two too, once the
    /// backend has listed any.
    pub fn commands(&self) -> impl Iterator<Item = (&str, String)> {
        let own = [
            ("model", "the model, from the next request on"),
            ("effort", "how much it thinks"),
        ];
        let listed = self.commands.as_deref().unwrap_or_default();
        (own.into_iter().filter(|_| !listed.is_empty()))
            .map(|(name, said)| (name, said.to_owned()))
            .chain(
                (listed.iter())
                    .filter(move |command| own.iter().all(|(name, _)| *name != command.name))
                    .filter(|command| one_word(&command.name))
                    .map(|command| {
                        let hint = first_line(&command.hint);
                        let gap = if hint.is_empty() { "" } else { "  " };
                        (
                            &*command.name,
                            format!("{hint}{gap}{}", first_line(&command.description)),
                        )
                    }),
            )
    }

    /// Whether opencode runs `text`, sent as a message, as a command: one it lists, or any while it has not
    /// listed them. It trims a message first.
    pub fn runs(&self, text: &str) -> bool {
        first_word(text.trim_start_matches(ends_word)).is_some_and(|word| match &self.commands {
            None => true,
            Some(listed) => listed.iter().any(|command| command.name == word),
        })
    }

    /// Why `text` is not sent, if it is not.
    pub fn unsent<'a>(&self, text: &'a str) -> Option<Unsent<'a>> {
        let word = first_word(text).filter(|word| CLEARS.contains(word))?;
        match &self.commands {
            None => Some(Unsent::Unknown),
            Some(listed) if listed.iter().any(|command| command.name == word) => None,
            Some(_) => Some(Unsent::Unlisted(word)),
        }
    }
}

/// What `of` is called.
pub fn name(of: Of) -> &'static str {
    match of {
        Of::Model => "model",
        Of::Effort => "effort",
        Of::Agent => "agent",
    }
}

/// The start of `text`'s first line, escaped, with `…` where anything of `text` is left out: it only helps to
/// choose. It is cut before it is escaped too, as thousands of descriptions may be long.
fn first_line(text: &str) -> String {
    let text = text.trim();
    let line = text.lines().next().unwrap_or_default();
    let start = &line[..line.floor_char_boundary(MAX_LINE)];
    let mut said = shown(start);
    if start.len() < text.len() && !said.ends_with('…') {
        said.push('…');
    }
    said
}

/// Whether `value` can be typed and read as it is: one word, with nothing in it that is shown escaped.
fn one_word(value: &str) -> bool {
    !value.is_empty() && !value.contains(ends_word) && shown(value) == value
}

#[cfg(test)]
mod tests;
