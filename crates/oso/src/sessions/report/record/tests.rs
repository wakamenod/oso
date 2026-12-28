//! What a record keeps of a worker's calls, read from lines in Claude Code's form, and what it says of them
//! (ADR 0352, sections 4 and 4a).
//!
//! Must not depend on: files, git, threads or the app.

use serde_json::{Value, json};

use super::{MAX_ANSWER, MAX_ANSWER_BYTES, MAX_COMMANDS, MAX_EDITS, MAX_GIVEN, Record};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::call::{Called, Kind, ToolInput};
use crate::sessions::driver::event::command::{Command, MAX_KEPT};
use crate::sessions::driver::event::{Block, Event, Message};
use crate::sessions::native::past::{Missing, Past, Since};
use crate::sessions::report::reply::{Checked, From, Mark, Text, command};
use crate::sessions::report::{Claim, Outcome};

fn record() -> Record {
    Record::new(From::Stream, "/work".to_owned(), true)
}

fn hear(record: &mut Record, line: &Value) {
    record.hear(&parse(line.to_string().as_bytes()));
}

fn calls(record: &mut Record, id: &str, tool: &str, input: &Value, parent: Option<&str>) {
    hear(
        record,
        &json!({ "type": "assistant", "parent_tool_use_id": parent, "message": { "id": format!("m{id}"),
            "role": "assistant", "content": [{ "type": "tool_use", "id": id, "name": tool, "input": input }] } }),
    );
}

fn runs(record: &mut Record, id: &str, command: &str) {
    calls(
        record,
        id,
        "Bash",
        &json!({ "command": command, "description": "WORDS" }),
        None,
    );
}

/// The result of call `id`, an error with `error`'s text or one that went well; `more` beside it.
fn ends(record: &mut Record, id: &str, error: Option<&str>, more: &Value) {
    let mut line = json!({ "type": "user", "message": { "role": "user", "content": [{ "type": "tool_result",
        "tool_use_id": id, "is_error": error.is_some(), "content": error.unwrap_or("OUTPUT") }] } });
    for (key, value) in more.as_object().unwrap() {
        line[key] = value.clone();
    }
    hear(record, &line);
}

fn claim(command: &str, outcome: Outcome) -> Claim {
    Claim {
        command: command.to_owned(),
        outcome,
        note: None,
    }
}

fn check(record: &Record, command: &str, outcome: Outcome) -> Checked {
    record.check(&[claim(command, outcome)]).remove(0)
}

fn mark(record: &Record, command: &str) -> String {
    check(record, command, Outcome::Unknown).mark.words()
}

/// A call that runs a command, with `input`, as a session on opencode gives it.
fn shell(id: &str, input: ToolInput) -> Event {
    let call = Called {
        id: id.to_owned(),
        name: "shell".to_owned(),
        server: None,
        kind: Kind::Run,
    };
    Event::Message(Message {
        id: id.to_owned(),
        uuid: None,
        parent: None,
        blocks: vec![Block::ToolUse {
            call,
            input: Box::new(input),
        }],
        usage: None,
    })
}

fn too_long() -> Event {
    let input = ToolInput {
        cut: true,
        ..ToolInput::default()
    };
    shell("c", input)
}

fn none() -> Value {
    json!({})
}

