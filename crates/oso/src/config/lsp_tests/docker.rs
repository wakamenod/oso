//! Tests of the Dockerfiles' server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0349, step 8: `PATH`'s alone, never the project's, with nothing of the environment.
#[test]
fn docker_langserver_is_path_s_alone() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let docker = lsp.for_mode(Mode::Dockerfile).unwrap();
    assert_eq!(docker.name, "docker-langserver");
    assert_eq!(docker.command, ["docker-langserver", "--stdio"]);
    assert!(docker.in_project.is_empty() && docker.env.is_empty());
    assert_eq!(docker.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert_eq!(docker.options, None);
    assert!(!docker.watches);
}
