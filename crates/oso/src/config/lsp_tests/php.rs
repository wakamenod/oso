//! Tests of PHP's and Blade's server in the built-in table, and of what it leaves out.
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

/// ADR 0372, step 4: it serves Blade too, where oso leaves its `unknown_variable` out, and nowhere
/// else; the person's list takes that one's place, and an empty one leaves nothing out.
#[test]
fn phpantom_lsp_serves_blade_without_its_unknown_variables_unless_the_person_says() {
    let left_out = |text: &str| {
        let (lsp, said) = parsed(text);
        let blade = lsp.for_mode(Mode::Blade).unwrap();
        assert_eq!(blade.name, "phpantom_lsp");
        assert_eq!(Some(blade), lsp.for_mode(Mode::Php));
        (blade.leaves_out.clone(), said)
    };
    let own = vec![(Mode::Blade, vec!["unknown_variable".to_owned()])];
    assert_eq!(left_out(""), (own.clone(), Vec::new()));
    assert_eq!(
        left_out("[lsp.servers.phpantom_lsp.leave-out]\nblade = []\n"),
        (vec![(Mode::Blade, Vec::new())], Vec::new())
    );
    let (both, said) = left_out("[lsp.servers.phpantom_lsp.leave-out]\nphp = [\"a\", \"b\"]\n");
    assert!(said.is_empty());
    let php = (Mode::Php, vec!["a".to_owned(), "b".to_owned()]);
    assert_eq!(both, [own[0].clone(), php]);
}

/// A list that does not read is said and skipped whole, and oso's own then stands.
#[test]
fn a_leave_out_that_does_not_read_is_said_and_skipped() {
    let long = "x".repeat(129);
    let many = vec!["\"a\""; 33].join(", ");
    for (line, says) in [
        ("blade = \"a\"".to_owned(), "leave-out blade takes a list"),
        (
            "blade = [\"a\", 1]".to_owned(),
            "leave-out blade takes a list",
        ),
        ("blade = [\"\"]".to_owned(), "leave-out blade takes a list"),
        (
            format!("blade = [\"{long}\"]"),
            "leave-out blade takes a list",
        ),
        (format!("blade = [{many}]"), "leave-out blade takes a list"),
        ("cobol = []".to_owned(), "leave-out takes rust, "),
        ("fundamental = []".to_owned(), "leave-out takes rust, "),
    ] {
        let (lsp, said) = parsed(&format!("[lsp.servers.phpantom_lsp.leave-out]\n{line}\n"));
        assert_eq!(said.len(), 1, "{line}: {said:?}");
        assert!(said[0].contains(says), "{line}: {said:?}");
        let blade = lsp.for_mode(Mode::Blade).unwrap();
        assert_eq!(
            blade.leaves_out,
            [(Mode::Blade, vec!["unknown_variable".to_owned()])]
        );
    }
    let (_, said) = parsed("[lsp.servers.phpantom_lsp]\nleave-out = 3\n");
    assert_eq!(said.len(), 1, "{said:?}");
}