#[test]
fn a_command_is_marked_with_how_it_ended() {
    let mut record = record();
    let meta = |id: &str, more: Value| {
        let mut meta = json!({ "id": id });
        for (key, value) in more.as_object().unwrap() {
            meta[key] = value.clone();
        }
        json!({ "tool_result_meta": [meta] })
    };
    let kind = json!({ "non_execution_kind": "user-rejected" });
    let stopped =
        json!({ "non_execution_kind": "user-rejected", "call_ended": "stopped_during_run" });
    let behind = json!({ "tool_use_result": { "backgroundTaskId": "b", "interrupted": false } });
    for (id, error, more) in [
        ("good", None, none()),
        ("bad", Some("Exit code 101\nOUTPUT"), none()),
        ("error", Some("OUTPUT"), none()),
        ("no", Some("No"), meta("no", kind)),
        ("cut", Some("Stopped"), meta("cut", stopped)),
        ("behind", None, behind),
    ] {
        runs(&mut record, id, &format!("run {id}"));
        ends(&mut record, id, error, &more);
    }
    runs(&mut record, "runs", "run runs");
    runs(&mut record, "denied", "run denied");
    hear(
        &mut record,
        &json!({ "type": "system", "subtype": "permission_denied", "tool_use_id": "denied", "message": "No" }),
    );
    // The result of a refused call is no other end.
    ends(&mut record, "denied", Some("Exit code 1"), &none());
    for (id, expected) in [
        ("good", "ran, no error"),
        ("bad", "ran, ended with 101"),
        ("error", "ran, error"),
        ("no", "refused"),
        ("cut", "ran, end not known"),
        ("behind", "ran, end not known"),
        ("runs", "ran, end not known"),
        ("denied", "refused"),
    ] {
        assert_eq!(mark(&record, &format!("run {id}")), expected);
    }
    // Whether it differs from what the worker says.
    for (id, passed, failed) in [
        ("good", false, true),
        ("bad", true, false),
        ("no", true, false),
        ("cut", false, false),
        ("behind", false, false),
    ] {
        let command = format!("run {id}");
        let differs = |outcome| check(&record, &command, outcome).differs;
        assert_eq!(differs(Outcome::Passed), passed, "{id}");
        assert_eq!(differs(Outcome::Failed), failed, "{id}");
        assert!(!differs(Outcome::Unknown), "{id}");
    }
}

#[test]
fn a_command_in_the_background_ends_when_its_task_does() {
    for (status, expected) in [
        ("completed", "ran, no error"),
        ("failed", "ran, error"),
        ("stopped", "ran, end not known"),
    ] {
        let mut record = record();
        runs(&mut record, "c", "serve");
        let behind = json!({ "tool_use_result": { "backgroundTaskId": "b" } });
        ends(&mut record, "c", None, &behind);
        let task = |subtype: &str| json!({ "type": "system", "subtype": subtype, "tool_use_id": "c", "status": status });
        hear(&mut record, &task("task_updated"));
        assert_eq!(mark(&record, "serve"), "ran, end not known");
        hear(&mut record, &task("task_notification"));
        assert_eq!(mark(&record, "serve"), expected);
        // An end that was seen stays.
        runs(&mut record, "d", "make");
        ends(&mut record, "d", None, &none());
        let late = json!({ "type": "system", "subtype": "task_notification", "tool_use_id": "d", "status": "failed" });
        hear(&mut record, &late);
        assert_eq!(mark(&record, "make"), "ran, no error");
    }
}

/// No part of a longer command matches, and of two alike the last counts.
#[test]
fn a_command_matches_the_last_whose_whole_text_is_the_same() {
    let mut record = record();
    runs(&mut record, "1", "just ci");
    ends(&mut record, "1", Some("Exit code 1"), &none());
    runs(&mut record, "2", "just ci | tail");
    ends(&mut record, "2", None, &none());
    assert_eq!(mark(&record, " just ci\n"), "ran, ended with 1");
    runs(&mut record, "3", " just ci ");
    ends(&mut record, "3", None, &none());
    assert_eq!(mark(&record, "just ci"), "ran, no error");
    assert_eq!(mark(&record, "just"), "not found");
    assert_eq!(mark(&record, "ci | tail"), "not found");
    let ran = record.ran(None, &[claim("just ci", Outcome::Passed)]);
    let named: Vec<u64> = (ran.commands.iter())
        .filter(|command| command.named)
        .map(|command| command.number)
        .collect();
    assert_eq!(named, [3]);
    // One kept cut never matches, and the line told again is one command.
    let long = "a".repeat(MAX_KEPT + 1);
    runs(&mut record, "4", &long);
    runs(&mut record, "4", &long);
    assert_eq!(mark(&record, &long[..MAX_KEPT]), "not found");
    assert_eq!(record.ran(None, &[]).commands.len(), 4);
}

#[test]
fn a_record_that_lost_something_says_so_and_accuses_nobody() {
    let whole = record();
    assert_eq!(check(&whole, "a", Outcome::Passed).mark, Mark::NotFound);
    let mut lost = record();
    lost.lost();
    let late = Record::new(From::Hooks, "/work".to_owned(), false);
    // One whose command was too long to read.
    let mut long = record();
    long.hear(&too_long());
    for record in [&lost, &late, &long] {
        assert_eq!(check(record, "a", Outcome::Passed).mark, Mark::NotCheckable);
        assert!(record.ran(None, &[]).gap);
    }
    let mut full = record();
    for n in 0..=MAX_COMMANDS {
        runs(&mut full, &n.to_string(), &format!("echo {n}"));
    }
    assert_eq!(
        check(&full, "echo 0", Outcome::Passed).mark,
        Mark::NotCheckable
    );
    let ran = full.ran(None, &[]);
    assert_eq!((ran.earlier_not_kept, ran.gap, ran.more), (1, false, true));
    assert_eq!(mark(&full, "echo 1"), "ran, end not known");
}

