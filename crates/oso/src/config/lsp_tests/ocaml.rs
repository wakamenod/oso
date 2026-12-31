//! Tests of OCaml's server in the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use std::path::Path;

use super::*;

/// ADR 0378, step 4: the server of the project's own switch, with its directory first in its `PATH`,
/// then `PATH`'s, and nothing of another switch passed on.
#[test]
fn ocamllsp_is_the_switch_s_first_and_no_other_server_has_its_directory_in_path() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    let ocaml = lsp.for_mode(Mode::Ocaml).unwrap();
    assert_eq!(ocaml.name, "ocamllsp");
    assert_eq!(ocaml.modes, [Mode::Ocaml]);
    assert_eq!(ocaml.command, ["ocamllsp"]);
    assert_eq!(ocaml.also_in, super::super::lsp::AlsoIn::Nowhere);
    assert!(ocaml.env.is_empty() && ocaml.options.is_none());
    let first: Vec<_> = (lsp.servers.iter())
        .flat_map(|entry| &entry.in_project)
        .filter(|own| own.dir_first)
        .map(|own| (own.dir, own.program))
        .collect();
    assert_eq!(first, [("_opam/bin", "ocamllsp")]);
    let asks = lsp.servers.iter().filter(|entry| entry.asks_dune);
    assert_eq!(asks.count(), 1, "no other asks dune");
    assert!(ocaml.asks_dune);
}

/// A command of the person's own is theirs alone: nothing of the project runs in its place.
#[test]
fn the_person_s_command_leaves_the_switch_out() {
    let (lsp, said) = parsed(
        "[lsp.servers.ocamllsp]\ncommand = [\"ocamllsp\", \"--fallback-read-dot-merlin\"]\n",
    );
    assert!(said.is_empty(), "{said:?}");
    let ocaml = lsp.for_mode(Mode::Ocaml).unwrap();
    assert!(ocaml.in_project.is_empty());
    assert_eq!(ocaml.command, ["ocamllsp", "--fallback-read-dot-merlin"]);
}

#[test]
fn it_follows_implementations_and_interfaces_alone() {
    let (lsp, _) = parsed("");
    let follows = |path: &str, interpreter| {
        lsp.for_file(Mode::Ocaml, Path::new(path), || interpreter)
            .is_some()
    };
    assert!(follows("/p/tide.ml", None) && follows("/p/tide.mli", None));
    assert!(!follows("/p/.ocamlinit", None) && !follows("/p/tide", Some("ocaml")));
}
