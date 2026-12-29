//! Tests of Haskell's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use std::path::Path;

use super::*;

/// ADR 0375, step 4: `PATH`'s alone, never the project's, checking what is open and running no code
/// of a comment, with hlint's hints on until the person says otherwise.
#[test]
fn haskell_language_server_is_path_s_alone_and_keeps_hlint_on() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let haskell = lsp.for_mode(Mode::Haskell).unwrap();
    assert_eq!(haskell.name, "haskell-language-server");
    assert_eq!(
        haskell.command,
        ["haskell-language-server-wrapper", "--lsp"]
    );
    assert!(haskell.in_project.is_empty() && haskell.watches);
    assert_eq!(haskell.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert_eq!(haskell.section.as_deref(), Some("haskell"));
    assert_eq!(
        haskell.options,
        Some(json!({"checkProject": false, "plugin": {"eval": {"globalOn": false}}}))
    );

    let (lsp, said) =
        parsed("[lsp.servers.haskell-language-server.options.plugin.hlint]\nglobalOn = false\n");
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(
        lsp.for_mode(Mode::Haskell).unwrap().options,
        Some(json!({
            "checkProject": false,
            "plugin": {"eval": {"globalOn": false}, "hlint": {"globalOn": false}},
        }))
    );
}

#[test]
fn it_follows_no_hsc_file() {
    let (lsp, _) = parsed("");
    let follows = |path: &str| {
        assert_eq!(Mode::for_path(Path::new(path)), Mode::Haskell, "{path}");
        lsp.for_file(Mode::Haskell, Path::new(path), || None)
            .is_some()
    };
    assert!(follows("/p/A.hs") && follows("/p/A.hs-boot"));
    assert!(!follows("/p/A.hsc"));
}
