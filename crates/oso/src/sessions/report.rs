//! A worker's report (ADR 0352): what it wrote, read within its limits, and its number. [`record`] holds
//! the commands it ran, and [`reply`] makes what its orchestrator reads.
//!
//! Must not depend on: files, git, threads, the channel, the UI or the app; the caller gives the facts and the
//! time.
//!
//! - **A report is information, never a permission:** nothing here acts on one.
//! - Nothing is cut silently: a field past its limit refuses the call and names the field.
//! - A session keeps one report, the newest. Its number says how many it filed.

pub mod page;
pub mod record;
pub mod reply;

#[cfg(test)]
mod tests;

use oso_core::date::Date;
use serde_json::{Map, Value};

/// The most bytes of a report's texts together.
pub const MAX_ALL: usize = 32 * 1024;
/// The most bytes of the summary, of one command, of a command's note, of one thing left and of what stopped it.
pub const MAX_SUMMARY: usize = 4 * 1024;
pub const MAX_COMMAND: usize = 2 * 1024;
pub const MAX_NOTE: usize = 512;
pub const MAX_LEFT: usize = 512;
pub const MAX_STOPPED: usize = 2 * 1024;
/// The most commands, and the most things left.
pub const MAX_ITEMS: usize = 20;

/// How far the worker says it came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Done,
    Partial,
    Blocked,
}

impl Status {
    pub const ALL: [Self; 3] = [Self::Done, Self::Partial, Self::Blocked];

    pub fn name(self) -> &'static str {
        match self {
            Self::Done => "done",
            Self::Partial => "partial",
            Self::Blocked => "blocked",
        }
    }
}

/// How the worker says a command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Passed,
    Failed,
    Unknown,
}

impl Outcome {
    pub const ALL: [Self; 3] = [Self::Passed, Self::Failed, Self::Unknown];

    pub fn name(self) -> &'static str {
        match self {
            Self::Passed => "passed",
            Self::Failed => "failed",
            Self::Unknown => "unknown",
        }
    }
}

/// A command the worker names as proof.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Claim {
    pub command: String,
    pub outcome: Outcome,
    pub note: Option<String>,
}

/// What the worker wrote: another agent's words, kept as they came.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    pub status: Status,
    pub summary: String,
    pub commands: Vec<Claim>,
    pub left: Vec<String>,
    pub stopped: Option<String>,
}

/// A report as it is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    /// From 1, one more for each that the session files.
    pub number: u64,
    /// When it was filed, as the caller writes a time.
    pub filed: String,
    /// The orchestrator, or another session, has read it.
    pub read: bool,
    pub words: Words,
}

/// `seconds` since 1970 as a time in the zone `offset` seconds east of UTC: `2026-12-27T14:02:11+09:00`.
pub fn time(seconds: i64, offset: i32) -> String {
    let offset = i64::from(offset) / 60 * 60;
    let local = seconds.saturating_add(offset);
    let (day, second) = (local.div_euclid(86_400), local.rem_euclid(86_400));
    let (hours, minutes) = (offset.abs() / 3600, offset.abs() / 60 % 60);
    format!(
        "{}T{:02}:{:02}:{:02}{}{hours:02}:{minutes:02}",
        Date::from_days(day),
        second / 3600,
        second / 60 % 60,
        second % 60,
        if offset < 0 { '-' } else { '+' },
    )
}

impl Report {
    /// The report that takes the place of `before`, and whether that one had not been read.
    pub fn after(before: Option<&Self>, words: Words, filed: String) -> (Self, bool) {
        let number = before.map_or(0, |before| before.number).saturating_add(1);
        let report = Self {
            number,
            filed,
            read: false,
            words,
        };
        (report, before.is_some_and(|before| !before.read))
    }
}

/// The report in `session_report`'s arguments.
///
/// # Errors
///
/// What is wrong, and in which field, for the worker to mend: a field that is missing, unknown, of another kind
/// or past its limit.
pub fn read(arguments: &Map<String, Value>) -> Result<Words, String> {
    let fields = ["status", "summary", "commands", "left", "stopped"];
    only(arguments, "", &fields)?;
    let words = Words {
        status: one_of(arguments, "status", "status", Status::ALL, Status::name)?,
        summary: needed(arguments, "summary", "summary", MAX_SUMMARY)?,
        commands: list(arguments, "commands")?
            .iter()
            .enumerate()
            .map(|(at, value)| claim(value, at + 1))
            .collect::<Result<_, _>>()?,
        left: list(arguments, "left")?
            .iter()
            .enumerate()
            .map(|(at, value)| string(value, &format!("left {}", at + 1), MAX_LEFT))
            .collect::<Result<_, _>>()?,
        stopped: optional(arguments, "stopped", "stopped", MAX_STOPPED)?,
    };
    let all = words.bytes();
    if all > MAX_ALL {
        return Err(format!(
            "the report's texts are {all} bytes together, and at most {MAX_ALL} are taken: \
             shorten summary, commands or left"
        ));
    }
    Ok(words)
}

