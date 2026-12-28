//! A report's fields, limits and numbers, and the three parts of what is read of it (ADR 0352).
//!
//! Must not depend on: files, git, threads or the app.

use serde_json::{Value, json};

use super::reply::{
    Changed, Checked, Command, Compared, Facts, From, MAX_FILES, Mark, Ran, Since, Text, Tree,
    reply,
};
use super::{
    Claim, MAX_ALL, MAX_COMMAND, MAX_ITEMS, MAX_LEFT, MAX_NOTE, MAX_STOPPED, MAX_SUMMARY, Outcome,
    Report, Status, Words, read,
};
use crate::sessions::driver::event::command::End;

fn given(arguments: &Value) -> Result<Words, String> {
    read(arguments.as_object().unwrap())
}

fn words() -> Words {
    given(&json!({
        "status": "partial",
        "summary": "Mended the retry.\nThe tests pass.",
        "commands": [
            { "command": "just ci", "outcome": "passed", "note": "twice" },
            { "command": "just e2e", "outcome": "unknown" },
        ],
        "left": ["Windows"],
        "stopped": "no network",
    }))
    .unwrap()
}

#[test]
fn a_report_is_read_as_it_was_written() {
    let read = words();
    assert_eq!(read.status, Status::Partial);
    assert_eq!(read.summary, "Mended the retry.\nThe tests pass.");
    let claim = Claim {
        command: "just ci".to_owned(),
        outcome: Outcome::Passed,
        note: Some("twice".to_owned()),
    };
    assert_eq!(read.commands[0], claim);
    assert_eq!(read.commands[1].note, None);
    assert_eq!(read.left, ["Windows"]);
    assert_eq!(read.stopped.as_deref(), Some("no network"));
    // Only the status and the summary are needed; one that is blank or null was not given.
    let least = json!({ "status": "done", "summary": "s", "left": null, "stopped": " " });
    let read = given(&least).unwrap();
    assert_eq!(
        (read.commands.len(), read.left.len(), read.stopped),
        (0, 0, None)
    );
}

/// A report whose field `name` is `value`.
fn with(name: &str, value: Value) -> Result<Words, String> {
    let mut report = json!({ "status": "done", "summary": "s" });
    report[name] = value;
    given(&report)
}

/// A report whose second command has `value` in its field `name`.
fn command(name: &str, value: Value) -> Result<Words, String> {
    let mut command = json!({ "command": "just ci", "outcome": "passed" });
    command[name] = value;
    let first = json!({ "command": "a", "outcome": "failed" });
    with("commands", json!([first, command]))
}

#[test]
fn a_field_past_its_limit_refuses_the_report_and_is_named() {
    let long = |bytes: usize| "a".repeat(bytes);
    for (max, fits, over, place) in [
        (
            MAX_SUMMARY,
            with("summary", json!(long(MAX_SUMMARY))),
            with("summary", json!(long(MAX_SUMMARY + 1))),
            "summary",
        ),
        (
            MAX_STOPPED,
            with("stopped", json!(long(MAX_STOPPED))),
            with("stopped", json!(long(MAX_STOPPED + 1))),
            "stopped",
        ),
        (
            MAX_LEFT,
            with("left", json!(["a", long(MAX_LEFT)])),
            with("left", json!(["a", long(MAX_LEFT + 1)])),
            "left 2",
        ),
        (
            MAX_COMMAND,
            command("command", json!(long(MAX_COMMAND))),
            command("command", json!(long(MAX_COMMAND + 1))),
            "commands 2: command",
        ),
        (
            MAX_NOTE,
            command("note", json!(long(MAX_NOTE))),
            command("note", json!(long(MAX_NOTE + 1))),
            "commands 2: note",
        ),
    ] {
        assert!(fits.is_ok(), "{fits:?}");
        assert_eq!(
            over.unwrap_err(),
            format!("{place} is {} bytes, and at most {max} are taken", max + 1)
        );
    }
    let many = |n: usize| with("left", json!(vec!["a"; n]));
    assert!(many(MAX_ITEMS).is_ok());
    assert_eq!(
        many(MAX_ITEMS + 1).unwrap_err(),
        "left has 21 entries, and at most 20 are taken"
    );
}

