//! Tests of the places that OCaml's compiler and dune name. The outputs are theirs, on small projects.
//!
//! Must not depend on: the file system, threads or processes.

use oso_core::editor::RunSeverity::{Error, Note, Warning};

use super::*;

fn read_in(reader: &mut Reader, text: &str) -> RunText {
    let mut out = RunText::default();
    reader.read(text, &mut out);
    out
}

type Named = (String, usize, Option<usize>, RunSeverity);

fn named(out: &RunText) -> Vec<Named> {
    (out.places.iter())
        .map(|place| (place.path.clone(), place.line, place.column, place.severity))
        .collect()
}

fn read(text: &str) -> Vec<Named> {
    let out = read_in(&mut Reader::default(), text);
    for place in &out.places {
        assert!(out.text[place.range.clone().unwrap()].starts_with(&place.path));
    }
    named(&out)
}

const WRONG: &str = "File \"lib/shapes.ml\", line 4, characters 18-21:\n\
                     4 | let wrong : int = \"x\"\n                      ^^^\n\
                     Error: This constant has type string but an expression was expected of type\n         int\n";
const UNUSED: &str = "File \"bin/main.ml\", line 1, characters 13-19:\n\
                      1 | let () = let unused = \"a.ml:7\" in ()\n                 ^^^^^^\n\
                      Warning 26 [unused-var]: unused variable unused.\n";

#[test]
fn a_place_is_as_bad_as_the_word_below_the_code_says() {
    let wrong = ("lib/shapes.ml".to_owned(), 4, Some(19), Error);
    let unused = ("bin/main.ml".to_owned(), 1, Some(14), Warning);
    assert_eq!(read(WRONG), std::slice::from_ref(&wrong));
    assert_eq!(
        read(UNUSED),
        std::slice::from_ref(&unused),
        "none in the code shown"
    );
    let both = format!("{UNUSED}{WRONG}{UNUSED}");
    assert_eq!(read(&both), [unused.clone(), wrong, unused]);

    let out = read_in(&mut Reader::default(), &both);
    let words: Vec<_> = (out.words.iter())
        .map(|(at, bad)| (&out.text[at.clone()], *bad))
        .collect();
    assert_eq!(
        words,
        [("Warning", Warning), ("Error", Error), ("Warning", Warning)]
    );
}

#[test]
fn a_warning_made_an_error_is_one_and_an_alert_is_a_warning() {
    let text = |word: &str| {
        format!(
            "File \"a.ml\", line 2, characters 20-23:\n2 | let () = print_int (old ())\n{word}\n"
        )
    };
    for (word, bad) in [
        ("Error (warning 26 [unused-var]): unused variable x.", Error),
        ("Error (alert deprecated): old", Error),
        ("Alert deprecated: old", Warning),
        ("Warning: No such field", Warning),
        ("Errors are fine", Error),
    ] {
        assert_eq!(read(&text(word)), [("a.ml".to_owned(), 2, Some(21), bad)]);
    }
}

#[test]
fn of_several_lines_the_first_counts() {
    let text = "File \"bin/a.ml\", lines 2-4, characters 12-17:\n2 | ............(match 1 with\n\
                3 |     | 1 -> \"a\"\n4 |     | _ -> \"b\")\nError: No\n";
    assert_eq!(read(text), [("bin/a.ml".to_owned(), 2, Some(13), Error)]);
}

#[test]
fn what_an_error_says_of_other_files_are_notes() {
    let text = "File \"b.ml\", line 1:\nError: The implementation b.ml does not match the interface b.mli:\n\
                \x20      Values do not match: val f : int -> int is not included in val f : unit -> unit\n\
                \x20      File \"b.mli\", line 1, characters 0-20: Expected declaration\n\
                \x20      File \"b.ml\", line 1, characters 4-5: Actual declaration\n";
    let found = [
        ("b.ml".to_owned(), 1, None, Error),
        ("b.mli".to_owned(), 1, Some(1), Note),
        ("b.ml".to_owned(), 1, Some(5), Note),
    ];
    assert_eq!(read(text), found);
    let test = "File \"a.ml\", line 2, characters 1-26: <<1 = 2>> is false.\n";
    assert_eq!(read(test), [("a.ml".to_owned(), 2, Some(2), Error)]);
}

/// The text up to a place may be handed on before its word comes: the place that is then last is another.
#[test]
fn a_word_that_comes_too_late_changes_no_other_place() {
    let mut reader = Reader::default();
    let (place, rest) = UNUSED.split_once("\n1 | ").unwrap();
    let first = read_in(&mut reader, &format!("{place}\n"));
    assert_eq!(named(&first)[0].3, Error);
    let second = read_in(&mut reader, &format!("1 | {rest}{WRONG}"));
    assert_eq!(named(&second), read(WRONG));
}

#[test]
fn dune_says_which_directory_its_paths_are_from() {
    let text = format!("Entering directory '/w/shop'\n{WRONG}Leaving directory '/w/shop'\n{WRONG}");
    let out = read_in(&mut Reader::default(), &text);
    let from: Vec<_> = (out.places.iter())
        .map(|place| place.directory.as_deref())
        .collect();
    assert_eq!(from, [Some("/w/shop"), None]);
}

/// dune names its rule above what a failed test wrote: the test's own place is the error.
#[test]
fn the_rule_of_a_test_that_failed_is_a_note() {
    let text = "File \"t/dune\", line 1, characters 12-20:\n1 | (test (name alco_bad) (libraries alcotest))\n                \
                ^^^^^^^^\nTesting `lib'.\nFile \"t/a.ml\", line 6, character 56:\nFAIL text\n";
    let found = [
        ("t/dune".to_owned(), 1, Some(13), Note),
        ("t/a.ml".to_owned(), 6, Some(57), Error),
    ];
    assert_eq!(read(text), found);
    // An error of the file itself has its word.
    let text = "File \"dune\", line 1, characters 32-41:\n1 | (executable (name a) (libraries no))\n\
                Error: Library \"no\" not found.\n";
    assert_eq!(read(text), [("dune".to_owned(), 1, Some(33), Error)]);
}
