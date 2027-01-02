//! Tests of the gate's memory of what each project was told, and of a server kept from a program.
//!
//! Must not depend on: the editor or a server.

use super::*;

/// An absolute path on this system.
fn at(path: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(format!("C:{path}"))
    } else {
        PathBuf::from(path)
    }
}

#[test]
fn a_note_is_said_once_a_project() {
    let said = Said::default();
    let gate = said.clone();
    assert!(gate.first(&at("/p"), "shellcheck is not installed: no lint"));
    assert!(!said.first(&at("/p"), "shellcheck is not installed: no lint"));
    assert!(said.first(&at("/p"), "shfmt is not installed: no formatting"));
    assert!(said.first(&at("/q"), "shellcheck is not installed: no lint"));
}

/// ADR 0387: terraform-ls finds no program by its name, unless the person gives it `terraform`.
#[test]
fn a_server_kept_from_a_program_is_started_to_find_none() {
    let mut entry = (crate::config::Lsp::default().servers.into_iter())
        .find(|entry| entry.name == "terraform-ls")
        .unwrap();
    let start = |entry: &LspEntry| start_of(&at("/p"), entry, None, 1);
    assert!(start(&entry).finds_no_programs && start(&entry).root_alone);
    entry.withholds = None;
    assert!(!start(&entry).finds_no_programs);
}

/// ADR 0387: a version manager's stand-in is not started in the server's place, and says what to do; the program itself
/// is, through a link to its version too.
#[cfg(unix)]
#[test]
fn a_stand_in_for_a_server_kept_from_a_program_is_refused_with_words() {
    let dir = std::env::temp_dir().join(format!("oso-stand-in-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        path
    };
    let link = |name: &str, to: &Path| {
        let path = dir.join(name);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(to, &path).unwrap();
        path
    };
    let withheld = (crate::config::Lsp::default().servers.into_iter())
        .find(|entry| entry.name == "terraform-ls")
        .unwrap()
        .withholds;
    assert!(withheld.is_some());
    // As asdf writes one, and as mise links one to itself.
    let asdf = "#!/usr/bin/env bash\n# asdf-plugin: terraform-ls 0.39.1\nexec asdf exec \"terraform-ls\" \"$@\"\n";
    let script = file("asdf/terraform-ls", asdf);
    let mise = file("bin/mise", "program");
    let shim = link("shims/terraform-ls", &mise);
    for (path, what) in [(&script, "is a script"), (&shim, "leads to ")] {
        let why = may_be_kept_from(withheld, path).unwrap_err();
        let said = format!("{} {what}", path.display());
        assert!(why.starts_with(&said), "{why}");
        for part in [
            "version manager",
            "command = [\"/path/to/terraform-ls\", \"serve\"]",
        ] {
            assert!(why.contains(part), "{why}");
        }
        assert_eq!(may_be_kept_from(None, path), Ok(()), "with runs_terraform");
    }
    let program = file("v/terraform-ls_0.39.1", "program");
    for path in [&program, &link("linked/terraform-ls", &program)] {
        assert_eq!(may_be_kept_from(withheld, path), Ok(()));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// ADR 0390: told once in a run of oso, and again each time the person asks for the server.
#[test]
fn the_one_that_is_off_is_told_once_and_when_asked_for() {
    let said = Said::default();
    let gate = said.clone();
    assert!(!said.tells_off());
    gate.off(false);
    assert!(said.tells_off() && !said.tells_off());
    gate.off(false);
    assert!(!said.tells_off(), "a second visit");
    gate.off(true);
    assert!(said.tells_off());
}

/// Not installed is nothing to say at a visit, and the usual words when asked for.
#[test]
fn the_one_that_is_off_never_starts_and_says_what_is_so() {
    let said = Said::default();
    assert_eq!(may_say(false, false, &said), Err(Refused::Quietly));
    assert!(!said.tells_off());
    assert_eq!(may_say(false, true, &said), Ok(()), "the search says why");
    assert!(!said.tells_off());
    for asked in [false, true] {
        assert_eq!(may_say(true, asked, &said), Err(Refused::Quietly));
        assert!(said.tells_off());
    }
}
