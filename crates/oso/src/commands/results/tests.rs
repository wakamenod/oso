//! Tests of a list's commands away from a list (ADR 0368); its keys are tested in `dispatch`.
//!
//! Must not depend on: `app` or winit.

use oso_core::command::Args;

use super::COMMANDS;
use crate::commands::tests::{editor, run};

#[test]
fn away_from_a_list_and_its_prompt_each_says_so_and_does_nothing() {
    for command in COMMANDS {
        let mut editor = editor("");
        let (result, _) = run(&mut editor, command.name, Args::NONE);
        assert!(result.is_err(), "{}", command.name);
        assert!(editor.take_visits().is_empty() && editor.take_result_shows().is_empty());
        assert!(editor.take_results_searches().is_empty());
    }
}