#[test]
fn an_edit_after_a_command_is_told_and_one_refused_is_not() {
    let edit = json!({ "file_path": "/work/a.rs" });
    let mut record = record();
    let edited = |record: &Record| check(record, "just ci", Outcome::Passed).edited_after;
    calls(&mut record, "e1", "Edit", &edit, None);
    ends(&mut record, "e1", None, &none());
    runs(&mut record, "c", "just ci");
    ends(&mut record, "c", None, &none());
    assert!(!edited(&record), "it was before");
    calls(&mut record, "e2", "Write", &edit, None);
    assert!(!edited(&record), "it has not ended");
    let refused =
        json!({ "tool_result_meta": [{ "id": "e2", "non_execution_kind": "user-rejected" }] });
    ends(&mut record, "e2", Some("No"), &refused);
    assert!(!edited(&record), "it was refused");
    calls(&mut record, "e3", "Edit", &edit, Some("agent"));
    ends(&mut record, "e3", None, &none());
    assert!(edited(&record));
    runs(&mut record, "d", "just ci");
    assert!(!edited(&record), "the new run is after it");
    // Past the limit the oldest is taken as done.
    for n in 0..=MAX_EDITS {
        calls(&mut record, &format!("m{n}"), "Edit", &edit, None);
    }
    assert!(edited(&record));
}

#[test]
fn what_a_subagent_ran_says_so_and_nothing_but_commands_is_given() {
    let mut record = record();
    calls(
        &mut record,
        "s",
        "Bash",
        &json!({ "command": "ls" }),
        Some("agent"),
    );
    ends(&mut record, "s", None, &none());
    calls(
        &mut record,
        "r",
        "Read",
        &json!({ "file_path": "/work/a" }),
        None,
    );
    runs(&mut record, "c", "just ci");
    ends(&mut record, "c", Some("Exit code 2\nOUTPUT"), &none());
    assert!(check(&record, "ls", Outcome::Passed).by_subagent);
    let ran = record.ran(None, &[]);
    let given: Vec<Value> = ran.commands.iter().map(command).collect();
    assert_eq!(
        given,
        [
            json!({ "n": 2, "command": "just ci", "end": "ran, ended with 2" }),
            json!({ "n": 1, "command": "ls", "end": "ran, no error", "by_subagent": true }),
        ]
    );
    let all = format!("{record:?}");
    assert!(!all.contains("OUTPUT") && !all.contains("WORDS"), "{all}");
}

#[test]
fn a_secret_is_withheld_whole_and_its_entry_stays() {
    let mut record = record();
    // The secret stands past what is kept.
    let late = format!("echo {} && TOKEN=abc run", "a".repeat(MAX_KEPT));
    runs(&mut record, "1", "just ci");
    runs(&mut record, "2", "tool --password abc");
    ends(&mut record, "2", None, &none());
    runs(&mut record, "3", &late);
    let ran = record.ran(None, &[]);
    assert_eq!(ran.withheld, 2);
    let given: Vec<Value> = ran.commands.iter().map(command).collect();
    let end = "ran, end not known";
    assert_eq!(
        given[0],
        json!({ "n": 3, "withheld": "may hold a secret", "end": end })
    );
    assert_eq!(
        given[1],
        json!({ "n": 2, "withheld": "may hold a secret", "end": "ran, no error" })
    );
    assert_eq!(given[2]["command"], "just ci");
    // Its mark is given all the same.
    assert_eq!(mark(&record, "tool --password abc"), "ran, no error");
}

