//! Tests of Haskell's rules (ADR 0375): where a new line goes, that no line with text ever moves, the
//! places `TAB` and `DEL` go through, strings, comments, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use super::haskell::Haskell;
use super::pass::{Lexer, MAX_COLUMN, fallback};
use super::tests::misindented;
use super::{Answer, Budget, Line, Settings, Style, haskell, haskell_places};
use crate::rope::Rope;

fn two() -> Settings {
    Settings::new(2, Style::Spaces, 8).unwrap()
}

/// The answer for a new line where `|` is in `marked`; `¦` there is a `|` of the text.
fn new_line(marked: &str) -> Answer {
    let at = marked.find('|').unwrap();
    let text = marked.replacen('|', "", 1).replace('¦', "|");
    let rope = Rope::from(text.as_str());
    haskell(&rope, two(), &[Line::New(at)], &mut Budget::new())[0]
}

#[track_caller]
fn goes_to(cases: &[(&str, usize)]) {
    for (text, column) in cases {
        assert_eq!(new_line(text), Answer::Column(*column), "{text}");
    }
}

/// The stops and the levels of the last line of `text`.
fn places(text: &str) -> Option<(Vec<usize>, Vec<usize>)> {
    let rope = Rope::from(text);
    let row = rope.line_count() - 1;
    let found = haskell_places(&rope, two(), &[row], &mut Budget::new());
    let found = found.into_iter().next().unwrap()?;
    Some((found.stops, found.levels))
}

fn stops(text: &str) -> Vec<usize> {
    places(text).unwrap().0
}

#[test]
fn a_new_line_is_another_item() {
    goes_to(&[
        ("|", 0),
        ("import A|", 0),
        ("f :: Int|", 0),
        ("f a = b|", 0),
        ("f a\n  ¦ a > 1 = b|", 0),
        ("main = do\n  a|", 2),
        ("main = do\n  a\n\n|", 2),
        ("main = do a|", 10),
        ("main = do\n  let a = 1|", 6),
        ("f = case a of\n  B -> c|", 2),
        ("class A b where\n  c :: b|", 2),
        ("f = a\n  where\n    a = 1|", 4),
        ("f = a\n  where a = 1|", 8),
        // A line further out ends a block, and one further in goes on with an item.
        ("f = do\n  a\n  where\n    b = c\n      d|", 4),
        ("main = do\n  when a $ do\n    b\n  c|", 2),
        ("f = let a = 1\n    in a|", 0),
        ("f = do\n  let a = 1\n  b|", 2),
        ("f = [do a, b]|", 0),
        ("f = do { a; b }|", 0),
    ]);
}

#[test]
fn a_new_line_goes_in_after_what_goes_on() {
    goes_to(&[
        ("main = do|", 2),
        ("main = do -- why|", 2),
        ("f a =|", 2),
        ("f = \\a ->|", 2),
        ("f = \\case|", 2),
        ("f = case a of|", 2),
        ("f = g\n  where|", 4),
        ("class A b where|", 2),
        ("f = do\n  a <-|", 4),
        ("f = do\n  if a then|", 4),
        ("f = do\n  if a\n    then b\n    else|", 6),
        // Past the column of the block's items, or it would end the block.
        ("f = do\n  let a = do|", 8),
        ("f = foldr (\\a b -> do|", 2),
        ("f = a <>|", 2),
        ("f = a <>\n  b <>|", 2),
        // The file's items are at the margin.
        ("module A where|", 0),
        ("module A\n  ( b\n  ) where|", 0),
        // A `case` alone opens nothing, nor a name with a word in it.
        ("f = case|", 0),
        ("f = todo|", 0),
        ("f = do'|", 0),
        ("f = a.of|", 0),
    ]);
}

#[test]
fn a_new_line_in_a_bracket_goes_under_what_comes_first() {
    goes_to(&[
        ("f = [|", 2),
        ("f = [ a|", 6),
        ("f = [ a|, b", 4),
        ("f = [ a|]", 4),
        ("f = [|]", 0),
        ("f = g (a +|", 7),
        ("f = '(' : a|", 0),
        ("f = '\\'' : \"(\"|", 0),
        ("f = '[]|", 0),
        // Under the line before.
        ("module A (\n    b,|", 4),
        ("module A (\n    -- c\n    b,\n    d,|", 4),
        ("f = [ a\n    , b|", 4),
        ("f = [ a\n    , b|]", 4),
        ("f = [ do a\n    , b|", 4),
    ]);
}

