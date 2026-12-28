//! A TUI worker's record as a value that a file can hold, and read again from one (ADR 0352, section 11).
//!
//! Must not depend on: files, git, threads, the channel, the UI or the app; plain values in and out.
//!
//! - A command that may hold a secret has no text there, so the file holds none of what the reader withholds.
//! - What is read may have been changed by another program of the user's: it is bounded and judged for a secret as a
//!   hook's line is. A record read again has a gap, as what came between was not heard.

use serde_json::{Value, json};

use super::{Entry, MAX_COMMANDS, MAX_DIRECTORY, MAX_ID, Record};
use crate::sessions::driver::event::command::{Command, End, MAX_KEPT, may_hold_secret};
use crate::sessions::report::reply::From;

/// The longest name of a signal kept, in bytes.
const MAX_SIGNAL: usize = 32;

impl Record {
    /// What a file keeps of it: its commands, never what one printed.
    pub fn kept(&self) -> Value {
        json!({
            "count": self.count,
            "edited_at": self.edited_at,
            "heard": self.heard,
            "commands": self.commands.iter().map(entry).collect::<Vec<_>>(),
        })
    }

    /// Puts before what it holds the commands of `earlier`, the same worker's record from before a restart, with a
    /// gap between them.
    pub fn follows(&mut self, mut earlier: Self) {
        for entry in std::mem::take(&mut self.commands) {
            earlier.told_command(
                entry.at,
                entry.call,
                entry.command,
                entry.by_subagent,
                entry.end,
            );
        }
        earlier.edited_at = earlier.edited_at.max(self.edited_at);
        earlier.heard |= self.heard;
        earlier.gap = true;
        *self = earlier;
    }

    /// The record of a TUI worker in the directory `home` that [`Record::kept`] made `value` of, with a gap; `None`
    /// if it is none.
    pub fn again(value: &Value, home: String) -> Option<Self> {
        let count = value.get("count")?.as_u64()?;
        let commands = value.get("commands")?.as_array()?;
        if commands.len() > MAX_COMMANDS {
            return None;
        }
        let mut record = Self::new(From::Hooks, home, false);
        let mut last = 0;
        for command in commands {
            let entry = entry_of(command)?;
            if entry.number <= last || entry.number > count {
                return None;
            }
            last = entry.number;
            record.commands.push_back(entry);
        }
        record.count = count;
        record.edited_at = value.get("edited_at").and_then(Value::as_u64);
        record.heard = value.get("heard") == Some(&Value::Bool(true));
        Some(record)
    }
}

fn entry(entry: &Entry) -> Value {
    let Command {
        text,
        bytes,
        may_hold_secret,
        directory,
    } = &entry.command;
    json!({
        "n": entry.number,
        "call": entry.call,
        "at": entry.at,
        "text": if *may_hold_secret { "" } else { text },
        "bytes": bytes,
        "may_hold_secret": may_hold_secret,
        "directory": directory,
        "by_subagent": entry.by_subagent,
        "end": entry.end.as_ref().map(end),
    })
}

fn entry_of(value: &Value) -> Option<Entry> {
    let says = |key: &str| value.get(key) == Some(&Value::Bool(true));
    let text = within(value.get("text")?, MAX_KEPT)?;
    let mut entry = Entry {
        number: value.get("n")?.as_u64()?,
        call: within(value.get("call")?, MAX_ID)?,
        command: Command {
            bytes: usize::try_from(value.get("bytes")?.as_u64()?)
                .ok()?
                .max(text.len()),
            may_hold_secret: says("may_hold_secret") || may_hold_secret(&text),
            text,
            directory: match value.get("directory")? {
                Value::Null => None,
                directory => Some(within(directory, MAX_DIRECTORY)?),
            },
        },
        by_subagent: says("by_subagent"),
        end: None,
        error: false,
        at: value.get("at")?.as_u64()?,
    };
    entry.ends(match value.get("end")? {
        Value::Null => None,
        end => Some(end_of(end)?),
    });
    Some(entry)
}

/// `end` as a value: a hook's line has it so too.
pub fn end(end: &End) -> Value {
    match end {
        End::NoError => json!("no error"),
        End::Status(status) => json!({ "status": status }),
        End::Signal(signal) => json!({ "signal": signal }),
        End::Error => json!("error"),
        End::NotKnown | End::BeganNotKnown | End::Refused => json!("not known"),
    }
}

/// The end that [`end`] made `value` of.
pub fn end_of(value: &Value) -> Option<End> {
    if let Some(status) = value.get("status") {
        return status.as_i64().map(End::Status);
    }
    if let Some(signal) = value.get("signal") {
        return within(signal, MAX_SIGNAL).map(End::Signal);
    }
    match value.as_str()? {
        "no error" => Some(End::NoError),
        "error" => Some(End::Error),
        "not known" => Some(End::NotKnown),
        _ => None,
    }
}

