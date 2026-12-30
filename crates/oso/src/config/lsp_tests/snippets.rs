//! Tests of which servers are told that oso takes snippets (ADR 0379).
//!
//! Must not depend on: `app`, `dispatch` or the file system.

use super::super::lsp::Lsp;
use super::parsed;

#[test]
fn only_a_server_seen_or_named_by_the_person_is_told_of_snippets() {
    let told = |lsp: &Lsp| -> Vec<String> {
        (lsp.servers.iter())
            .filter(|entry| entry.snippets)
            .map(|entry| entry.name.clone())
            .collect()
    };
    assert_eq!(told(&Lsp::default()), ["clangd"]);
    let (lsp, said) = parsed(
        "[lsp.servers.clangd]\nsnippets = false\n\
         [lsp.servers.gopls]\nsnippets = true\n\
         [lsp.servers.mine]\nmodes = [\"toml\"]\ncommand = [\"mine\"]\n",
    );
    assert_eq!(said, Vec::<String>::new());
    assert_eq!(told(&lsp), ["gopls"]);
}
