//! Tests of motion by OCaml's expressions (ADR 0378): the words that are brackets, its comments, quoted
//! strings and characters.
//!
//! Must not depend on: `window` or `word`.

use proptest::prelude::*;

use super::tests::display;
use super::*;

type Motion = fn(&Syntax<'_>, &mut Selection, isize, &mut WalkBudget) -> Result<(), ScanError>;

/// Where `motion` goes from the `|` in `case`, or its error.
fn go(case: &str, motion: Motion, n: isize) -> String {
    let from = case.find('|').expect("a | marks point");
    let text = case.replacen('|', "", 1);
    let display = display(&text);
    let mut selection = Selection::at(from);
    let syntax = Syntax::new(&display, None, Table::Ocaml);
    match motion(&syntax, &mut selection, n, &mut WalkBudget::new()) {
        Ok(()) => format!(
            "{}|{}",
            &text[..selection.cursor],
            &text[selection.cursor..]
        ),
        Err(error) => format!("{error:?}"),
    }
}

#[test]
fn some_words_are_brackets() {
    for group in [
        "begin f x end",
        "struct let a = 1 end",
        "sig val a : int end",
        "object method a = begin 1 end end",
        "do f (); g () done",
        "begin end",
    ] {
        let (before, after) = (format!("|{group} b"), format!("{group}| b"));
        assert_eq!(go(&before, forward_sexp, 1), after);
        assert_eq!(go(&before, forward_list, 1), after);
        assert_eq!(go(&after, forward_sexp, -1), before);
    }
    let inside = "while a do f |x done";
    assert_eq!(go(inside, up_list, -1), "while a |do f x done");
    assert_eq!(go(inside, up_list, 1), "while a do f x done|");
    assert_eq!(go("|a begin b end", down_list, 1), "a begin| b end");
    assert_eq!(go("begin a| end", forward_sexp, 1), "EndsPrematurely");
}

#[test]
fn a_part_of_a_word_is_no_bracket() {
    for word in [
        "ending",
        "append",
        "x_end",
        "end'",
        "beginning",
        "done_",
        "endé",
    ] {
        assert_eq!(
            go(&format!("|{word} b"), forward_sexp, 1),
            format!("{word}| b")
        );
        assert_eq!(
            go(&format!("{word}| b"), forward_sexp, -1),
            format!("|{word} b")
        );
    }
    // From inside a word, what is left of it is none either.
    assert_eq!(go("app|end b", forward_sexp, 1), "append| b");
    assert_eq!(go("end|ing b", forward_sexp, -1), "|ending b");
    // Nor in a comment or a string.
    assert_eq!(go("(* |end a *)", forward_sexp, 1), "(* end| a *)");
    assert_eq!(go("\"a end|\"", forward_sexp, -1), "\"a |end\"");
}

#[test]
fn literals_and_names_are_one_expression_each() {
    for one in ["'\"'", "'('", r"'\''", "x'", "'a"] {
        assert_eq!(
            go(&format!("|{one} (b)"), forward_sexp, 1),
            format!("{one}| (b)")
        );
        assert_eq!(
            go(&format!("(b) {one}|"), forward_sexp, -1),
            format!("(b) |{one}")
        );
    }
    assert_eq!(
        go("| (* a) (* \"*)\" *) end *) b c", forward_sexp, 1),
        " (* a) (* \"*)\" *) end *) b| c"
    );
}

/// A `|` is in the text, so none marks point.
#[test]
fn a_quoted_string_is_one_expression() {
    let string = "{x|a) \" |}|x}";
    let text = format!("{string} (b) {string}");
    let display = display(&text);
    let syntax = Syntax::new(&display, None, Table::Ocaml);
    let mut budget = WalkBudget::new();
    let (first, last) = (string.len(), text.len() - string.len());
    assert_eq!(sexp_end(&syntax, 0, 1, &mut budget), Ok(first));
    assert_eq!(sexp_end(&syntax, text.len(), -1, &mut budget), Ok(last));
    assert_eq!(sexp_end(&syntax, first, 2, &mut budget), Ok(text.len()));
}

/// A piece of arbitrary text, with OCaml's words, comments and quoted strings among it.
fn piece() -> impl Strategy<Value = &'static str> {
    prop::sample::select(vec![
        "begin", "end", "do", "done", "struct", "a", "日", " ", "\n", "(", ")", "[", "}", "\"",
        "'", "(*", "*)", "{|", "|}", "{a|", "|a}", "{%a.b ", "\\", "_", ".", "~", "\u{301}",
        "\u{200d}", "\r\n",
    ])
}

proptest! {
    #[test]
    fn any_text_scans_to_a_clusters_start_and_never_panics(
        pieces in prop::collection::vec(piece(), 0..40),
        at in any::<prop::sample::Index>(),
        n in -3isize..=3,
    ) {
        let text = pieces.concat();
        let display = display(&text);
        let starts: Vec<usize> = (0..=text.len())
            .filter(|&offset| display.cluster_at(offset).0 == offset)
            .collect();
        let from = starts[at.index(starts.len())];
        let syntax = Syntax::new(&display, None, Table::Ocaml);
        let motions: [Motion; 4] = [forward_sexp, forward_list, up_list, down_list];
        for motion in motions {
            let mut selection = Selection::at(from);
            if motion(&syntax, &mut selection, n, &mut WalkBudget::new()).is_ok() {
                prop_assert!(starts.contains(&selection.cursor), "to {}", selection.cursor);
            } else {
                prop_assert_eq!(selection.cursor, from);
            }
        }
    }

    /// Words as brackets, one in another: over a group and back, from outside and from in it.
    #[test]
    fn a_group_of_words_is_passed_both_ways(openers in prop::collection::vec(0usize..6, 1..8)) {
        let mut text = String::from("x");
        for &opener in openers.iter().rev() {
            let (open, close) = [
                ("begin", "end"), ("struct", "end"), ("sig", "end"), ("object", "end"),
                ("do", "done"), ("(", ")"),
            ][opener];
            text = format!("{open} {text} {close}");
        }
        let display = display(&text);
        let syntax = Syntax::new(&display, None, Table::Ocaml);
        let mut budget = WalkBudget::new();
        prop_assert_eq!(sexp_end(&syntax, 0, 1, &mut budget), Ok(text.len()));
        prop_assert_eq!(sexp_end(&syntax, text.len(), -1, &mut budget), Ok(0));
        let depth = isize::try_from(openers.len()).unwrap();
        let mut selection = Selection::at(text.find('x').unwrap());
        prop_assert_eq!(up_list(&syntax, &mut selection, depth, &mut budget), Ok(()));
        prop_assert_eq!(selection.cursor, text.len());
    }
}
