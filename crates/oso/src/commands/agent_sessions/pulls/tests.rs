//! The space pull request commands' requests (ADR 0243): `space-pulls` asks for the space in
//! front's list, every open space's with `C-u`, and the list's own keys ask only in a list.
//!
//! Must not depend on: `bindings`, `dispatch`, `app` or winit; these run commands through the
//! registry.

use oso_core::buffer::{Buffer, Mode};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::editor::{Editor, PullAct, SessionRequest, SpaceRequest};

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
    ];
    for (name, _) in &names {
        let refused = run(&mut editor, name, Args::NONE);
        assert!(refused.is_err_and(|why| why.contains("*pulls*")), "{name}");
    }
    assert!(asked(&mut editor).is_empty());
    let list = editor.add_internal_buffer("*pulls: s*", Mode::SpacePulls);
    editor.show(list);
    for (name, request) in names {
        assert_eq!(run(&mut editor, name, Args::NONE), Ok(()), "{name}");
        assert_eq!(asked(&mut editor), [request]);
    }
}

#[test]
fn every_key_of_the_list_binds() {
    let keymap = oso_core::keymap::Keymap::from_table(&registry(), super::KEYS);
    assert!(keymap.is_ok(), "{:?}", keymap.err());
}
