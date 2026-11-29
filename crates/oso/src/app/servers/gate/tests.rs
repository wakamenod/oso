//! Tests of the gate's memory of what each project was told.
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
