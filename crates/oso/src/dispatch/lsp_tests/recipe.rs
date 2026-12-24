//! Tests of the question before a justfile's recipe runs, through the real keys (ADR 0349, step 7).
//!
//! Must not depend on: a server, or `just`.

use super::*;

#[test]
fn a_recipe_s_question_runs_it_on_yes_and_nothing_on_no_and_never_for_an_agent() {
    use crate::dispatch::args::Given;
    use oso_core::command::Reach;
    use oso_core::editor::ServerRequest;
    let (mut d, mut editor) = followed(Some(ServerMark::Ready));
    for (key, asked) in [
        ("n", vec![]),
        ("C-g", vec![]),
        ("y", vec![ServerRequest::RunRecipe]),
    ] {
        editor.ask("run?", "lsp-run-recipe").unwrap();
        for reach in [Reach::Look, Reach::Change] {
            let ran = d.run_for_agent(&mut editor, "lsp-run-recipe", Given::Nothing, reach);
            assert!(ran.is_err() || ran.is_ok_and(|(_, done)| done.is_err()));
        }
        send(&mut d, &mut editor, key);
        assert_eq!(editor.take_server_requests(), asked, "{key}");
        assert!(editor.prompt().is_none(), "{key}");
    }
}
