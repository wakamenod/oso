//! A turn's end for a wake (ADR 0302, step 2a), from stream lines as the CLI writes them.
//!
//! Must not depend on: the app.

use std::time::Duration;

use super::{Spent, TurnEnd, TurnWatch};
use crate::sessions::driver::claude::wire::parse;
use crate::sessions::driver::event::turn::TurnEnded;
use crate::sessions::wake::{Failure, State};

fn call(id: &str, name: &str, to: &str, parent: Option<&str>) -> String {
    let parent = parent.map_or("null".to_owned(), |p| format!("\"{p}\""));
    format!(
        r#"{{"type":"assistant","parent_tool_use_id":{parent},"message":{{"id":"m-{id}","model":"m","content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"to":"{to}","message":"done"}}}}]}}}}"#
    )
}

fn answer(id: &str, error: bool, parent: Option<&str>) -> String {
    let parent = parent.map_or("null".to_owned(), |p| format!("\"{p}\""));
    format!(
        r#"{{"type":"user","parent_tool_use_id":{parent},"message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"{id}","content":"ok","is_error":{error}}}]}}}}"#
    )
}

fn result(error: bool, reason: &str, millis: u64, cost: f64) -> String {
    format!(
        r#"{{"type":"result","subtype":"success","is_error":{error},"terminal_reason":"{reason}","duration_ms":{millis},"total_cost_usd":{cost},"session_id":"s"}}"#
    )
}

fn run(watch: &mut TurnWatch, lines: &[String]) -> Vec<TurnEnd> {
    lines
        .iter()
        .filter_map(|line| watch.event(&parse(line.as_bytes())))
        .collect()
}

#[test]
fn a_send_that_went_is_kept_for_its_turn() {
    let mut watch = TurnWatch::default();
    let ends = run(
        &mut watch,
        &[
            call("t1", "SendMessage", "orch", None),
            answer("t1", false, None),
            result(false, "completed", 4200, 0.25),
        ],
    );
    assert_eq!(
        ends,
        [TurnEnd {
            state: State::TurnEnded,
            took: Some(Duration::from_millis(4200)),
            cost_usd: None,
            sent_to: vec!["orch".to_owned()],
        }]
    );
    // The next turn starts with none.
    let ends = run(&mut watch, &[result(false, "completed", 10, 0.5)]);
    assert_eq!(ends[0].sent_to, Vec::<String>::new());
}

#[test]
fn a_failed_send_another_tool_and_a_subagents_send_are_not() {
    let mut watch = TurnWatch::default();
    let ends = run(
        &mut watch,
        &[
            call("t1", "SendMessage", "orch", None),
            answer("t1", true, None),
            call("t2", "Bash", "orch", None),
            answer("t2", false, None),
            call("t3", "SendMessage", "orch", Some("agent-1")),
            answer("t3", false, Some("agent-1")),
            result(false, "completed", 1, 0.1),
        ],
    );
    assert_eq!(ends[0].sent_to, Vec::<String>::new());
}

#[test]
fn a_turns_own_cost_is_the_difference_from_the_one_before() {
    let mut watch = TurnWatch::default();
    let first = run(&mut watch, &[result(false, "completed", 1, 0.25)]);
    assert_eq!(first[0].cost_usd, None, "no result before it");
    let second = run(&mut watch, &[result(false, "completed", 1, 0.56)]);
    let cost = second[0].cost_usd.expect("known");
    assert!((cost - 0.31).abs() < 1e-9, "{cost}");
}

#[test]
fn a_turn_s_cost_is_none_where_the_total_before_it_is_not_known() {
    let turns = |mut spent: Spent, totals: &[Option<f64>]| -> Vec<Option<f64>> {
        let said = |cost_usd| TurnEnded {
            cost_usd,
            ..TurnEnded::default()
        };
        (totals.iter())
            .map(|total| spent.turn(&said(*total)))
            .collect()
    };
    let totals = [Some(0.25), Some(0.75)];
    assert_eq!(turns(Spent::default(), &totals), [None, Some(0.5)]);
    assert_eq!(turns(Spent::nothing(), &totals), [Some(0.25), Some(0.5)]);
    // A result that does not say it, or says no cost, leaves the total as it was.
    let odd = [Some(0.25), None, Some(f64::NAN), Some(-1.0), Some(0.5)];
    let costs = [None, None, None, None, Some(0.25)];
    assert_eq!(turns(Spent::default(), &odd), costs);
    // A total that went back is another's: the turns after it count from there.
    let back = [Some(2.0), Some(0.25), Some(0.5)];
    assert_eq!(
        turns(Spent::nothing(), &back),
        [Some(2.0), None, Some(0.25)]
    );
}

#[test]
fn an_error_is_a_failure_and_an_interrupt_is_no_end() {
    let mut watch = TurnWatch::default();
    let ends = run(&mut watch, &[result(true, "completed", 1, 0.1)]);
    assert_eq!(ends[0].state, State::Failed(Failure::ApiError));
    let ends = run(
        &mut watch,
        &[
            call("t1", "SendMessage", "orch", None),
            answer("t1", false, None),
            result(true, "aborted_streaming", 1, 0.2),
        ],
    );
    assert_eq!(ends, []);
    // What the interrupted turn sent is not carried into the next.
    let ends = run(&mut watch, &[result(false, "completed", 1, 0.3)]);
    assert_eq!(ends[0].sent_to, Vec::<String>::new());
    let cost = ends[0].cost_usd.expect("known");
    assert!((cost - 0.1).abs() < 1e-9, "{cost}");
}

#[test]
fn a_local_commands_result_is_no_end() {
    let mut watch = TurnWatch::default();
    let line = r#"{"type":"result","subtype":"success","is_error":false,"local_command":"model","session_id":"s"}"#;
    assert_eq!(watch.event(&parse(line.as_bytes())), None);
}

/// One end for a turn and the one that went on with its work.
#[test]
fn two_ends_told_as_one_have_the_last_ones_state_and_both_ones_cost() {
    let end = |state, millis, cost_usd, to: &str| TurnEnd {
        state,
        took: Some(Duration::from_millis(millis)),
        cost_usd,
        sent_to: vec![to.to_owned()],
    };
    let first = end(State::Failed(Failure::ApiError), 100, Some(0.25), "a");
    let joined = first
        .clone()
        .joined(end(State::TurnEnded, 50, Some(0.5), "b"));
    assert_eq!(joined.state, State::TurnEnded);
    assert_eq!(joined.took, Some(Duration::from_millis(150)));
    assert_eq!(joined.cost_usd, Some(0.75));
    assert_eq!(joined.sent_to, ["a", "b"]);
    // What is not known of one is not known of both.
    let unknown = first.joined(end(State::TurnEnded, 50, None, "b"));
    assert_eq!(unknown.cost_usd, None);
}
