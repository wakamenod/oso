//! Reading YAML's structure (ADR 0392, step 4): the width under its keys, what only looks like keys,
//! and the columns of the lines around a line.
//!
//! Must not depend on: `buffer` or `editor`.

use super::{enclosing, from_text};
use crate::indent::{Budget, COMMAND_READ, LINE_LOOKBACK, Settings, Style};
use crate::rope::Rope;

fn spaces(size: u32) -> Settings {
    Settings::new(size, Style::Spaces, 8).unwrap()
}

/// What `text` is read as where YAML's two columns are taken otherwise.
fn read(text: &str) -> Option<usize> {
    from_text(&Rope::from(text), spaces(2)).map(Settings::indent_size)
}

/// A compose file whose levels are four deep and whose lists stand four in.
const COMPOSE: &str = "\
services:
    - name: web
      ports:
          - 80
      restart: always
    - name: db
volumes:
    data:
        driver: local
";

#[test]
fn the_width_is_how_far_the_lines_under_a_key_stand_in() {
    assert_eq!(read(COMPOSE), Some(4));
    assert_eq!(read("a:\n   b:\n      c: 1\n"), Some(3));
    // Two columns is what it is taken to have anyway, and a flat file says nothing.
    for text in [
        "a:\n  b:\n    c: 1\n",
        "a: 1\nb: 2\n",
        "",
        "# a:\n#     b\n",
    ] {
        assert_eq!(read(text), None, "{text:?}");
    }
    // A file of two columns where four are taken otherwise.
    let two = Rope::from("a:\n  b:\n    c: 1\n");
    assert_eq!(from_text(&two, spaces(4)), Some(spaces(2)));
}

#[test]
fn list_items_say_it_only_where_no_mapping_does() {
    // At the key's own column, two in, and four in, under keys whose mappings stand four in.
    for item in ["    - x", "      - x", "        - x"] {
        let text = format!("a:\n    b:\n{item}\n    c:\n{item}\n    d:\n        e: 1\n");
        assert_eq!(read(&text), Some(4), "{item:?}");
    }
    assert_eq!(read("a:\n    - x\nb:\n    - y\n"), Some(4));
    assert_eq!(read("a:\n- x\nb:\n- y\n"), None);
    // The key of an item counts from past its marker.
    assert_eq!(read("- a:\n      b: 1\n- a:\n      b: 1\n"), Some(4));
}

#[test]
fn what_only_looks_like_keys_does_not_count() {
    // The text of a block scalar, as a script of a CI file, its blank lines among it.
    let scalar = "run: |\n  if:\n      a:\n\n          b:\n              c\nnext:\n  k: 1\n";
    assert_eq!(read(scalar), None);
    assert_eq!(read("- >-\n  a:\n      b:\n          c\n"), None);
    // Inside open brackets, also over lines, with a comment that holds one.
    let flow =
        "a: {\n    b:\n        c, # ]\n    d: [\n        e:\n            f ]\n}\nx:\n  y: 1\n";
    assert_eq!(read(flow), None);
    // A quoted text over lines, and an apostrophe that opens none.
    assert_eq!(
        read("a: \"b\n    c:\n        d:\n            e\"\nx:\n  y: 1\n"),
        None
    );
    assert_eq!(read("a: don't\nb:\n    c: 1\n"), Some(4));
    // A template's braces and brackets in a plain text open no collection.
    assert_eq!(read("a: ${{ b }} c[1\nd:\n    e: 1\n"), Some(4));
    // Comments between a key and its block, and a document that ends before one.
    assert_eq!(read("a:\n  # note\n\n    b: 1\n"), Some(4));
    assert_eq!(read("a:\n---\n    b: 1\n"), None);
}

#[test]
fn of_mixed_widths_the_commoner_counts_if_it_fits_clearly_better() {
    let (two, four) = ("a:\n  b: 1\n", "a:\n    b: 1\n");
    assert_eq!(read(&format!("{two}{two}{two}{four}")), None);
    assert_eq!(read(&format!("{two}{four}{four}")), Some(4));
    // At two thirds it does not.
    assert_eq!(read(&format!("{two}{two}{four}{four}{four}")), None);
}

#[test]
fn documents_count_together_and_only_the_head_is_read() {
    let documents = format!("{COMPOSE}---\n{COMPOSE}...\n---\nx:\n    y: 1\n");
    assert_eq!(read(&documents), Some(4));
    let filler = "k: v\n".repeat(20_000);
    assert_eq!(read(&format!("{filler}{COMPOSE}")), None);
    assert_eq!(read(&format!("{COMPOSE}{filler}")), Some(4));
    // One line longer than the head.
    assert_eq!(
        read(&format!("a: {}\n{COMPOSE}", "x".repeat(200_000))),
        None
    );
    assert_eq!(read(&COMPOSE.replace('\n', "\r\n")), Some(4));
}

/// The columns of the lines each of `rows` of `text` stands in, each once, the deepest first.
fn around(text: &str, rows: &[usize]) -> Vec<Vec<usize>> {
    let rope = Rope::from(text);
    let mut found = enclosing(&rope, rows, &mut Budget::new());
    for columns in &mut found {
        columns.sort_unstable_by(|a, b| b.cmp(a));
        columns.dedup();
    }
    found
}

#[test]
fn a_line_stands_in_the_lines_that_start_further_out() {
    assert_eq!(
        around(COMPOSE, &[0, 1, 2, 3, 4, 6, 8]),
        [
            vec![],
            vec![0],
            vec![6, 4, 0],
            // `ports:` is no outer line of itself, but of the line after it.
            vec![6, 4, 0],
            vec![12, 10, 6, 4, 0],
            vec![6, 4, 0],
            vec![4, 0],
        ]
    );
    // A scalar's text and a comment are none of them.
    let scalar = "a:\n    run: |\n        if:\n          b\n  # c\n    x";
    assert_eq!(around(scalar, &[5]), [vec![4, 0]]);
}

#[test]
fn far_down_the_columns_are_read_from_the_nearest_outermost_line_or_not_at_all() {
    let filler = format!("x:\n{}", "  - y\n".repeat(30_000));
    let rope = Rope::from(format!("{filler}{COMPOSE}").as_str());
    let first = rope.offset_to_point(filler.len()).row;
    let found = enclosing(&rope, &[first + 4], &mut Budget::new());
    assert!(found[0].contains(&6));
    // No outermost line within the reach: none, and quickly.
    let deep = Rope::from(format!("a:\n{}", "  b:\n".repeat(2 * LINE_LOOKBACK / 5)).as_str());
    let last = deep.line_count() - 1;
    assert_eq!(enclosing(&deep, &[last], &mut Budget::new()), [vec![]]);
    // Rows further apart than a command may read.
    let wide = Rope::from("a:\n  b: 1\n".repeat(COMMAND_READ / 5).as_str());
    let rows = [1, wide.line_count() - 1];
    assert_eq!(
        enclosing(&wide, &rows, &mut Budget::new()),
        [Vec::new(), Vec::new()]
    );
    assert!(enclosing(&wide, &[], &mut Budget::new()).is_empty());
}
