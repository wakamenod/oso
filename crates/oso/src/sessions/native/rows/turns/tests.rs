//! A native session's finished turns folded to one line (ADR 0200), from lines of its stream and
//! of its transcript.
//!
//! Must not depend on: the editor or the UI.

use std::path::PathBuf;

use serde_json::json;

use super::super::{RowChange, Rows};
use super::short_name;
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::peer::Peer;
use crate::sessions::driver::claude::wire::tools::called;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::native::render::render;
use crate::sessions::native::rows::Kind;

pub(in crate::sessions::native::rows) fn read(
    rows: &mut Rows,
    line: &serde_json::Value,
) -> Vec<RowChange> {
    rows.apply(parse(line.to_string().as_bytes()))
}

/// Every row rendered, as the buffer would hold it.
pub(in crate::sessions::native::rows) fn shown(rows: &Rows) -> String {
    (rows.rows().iter())
        .map(|row| render(row, rows.directory(), 100).text)
        .collect()
}

pub(in crate::sessions::native::rows) fn said(rows: &mut Rows, text: &str) {
    let _ = rows.sent(text);
    read(
        rows,
        &json!({"type": "user", "isReplay": true, "message": {"content": text}}),
    );
}

pub(in crate::sessions::native::rows) fn text(id: &str, text: &str) -> serde_json::Value {
    json!({"type": "assistant", "message": {"id": id, "content": [{"type": "text", "text": text}]}})
}

pub(in crate::sessions::native::rows) fn call(id: &str, name: &str) -> serde_json::Value {
    json!({"type": "assistant", "message": {"id": format!("m-{id}"), "content": [
        {"type": "tool_use", "id": id, "name": name, "input": {"command": "ls"}},
    ]}})
}

pub(in crate::sessions::native::rows) fn answer(id: &str) -> serde_json::Value {
    json!({"type": "user", "message": {"content": [
        {"type": "tool_result", "tool_use_id": id, "content": "ok"},
    ]}})
}

pub(in crate::sessions::native::rows) fn result(millis: u64) -> serde_json::Value {
    json!({"type": "result", "subtype": "success", "duration_ms": millis})
}

/// A turn: the person's message, thinking, a word, three calls, then the reply.
pub(in crate::sessions::native::rows) fn worked(rows: &mut Rows) {
    said(rows, "Go");
    read(
        rows,
        &json!({"type": "assistant", "message": {"id": "m0", "content": [
            {"type": "thinking", "thinking": "hmm"},
        ]}}),
    );
    read(rows, &text("m1", "Looking first."));
    for (id, name) in [
        ("a", "Bash"),
        ("b", "mcp__oso__worktree_remove"),
        ("c", "Bash"),
    ] {
        read(rows, &call(id, name));
        read(rows, &answer(id));
    }
    read(rows, &text("m2", "Done."));
}

#[test]
fn a_turn_folds_to_one_line_once_it_ends_and_its_replies_stay() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    worked(&mut rows);
    // While it runs, each row shows.
    assert!(shown(&rows).contains("Looking first."));
    let changes = read(&mut rows, &result(134_000));
    assert_eq!(
        shown(&rows),
        "〉Go\n\n▸ Worked 2 min 14 s · 3 tools (Bash 2, worktree_remove 1)\n\n  Looking first.\n\n  Done.\n\n",
    );
    // The message's row ends with the line, each folded row, the thinking and the calls, is drawn
    // as nothing, and the result is added.
    let folded = rows.rows().iter().filter(|row| row.hidden).count();
    assert_eq!(folded, 4);
    assert_eq!(changes.first(), Some(&RowChange::Changed(0)));
    assert_eq!(
        changes.last(),
        Some(&RowChange::Added(rows.rows().len() - 1))
    );
    assert_eq!(changes.len(), folded + 2);
}

