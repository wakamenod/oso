//! The space pull request commands' requests (ADR 0243): `space-pulls` asks for the space in
//! front's list, every open space's with `C-u`, and the list's own keys ask only in a list.
//!
//! Must not depend on: `bindings`, `dispatch`, `app` or winit; these run commands through the
//! registry.

use oso_core::buffer::{Buffer, BufferId, Mode};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::complete::Candidate;
use oso_core::editor::{Editor, PullAct, SessionRequest, SpaceRequest};
use oso_core::frame::FloatPlace;

use super::{PULL_REPOSITORIES, prompt_label};
use crate::commands::registry;

fn run(editor: &mut Editor, name: &str, args: Args) -> Result<(), String> {
    let registry = registry();
    let id = registry.lookup(name).unwrap();
    let mut ctx = Ctx::invoked(editor, Invocation::default());
    (registry.execute(id, &mut ctx, args)).map_err(|e| match e {
        ExecuteError::Failed { error, .. } => error.message().to_owned(),
        other => panic!("{other}"),
    })
}

/// Runs `name` as a prompt's `answer` gives it.
fn answered(editor: &mut Editor, name: &str, answer: &str) -> Result<(), String> {
    let registry = registry();
    let id = registry.lookup(name).unwrap();
    let invocation = Invocation {
        answer: Some(answer),
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(editor, invocation);
    (registry.execute(id, &mut ctx, Args::NONE)).map_err(|e| match e {
        ExecuteError::Failed { error, .. } => error.message().to_owned(),
        other => panic!("{other}"),
    })
}

/// Shows `list` in its float.
fn float(editor: &mut Editor, list: BufferId) {
    let place = FloatPlace::CompletionPlace { rows: 20 };
    editor.open_buffer_float(list, place).unwrap();
}

fn asked(editor: &mut Editor) -> Vec<SpaceRequest> {
    (editor.take_session_requests().into_iter())
        .filter_map(|request| match request {
            SessionRequest::Spaces(space) => Some(space),
            _ => None,
        })
        .collect()
}

#[test]
fn space_pulls_asks_for_the_space_in_front_s_or_every_one_s_with_c_u() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n"));
    assert_eq!(run(&mut editor, "space-pulls", Args::NONE), Ok(()));
    let universal = Args::with_prefix(Some(Prefix::universal(None)));
    assert_eq!(run(&mut editor, "space-pulls", universal), Ok(()));
    assert_eq!(
        asked(&mut editor),
        [
            SpaceRequest::Pulls { all: false },
            SpaceRequest::Pulls { all: true }
        ]
    );
}

#[test]
fn the_list_s_keys_ask_only_in_a_list() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n"));
    let names = [
        ("space-pulls-refresh", SpaceRequest::PullsRefresh),
        ("space-pull-open", SpaceRequest::Pull(PullAct::Open)),
        (
            "space-pull-copy-link",
            SpaceRequest::Pull(PullAct::CopyLink),
        ),
        ("space-pull-view", SpaceRequest::Pull(PullAct::View)),
        ("space-pull-remove", SpaceRequest::Pull(PullAct::Forget)),
        ("space-pulls-all", SpaceRequest::Pulls { all: true }),
    ];
    for (name, _) in &names {
        let refused = run(&mut editor, name, Args::NONE);
        assert!(refused.is_err_and(|why| why.contains("*pulls*")), "{name}");
    }
    assert!(asked(&mut editor).is_empty());
    let list = editor.add_internal_buffer("*pulls: s*", Mode::SpacePulls);
    float(&mut editor, list);
    for (name, request) in names {
        assert_eq!(run(&mut editor, name, Args::NONE), Ok(()), "{name}");
        assert_eq!(asked(&mut editor), [request]);
    }
}

#[test]
fn plus_asks_to_add_what_was_typed_in_a_list_only() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n"));
    let refused = answered(&mut editor, "space-pull-add", "api#12");
    assert!(refused.is_err_and(|why| why.contains("*pulls*")));
    let list = editor.add_internal_buffer("*pulls: s*", Mode::SpacePulls);
    float(&mut editor, list);
    assert!(answered(&mut editor, "space-pull-add", "  ").is_err());
    assert!(asked(&mut editor).is_empty());
    assert_eq!(answered(&mut editor, "space-pull-add", " api#12 "), Ok(()));
    assert_eq!(asked(&mut editor), [SpaceRequest::PullAdd("api#12".into())]);
}

#[test]
fn plus_names_the_repositories_of_the_list_in_front() {
    let mut editor = Editor::with_buffer(Buffer::from_text("a.rs", "a\n"));
    let label = |editor: &Editor| prompt_label(editor, "space-pull-add");
    let (one, four) = ("*pulls: one*", "*pulls: four*");
    let mut offered = vec![Candidate::new("solo", "", one)];
    offered.extend(["api", "docs", "site", "tools"].map(|name| Candidate::new(name, "", four)));
    editor.set_listed(PULL_REPOSITORIES, offered.into());
    assert_eq!(label(&editor), None);
    let list = editor.add_internal_buffer(one, Mode::SpacePulls);
    float(&mut editor, list);
    assert_eq!(label(&editor), None, "one repository needs no name");
    let list = editor.add_internal_buffer(four, Mode::SpacePulls);
    float(&mut editor, list);
    assert_eq!(
        label(&editor).as_deref(),
        Some("Add pull request (REPO#NUMBER or its URL; REPO: api, docs, site, tools): ")
    );
    assert_eq!(prompt_label(&editor, "space-pull-open"), None);
}