impl Words {
    fn bytes(&self) -> usize {
        let commands = self.commands.iter();
        let claims =
            commands.map(|claim| claim.command.len() + claim.note.as_ref().map_or(0, String::len));
        self.summary.len()
            + claims.sum::<usize>()
            + self.left.iter().map(String::len).sum::<usize>()
            + self.stopped.as_ref().map_or(0, String::len)
    }
}

/// The command that `value`, the `nth` of the list from 1, names.
fn claim(value: &Value, nth: usize) -> Result<Claim, String> {
    let whole = format!("commands {nth}");
    let Value::Object(fields) = value else {
        return Err(format!(
            "{whole} must be an object with command and outcome"
        ));
    };
    only(
        fields,
        &format!("{whole}: "),
        &["command", "outcome", "note"],
    )?;
    let place = |name: &str| format!("{whole}: {name}");
    Ok(Claim {
        command: needed(fields, "command", &place("command"), MAX_COMMAND)?,
        outcome: one_of(
            fields,
            "outcome",
            &place("outcome"),
            Outcome::ALL,
            Outcome::name,
        )?,
        note: optional(fields, "note", &place("note"), MAX_NOTE)?,
    })
}

/// Refuses a field that is none of `known`; `place` says where, before its name.
fn only(fields: &Map<String, Value>, place: &str, known: &[&str]) -> Result<(), String> {
    match fields.keys().find(|name| !known.contains(&name.as_str())) {
        None => Ok(()),
        Some(name) => {
            let name = &name[..name.floor_char_boundary(64)];
            Err(format!(
                "{place}{name:?} is no field: it takes {}",
                known.join(", ")
            ))
        }
    }
}

/// The one of `all` that the field `name` names by its `word`.
fn one_of<T: Copy, const N: usize>(
    fields: &Map<String, Value>,
    name: &str,
    place: &str,
    all: [T; N],
    word: fn(T) -> &'static str,
) -> Result<T, String> {
    let given = fields.get(name).and_then(Value::as_str);
    let found = all.into_iter().find(|one| given == Some(word(*one)));
    found.ok_or_else(|| format!("{place} must be one of {}", all.map(word).join(", ")))
}

/// The list `name`, empty if it is not given.
fn list<'a>(fields: &'a Map<String, Value>, name: &str) -> Result<&'a [Value], String> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(list)) if list.len() > MAX_ITEMS => Err(format!(
            "{name} has {} entries, and at most {MAX_ITEMS} are taken",
            list.len()
        )),
        Some(Value::Array(list)) => Ok(list),
        Some(_) => Err(format!("{name} must be a list")),
    }
}

fn needed(
    fields: &Map<String, Value>,
    name: &str,
    place: &str,
    max: usize,
) -> Result<String, String> {
    match fields.get(name) {
        None | Some(Value::Null) => Err(format!("{place} is missing")),
        Some(value) => string(value, place, max),
    }
}

/// The text `name`; one that is not given or blank is none.
fn optional(
    fields: &Map<String, Value>,
    name: &str,
    place: &str,
    max: usize,
) -> Result<Option<String>, String> {
    match fields.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) if text.trim().is_empty() && text.len() <= max => Ok(None),
        Some(value) => string(value, place, max).map(Some),
    }
}

/// The text that `value` is, not blank and of at most `max` bytes.
fn string(value: &Value, place: &str, max: usize) -> Result<String, String> {
    match value {
        Value::String(text) if text.len() > max => Err(format!(
            "{place} is {} bytes, and at most {max} are taken",
            text.len()
        )),
        Value::String(text) if text.trim().is_empty() => Err(format!("{place} is blank")),
        Value::String(text) => Ok(text.clone()),
        _ => Err(format!("{place} must be a string")),
    }
}
