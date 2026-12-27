//! The tests of `[lsp.inlay-hints]` (ADR 0369), and of what TypeScript's servers are told of hints.
//!
//! Must not depend on: `app`, `dispatch` or the file system.

use oso_core::buffer::Mode;
use oso_core::editor::HintSettings;

use super::parsed;

#[test]
fn inlay_hints_are_off_and_for_every_mode_unless_set() {
    let (lsp, said) = parsed("");
    assert!(said.is_empty());
    assert_eq!(lsp.hints, HintSettings::default());
    assert!(!lsp.hints.show && lsp.hints.modes.is_none());

    let (lsp, said) = parsed("[lsp.inlay-hints]\nshow = true\nmodes = [\"rust\", \"go\"]\n");
    assert!(said.is_empty(), "{said:?}");
    let modes = Some(vec![Mode::Rust, Mode::Go]);
    assert_eq!(lsp.hints, HintSettings { show: true, modes });
}

#[test]
fn what_is_wrong_in_inlay_hints_is_reported_and_skipped() {
    let (lsp, said) =
        parsed("[lsp.inlay-hints]\nshow = \"yes\"\nmodes = [\"rust\", \"cobol\"]\nsize = 1\n");
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(
        said.iter().all(|said| said.contains("[lsp.inlay-hints]")),
        "{said:?}"
    );
    let modes = Some(vec![Mode::Rust]);
    assert_eq!(lsp.hints, HintSettings { show: false, modes });
}

#[test]
fn typescript_s_servers_are_told_to_give_hints_and_the_person_s_options_win() {
    let (lsp, _) =
        parsed("[lsp.servers.typescript.options.inlayHints.variableTypes]\nenabled = false\n");
    let entry = lsp.for_mode(Mode::TypeScript).unwrap();
    assert_eq!(entry.section.as_deref(), Some("typescript"));
    let options = entry.options.as_ref().unwrap();
    assert_eq!(options["runExternalCode"], true);
    assert_eq!(options["inlayHints"]["parameterNames"]["enabled"], "all");
    assert_eq!(options["inlayHints"]["variableTypes"]["enabled"], false);
    assert_eq!(
        options["preferences"]["includeInlayParameterNameHints"],
        "all"
    );
}
