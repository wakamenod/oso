//! What the tangle commands ask of the host, and what they refuse.
//!
//! Must not depend on: the host, files or processes; these run commands on an editor of their own.

use std::path::PathBuf;

use oso_core::buffer::{Buffer, Mode, Replacement};
use oso_core::command::{Args, Ctx, ExecuteError, Invocation, Prefix};
use oso_core::editor::{Editor, TangleRequest};
use oso_core::org::tangle::Scope;

use super::scope;
use crate::commands::tests::{editor, run};

/// An editor showing an Org buffer visiting `init.org`, holding `text`, point at `at`.
fn org_editor(text: &str, at: usize) -> Editor {
    let mut buffer = Buffer::visiting(PathBuf::from("/tmp/oso-org-command/init.org"));
    buffer.finish_empty();
    assert!(buffer.set_mode(Mode::Org));
    let mut editor = Editor::with_buffer(buffer);
    let id = editor.current().0.buffer();
    let edit = Replacement { range: 0..0, text };
    editor.apply_edits(id, &[edit]).unwrap();
    editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(at);
    editor
}

#[test]
fn a_prefix_chooses_the_scope_as_emacs_does() {
    assert_eq!(scope(None, 7), Scope::File);
    assert_eq!(scope(Some(Prefix::Universal(4)), 7), Scope::Block(7));
    assert_eq!(scope(Some(Prefix::Universal(16)), 7), Scope::TargetOf(7));
    assert_eq!(scope(Some(Prefix::Universal(64)), 7), Scope::TargetOf(7));
    assert_eq!(scope(Some(Prefix::Number(1)), 7), Scope::Block(7));
}

#[test]
fn a_tangle_asks_the_host_for_the_buffer_and_scope() {
    let text = "#+begin_src sh :tangle a.sh\necho a\n#+end_src\n";
    let mut editor = org_editor(text, 30);
    let buffer = editor.current().0.buffer();
    assert_eq!(run(&mut editor, "org-babel-tangle", Args::NONE).0, Ok(()));
    let universal = |n| Args::with_prefix(Some(Prefix::Universal(n)));
    assert_eq!(run(&mut editor, "org-babel-tangle", universal(4)).0, Ok(()));
    assert_eq!(
        run(&mut editor, "org-babel-tangle", universal(16)).0,
        Ok(())
    );
    let at = editor.current().0.selections.primary().cursor;
    assert_eq!(
        editor.take_tangle_requests(),
        [
            TangleRequest::Tangle {
                buffer,
                scope: Scope::File
            },
            TangleRequest::Tangle {
                buffer,
                scope: Scope::Block(at)
            },
            TangleRequest::Tangle {
                buffer,
                scope: Scope::TargetOf(at)
            },
        ]
    );
}

#[test]
fn a_tangle_needs_an_org_buffer_visiting_a_file() {
    let mut plain = editor("#+begin_src sh :tangle a.sh\n#+end_src\n");
    assert_eq!(
        run(&mut plain, "org-babel-tangle", Args::NONE).0,
        Err("Not an Org buffer".to_owned())
    );
    let mut unsaved = editor("text");
    let id = unsaved.current().0.buffer();
    assert!(unsaved.buffer_mut(id).unwrap().set_mode(Mode::Org));
    assert!(
        run(&mut unsaved, "org-babel-tangle", Args::NONE)
            .0
            .unwrap_err()
            .starts_with("The buffer visits no file")
    );
    assert!(plain.take_tangle_requests().is_empty());
    assert!(unsaved.take_tangle_requests().is_empty());
}

#[test]
fn only_the_question_s_yes_goes_on() {
    let mut editor = editor("text");
    let refused = run(&mut editor, super::CONFIRMED, Args::NONE).0;
    assert_eq!(
        refused,
        Err("Nothing was tangled: org-babel-tangle asks first".to_owned())
    );
    assert!(editor.take_tangle_requests().is_empty());
    let registry = crate::commands::registry();
    let id = registry.lookup(super::CONFIRMED).unwrap();
    let invocation = Invocation {
        confirmed: true,
        ..Invocation::default()
    };
    let mut ctx = Ctx::invoked(&mut editor, invocation);
    assert!(registry.execute(id, &mut ctx, Args::NONE).is_ok());
    assert_eq!(editor.take_tangle_requests(), [TangleRequest::Confirmed]);
}

#[test]
fn forgetting_reads_a_file_and_forgets_what_was_read() {
    let mut editor = editor("text");
    assert_eq!(run(&mut editor, "org-tangle-forget", Args::NONE).0, Ok(()));
    assert_eq!(editor.take_tangle_requests(), [TangleRequest::ForgetPrompt]);
    let registry = crate::commands::registry();
    let id = registry.lookup(super::FORGET_ANSWER).unwrap();
    let mut answered = |answer: &str| {
        let invocation = Invocation {
            answer: Some(answer),
            ..Invocation::default()
        };
        let mut ctx = Ctx::invoked(&mut editor, invocation);
        registry
            .execute(id, &mut ctx, Args::NONE)
            .map_err(|e| match e {
                ExecuteError::Failed { error, .. } => error.message().to_owned(),
                other => panic!("{other}"),
            })
    };
    assert_eq!(answered(" /a/init.org "), Ok(()));
    assert_eq!(answered("  "), Err("No Org file was read".to_owned()));
    assert_eq!(
        editor.take_tangle_requests(),
        [TangleRequest::Forget("/a/init.org".into())]
    );
}

#[test]
fn ret_in_the_report_visits_its_row() {
    let mut editor = editor("text");
    assert_eq!(
        run(&mut editor, "org-tangle-visit", Args::NONE).0,
        Err("Not in *Tangle*".to_owned())
    );
    let report = editor.add_internal_buffer("*Tangle*", Mode::Tangle);
    editor.set_internal_text(report, "Tangled from init.org\nwritten  1 block  /a/x\n");
    editor.show(report);
    editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(25);
    assert_eq!(run(&mut editor, "org-tangle-visit", Args::NONE).0, Ok(()));
    assert_eq!(
        editor.take_tangle_requests(),
        [TangleRequest::Visit {
            buffer: report,
            line: 1
        }]
    );
}
