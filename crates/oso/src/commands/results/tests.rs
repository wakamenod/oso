//! Tests of a list's commands away from a list (ADR 0368); its keys are tested in `dispatch`.
//!
//! Must not depend on: `app` or winit.

use oso_core::command::Args;
use oso_core::editor::ResultsRequest;

use super::COMMANDS;
use crate::commands::tests::{editor, run};

#[test]
fn away_from_a_list_and_its_prompt_each_says_so_and_does_nothing() {
    for command in COMMANDS {
        let mut editor = editor("");
        let (result, _) = run(&mut editor, command.name, Args::NONE);
        // The `y` of a question asks the host, which has no change that waits.
        let confirms = command.name == "search-results-apply-confirm";
        assert_eq!(result.is_ok(), confirms, "{}", command.name);
        let asked = editor.take_results_requests();
        assert!(
            asked
                .iter()
                .all(|asked| matches!(asked, ResultsRequest::Confirm))
        );
        assert_eq!(asked.len(), usize::from(confirms));
        assert!(editor.take_visits().is_empty() && editor.take_result_shows().is_empty());
        assert!(editor.take_results_searches().is_empty());
    }
}
