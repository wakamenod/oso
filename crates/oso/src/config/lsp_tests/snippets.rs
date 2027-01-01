//! Tests of which servers are told that oso takes snippets (ADR 0379).
//!
//! Must not depend on: `app`, `dispatch` or the file system.

use std::collections::BTreeSet;

use super::super::lsp::Lsp;
use super::parsed;

#[test]
fn only_a_server_seen_or_named_by_the_person_is_told_of_snippets() {
    // A set: the order says nothing, as no two servers in the table have one mode in the same place.
    let told = |lsp: &Lsp| -> BTreeSet<String> {
        (lsp.servers.iter())
            .filter(|entry| entry.snippets)
            .map(|entry| entry.name.clone())
            .collect()
    };
    let names = |names: &[&str]| names.iter().map(|&name| name.to_owned()).collect();
    let seen: BTreeSet<String> = names(&[
        "bash-language-server",
        "clangd",
        "dart",
        "docker-langserver",
        "gopls",
        "jdtls",
        "just-lsp",
        "lemminx",
        "phpantom_lsp",
        "rust-analyzer",
        "sourcekit-lsp",
        "taplo",
        "terraform-ls",
        "texlab",
    ]);
    assert_eq!(told(&Lsp::default()), seen);
    let (lsp, said) = parsed(
        "[lsp.servers.clangd]\nsnippets = false\n\
         [lsp.servers.gopls]\nsnippets = false\n\
         [lsp.servers.ty]\nsnippets = true\n\
         [lsp.servers.mine]\nmodes = [\"toml\"]\ncommand = [\"mine\"]\n",
    );
    assert_eq!(said, Vec::<String>::new());
    let mut expected = seen;
    // `mine` takes TOML from taplo.
    for off in ["clangd", "gopls", "taplo"] {
        expected.remove(off);
    }
    expected.insert("ty".to_owned());
    assert_eq!(told(&lsp), expected);
}