#[test]
fn tab_opens_a_turn_and_c_u_tab_opens_or_folds_them_all() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    worked(&mut rows);
    read(&mut rows, &result(4_200));
    let folded = shown(&rows);
    let changes = rows.toggle_turn(0);
    assert_eq!(changes.len(), 5);
    let open = shown(&rows);
    assert!(open.contains("▾ Worked 4.2 s · 3 tools"), "{open}");
    assert!(open.contains("Looking first."), "{open}");
    assert!(
        rows.toggle_turn(1).is_empty(),
        "no turn's line ends a folded row"
    );
    // Again, a second turn: one is open, so all fold; then all open.
    said(&mut rows, "Again");
    read(&mut rows, &call("d", "Read"));
    read(&mut rows, &answer("d"));
    read(&mut rows, &text("m3", "Read it."));
    read(&mut rows, &result(1_000));
    assert!(shown(&rows).contains("▸ Worked 1.0 s · 1 tool (Read 1)"));
    let changes = rows.toggle_turns();
    assert!(changes.windows(2).all(|two| two[0].row() < two[1].row()));
    assert!(!shown(&rows).contains("▸ Worked"), "all open");
    rows.toggle_turns();
    assert!(!shown(&rows).contains("▾ Worked"), "all folded");
    // The first open, the second folded: it opens.
    rows.toggle_turn(0);
    assert_eq!(rows.toggle_turns().len(), 2, "the one folded opens");
    assert!(!shown(&rows).contains("▸ Worked"));
    rows.toggle_turns();
    assert!(shown(&rows).starts_with(&folded));
}

#[test]
fn a_turn_with_nothing_but_its_reply_does_not_fold() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Hi");
    read(&mut rows, &text("m", "Hello."));
    let changes = read(&mut rows, &result(800));
    assert_eq!(changes, [RowChange::Added(2)]);
    assert!(
        rows.rows()
            .iter()
            .all(|row| !row.hidden && row.worked.is_none())
    );
}

#[test]
fn an_interrupted_turn_with_no_reply_folds_whole() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Go");
    read(&mut rows, &call("a", "Bash"));
    let line = json!({"type": "result", "subtype": "error_during_execution", "is_error": true,
        "terminal_reason": "aborted_streaming", "duration_ms": 1200});
    read(&mut rows, &line);
    let text = shown(&rows);
    assert!(
        text.starts_with("〉Go\n\n▸ Worked 1.2 s · 1 tool (Bash 1)\n"),
        "{text}"
    );
    assert!(text.contains("✗ interrupted"), "{text}");
}

#[test]
fn a_turn_no_message_started_ends_the_last_result_s_row() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Hi");
    read(&mut rows, &text("m", "Hello."));
    read(&mut rows, &result(800));
    // A background task's end starts a turn of its own.
    read(&mut rows, &call("a", "Bash"));
    read(&mut rows, &text("m2", "It ended."));
    read(&mut rows, &result(500));
    let anchor = rows.rows().iter().position(|row| row.worked.is_some());
    assert_eq!(anchor, Some(2), "the first turn's result");
    let text = shown(&rows);
    assert!(
        text.contains("800 ms\n\n▸ Worked 500 ms · 1 tool (Bash 1)\n\n  It ended."),
        "{text}"
    );
}

#[test]
fn a_call_that_comes_to_wait_opens_its_turn() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    worked(&mut rows);
    read(&mut rows, &result(1));
    assert!(rows.rows()[0].worked.as_ref().is_some_and(|w| w.folded()));
    let changes = rows.waits("a", true);
    assert!(changes.len() > 1, "{changes:?}");
    assert!(rows.rows()[0].worked.as_ref().is_some_and(|w| w.open));
    assert_eq!(rows.turn_of(3), Some(0));
    assert_eq!(rows.turn_of(0), None);
}

#[test]
fn earlier_turns_fold_as_the_next_starts_by_when_their_lines_were_written() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    rows.note("Earlier turns");
    let assistant = |line: serde_json::Value| {
        let Some(said) = crate::sessions::driver::claude::wire::transcript::said(
            line.to_string().as_bytes(),
            crate::sessions::driver::claude::wire::transcript::Shows::Message,
        )
        .unwrap() else {
            panic!("reads");
        };
        said
    };
    let mut call = call("a", "Bash");
    call["message"]["role"] = json!("assistant");
    let said = vec![
        Said::Prompt {
            images: Default::default(),
            text: "One".into(),
            uuid: None,
        },
        assistant(call),
        assistant(text("m1", "First.")),
        Said::Prompt {
            images: Default::default(),
            text: "Two".into(),
            uuid: None,
        },
        assistant(text("m2", "Second.")),
    ];
    let at = [Some(1_000), Some(2_000), Some(62_000), Some(70_000), None];
    rows.past_at(said, &at, true);
    let text = shown(&rows);
    assert!(
        text.contains("〉One\n\n▸ Worked 1 min 1 s · 1 tool (Bash 1)\n\n  First."),
        "{text}"
    );
    // The second has nothing to fold.
    assert!(text.ends_with("〉Two\n\n  Second.\n"), "{text}");
}

