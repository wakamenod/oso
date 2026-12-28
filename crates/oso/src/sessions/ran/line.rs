//! The one line that a hook sends oso, written and read (ADR 0352, section 5).
//!
//! Must not depend on: sockets, files, threads or the app; plain functions over text.
//!
//! - It comes from a process that a worker may have started itself, so what is read is bounded again, and
//!   judged again for a secret.

use serde_json::{Value, json};

use crate::sessions::driver::event::command::{Command, End, MAX_KEPT, may_hold_secret};
use crate::sessions::report::record::{MAX_DIRECTORY, MAX_ID, Told, What};

/// The longest name of a signal kept, in bytes.
const MAX_SIGNAL: usize = 32;

/// `told` as a line, with no line break.
pub(super) fn write(told: &Told) -> String {
    let mut line = match &told.what {
        What::Edited => json!({ "edited": true }),
        What::Unread => json!({ "unread": true }),
        What::Command {
            call,
            command,
            by_subagent,
            end,
        } => json!({
            "call": call,
            "text": command.text,
            "bytes": command.bytes,
            "may_hold_secret": command.may_hold_secret,
            "directory": command.directory,
            "by_subagent": by_subagent,
            "end": end.as_ref().map(written),
        }),
    };
    line["at"] = told.at.into();
    line.to_string()
}

fn written(end: &End) -> Value {
    match end {
        End::NoError => json!("no error"),
        End::Status(status) => json!({ "status": status }),
        End::Signal(signal) => json!({ "signal": signal }),
        End::Error => json!("error"),
        End::NotKnown | End::BeganNotKnown | End::Refused => json!("not known"),
    }
}

/// What `line` tells, `None` if it is no line of [`write`]'s.
pub(super) fn read(line: &str) -> Option<Told> {
    let line: Value = serde_json::from_str(line).ok()?;
    let at = line.get("at")?.as_u64()?;
    let says = |key: &str| line.get(key) == Some(&Value::Bool(true));
    let what = match () {
        () if says("edited") => What::Edited,
        () if says("unread") => What::Unread,
        () => {
            let text = within(line.get("text")?, MAX_KEPT)?;
            let bytes = usize::try_from(line.get("bytes")?.as_u64()?).ok()?;
            let directory = line.get("directory")?;
            let directory = match directory {
                Value::Null => None,
                directory => Some(within(directory, MAX_DIRECTORY)?),
            };
            let end = match line.get("end")? {
                Value::Null => None,
                end => Some(ended(end)?),
            };
            What::Command {
                call: within(line.get("call")?, MAX_ID)?,
                command: Command {
                    bytes: bytes.max(text.len()),
                    may_hold_secret: says("may_hold_secret") || may_hold_secret(&text),
                    text,
                    directory,
                },
                by_subagent: says("by_subagent"),
                end,
            }
        }
    };
    Some(Told { at, what })
}

fn within(value: &Value, most: usize) -> Option<String> {
    (value.as_str())
        .filter(|text| text.len() <= most)
        .map(str::to_owned)
}

fn ended(end: &Value) -> Option<End> {
    if let Some(status) = end.get("status") {
        return status.as_i64().map(End::Status);
    }
    if let Some(signal) = end.get("signal") {
        return within(signal, MAX_SIGNAL).map(End::Signal);
    }
    match end.as_str()? {
        "no error" => Some(End::NoError),
        "error" => Some(End::Error),
        "not known" => Some(End::NotKnown),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::{Command, End, MAX_DIRECTORY, MAX_ID, MAX_KEPT, Told, What, read, write};

    fn command(text: &str, end: Option<End>) -> Told {
        Told {
            at: 7,
            what: What::Command {
                call: "c".to_owned(),
                command: Command::new(text, Some("/work".to_owned())),
                by_subagent: true,
                end,
            },
        }
    }

    #[test]
    fn a_line_is_read_as_it_was_told() {
        let ends = [
            End::NoError,
            End::Status(7),
            End::Signal("SIGKILL".to_owned()),
            End::Error,
            End::NotKnown,
        ];
        let mut all: Vec<Told> = (ends.into_iter().map(Some).chain([None]))
            .map(|end| command("printf 'a\nb'", end))
            .collect();
        all.extend([What::Edited, What::Unread].map(|what| Told { at: 7, what }));
        for told in all {
            let line = write(&told);
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(read(&line), Some(told));
        }
    }

    /// The longest texts, each byte of them escaped, stay within what the socket takes.
    #[test]
    fn the_longest_line_is_within_the_limit() {
        let told = Told {
            at: u64::MAX,
            what: What::Command {
                call: "\u{1}".repeat(MAX_ID),
                command: Command::new(
                    &"\u{1}".repeat(MAX_KEPT * 2),
                    Some("\u{1}".repeat(MAX_DIRECTORY)),
                ),
                by_subagent: true,
                end: Some(End::Status(i64::MIN)),
            },
        };
        let line = write(&told);
        assert!(line.len() < crate::channel::ran::MAX_LINE, "{}", line.len());
        assert_eq!(read(&line), Some(told));
    }

    #[test]
    fn a_line_of_a_shells_own_is_bounded_and_judged_again() {
        let line = write(&command("just test", None));
        let long = "x".repeat(MAX_KEPT + 1);
        assert_eq!(read(&line.replace("just test", &long)), None);
        assert_eq!(read(&line.replace("/work", &long)), None);
        for no in ["", "{}", "[]", r#"{"at":1}"#, r#"{"edited":true}"#] {
            assert_eq!(read(no), None, "{no}");
        }
        let hidden = line.replace("just test", "curl -H 'Authorization: Bearer abc'");
        let Some(What::Command { command, .. }) = read(&hidden).map(|told| told.what) else {
            panic!("{hidden}");
        };
        assert!(command.may_hold_secret);
        assert_eq!(command.bytes, command.text.len());
    }
}