#[test]
fn a_field_that_is_missing_unknown_or_of_another_kind_refuses_the_report_and_is_named() {
    for (refused, why) in [
        (given(&json!({ "status": "done" })), "summary is missing"),
        (
            given(&json!({ "summary": "s" })),
            "status must be one of done, partial, blocked",
        ),
        (
            with("status", json!("Done")),
            "status must be one of done, partial, blocked",
        ),
        (with("summary", json!(" \n")), "summary is blank"),
        (with("summary", json!(1)), "summary must be a string"),
        (with("left", json!("Windows")), "left must be a list"),
        (with("left", json!(["a", ""])), "left 2 is blank"),
        (
            with("commands", json!(["just ci"])),
            "commands 1 must be an object with command and outcome",
        ),
        (
            command("outcome", json!("ok")),
            "commands 2: outcome must be one of passed, failed, unknown",
        ),
        (
            command("command", Value::Null),
            "commands 2: command is missing",
        ),
        (
            command("exit", json!(0)),
            "commands 2: \"exit\" is no field: it takes command, outcome, note",
        ),
        (
            with("files", json!([])),
            "\"files\" is no field: it takes status, summary, commands, left, stopped",
        ),
    ] {
        assert_eq!(refused.unwrap_err(), why);
    }
}

/// Each text fits and all of them together do not.
#[test]
fn a_report_past_its_size_is_refused_whole() {
    let command = |bytes: usize| json!({ "command": "a".repeat(bytes), "outcome": "passed" });
    let report = |summary: usize| {
        let commands = vec![command(MAX_COMMAND); 15];
        json!({ "status": "done", "summary": "s".repeat(summary), "commands": commands })
    };
    let room = MAX_ALL - 15 * MAX_COMMAND;
    assert!(given(&report(room)).is_ok());
    let why = given(&report(room + 1)).unwrap_err();
    assert!(
        why.starts_with("the report's texts are 32769 bytes together"),
        "{why}"
    );
}

#[test]
fn a_new_report_takes_the_next_number_and_says_when_the_last_was_not_read() {
    let (mut first, unread) = Report::after(None, words(), "t1".to_owned());
    assert_eq!((first.number, first.read, unread), (1, false, false));
    let (second, unread) = Report::after(Some(&first), words(), "t2".to_owned());
    assert_eq!((second.number, second.read, unread), (2, false, true));
    first.read = true;
    let (second, unread) = Report::after(Some(&first), words(), "t2".to_owned());
    assert_eq!((second.number, unread), (2, false));
}

fn checked(mark: Mark) -> Checked {
    Checked {
        mark,
        differs: false,
        edited_after: false,
        by_subagent: false,
        directory: None,
    }
}

fn facts() -> Facts {
    let failed = Checked {
        differs: true,
        edited_after: true,
        directory: Some("web".to_owned()),
        ..checked(Mark::Ran(End::Status(101)))
    };
    Facts {
        since: Compared {
            since: Since::Changed(2),
            secret: 0,
        },
        tree: Ok(Tree {
            commit: "4b48529f5".to_owned(),
            branch: Some("fix-login".to_owned()),
            compared_with: "origin/main".to_owned(),
            files: vec![Changed {
                path: "src/login.rs".to_owned(),
                lines: Some((41, 7)),
            }],
            more_files: 0,
            uncommitted: 1,
            secret: 0,
            not_looked_at: 0,
        }),
        unsaved: 0,
        shared: false,
        commands: vec![failed, checked(Mark::NotFound)],
    }
}

fn ran() -> Ran {
    let command = |number, text, end| Command {
        number,
        text,
        end,
        named: false,
        by_subagent: false,
        directory: None,
    };
    let text = |text: &str, whole| Text::Given {
        text: text.to_owned(),
        whole,
    };
    Ran {
        from: From::Stream,
        gap: false,
        earlier_not_kept: 3,
        withheld: 1,
        more: true,
        commands: vec![
            Command {
                named: true,
                ..command(6, text("just ci", None), End::Status(101))
            },
            command(5, Text::MayHoldSecret, End::NoError),
            command(
                4,
                text("echo a", Some(5000)),
                End::Signal("SIGKILL".to_owned()),
            ),
        ],
    }
}