/// A message from another session as the CLI replays it (measured, CLI 2.1.332): its words in
/// the wrapper the model reads, and in its `origin`.
fn peer(body: &str) -> serde_json::Value {
    let wrapped = format!(
        "Another Claude session sent a message:\n<cross-session-message from=\"uds:/s\" \
         from-name=\"probe\" from-mode=\"prompting\">\n{body}\n</cross-session-message>\n\n\
         This came from another Claude session — not typed by your user."
    );
    json!({"type": "user", "isReplay": true, "isSynthetic": true, "parent_tool_use_id": null,
        "message": {"role": "user", "content": wrapped},
        "origin": {"kind": "peer", "name": "probe", "body": body, "verifiedLocal": true}})
}

/// The turns' lines: how long each took, and how many calls it counts.
fn lines(rows: &Rows) -> Vec<(Option<u64>, usize)> {
    (rows.rows().iter())
        .filter_map(|row| row.worked.as_ref())
        .map(|worked| (worked.millis, worked.calls))
        .collect()
}

#[test]
fn a_message_from_another_session_starts_a_turn_as_the_persons_does() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    worked(&mut rows);
    read(&mut rows, &result(134_000));
    read(&mut rows, &peer("Please look. Then more."));
    read(&mut rows, &call("d", "Bash"));
    read(&mut rows, &answer("d"));
    read(&mut rows, &text("m3", "Looked."));
    read(&mut rows, &result(5_000));
    let text = shown(&rows);
    assert!(
        text.contains(
            "▸ Message from probe · Please look.…\n\n▸ Worked 5.0 s · 1 tool (Bash 1)\n\n  Looked.\n"
        ),
        "{text}"
    );
    // Neither the wrapper nor the warning the CLI adds shows.
    assert!(!text.contains("cross-session"), "{text}");
    assert!(!text.contains("This came from"), "{text}");
    assert_eq!(lines(&rows), [(Some(134_000), 3), (Some(5_000), 1)]);
    // `TAB` on its row opens its words.
    let at = (rows.rows().iter())
        .position(|row| matches!(row.kind, Kind::Peer { .. }))
        .unwrap();
    assert!(rows.toggle(at, None).is_some());
    assert!(shown(&rows).contains("▾ Message from probe\n  Please look. Then more.\n"));
}

#[test]
fn one_that_came_while_a_turn_ran_splits_it_and_neither_part_says_how_long() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Go");
    read(&mut rows, &call("a", "Bash"));
    read(&mut rows, &answer("a"));
    // As it comes while a turn runs: the wrapper alone.
    let mut line = peer("Also this.");
    line["message"]["content"] =
        json!("<cross-session-message from=\"uds:/s\">\nAlso this.\n</cross-session-message>");
    read(&mut rows, &line);
    read(&mut rows, &call("b", "Grep"));
    read(&mut rows, &answer("b"));
    read(&mut rows, &text("m2", "Both done."));
    read(&mut rows, &result(9_000));
    let drawn = shown(&rows);
    assert!(
        drawn.starts_with(
            "〉Go\n\n▸ Worked · 1 tool (Bash 1)\n\n▸ Message from probe · Also this.\n\n▸ Worked · 1 tool (Grep 1)\n\n  Both done.\n"
        ),
        "{drawn}"
    );
    assert_eq!(lines(&rows), [(None, 1), (None, 1)]);
    // The next turn is whole again.
    said(&mut rows, "Next");
    read(&mut rows, &call("c", "Bash"));
    read(&mut rows, &answer("c"));
    read(&mut rows, &text("m3", "Ok."));
    read(&mut rows, &result(2_000));
    assert_eq!(lines(&rows), [(None, 1), (None, 1), (Some(2_000), 1)]);
}

#[test]
fn a_split_turn_of_which_one_part_folds_says_how_long_the_whole_took() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Go");
    read(&mut rows, &call("a", "Bash"));
    read(&mut rows, &answer("a"));
    read(&mut rows, &peer("Also."));
    read(&mut rows, &text("m2", "Only a reply."));
    read(&mut rows, &result(9_000));
    assert_eq!(lines(&rows), [(Some(9_000), 1)]);
}

