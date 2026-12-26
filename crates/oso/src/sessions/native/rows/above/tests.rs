//! Tests of the rows kept free: no live row moves as the earlier turns come, whole turns are left out, and a call
//! of both is the live one's.
//!
//! Must not depend on: files, threads or the UI.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::super::{Kind, Rows, ToolState};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::claude::wire::transcript::Said;
use crate::sessions::driver::event::Event;

fn rows() -> Rows {
    Rows::new(PathBuf::from("/w"))
}

fn apply(rows: &mut Rows, line: &Value) {
    rows.apply(parse(line.to_string().as_bytes()));
}

fn call(id: &str) -> Value {
    json!({ "type": "assistant", "message": { "id": format!("m-{id}"), "content": [
        { "type": "tool_use", "id": id, "name": "Bash", "input": { "command": "ls" } } ] } })
}

fn result(id: &str, text: &str) -> Value {
    json!({ "type": "user", "message": { "content": [
        { "type": "tool_result", "tool_use_id": id, "content": text } ] } })
}

/// `count` earlier turns, each a message, a call with its result and a reply: four events, and rows that fold.
fn earlier(count: usize) -> Rows {
    let mut said = Vec::new();
    for n in 0..count {
        said.push(Said::Prompt {
            text: format!("ask {n}"),
            uuid: None,
            images: Default::default(),
        });
        let reply = json!({ "type": "assistant", "message": { "id": format!("r{n}"),
            "content": [{ "type": "text", "text": format!("reply {n}") }] } });
        let id = format!("c{n}");
        for line in [call(&id), result(&id, "done"), reply] {
            match parse(line.to_string().as_bytes()) {
                Event::Message(message) => said.push(Said::Assistant(message)),
                Event::User { message, .. } => said.push(Said::User(message)),
                _ => {}
            }
        }
    }
    let mut rows = rows();
    rows.past(said, true);
    rows
}

/// Rows with `free` kept, and a live call after them.
fn live(free: usize) -> (Rows, std::ops::Range<usize>, usize) {
    let mut rows = rows();
    rows.note("Stopped.");
    let kept = rows.keep_free(free);
    rows.note("Kept running.");
    apply(&mut rows, &call("live"));
    let at = rows.rows().len() - 1;
    (rows, kept, at)
}

fn prompts(rows: &Rows) -> Vec<(usize, String)> {
    let texts = rows.rows().iter().enumerate();
    texts
        .filter_map(|(at, row)| match &row.kind {
            Kind::Prompt(text) => Some((at, text.clone())),
            _ => None,
        })
        .collect()
}

#[test]
fn no_live_row_moves_as_the_earlier_turns_come() {
    let (mut rows, free, call) = live(20);
    let before = rows.rows()[free.end..].to_vec();
    let own = earlier(2);
    let count = own.rows().len();
    let filled = rows.fill_free(free.clone(), own);
    assert_eq!(filled.rows, free.end - count..free.end);
    assert_eq!(filled.prompts_left_out, 0);
    assert_eq!(rows.rows()[free.end..], before);
    // A result lands on the live call where it was.
    apply(&mut rows, &result("live", "here"));
    let Kind::Tools(tools) = &rows.rows()[call].kind else {
        panic!("{:?}", rows.rows()[call]);
    };
    assert_eq!(tools[0].state, ToolState::Done);
    // Those not filled show nothing.
    assert!(
        rows.rows()[free.start..filled.rows.start]
            .iter()
            .all(|row| row.hidden)
    );
}

#[test]
fn a_folded_earlier_turn_opens_on_its_own_rows() {
    let (mut rows, free, _) = live(20);
    let filled = rows.fill_free(free, earlier(2));
    for (at, _) in prompts(&rows) {
        let worked = rows.rows()[at].worked.clone().expect("it folded");
        assert_eq!(worked.rows.start, at + 1);
        assert!(worked.rows.end <= filled.rows.end);
        let call = worked
            .rows
            .clone()
            .find(|row| matches!(rows.rows()[*row].kind, Kind::Tools(_)));
        let call = call.expect("its call");
        assert!(rows.rows()[call].hidden);
        assert_eq!(rows.turn_of(call), Some(at));
        let changed = rows.toggle_turn(at);
        assert!(
            changed
                .iter()
                .all(|change| (at..worked.rows.end).contains(&change.row()))
        );
        assert!(!rows.rows()[call].hidden);
    }
}

#[test]
fn turns_with_no_room_are_left_out_whole() {
    let one = earlier(1).rows().len();
    // Room for two turns and some of a third.
    let (mut rows, free, _) = live(2 * one + 1);
    let filled = rows.fill_free(free.clone(), earlier(4));
    assert_eq!(filled.prompts_left_out, 2);
    let shown: Vec<String> = prompts(&rows).into_iter().map(|(_, text)| text).collect();
    assert_eq!(shown, ["ask 2", "ask 3"]);
    assert_eq!(prompts(&rows)[0].0, filled.rows.start);
    // With no room for one, none.
    let (mut rows, free, _) = live(one - 1);
    let filled = rows.fill_free(free.clone(), earlier(1));
    assert_eq!((filled.rows.len(), filled.prompts_left_out), (0, 1));
    assert!(rows.rows()[free].iter().all(|row| row.hidden));
}

#[test]
fn a_call_of_both_is_the_live_ones() {
    let mut rows = rows();
    let free = rows.keep_free(20);
    apply(&mut rows, &call("c0"));
    let at = rows.rows().len() - 1;
    rows.fill_free(free, earlier(1));
    apply(&mut rows, &result("c0", "live"));
    let Kind::Tools(tools) = &rows.rows()[at].kind else {
        panic!("{:?}", rows.rows()[at]);
    };
    assert_eq!(tools[0].state, ToolState::Done);
}
