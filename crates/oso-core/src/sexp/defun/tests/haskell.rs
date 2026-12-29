//! Tests of motion by Haskell's defuns (ADR 0375).
//!
//! Must not depend on: `window` or `word`.

use super::*;

const MODULE: &str = "module A where\n\nimport B\n\n-- Adds.\nadd :: Int -> Int\nadd 0 = 1\n{-# INLINE add #-}\n\nadd a = b\n  where\n    b = a\n\n-- Of c.\nc = d\n";

fn at(text: &str, needle: &str) -> String {
    let at = text.find(needle).unwrap();
    format!("{}|{}", &text[..at], &text[at..])
}

#[test]
fn a_signature_and_its_equations_are_one_defun() {
    let go = |from: &str, motion, n| go(Table::Haskell, &at(MODULE, from), motion, n);
    assert_eq!(go("a\n\n--", BEGIN, 1), at(MODULE, "add ::"));
    assert_eq!(go("c = d", BEGIN, 1), at(MODULE, "add ::"));
    assert_eq!(go("module", BEGIN, -1), at(MODULE, "add ::"));
    assert_eq!(go("add 0", BEGIN, -1), at(MODULE, "c = d"));
    assert_eq!(go("module", END, 1), at(MODULE, "\n-- Of c."));
    assert_eq!(go("add a", END, 1), at(MODULE, "\n-- Of c."));
    assert_eq!(go("c = d", END, -1), at(MODULE, "\n-- Of c."));
    let marked = MODULE
        .replace("-- Adds", "[-- Adds")
        .replace("\n-- Of", "]\n-- Of");
    for from in ["-- Adds", "add ::", "add 0", "{-#", "\nadd a", "b = a"] {
        assert_eq!(bounds(Table::Haskell, &at(MODULE, from)), marked, "{from}");
    }
}

#[test]
fn an_operators_equations_are_one_defun_however_they_are_written() {
    let text = "infixr 5 +++\n(+++) :: [a] -> [a] -> [a]\n[] +++ b = b\n(a:c) +++ b = d\ne `f` g = h\nf a b = c\n";
    assert_eq!(
        bounds(Table::Haskell, &at(text, "d\n")),
        text.replace("(+++) ::", "[(+++) ::")
            .replace("e `f`", "]e `f`")
    );
    assert_eq!(
        bounds(Table::Haskell, &at(text, "h\n")),
        text.replace("e `f`", "[e `f`") + "]"
    );
}

#[test]
fn a_declaration_lasts_while_what_follows_is_indented() {
    let end = |case| go(Table::Haskell, case, END, 1);
    assert_eq!(
        end("data A\n  = |B\n\n  | C -- (\n  deriving Eq\n\ninstance D A where\n"),
        "data A\n  = B\n\n  | C -- (\n  deriving Eq\n|\ninstance D A where\n"
    );
    // A signature below its name, and lines of the C preprocessor among equations.
    assert_eq!(
        end("|f\n  :: Int\n#if A\nf = 1\n#else\nf = 2\n#endif\ng = 3\n"),
        "f\n  :: Int\n#if A\nf = 1\n#else\nf = 2\n|#endif\ng = 3\n"
    );
    // Two instances have no name, so each is its own.
    assert_eq!(
        end("|instance A B\ninstance A C\n"),
        "instance A B\n|instance A C\n"
    );
    // A bracket left open ends with the next declaration.
    assert_eq!(end("|f = (a\ng = b)\n"), "f = (a\n|g = b)\n");
    // Without a last line break.
    assert_eq!(end("|f = do\n  a"), "f = do\n  a|");
}

#[test]
fn text_and_splices_at_the_lines_start_are_no_defuns() {
    let text = "a = 1\n\nmakeLenses ''B\n\n{- words\nthat say nothing\nof it\n-}\n\nc = 2\n";
    assert_eq!(
        go(Table::Haskell, &at(text, "a = 1"), BEGIN, -1),
        at(text, "c = 2")
    );
    assert_eq!(
        go(Table::Haskell, &at(text, "c = 2"), BEGIN, 1),
        at(text, "a = 1")
    );
}

/// What the lines alone cannot tell, until the highlights do (ADR 0375, step 2).
#[test]
fn a_block_comments_text_may_look_like_a_declaration() {
    let text = "a = 1\n{-\nb = 2\n-}\nc = 3\n";
    assert_eq!(
        go(Table::Haskell, &at(text, "a = 1"), BEGIN, -1),
        at(text, "b = 2")
    );
    let comment = text.find("{-").unwrap();
    let highlights = highlights(text, &[(comment, "{-\nb = 2\n-}", Highlight::Comment)]);
    assert_eq!(
        go_in(
            Table::Haskell,
            &at(text, "a = 1"),
            Some(&highlights),
            BEGIN,
            -1
        ),
        at(text, "c = 3")
    );
}

/// Many equations of one name, and comments between them, are read once each way.
#[test]
fn a_long_functions_defun_is_found_within_the_budget() {
    let equations: String = (0..4000).map(|n| format!("f {n} = {n}\n-- c\n")).collect();
    let text = format!("a = 1\n{equations}");
    assert_eq!(
        go(Table::Haskell, &format!("{text}|"), BEGIN, 1),
        at(&text, "f 0")
    );
}