#[test]
fn what_is_read_has_three_parts() {
    let (report, _) = Report::after(None, words(), "2026-12-27T14:02:11+09:00".to_owned());
    let expected = json!({
        "session": "fix-login", "number": 1, "filed": "2026-12-27T14:02:11+09:00",
        "oso": {
            "since": "changed: 2 files",
            "head": { "commit": "4b48529f5", "branch": "fix-login" },
            "compared_with": "origin/main",
            "files": [{ "path": "src/login.rs", "added": 41, "removed": 7 }],
            "uncommitted": 1, "unsaved": 0, "shared": false,
            "commands": [
                { "mark": "ran, ended with 101", "exit": 101, "differs": true, "edited_after": true, "in": "web" },
                { "mark": "not found" },
            ],
        },
        "worker": {
            "status": "partial", "summary": "Mended the retry.\nThe tests pass.",
            "commands": [
                { "command": "just ci", "outcome": "passed", "note": "twice" },
                { "command": "just e2e", "outcome": "unknown" },
            ],
            "left": ["Windows"], "stopped": "no network",
        },
        "ran": {
            "from": "stream", "gap": false, "earlier_not_kept": 3, "withheld": 1, "more": true,
            "commands": [
                { "n": 6, "command": "just ci", "end": "ran, ended with 101", "named": true },
                { "n": 5, "withheld": "may hold a secret", "end": "ran, no error" },
                { "n": 4, "command": "echo a", "cut": true, "bytes": 5000, "end": "ran, ended by SIGKILL" },
            ],
        },
    });
    assert_eq!(
        reply("fix-login", Some((&report, &facts())), Some(&ran())),
        expected
    );
}

/// The commands are given before any report, and never to the worker itself.
#[test]
fn a_part_that_is_not_there_is_left_out() {
    let none = reply("fix-login", None, Some(&ran()));
    assert_eq!(none["report"], "none filed");
    assert!(
        none.get("oso").is_none() && none.get("worker").is_none(),
        "{none}"
    );
    assert_eq!(none["ran"]["commands"].as_array().unwrap().len(), 3);
    let (report, _) = Report::after(None, words(), "t".to_owned());
    let own = reply("fix-login", Some((&report, &facts())), None);
    assert!(own.get("ran").is_none(), "{own}");
}

#[test]
fn osos_part_holds_no_word_of_the_workers() {
    let mut report = Report::after(None, words(), "t".to_owned()).0;
    report.words.summary = "WORKER".to_owned();
    report.words.commands[0].command = "WORKER".to_owned();
    report.words.commands[0].note = Some("WORKER".to_owned());
    report.words.left = vec!["WORKER".to_owned()];
    report.words.stopped = Some("WORKER".to_owned());
    let all = reply("fix-login", Some((&report, &facts())), Some(&ran()));
    assert!(!all["oso"].to_string().contains("WORKER"), "{all}");
    assert_eq!(all["worker"].to_string().matches("WORKER").count(), 5);
}