#[test]
fn neither_a_result_nor_a_subagents_line_is_one() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Go");
    read(&mut rows, &call("a", "Read"));
    // A replay of a call's result with a peer origin: its result lands, and no row is added.
    let mut answered = answer("a");
    answered["isReplay"] = json!(true);
    answered["origin"] = json!({"kind": "peer", "name": "x", "body": "hi"});
    read(&mut rows, &answered);
    let Kind::Tools(tools) = &rows.rows()[1].kind else {
        panic!("not a call");
    };
    assert!(tools[0].result.is_some());
    // A subagent's.
    let mut nested = peer("hi");
    nested["parent_tool_use_id"] = json!("a");
    read(&mut rows, &nested);
    let peers = (rows.rows().iter()).filter(|row| matches!(row.kind, Kind::Peer { .. }));
    assert_eq!(peers.count(), 0);
}

#[test]
fn only_the_lines_origin_makes_one() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let wrapped =
        "<cross-session-message from=\"uds:/s\" from-name=\"x\">\nhi\n</cross-session-message>";
    // Sent by the person through oso: theirs.
    said(&mut rows, wrapped);
    // A call's result, which says so in its origin as no tool's does.
    read(&mut rows, &call("a", "Read"));
    let mut answered = answer("a");
    answered["message"]["content"][0]["content"] = json!(wrapped);
    answered["origin"] = json!({"kind": "peer", "name": "x", "body": "hi"});
    read(&mut rows, &answered);
    // The CLI's own, with the words but no origin: nothing, as any of its own.
    let mut own = peer("hi");
    own.as_object_mut().unwrap().remove("origin");
    read(&mut rows, &own);
    // Another kind of origin.
    let mut human = peer("hi");
    human["origin"]["kind"] = json!("human");
    read(&mut rows, &human);
    assert!(matches!(rows.rows()[0].kind, Kind::Prompt(_)));
    let peers = (rows.rows().iter()).filter(|row| matches!(row.kind, Kind::Peer { .. }));
    assert_eq!(peers.count(), 0);
}

#[test]
fn an_earlier_one_queued_while_a_turn_ran_splits_it_by_when_its_lines_were_written() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let assistant = |line: serde_json::Value| {
        let shows = crate::sessions::driver::claude::wire::transcript::Shows::Message;
        let read = crate::sessions::driver::claude::wire::transcript::said(
            line.to_string().as_bytes(),
            shows,
        );
        read.unwrap().unwrap()
    };
    let call = |id: &str| {
        let mut call = call(id, "Bash");
        call["message"]["role"] = json!("assistant");
        assistant(call)
    };
    let said = vec![
        Said::Prompt {
            images: Default::default(),
            text: "One".into(),
            uuid: None,
        },
        call("a"),
        Said::Peer {
            peer: Peer {
                from: Some("probe".into()),
                body: "Also.".into(),
            },
            uuid: None,
        },
        call("b"),
        assistant(text("m1", "Done.")),
    ];
    // It says when it was sent: before the call it came after had ended.
    let at = [
        Some(1_000),
        Some(3_000),
        Some(2_000),
        Some(4_000),
        Some(10_000),
    ];
    rows.past_at(said, &at, true);
    assert_eq!(lines(&rows), [(Some(2_000), 1), (Some(7_000), 1)]);
    assert!(shown(&rows).contains("▸ Message from probe · Also.\n\n▸ Worked 7.0 s"));
}

#[test]
fn an_mcp_tool_is_named_without_its_server() {
    for (name, short) in [
        ("mcp__oso__worktree_remove", "worktree_remove"),
        ("mcp__plugin_a_b__c__d", "c__d"),
        ("mcp____mix", "mix"),
        ("mcp__oso__", "mcp__oso__"),
        ("mcp__", "mcp__"),
        ("Bash", "Bash"),
    ] {
        let call = called(String::new(), name.to_owned());
        assert_eq!(short_name(&call.name, call.server.as_ref()), short);
    }
}

