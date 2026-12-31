//! Tests of the places that TypeScript's compiler names (ADR 0361). The lines have the form that the source of 5.9.3 and of 7
//! gives them; none is from a run.
//!
//! Must not depend on: TypeScript, the file system, threads or processes.

use oso_core::editor::RunSeverity::{Error, Note, Warning};
use oso_core::editor::{RunSeverity, RunText};

use super::Reader;

/// Each place that `text` names, as its text there, with its path, line, column and how bad it is.
fn read(text: &str) -> Vec<(String, String, usize, Option<usize>, RunSeverity)> {
    let mut out = RunText::default();
    Reader::default().read(text, &mut out);
    (out.places.iter())
        .map(|of| {
            let at = &out.text[of.range.clone().unwrap()];
            (
                at.to_owned(),
                of.path.clone(),
                of.line,
                of.column,
                of.severity,
            )
        })
        .collect()
}

#[test]
fn an_error_is_at_its_file_whatever_signs_the_path_holds() {
    for (path, before) in [
        ("src/a.ts", ""),
        ("../shared/b.d.ts", ""),
        ("app/(shop)/[id]/page.tsx", ""),
        ("/w/my app/a.ts", ""),
        ("C:/w/a.ts", ""),
        ("src/a.ts", "web: "),
        ("C:/w/a.ts", "packages/web check: "),
    ] {
        let line = format!(
            "{before}{path}(3,15): error TS2322: Type '(a: 1) => 2' is not assignable to type 'x.y:4'.\n"
        );
        let place = (format!("{path}(3,15)"), path.to_owned(), 3, Some(15), Error);
        assert_eq!(read(&line), [place], "{line}");
    }
}

#[test]
fn how_bad_it_is_the_word_says() {
    let bad = |word: &str| read(&format!("a.ts(1,2): {word} TS1: x\n"))[0].4;
    assert_eq!(
        ["error", "warning", "message"].map(bad),
        [Error, Warning, Note]
    );
    // An error of another tool that TypeScript 7 tells.
    assert_eq!(read("a.vue(1,2): error vue-tsc6133: x\n").len(), 1);
    // The words below an error, and one with no file, name none.
    let text =
        "a.ts(1,2): error TS1: x\n  Type 'a' is not 'b'.\nerror TS18003: No inputs were found.\n";
    assert_eq!(read(text).len(), 1);
}

#[test]
fn what_is_not_the_compiler_s_is_no_place_by_this_rule() {
    for line in [
        "f(3,5): error in x",
        "at(3,5): it was",
        "a.ts(0,1): error TS1: x",
        "  a.ts(3,5): error TS1: x",
        "a.ts(3,5) error TS1: x",
        "a.ts(12345678,5): error TS1: x",
    ] {
        assert_eq!(read(line), [], "{line}");
    }
    // On a terminal it has the general form.
    let general = read("src/a.ts:3:5 - error TS2322: Type 'a' is not 'b'.\n");
    assert_eq!((general.len(), general[0].4), (1, Error));
}