#[test]
fn what_is_not_known_is_said() {
    let mut facts = facts();
    facts.since.since = Since::NotKnown("the project is not trusted");
    facts.tree = Err("the project is not trusted");
    let (report, _) = Report::after(None, words(), "t".to_owned());
    let all = reply("a", Some((&report, &facts)), None);
    assert_eq!(all["oso"]["since"], "not known: the project is not trusted");
    assert_eq!(all["oso"]["head"], "not known: the project is not trusted");
    assert!(all["oso"].get("files").is_none(), "{all}");
    for (since, words) in [
        (Since::Unchanged, "unchanged"),
        (Since::Changed(1), "changed: 1 file"),
    ] {
        facts.since.since = since;
        let all = reply("a", Some((&report, &facts)), None);
        assert_eq!(all["oso"]["since"], words);
    }
    assert!(all["oso"].get("not_compared").is_none(), "{all}");
    for (secret, words) in [
        (1, "1 file that may hold secrets"),
        (3, "3 files that may hold secrets"),
    ] {
        facts.since.secret = secret;
        let all = reply("a", Some((&report, &facts)), None);
        assert_eq!(all["oso"]["not_compared"], words);
    }
    let hooks = Ran {
        from: From::Hooks,
        gap: true,
        ..ran()
    };
    let all = reply("a", None, Some(&hooks));
    assert_eq!(
        (&all["ran"]["from"], &all["ran"]["gap"]),
        (&json!("hooks"), &json!(true))
    );
    let marks = [
        (Mark::Ran(End::NoError), "ran, no error"),
        (Mark::Ran(End::Status(0)), "ran, no error"),
        (Mark::Ran(End::Error), "ran, error"),
        (Mark::Ran(End::NotKnown), "ran, end not known"),
        (Mark::Ran(End::BeganNotKnown), "began, end not known"),
        (Mark::Ran(End::Refused), "refused"),
        (Mark::NotSeen, "not seen"),
        (Mark::NotCheckable, "not checkable"),
    ];
    for (mark, words) in marks {
        assert_eq!(mark.words(), words);
    }
}

/// A status stands as a number beside its mark, 0 too, and only where one is known.
#[test]
fn a_known_status_is_given_as_a_number() {
    let (report, _) = Report::after(None, words(), "t".to_owned());
    let mut facts = facts();
    facts.commands = [End::Status(0), End::NoError]
        .map(|end| checked(Mark::Ran(end)))
        .into();
    let all = reply("a", Some((&report, &facts)), None);
    let zero = json!({ "mark": "ran, no error", "exit": 0 });
    assert_eq!(
        all["oso"]["commands"],
        json!([zero, { "mark": "ran, no error" }])
    );
}

#[test]
fn files_past_the_limit_are_counted() {
    let mut facts = facts();
    let tree = facts.tree.as_mut().unwrap();
    tree.files = vec![tree.files[0].clone(); MAX_FILES + 5];
    (tree.more_files, tree.secret, tree.not_looked_at) = (2, 3, 4);
    let (report, _) = Report::after(None, words(), "t".to_owned());
    let oso = reply("a", Some((&report, &facts)), None)["oso"].take();
    assert_eq!(oso["files"].as_array().unwrap().len(), MAX_FILES);
    assert_eq!(oso["more_files"], 7);
    assert_eq!(
        (&oso["may_hold_secrets"], &oso["not_looked_at"]),
        (&json!(3), &json!(4))
    );
}

/// A text keeps its lines and tabs; a character that does not show, or that turns the text around it, is escaped.
#[test]
fn what_does_not_show_is_escaped() {
    let mut report = Report::after(None, words(), "t".to_owned()).0;
    report.words.summary = "a\n\tb\u{202e}c\u{1b}[31m".to_owned();
    let mut facts = facts();
    facts.tree.as_mut().unwrap().files[0].path = "a\nb".to_owned();
    let all = reply("a", Some((&report, &facts)), None);
    assert_eq!(all["worker"]["summary"], "a\n\tb\\u{202e}c\\u{1b}[31m");
    assert_eq!(all["oso"]["files"][0]["path"], "a\\u{a}b");
}

#[test]
fn a_time_has_its_zone() {
    for (seconds, offset, said) in [
        (0, 0, "1970-01-01T00:00:00+00:00"),
        (1_798_347_731, 9 * 3600, "2026-12-27T14:02:11+09:00"),
        (
            1_798_347_731,
            -(3 * 3600 + 1800),
            "2026-12-27T01:32:11-03:30",
        ),
    ] {
        assert_eq!(super::time(seconds, offset), said);
    }
}

#[test]
fn the_worker_is_told_its_number_and_what_oso_saw() {
    let said = super::reply::filed(2, (true, false), &facts());
    assert_eq!(said["number"], 2);
    assert_eq!(said["replaced_unread"], true);
    assert_eq!(said["oso"]["since"], "changed: 2 files");
    assert_eq!(said["orchestrator_told"], false);
    assert!(!said.to_string().contains("WORKER"), "{said}");
}
