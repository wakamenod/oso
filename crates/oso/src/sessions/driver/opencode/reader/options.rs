//! What a session on opencode can be set to and which slash commands it lists, as the reader keeps them
//! and gives them to all (ADR 0341, steps 8.1 and 8.2); and the line that sets one.
//!
//! Must not depend on: threads, files, sockets or the UI; it is given lines, and gives events and lines.
//!
//! - An event is given only for a list that differs from the last one, as opencode says all of it again
//!   with each change.
//! - **One set waits at a time.** An answer that refuses one changes nothing here.

use std::sync::Arc;

use super::super::super::acp::connection::{Outcome, Refusal, Sent};
use super::super::super::acp::fields::List;
use super::super::super::acp::options::{self, About, ConfigOption};
use super::Reader;
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::options::{Choice, Command, Of, Options, Setting};

/// What was last given, and the ids that opencode's lines name the settings by.
#[derive(Debug, Default)]
pub(super) struct Kept {
    options: Options,
    model: Option<String>,
    effort: Option<String>,
    agent: Option<String>,
    commands: Option<Vec<Command>>,
}

impl Reader {
    /// The line that sets `of` to `value`; `None` while another set waits, before the session is open,
    /// or where opencode does not list that value.
    pub fn set(&mut self, of: Of, value: &str) -> Option<String> {
        let session = self.session.clone().filter(|_| self.begin.is_open())?;
        if self.connection.setting() {
            return None;
        }
        let setting = self.kept.options.of(of)?;
        if !setting.choices.iter().any(|choice| choice.value == value) {
            return None;
        }
        let id = match of {
            Of::Model => self.kept.model.clone(),
            Of::Effort => self.kept.effort.clone(),
            Of::Agent => self.kept.agent.clone(),
        }?;
        let line = |number| options::set(number, &session, &id, value);
        self.connection.send(Sent::Set, line).map(|(_, line)| line)
    }

    /// Whether a set waits for its answer.
    pub fn setting(&self) -> bool {
        self.connection.setting()
    }

    /// Keeps `options`, all that a line lists: the event, if they differ from the last.
    pub(super) fn options(&mut self, options: Option<&List<ConfigOption>>) -> Option<Event> {
        let options = options?;
        let mut now = Options::default();
        let (mut model, mut effort, mut agent) = (None, None, None);
        for option in &options.read {
            let options::Setting::Choice {
                now: value,
                choices,
            } = &option.setting
            else {
                continue;
            };
            let (place, id, before) = match option.about {
                About::Model => (&mut now.model, &mut model, &self.kept.options.model),
                About::Effort => (&mut now.effort, &mut effort, &self.kept.options.effort),
                About::Mode => (&mut now.agent, &mut agent, &self.kept.options.agent),
                About::Other(_) => continue,
            };
            // The first of a kind is the one.
            if place.is_none() {
                *id = Some(option.id.clone());
                *place = Some(Setting {
                    now: value.clone(),
                    choices: same_or_new(before.as_ref(), choices),
                });
            }
        }
        if let Some(value) = now
            .model
            .as_ref()
            .map(|m| m.now.clone().unwrap_or_default())
            && value != self.model
        {
            // The window was the model's before.
            self.window = None;
            self.model = value;
        }
        (self.kept.model, self.kept.effort, self.kept.agent) = (model, effort, agent);
        if now == self.kept.options {
            return None;
        }
        self.kept.options = now.clone();
        Some(Event::Options(Box::new(now)))
    }

    /// The answer to a set: what it lists, if it was made, then that it is over.
    pub(super) fn was_set(&mut self, outcome: &Outcome<List<ConfigOption>>) -> Vec<Event> {
        let options = self.options(outcome.as_ref().ok());
        let refused = match outcome {
            Ok(_) => None,
            Err(Refusal::Failed(failure)) => Some(failure.message.text.clone()),
            Err(Refusal::Unread) => Some(String::new()),
        };
        options
            .into_iter()
            .chain([Event::WasSet { refused }])
            .collect()
    }

    /// Keeps `commands`: the event, if they differ from the last.
    pub(super) fn commands(&mut self, commands: &List<options::Command>) -> Option<Event> {
        let commands: Vec<Command> = (commands.read.iter())
            .map(|command| Command {
                name: command.name.clone(),
                description: command.description.text.clone(),
                hint: (command.hint.as_ref()).map_or_else(String::new, |hint| hint.text.clone()),
            })
            .collect();
        if self.kept.commands.as_ref() == Some(&commands) {
            return None;
        }
        self.kept.commands = Some(commands.clone());
        Some(Event::Commands(commands))
    }
}

/// `choices`, or those of `before` where they are the same.
fn same_or_new(before: Option<&Setting>, choices: &List<options::Choice>) -> Arc<[Choice]> {
    let same = |before: &&Setting| {
        before.choices.len() == choices.read.len()
            && (before.choices.iter().zip(&choices.read)).all(|(old, new)| {
                old.value == new.value
                    && old.name == new.name.text
                    && old.description == new.description.text
            })
    };
    match before.filter(same) {
        Some(before) => Arc::clone(&before.choices),
        None => (choices.read.iter())
            .map(|choice| Choice {
                value: choice.value.clone(),
                name: choice.name.text.clone(),
                description: choice.description.text.clone(),
            })
            .collect(),
    }
}
