//! What an ACP session can be set to, such as its model, effort and mode, and the slash commands
//! it lists; and the line that sets one (ADR 0341).
//!
//! Must not depend on: threads or the UI; plain functions over a parsed value.
//!
//! - An option or a choice whose id cannot be sent back is counted, not read.

use serde_json::{Map, Value, json};

use super::fields::{List, MAX_FIELD, Text, id, list, string, text};
use super::{MAX_NAME, request_line};

/// The most options of a session read.
pub const MAX_OPTIONS: usize = 64;
/// The most choices of one option read, over all its groups: an agent lists every model of
/// every provider.
pub const MAX_CHOICES: usize = 4096;
/// The most slash commands read.
pub const MAX_COMMANDS: usize = 512;

/// Something a session can be set to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfigOption {
    pub id: String,
    pub name: Text,
    pub description: Text,
    pub about: About,
    pub setting: Setting,
}

/// What an option is about, as its `category` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum About {
    Model,
    Effort,
    Mode,
    Other(String),
}

/// An option's value now, and those it can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Setting {
    /// One of the choices; `None` when the value now is no id that can be sent back.
    Choice {
        now: Option<String>,
        choices: List<Choice>,
    },
    Flag(bool),
    /// Of a type not known here.
    Other(String),
}

/// A value an option can have.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub name: Text,
    pub description: Text,
}

/// A slash command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Command {
    pub name: String,
    pub description: Text,
    /// What to type after it.
    pub hint: Option<Text>,
}

/// The line that sets the option `option` of `session` to `value`.
pub fn set(request: u64, session: &str, option: &str, value: &str) -> String {
    request_line(
        request,
        "session/set_config_option",
        &json!({ "sessionId": session, "configId": option, "value": value }),
    )
}

/// The options that the answer to [`set`] lists: all of the session's, as one may change others.
pub fn changed(result: &Value) -> Option<List<ConfigOption>> {
    read(result.as_object()?)
}

/// `configOptions` of an answer or an update.
pub(super) fn read(object: &Map<String, Value>) -> Option<List<ConfigOption>> {
    list(object, "configOptions", MAX_OPTIONS, option)
}

fn option(object: &Map<String, Value>) -> Option<ConfigOption> {
    Some(ConfigOption {
        id: id(object, "id")?,
        name: text(object, "name", MAX_NAME).unwrap_or_default(),
        description: text(object, "description", MAX_FIELD).unwrap_or_default(),
        about: match string(object, "category").unwrap_or_default() {
            "model" => About::Model,
            "thought_level" => About::Effort,
            "mode" => About::Mode,
            other => About::Other(super::name(other)),
        },
        setting: match string(object, "type").unwrap_or_default() {
            "select" => Setting::Choice {
                now: id(object, "currentValue"),
                choices: choices(object),
            },
            "boolean" => Setting::Flag(object.get("currentValue")?.as_bool()?),
            other => Setting::Other(super::name(other)),
        },
    })
}

/// An option's choices, those in groups in the groups' order.
fn choices(option: &Map<String, Value>) -> List<Choice> {
    let mut all = List::default();
    let items = option.get("options").and_then(Value::as_array);
    for item in items.into_iter().flatten() {
        match item.get("options").and_then(Value::as_array) {
            Some(group) => group.iter().for_each(|item| add(&mut all, item)),
            None => add(&mut all, item),
        }
    }
    all
}

fn add(all: &mut List<Choice>, item: &Value) {
    let choice = (item.as_object())
        .filter(|_| all.read.len() < MAX_CHOICES)
        .and_then(|item| {
            Some(Choice {
                value: id(item, "value")?,
                name: text(item, "name", MAX_NAME).unwrap_or_default(),
                description: text(item, "description", MAX_FIELD).unwrap_or_default(),
            })
        });
    match choice {
        Some(choice) => all.read.push(choice),
        None => all.unread += 1,
    }
}

/// `availableCommands` of an update.
pub(super) fn commands(object: &Map<String, Value>) -> Option<List<Command>> {
    list(object, "availableCommands", MAX_COMMANDS, |command| {
        let input = command.get("input").and_then(Value::as_object);
        Some(Command {
            name: id(command, "name")?,
            description: text(command, "description", MAX_FIELD).unwrap_or_default(),
            hint: input.and_then(|input| text(input, "hint", MAX_NAME)),
        })
    })
}
