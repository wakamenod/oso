//! Tests of a transcript's messages of the person's that a turn read as it ran (ADR 0303): the
//! rows an earlier session gives, and where the rows follow on from one.
//!
//! Must not depend on: files, threads or the person's own transcripts.

use super::*;

/// The line of the person's message `text` that a turn read, whose replay had the id `replay`.
fn steered(n: usize, of: usize, replay: usize, text: &str) -> String {
    format!(
        r#"{{"parentUuid":"{}","isSidechain":false,"attachment":{{"type":"queued_command","prompt":"{text}","source_uuid":"{}","commandMode":"prompt","rowSource":"local","hostsOwnTurn":true}},"type":"attachment","uuid":"{}","timestamp":"2026-12-26T13:30:48.945Z","rendered":[{{"content":"<system-reminder>\\nThe user sent a new message while you were working:\\n{text}\\n</system-reminder>"}}],"renderedRole":"system"}}"#,
        id(of),
        id(replay),
        id(n)
    )
}

/// The line of a call of `Bash` by the message `n`.
fn call(n: usize, of: usize) -> String {
    format!(
        r#"{{"parentUuid":"{}","isSidechain":false,"message":{{"id":"m{n}","role":"assistant","content":[{{"type":"tool_use","id":"t{n}","name":"Bash","input":{{"command":"ls"}}}}]}},"type":"assistant","uuid":"{}"}}"#,
        id(of),
        id(n)
    )
}

#[test]
fn one_that_a_turn_read_is_a_prompt_that_starts_a_part_of_it() {
    let lines = [
        prompt(1, None, "Go"),
        call(2, 1),
        steered(3, 2, 90, "Also this"),
        call(4, 3),
        reply(5, 4, "Both done"),
    ];
    let chosen = index(&lines).chosen(&[]);
    // Every line shows, in its order.
    let read: Vec<_> = (lines.iter().zip(&chosen.lines))
        .filter_map(|(line, shown)| said(line.as_bytes(), shown.shows).unwrap())
        .collect();
    assert_eq!((read.len(), chosen.lines.len()), (5, 5));
    let mut rows = Rows::new(PathBuf::from("/w"));
    rows.past(read, true);
    let anchors: Vec<_> = (rows.rows().iter())
        .filter(|row| row.worked.is_some())
        .map(|row| &row.kind)
        .collect();
    assert_eq!(
        anchors,
        [
            &Kind::Prompt("Go".into()),
            &Kind::Prompt("Also this".into())
        ]
    );
    assert_eq!(rows.kept_ids()[..3], [id(5), id(4), id(3)]);
}

#[test]
fn the_rows_follow_on_from_one_by_its_replays_id() {
    let lines = [
        prompt(1, None, "Go"),
        call(2, 1),
        steered(3, 2, 90, "Also this"),
        reply(4, 3, "after it"),
    ];
    let chosen = index(&lines).chosen(&[id(90), id(2)]);
    assert_eq!(chosen.since, Since::After { last: true });
    let shown = texts(&lines, &chosen);
    assert_eq!(shown.len(), 1, "{shown:?}");
    assert!(shown[0].contains("after it"), "{shown:?}");
}

/// One first among the rows, as after a cut, is never the brief a session started with.
#[test]
fn one_is_never_a_brief() {
    let text = "You are in a git worktree of /w at /w/x, on branch x.";
    let mut rows = Rows::new(PathBuf::from("/w"));
    rows.note_started_by(Some("session a".into()));
    let uuid = None;
    rows.past(
        vec![Said::Steered {
            text: text.into(),
            uuid,
        }],
        true,
    );
    assert_eq!(rows.rows()[0].kind, Kind::Prompt(text.into()));
}
