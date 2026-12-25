//! Tests of a tool row's columns (ADR 0327).
//!
//! Must not depend on: what a tool is.

use super::{Columns, Face, Rendered};

fn row(name: &str, result: &str, target: &str, after: &[&str]) -> Columns {
    Columns {
        name: name.to_owned(),
        result: (!result.is_empty()).then(|| (result.to_owned(), None)),
        target: target.to_owned(),
        cut: false,
        file: None,
        after: (after.iter())
            .map(|text| ((*text).to_owned(), Some(Face::Error)))
            .collect(),
        faces: None,
    }
}

fn line(row: &Columns, width: usize) -> String {
    let mut out = Rendered::default();
    row.put(&mut out, 4, width);
    assert!(out.fitted);
    out.text
}

#[test]
fn the_name_the_result_and_the_target_stand_in_columns() {
    for (said, columns) in [
        (
            row("Read", "48 lines", "src/main.rs", &[]),
            "Read     48 lines   src/main.rs",
        ),
        (
            row("Bash", "", "cargo test", &[]),
            "Bash                cargo test",
        ),
        // A name goes on into the empty column after it, and else moves the rest of its row.
        (
            row("issues:comment", "", "fixed", &[]),
            "issues:comment      fixed",
        ),
        (
            row("issues:comment", "error", "fixed", &[]),
            "issues:comment  error  fixed",
        ),
        (
            row("a-server:a-long-tool", "", "fixed", &[]),
            "a-server:a-long-tool  fixed",
        ),
        (
            row("Edit", "+1200 −1100", "a.rs", &[]),
            "Edit     +1200 −1100  a.rs",
        ),
        // Two cells a character.
        (row("予定表", "error", "x", &[]), "予定表   error      x"),
        (
            row("Bash", "denied", "rm a", &["why", "more"]),
            "Bash     denied     rm a · why · more",
        ),
        // With nothing it works on, the first thing more stands there.
        (
            row("Plan", "", "", &["approved", "more"]),
            "Plan                approved · more",
        ),
        // No row ends in spaces.
        (row("Read", "48 lines", "", &[]), "Read     48 lines"),
        (row("Read", "", "", &[]), "Read"),
    ] {
        assert_eq!(line(&said, 100), columns);
        assert_eq!(line(&said, 60), columns);
        assert_eq!(line(&said, 0), columns);
    }
}

#[test]
fn in_a_narrow_window_they_stand_two_cells_apart() {
    for (said, narrow) in [
        (
            row("Read", "48 lines", "a.rs", &["more"]),
            "Read  48 lines  a.rs · more",
        ),
        (row("Bash", "", "ls", &[]), "Bash  ls"),
        (row("Plan", "", "", &["approved"]), "Plan  approved"),
        (row("Read", "", "", &[]), "Read"),
    ] {
        assert_eq!(line(&said, 59), narrow);
    }
}

/// A target that is cut leaves room for what comes after it, and is left out where not even a
/// character of it fits.
#[test]
fn a_cut_target_keeps_the_row_on_one_line() {
    let mut said = row("Ask", "", "Scope → The whole workspace", &["error"]);
    said.cut = true;
    // Four cells before the name, twenty to the target, and ` · error`.
    assert_eq!(
        line(&said, 100),
        "Ask                 Scope → The whole workspace · error"
    );
    assert_eq!(line(&said, 59), "Ask  Scope → The whole workspace · error");
    assert_eq!(line(&said, 30), "Ask  Scope → The … · error");
    assert_eq!(line(&said, 18), "Ask  error");
}
