//! Tests of Vue's place in TypeScript's entry of the built-in table.
//!
//! Must not depend on: the file system, as the tests beside it.

use super::*;

/// ADR 0367: a component goes to TypeScript 7.1 or later alone, told that it may run the program
/// that reads it. The person's own `modes` are their word that the server reads them.
#[test]
fn vue_goes_to_typescript_7_1_unless_the_person_names_the_modes() {
    let (lsp, _) = parsed("");
    let entry = lsp.for_mode(Mode::Vue).unwrap();
    let needs = entry.needs.unwrap();
    assert_eq!(
        (needs.of.language, needs.of.server, needs.of.from),
        ("vue", "typescript", (7, 1))
    );
    assert_eq!(needs.program, "node");
    assert_eq!(entry.options.as_ref().unwrap()["runExternalCode"], true);
    let (lsp, said) = parsed("[lsp.servers.typescript]\ncommand = [\"wrapper\"]\n");
    assert!(said.is_empty(), "{said:?}");
    assert!(lsp.for_mode(Mode::Vue).unwrap().needs.is_some());
    let (lsp, said) =
        parsed("[lsp.servers.typescript]\ncommand = [\"wrapper\"]\nmodes = [\"vue\"]\n");
    assert!(said.is_empty(), "{said:?}");
    assert_eq!(lsp.for_mode(Mode::Vue).unwrap().needs, None);
    // The line security.md and daily-use.md give, which lets no `tsconfig.json` name a program.
    let (lsp, said) = parsed("[lsp.servers.typescript]\noptions = { runExternalCode = false }\n");
    assert!(said.is_empty(), "{said:?}");
    let options = lsp.for_mode(Mode::TypeScript).unwrap().options.as_ref();
    assert_eq!(options.unwrap()["runExternalCode"], false);
}