/// The text that `value` is, of at most `most` bytes.
pub fn within(value: &Value, most: usize) -> Option<String> {
    (value.as_str())
        .filter(|text| text.len() <= most)
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::super::{Told, What};
    use super::{Command, End, From, MAX_COMMANDS, Record};
    use crate::sessions::report::reply::Mark;
    use crate::sessions::report::{Claim, Outcome};

    fn told(record: &mut Record, at: u64, text: &str, end: Option<End>) {
        record.told(Told {
            at,
            what: What::Command {
                call: format!("c{at}"),
                command: Command::new(text, Some("/work/sub".to_owned())),
                by_subagent: at == 2,
                end,
            },
        });
    }

    fn record() -> Record {
        let mut record = Record::new(From::Hooks, "/work".to_owned(), true);
        told(&mut record, 1, "just ci", Some(End::Status(101)));
        told(&mut record, 2, "just test", Some(End::NoError));
        told(&mut record, 3, "export API_KEY=abc", None);
        told(
            &mut record,
            5,
            "sleep 9",
            Some(End::Signal("SIGKILL".to_owned())),
        );
        record.told(Told {
            at: 4,
            what: What::Edited,
        });
        record
    }

    #[test]
    fn a_record_read_again_says_the_same_with_a_gap() {
        let record = record();
        let text = record.kept().to_string();
        let value: Value = serde_json::from_str(&text).unwrap();
        let again = Record::again(&value, "/work".to_owned()).unwrap();
        let claims = ["just ci", "just test", "sleep 9"].map(|command| Claim {
            command: command.to_owned(),
            outcome: Outcome::Passed,
            note: None,
        });
        assert_eq!(again.check(&claims), record.check(&claims));
        let (now, before) = (again.ran(None, &claims), record.ran(None, &claims));
        assert_eq!(now.commands, before.commands);
        assert!(now.gap && !before.gap);
        let other = Claim {
            command: "just lint".to_owned(),
            ..claims[0].clone()
        };
        assert_eq!(again.check(&[other])[0].mark, Mark::NotCheckable);
    }

    /// A command that ran over the restart has its start in the file and its end in what came after.
    #[test]
    fn what_came_after_a_restart_goes_behind_what_was_kept() {
        let mut before = record();
        told(&mut before, 6, "just e2e", None);
        let value: Value = serde_json::from_str(&before.kept().to_string()).unwrap();
        let mut after = Record::new(From::Hooks, "/work".to_owned(), false);
        after.told(Told {
            at: 9,
            what: What::Command {
                call: "c6".to_owned(),
                command: Command::new("just e2e", None),
                by_subagent: false,
                end: Some(End::Status(2)),
            },
        });
        told(&mut after, 10, "git status", Some(End::NoError));
        after.follows(Record::again(&value, "/work".to_owned()).unwrap());
        let ran = after.ran(None, &[]);
        let said: Vec<_> = (ran.commands.iter())
            .map(|command| (command.number, command.end.words()))
            .collect();
        assert_eq!(
            said[..2],
            [
                (6, "ran, no error".to_owned()),
                (5, "ran, ended with 2".to_owned())
            ]
        );
        assert_eq!((said.len(), ran.gap), (6, true));
    }

    #[test]
    fn a_command_that_may_hold_a_secret_is_kept_without_its_text() {
        let text = record().kept().to_string();
        assert!(
            !text.contains("API_KEY") && !text.contains("abcdef"),
            "{text}"
        );
        let again = Record::again(&serde_json::from_str(&text).unwrap(), String::new()).unwrap();
        assert_eq!(again.ran(None, &[]).withheld, 1);
    }

    #[test]
    fn a_text_changed_to_hold_a_secret_is_withheld() {
        let mut value = record().kept();
        value["commands"][0]["text"] = json!("export API_KEY=abc");
        let again = Record::again(&value, String::new()).unwrap();
        assert_eq!(again.ran(None, &[]).withheld, 2);
    }

    #[test]
    fn what_is_no_record_is_refused_whole() {
        let changed = |change: &dyn Fn(&mut Value)| {
            let mut value = record().kept();
            change(&mut value);
            Record::again(&value, String::new()).is_none()
        };
        assert!(!changed(&|_| {}));
        assert!(
            changed(&|value| value["count"] = json!(2)),
            "a number past it"
        );
        assert!(
            changed(&|value| value["commands"][1]["n"] = json!(1)),
            "twice"
        );
        assert!(changed(
            &|value| value["commands"][0]["text"] = json!("x".repeat(2049))
        ));
        assert!(changed(&|value| value["commands"][0]["end"] = json!("fine")));
        assert!(changed(&|value| value["commands"][0]["at"] = json!(-1)));
        assert!(changed(&|value| {
            let one = value["commands"][0].clone();
            value["commands"] = Value::Array(vec![one; MAX_COMMANDS + 1]);
        }));
    }
}
