//! What a block says of its call's subagent (ADR 0353): its title, and its task's row whatever the task
//! holds, over a body that is as it was.
//!
//! Must not depend on: the app; the tests give what the call and the task say.

use std::time::Duration;

use proptest::prelude::*;
use serde_json::json;

use super::{MAX_TASK, Subagent, TASK};
use crate::sessions::native::render::Face;
use crate::sessions::native::request::Block;
use crate::sessions::native::request::fuzz_tests::{call, text_of};
use crate::sessions::native::request::reading::{Reading, Row, View};
use crate::sessions::native::request::tests::{block, later};
use oso_core::minibuffer::cells_of;
use std::time::Instant;

/// A subagent with `task`.
fn with(task: &str) -> Subagent {
    Subagent {
        task: Some(task.to_owned()),
    }
}

/// The words of `block`'s title in `width` cells.
fn title(block: &Block, width: usize) -> String {
    let title = block.title((1, 1), width).text;
    title.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn a_subagents_call_says_so_in_its_title_and_its_task_under_it() {
    let bash = block("Bash", &json!({"command": "ls"}));
    let its = bash.clone().of_subagent(&with("Check the parser's tests"));
    assert_eq!(title(&its, 100), "⚠ Bash asks to run, for a subagent");
    assert_eq!(
        its.body().text,
        "for the task: Check the parser's tests\n$ ls"
    );
    let faces: Vec<_> = (its.body().faces.iter())
        .map(|(range, face)| (&its.body().text[range.clone()], *face))
        .collect();
    let osos = Face::RequestBody;
    let said = [(TASK, osos), ("Check the parser's tests", Face::Dim)];
    assert_eq!(faces, [said[0], said[1], ("\n", osos), ("$ ", osos)]);
    // Where its task is not known, or is blank, nothing is said of it.
    for unknown in [Subagent::default(), with(""), with(" \n\t")] {
        let its = bash.clone().of_subagent(&unknown);
        assert_eq!(title(&its, 100), "⚠ Bash asks to run, for a subagent");
        assert_eq!(its.body(), bash.body(), "{unknown:?}");
    }
    let edit = json!({"file_path": "/w/a", "old_string": "a", "new_string": "b"});
    let edit = block("Edit", &edit).of_subagent(&with("Fix it"));
    assert_eq!(
        title(&edit, 100),
        "⚠ Edit asks to change a file, for a subagent adds 1 line, removes 1"
    );
    // The tool's name and what it asks come first in a narrow window.
    assert!(title(&edit, 30).starts_with("⚠ Edit asks to change a"));
}

/// A task is read before the call is allowed, as every row of its block.
#[test]
fn a_task_is_read_before_y() {
    let its = block("Bash", &json!({"command": "ls"})).of_subagent(&with("Look around"));
    let mut reading = Reading::new(&its);
    assert_eq!(reading.lines(), (0, 2));
    let text = &its.body().text;
    let task = text.find('\n').unwrap() + 1;
    let row = |start, end, at| Row {
        start,
        end,
        at,
        cells: end - start,
        under: None,
    };
    let mut now = Instant::now();
    let mut read = |rows: Vec<Row>| {
        let view = View {
            window: None,
            columns: 80,
            wraps: true,
            across: false,
            attended: true,
            rows,
        };
        reading.look(&view, true, now);
        now += Duration::from_secs(1);
        reading.look(&view, false, now);
        (reading.lines(), reading.allows())
    };
    let command = || row(task, text.len(), 1);
    assert_eq!(read(vec![command()]), ((1, 2), false), "the task was not");
    let all = vec![row(0, task, 0), command()];
    assert_eq!(read(all), ((2, 2), true));
}

proptest! {
    /// Whatever a task holds, it is one line after oso's words, cut, and what is under it is as it was.
    #[test]
    fn a_task_is_one_line_over_a_body_that_stays((tool, input) in call(), task in text_of(8)) {
        prop_assume!(!matches!(tool.as_str(), "AskUserQuestion" | "ExitPlanMode"));
        let plain = Block::call(&tool, Some(&input), later());
        let its = plain.clone().of_subagent(&with(&task));
        let (text, before) = (&its.body().text, &plain.body().text);
        if task.trim().is_empty() {
            prop_assert_eq!(text, before);
            return Ok(());
        }
        let (row, under) = text.split_once('\n').unwrap();
        prop_assert!(row.starts_with(TASK), "{:?}", row);
        prop_assert!(cells_of(&row[TASK.len()..]) <= MAX_TASK, "{:?}", row);
        // The display escapes what else it does not print.
        prop_assert!(!row.contains('\r'), "{:?}", row);
        prop_assert_eq!(under, before);
        let first = row.len() + 1;
        let shifted: Vec<_> = (its.body().faces.iter())
            .filter(|(range, _)| range.end > first)
            .map(|(range, face)| (range.start.max(first) - first..range.end - first, *face))
            .collect();
        prop_assert_eq!(&shifted, &plain.body().faces);
        prop_assert_eq!(its.hidden(), plain.hidden());
    }
}