#[test]
fn text_pushed_down_goes_on_with_its_item() {
    goes_to(&[
        ("f = a| b", 2),
        ("f = a\n  b| c", 2),
        ("f = do\n  a| b", 4),
        ("f = a| where b = c", 2),
        ("f = do\n  a| where b = c", 2),
        ("data A = B| ¦ C", 2),
        ("f = a| -- why", 0),
    ]);
}

#[test]
fn comments_and_strings() {
    goes_to(&[
        ("-- a|", 0),
        ("f = do\n  -- a|", 2),
        ("f =\n    -- a|", 4),
        ("{- a|", 0),
        ("{- a\n   b|", 3),
        ("{- a {- b -}\n  c|", 2),
        ("{-# LANGUAGE A #-}|", 0),
        ("f = a {- do -}|", 0),
        ("f = a --> do|", 2),
        ("f = \"do|", 0),
        ("#if A\nf = do\n#endif|", 2),
    ]);
    assert_eq!(new_line("f = \"a\\|"), Answer::Keep);
    assert_eq!(new_line("f = \"\"\"\n  do|"), Answer::Keep);
    assert_eq!(new_line("f = \"\"\"\n  do\n  \"\"\"|"), Answer::Column(0));
    assert_eq!(new_line("f = \"a\\\n  \\b\"|"), Answer::Column(0));
}

/// Nothing that has text moves, wherever it is: not even a closer, a clause or a comment.
#[test]
fn no_line_with_text_moves() {
    let text = "module A where\nimport B\nf = do\n      a\n      where\n b = [ c\n , d\n ]\n   -- e\n{- g\n h -}\n";
    assert!(misindented(haskell, text).is_empty());
}

#[test]
fn tab_goes_through_the_places_a_line_could_take() {
    assert_eq!(stops("f = a\nb"), [4, 2, 0]);
    assert_eq!(stops("main = do\n  a\nb"), [4, 2, 0]);
    assert_eq!(stops("main = do\n  a <- b\nc"), [7, 4, 2, 0]);
    assert_eq!(stops("f = do\n  let a = 1\nb"), [10, 8, 6, 2, 0]);
    // The likeliest first.
    assert_eq!(stops("f = do\n  a\nwhere"), [2, 4, 0]);
    assert_eq!(stops("f = do\n  if a\nthen b"), [4, 2, 0]);
    assert_eq!(stops("data A\n  = B\n| C")[0], 2);
    assert_eq!(stops("data A = B\n| C"), [2, 7, 9, 0]);
    assert_eq!(stops("f = [ a\n, b")[0], 4);
    // In line with the line before that goes on.
    assert_eq!(stops("f = a\n    b\nc"), [6, 4, 2, 0]);
    assert_eq!(places("f = \"\"\"\n  a"), None);
    assert_eq!(places("{- a\n  b"), None);
}

#[test]
fn del_goes_back_through_every_level() {
    let (_, levels) = places("f = do\n  case a of\n    B -> c\n  where").unwrap();
    assert_eq!(levels, [9, 6, 4, 2, 0]);
}

/// Deeper than the rules keep, they cannot tell, until the next declaration.
#[test]
fn past_the_deepest_brackets() {
    let deep = format!("f = {}", "(".repeat(400));
    assert_eq!(places(&format!("{deep}\na")), None);
    assert!(places(&format!("{deep}\ng :: Int\na")).is_some());
    let far = format!("f = {}(a", " ".repeat(MAX_COLUMN));
    assert_eq!(new_line(&format!("{far}|")), Answer::Keep);
}

#[test]
fn a_declaration_is_an_anchor_and_prose_is_none() {
    for line in [
        "f :: a",
        "f' ::  a",
        "module A",
        "import B",
        "data A",
        "class A",
        "import  B",
    ] {
        assert!(Haskell::is_anchor(line.as_bytes()), "{line}");
    }
    for line in [
        "",
        "type of",
        "class",
        "A :: b",
        "f = a",
        "import of goods",
        ":: a",
    ] {
        assert!(!Haskell::is_anchor(line.as_bytes()), "{line}");
    }
}

#[test]
fn past_the_budget_an_opener_still_goes_in() {
    let answer = |text: &str| {
        let rope = Rope::from(text);
        let at = Line::New(rope.len());
        fallback::<Haskell>(&rope, two(), at, &mut Budget::new())
    };
    assert_eq!(answer("  a <- do"), Answer::Column(4));
    assert_eq!(answer("  a ="), Answer::Column(4));
    assert_eq!(answer("  todo"), Answer::Column(2));
}
