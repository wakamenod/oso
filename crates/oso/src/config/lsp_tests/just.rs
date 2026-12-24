//! Tests of the Justfiles' server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0349, step 7: `PATH`'s, then Cargo's, never the project's, with nothing of the environment.
#[test]
fn just_lsp_is_never_the_project_s_and_hears_of_changed_files() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let just = lsp.for_mode(Mode::Just).unwrap();
    assert_eq!(just.name, "just-lsp");
    assert_eq!(just.command, ["just-lsp"]);
    assert!(just.in_project.is_empty() && just.env.is_empty());
    assert_eq!(just.also_in, super::super::lsp::AlsoIn::CargoBin);
    assert_eq!(just.options, None);
    assert!(just.watches);
    assert!(lsp.for_mode(Mode::Makefile).is_none(), "none (Q9)");
}