/// The earlier turns of a session whose process came over `oso-restart` running its last leave
/// that one under way: its call still waits for an answer, as an open ask finds it, and the
/// stream's result folds it. Read with no process, the call is unfinished (ADR 0281).
#[test]
fn the_last_earlier_turn_goes_on_while_a_carried_process_runs_it() {
    let read_past = |goes_on: bool| {
        let mut rows = Rows::new(PathBuf::from("/w"));
        if goes_on {
            rows.turn_goes_on(true);
        }
        let mut line = call("a", "Bash");
        line["message"]["role"] = json!("assistant");
        let call = crate::sessions::driver::claude::wire::transcript::said(
            line.to_string().as_bytes(),
            crate::sessions::driver::claude::wire::transcript::Shows::Message,
        );
        let prompt = Said::Prompt {
            images: Default::default(),
            text: "One".into(),
            uuid: None,
        };
        rows.past_at(vec![prompt, call.unwrap().unwrap()], &[], true);
        rows
    };
    assert!(read_past(false).waiting_call("a").is_none());
    let mut rows = read_past(true);
    assert_eq!(
        rows.waiting_call("a").map(|tool| tool.name.as_str()),
        Some("Bash")
    );
    read(&mut rows, &answer("a"));
    read(&mut rows, &text("m2", "Done."));
    read(&mut rows, &result(4_000));
    let text = shown(&rows);
    assert!(text.contains("〉One\n\n▸ Worked"), "{text}");
    // The next read is as before.
    rows.past_at(Vec::new(), &[], false);
    assert!(!rows.goes_on);
}

/// Earlier turns read as a stopped session's leave the last one's call unfinished; a stream
/// taken over that says the call again runs it again, so that its ask finds it, and its result
/// ends it (ADR 0312, step 7a-2). A call that has its result, or none of the rows', stays as it
/// was.
#[test]
fn a_call_said_again_by_a_stream_taken_over_runs_again() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let mut line = call("a", "Bash");
    line["message"]["role"] = json!("assistant");
    let call = crate::sessions::driver::claude::wire::transcript::said(
        line.to_string().as_bytes(),
        crate::sessions::driver::claude::wire::transcript::Shows::Message,
    );
    let prompt = Said::Prompt {
        images: Default::default(),
        text: "One".into(),
        uuid: None,
    };
    rows.past_at(vec![prompt, call.unwrap().unwrap()], &[], true);
    assert!(rows.waiting_call("a").is_none(), "read as stopped");
    assert!(rows.run_again(&["b".to_owned()]).is_empty());
    assert_eq!(rows.run_again(&["a".to_owned()]).len(), 1);
    assert_eq!(
        rows.waiting_call("a").map(|tool| tool.name.as_str()),
        Some("Bash")
    );
    assert!(rows.run_again(&["a".to_owned()]).is_empty(), "runs already");
    read(&mut rows, &answer("a"));
    assert!(rows.waiting_call("a").is_none(), "its result came");
    assert!(rows.run_again(&["a".to_owned()]).is_empty());
}

/// The author's turn: thinking with no text, a reply, a call, then the last reply.
#[test]
fn a_reply_before_a_call_stays_in_sight_and_empty_thinking_opens_nothing() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    said(&mut rows, "Go");
    read(
        &mut rows,
        &json!({"type": "assistant", "thinking_duration_ms": 773, "message": {"id": "m0", "content": [
            {"type": "thinking", "thinking": "", "signature": "s"},
        ]}}),
    );
    read(&mut rows, &text("m0", "Agreed.\n\n1. One\n2. Two"));
    read(&mut rows, &call("a", "Bash"));
    read(&mut rows, &answer("a"));
    read(&mut rows, &text("m1", "Plan noted."));
    read(&mut rows, &result(7_300));
    let tail = "  Plan noted.\n\n";
    assert_eq!(
        shown(&rows),
        format!(
            "〉Go\n\n▸ Worked 7.3 s · 1 tool (Bash 1)\n\n  Agreed.\n\n  1. One\n  2. Two\n\n{tail}"
        ),
    );
    rows.toggle_turn(0);
    assert_eq!(
        shown(&rows),
        format!(
            "〉Go\n\n▾ Worked 7.3 s · 1 tool (Bash 1)\n\n·   Thinking  773 ms\n\n  Agreed.\n\n  1. One\n  2. Two\n\n▸ $ Bash                ls\n\n{tail}"
        ),
    );
    // A row of thinking with no text opens nothing.
    assert_eq!(rows.toggle(1, None), None);
    // Folded again, the replies stay and only the thinking and the call fold.
    rows.toggle_turn(0);
    let hidden: Vec<bool> = rows.rows().iter().map(|row| row.hidden).collect();
    assert_eq!(hidden, [false, true, false, true, false, false]);
    assert_eq!(rows.turn_of(2), None, "a reply is in no fold");
    assert_eq!(rows.turn_of(3), Some(0));
}
