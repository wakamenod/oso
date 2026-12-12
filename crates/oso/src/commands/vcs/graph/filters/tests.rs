//! Tests of a graph's filter commands: each answer sets its filter and reads the graph again,
//! an empty one clears it, a value refused or a secret answer changes nothing, the switches
//! and the clear, and what a prompt opens holding.
//!
//! Must not depend on: `app` or winit.

use oso_core::buffer::BufferId;
use oso_core::command::{Args, Ctx, Invocation};
use oso_core::editor::{Editor, GitRequest, GraphAct, GraphFilters};

use super::prompt_text;
use crate::commands::tests::{editor, run};

fn in_graph() -> (Editor, BufferId) {
    let (mut editor, project) = crate::commands::review::tests::in_project(true);
    let id = editor.add_git_graph(project, "*graph: p*");
    editor.show(id);
    (editor, id)
}

/// Runs `name` with `answer` read in its prompt, `secret` if a secret was yanked into it.
fn answer(editor: &mut Editor, name: &str, answer: &str, secret: bool) -> Result<(), String> {
    let registry = crate::commands::registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        answer_secret: secret,
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| e.to_string())
}

fn filters(editor: &Editor, buffer: BufferId) -> GraphFilters {
    editor.git_graph_filters(buffer).cloned().unwrap()
}

fn refresh(buffer: BufferId) -> GitRequest {
    GitRequest::GraphAct {
        buffer,
        act: GraphAct::Refresh,
        line: 0,
    }
}

#[test]
fn each_answer_sets_its_filter_and_reads_the_graph_again() {
    let (mut editor, buffer) = in_graph();
    let answers = [
        ("git-graph-filter-message", "^fix"),
        ("git-graph-filter-author", "Ada"),
        ("git-graph-filter-pickaxe", "-needle"),
        ("git-graph-filter-diff", "fn .*"),
        ("git-graph-filter-since", "2026-01-02"),
        ("git-graph-filter-until", "2 Weeks ago"),
    ];
    for (name, text) in answers {
        assert_eq!(answer(&mut editor, name, text, false), Ok(()), "{name}");
    }
    assert_eq!(
        filters(&editor, buffer),
        GraphFilters {
            message: Some("^fix".into()),
            author: Some("Ada".into()),
            pickaxe: Some("-needle".into()),
            diff: Some("fn .*".into()),
            since: Some("2026-01-02".into()),
            until: Some("2 weeks ago".into()),
            ..GraphFilters::default()
        }
    );
    assert_eq!(editor.take_git_requests(), vec![refresh(buffer); 6]);
    // An empty answer clears its filter alone.
    assert_eq!(
        answer(&mut editor, "git-graph-filter-author", " ", false),
        Ok(())
    );
    assert_eq!(filters(&editor, buffer).author, None);
    assert_eq!(filters(&editor, buffer).message.as_deref(), Some("^fix"));
}

#[test]
fn a_value_refused_or_a_secret_answer_changes_nothing() {
    let (mut editor, buffer) = in_graph();
    assert!(answer(&mut editor, "git-graph-filter-message", "a\u{1b}b", false).is_err());
    assert!(answer(&mut editor, "git-graph-filter-since", "yesterday", false).is_err());
    assert!(answer(&mut editor, "git-graph-filter-author", "Ada", true).is_err());
    assert_eq!(filters(&editor, buffer), GraphFilters::default());
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn the_switches_flip_and_say_so_and_the_clear_clears_every_filter() {
    let (mut editor, buffer) = in_graph();
    let registry = crate::commands::registry();
    let state = |editor: &Editor, name: &str| {
        let command = registry.get(registry.lookup(name).unwrap());
        (command.unwrap().state.unwrap())(editor)
    };
    for name in [
        "git-graph-filter-invert",
        "git-graph-filter-no-merges",
        "git-graph-filter-ignore-case",
    ] {
        assert!(!state(&editor, name), "{name}");
        assert!(run(&mut editor, name, Args::NONE).0.is_ok(), "{name}");
        assert!(state(&editor, name), "{name}");
    }
    assert_eq!(
        answer(&mut editor, "git-graph-filter-message", "x", false),
        Ok(())
    );
    assert!(
        run(&mut editor, "git-graph-filter-no-merges", Args::NONE)
            .0
            .is_ok()
    );
    let set = filters(&editor, buffer);
    assert!(set.invert && set.ignore_case && !set.no_merges);
    assert!(
        run(&mut editor, "git-graph-filter-clear", Args::NONE)
            .0
            .is_ok()
    );
    assert_eq!(filters(&editor, buffer), GraphFilters::default());
    assert_eq!(editor.take_git_requests(), vec![refresh(buffer); 6]);
}

#[test]
fn outside_a_graph_the_filters_say_so() {
    let mut editor = editor("text\n");
    assert!(
        run(&mut editor, "git-graph-filter-clear", Args::NONE)
            .0
            .is_err()
    );
    assert!(answer(&mut editor, "git-graph-filter-message", "x", false).is_err());
    assert!(editor.take_git_requests().is_empty());
}

#[test]
fn a_prompt_opens_holding_its_filter() {
    let (mut editor, buffer) = in_graph();
    assert_eq!(prompt_text(&editor, "git-graph-filter-message"), None);
    let set = GraphFilters {
        message: Some("x".repeat(30)),
        since: Some("3 days ago".into()),
        ..GraphFilters::default()
    };
    assert!(editor.set_git_graph_filters(buffer, set));
    assert_eq!(
        prompt_text(&editor, "git-graph-filter-message"),
        Some("x".repeat(30))
    );
    assert_eq!(
        prompt_text(&editor, "git-graph-filter-since").as_deref(),
        Some("3 days ago")
    );
    assert_eq!(prompt_text(&editor, "git-graph-filter-author"), None);
    assert_eq!(prompt_text(&editor, "git-graph-refresh"), None);
}
