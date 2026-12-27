//! Tests of PHP's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0366, step 5: `PATH`'s, then Cargo's, never the project's, told that the project is trusted, as it
/// starts for no other.
#[test]
fn phpantom_lsp_is_never_the_project_s_and_is_told_of_the_trust() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let php = lsp.for_mode(Mode::Php).unwrap();
    assert_eq!(php.name, "phpantom_lsp");
    assert_eq!(php.command, ["phpantom_lsp"]);
    assert!(php.in_project.is_empty());
    assert_eq!(php.env, ["XDG_CONFIG_HOME"]);
    assert_eq!(php.also_in, super::super::lsp::AlsoIn::CargoBin);
    assert_eq!(php.options, Some(json!({"workspaceTrusted": true})));
}