#[test]
fn an_answer_is_bounded_and_the_next_goes_on_from_it() {
    let mut record = record();
    for n in 1..=MAX_ANSWER + 5 {
        runs(&mut record, &n.to_string(), &format!("echo {n}"));
    }
    let first = record.ran(None, &[]);
    assert_eq!((first.commands.len(), first.more), (MAX_ANSWER, true));
    let last = first.commands.last().unwrap().number;
    let rest = record.ran(Some(last), &[]);
    let numbers: Vec<u64> = rest.commands.iter().map(|command| command.number).collect();
    assert_eq!((numbers, rest.more), (vec![5, 4, 3, 2, 1], false));
    // Each byte here is six as JSON, so fewer fit.
    let mut wide = self::record();
    for n in 0..MAX_ANSWER {
        runs(&mut wide, &n.to_string(), &"\u{1}é".repeat(MAX_KEPT));
    }
    let ran = wide.ran(None, &[]);
    let bytes = |ran: &super::Ran| {
        (ran.commands.iter())
            .map(|one| command(one).to_string().len())
            .sum::<usize>()
    };
    assert!(ran.more && !ran.commands.is_empty());
    assert!(bytes(&ran) <= MAX_ANSWER_BYTES);
    let Text::Given { text, whole } = &ran.commands[0].text else {
        panic!("given");
    };
    assert_eq!((text.len(), *whole), (MAX_GIVEN, Some(3 * MAX_KEPT)));
}

/// A session on opencode says where a command ran; the session's own directory is not told.
#[test]
fn a_command_that_ran_elsewhere_says_where() {
    let mut record = record();
    for (n, directory) in [Some("/work/"), Some("/work/web"), None]
        .into_iter()
        .enumerate()
    {
        let text = format!("echo {n}");
        let command = Command::new(&text, directory.map(str::to_owned));
        let input = ToolInput {
            command: Some(Box::new(command)),
            ..ToolInput::default()
        };
        record.hear(&shell(&text, input));
    }
    let place = |n: usize| check(&record, &format!("echo {n}"), Outcome::Passed).directory;
    assert_eq!(
        [place(0), place(1), place(2)],
        [None, Some("/work/web".to_owned()), None]
    );
}

/// The host tells the last lines again after a restart, which the file held already.
#[test]
fn an_edit_told_again_is_no_later_edit() {
    let mut record = record();
    let edit = |record: &mut Record| {
        calls(
            record,
            "e",
            "Edit",
            &json!({ "file_path": "/work/a" }),
            None,
        );
        ends(record, "e", None, &none());
    };
    edit(&mut record);
    runs(&mut record, "c", "just ci");
    ends(&mut record, "c", None, &none());
    edit(&mut record);
    assert!(!check(&record, "just ci", Outcome::Passed).edited_after);
}

/// What a conversation says once it is read again, of `past`'s kind, with one call of `tool`.
fn read_again(record: &mut Record, id: &str, tool: &str, past: Past) {
    let line = json!({ "type": "assistant", "message": { "id": "m", "role": "assistant",
        "content": [{ "type": "tool_use", "id": id, "name": tool, "input": { "command": "ls", "prompt": "x" } }] } });
    let Event::Message(message) = parse(line.to_string().as_bytes()) else {
        unreachable!();
    };
    let said = vec![Said::Assistant(message)];
    Past { said, ..past }.tell(record);
}

#[test]
fn a_load_starts_a_new_record_and_says_what_it_lacks() {
    let whole = Past::default;
    for (tool, past, missing) in [
        ("Bash", whole(), "not found"),
        ("Agent", whole(), "not checkable"),
        (
            "Bash",
            Past {
                cut: true,
                ..whole()
            },
            "not checkable",
        ),
        (
            "Bash",
            Past {
                unreadable: 1,
                ..whole()
            },
            "not checkable",
        ),
    ] {
        let mut record = record();
        runs(&mut record, "old", "just old");
        record.lost();
        read_again(&mut record, "a", tool, past);
        assert_eq!(mark(&record, "just old"), missing, "it is new");
        assert_eq!(mark(&record, "just ci"), missing);
    }
    let mut record = record();
    runs(&mut record, "old", "just old");
    let missing = Past::missing(Missing::NotFound);
    read_again(&mut record, "a", "Bash", missing);
    assert_eq!(mark(&record, "just old"), "ran, end not known", "kept");
    assert_eq!(mark(&record, "just ci"), "not checkable");
}

#[test]
fn what_followed_goes_on_the_record() {
    let mut record = record();
    runs(&mut record, "old", "just old");
    let after = Past {
        since: Since::After { last: true },
        ..Past::default()
    };
    read_again(&mut record, "a", "Bash", after);
    assert_eq!(mark(&record, "just old"), "ran, end not known");
    assert_eq!(mark(&record, "ls"), "ran, end not known");
    assert_eq!(mark(&record, "just ci"), "not found");
}
