//! Tests of the first screen's colour from a small parse (ADR 0278): it colours the shown text
//! of a large text before the whole parse ends, never otherwise than the whole parse does in
//! the cases it is built for, gives up where it may be wrong, keeps to its tries, and leaves
//! the highlights as a document that never tried it has once the whole parse lands.
//!
//! Must not depend on: the worker; these call a document directly.

use std::ops::Range;
use std::time::{Duration, Instant};

use oso_core::rope::Rope;
use oso_core::syntax::{Highlight, Splice};
use proptest::prelude::*;

use super::first_screen::{MOST_TRIES, dropped, open_fence};
use super::highlight_tests::highlighted;
use super::tests::{LONG, cases};
use super::{Document, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

/// Rust with comments, strings, attributes and blank lines between items.
const RUST: &str = r#"/// A point on the grid.
#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub row: usize,
    pub column: usize,
}

impl Point {
    /// The point below.
    pub fn below(self, rows: usize) -> Option<Self> {
        let row = self.row.checked_add(rows)?;
        // Kept on the grid.
        Some(Self { row, ..self })
    }
}

fn describe(point: Point) -> String {
    format!("{}:{}\n", point.row, point.column)
}

"#;

/// Markdown with headings, inline markup, a list and a fence of Rust.
const MARKDOWN: &str = "# A heading\n\nSome *text*, **strong**, `code` and [a link](https://example.com).\n\n- an item\n- another\n\n```rust\nfn main() {\n    let x = 1;\n}\n```\n\n## Another heading\n\nMore text.\n\n";

/// `unit` repeated to at least `bytes`.
fn repeated(unit: &str, bytes: usize) -> String {
    unit.repeat(bytes / unit.len() + 1)
}

/// A JSON object of `bytes` or so, shaped as a grammar's file: a few keys, then one large
/// object of small ones.
fn json(bytes: usize) -> String {
    let item = |n: usize| {
        format!(
            "    \"rule{n}\": {{\"type\": \"SEQ\", \"count\": 12, \"ok\": true, \"members\": [\"a\", null]}}"
        )
    };
    let count = bytes / item(0).len() + 1;
    let items: Vec<String> = (0..count).map(item).collect();
    let items = items.join(",\n");
    format!("{{\n  \"name\": \"x\",\n  \"rules\": {{\n{items}\n  }},\n  \"total\": 3\n}}\n")
}

/// The lines a window of 40 rows shows from the start of the line that holds `at`.
fn screen(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    let end = text[start..]
        .match_indices('\n')
        .nth(39)
        .map_or(text.len(), |(found, _)| start + found + 1);
    start..end
}

/// Queries with `language`'s compiled, as a document's first slice compiles them.
fn queries(language: Language) -> Queries {
    let mut queries = Queries::new();
    let mut small = Document::new(language, Rope::from("x\n"));
    assert_eq!(
        small.highlight(&mut queries, &[], LONG, wall),
        Highlighted::Done
    );
    queries
}

/// A document of `text` whose whole parse is stopped part way, with no time limit on the small
/// parse.
fn stopped(language: Language, text: &str) -> Document {
    let mut document = Document::new(language, Rope::from(text));
    document.first_screen.budget = LONG;
    while document.running.is_none() {
        assert_eq!(
            document.parse(Duration::from_micros(100), wall),
            Parsed::Paused,
            "the whole parse ended in its first slice: the text is too small"
        );
    }
    document
}

/// The runs of `document` over `range` that have a highlight.
fn coloured(document: &Document, range: Range<usize>) -> Vec<(Range<usize>, Highlight)> {
    document
        .highlights()
        .runs(range)
        .filter_map(|(range, highlight)| Some((range, highlight?)))
        .collect()
}

/// Bytes of `early` that `late` colours otherwise, or leaves plain.
fn wrong(early: &[(Range<usize>, Highlight)], late: &Document) -> usize {
    early
        .iter()
        .map(|(range, highlight)| {
            late.highlights()
                .runs(range.clone())
                .filter(|(_, late)| *late != Some(*highlight))
                .map(|(part, _)| part.len())
                .sum::<usize>()
        })
        .sum()
}

/// Paints the screen `shown` of `text` from a small parse while the whole parse is stopped, and
/// returns what it coloured; then highlights the rest, and checks that the highlights are a
/// fresh document's and that nothing coloured early was coloured otherwise.
fn first_screen(
    language: Language,
    text: &str,
    shown: Range<usize>,
) -> Vec<(Range<usize>, Highlight)> {
    let mut queries = queries(language);
    let mut document = stopped(language, text);
    let first = [shown.clone()];
    assert!(document.first_screen_due(&first));
    document.paint_first_screen(&mut queries, &first, Instant::now() + LONG, wall);
    let early = coloured(&document, shown.clone());
    assert!(early.is_empty() || document.shows_first_screen());
    assert!(!document.first_screen_due(&first), "tried twice");
    while document.highlight(&mut queries, &first, LONG, wall) == Highlighted::Paused {}
    assert!(!document.shows_first_screen());
    let fresh = highlighted(language, text);
    let all = 0..text.len();
    assert!(
        document
            .highlights()
            .runs(all.clone())
            .eq(fresh.highlights().runs(all)),
        "the whole parse did not paint over the first screen"
    );
    assert_eq!(wrong(&early, &fresh), 0, "coloured otherwise: {early:?}");
    early
}

#[test]
fn a_large_rust_text_is_coloured_at_its_top_and_in_its_middle() {
    let text = repeated(RUST, 256 << 10);
    for at in [0, text.len() / 2] {
        let shown = screen(&text, at);
        let early = first_screen(Language::Rust, &text, shown);
        assert!(
            early.iter().any(|(_, h)| *h == Highlight::Keyword),
            "{early:?}"
        );
    }
}

#[test]
fn a_large_markdown_text_is_coloured_at_its_top_and_in_its_middle() {
    let text = repeated(MARKDOWN, 256 << 10);
    for at in [0, text.len() / 2] {
        let early = first_screen(Language::Markdown, &text, screen(&text, at));
        assert!(
            early.iter().any(|(_, h)| *h == Highlight::Heading),
            "{early:?}"
        );
    }
}

#[test]
fn a_json_object_cut_at_the_range_is_coloured_at_its_top() {
    // The range ends inside the object, which the parser wraps in an error: it is the cut's.
    let text = json(256 << 10);
    let early = first_screen(Language::Json, &text, screen(&text, 0));
    assert!(
        early.iter().any(|(_, h)| *h == Highlight::String),
        "{early:?}"
    );
    // In the middle no line starts a block: whatever it colours is right.
    first_screen(Language::Json, &text, screen(&text, text.len() / 2));
}

#[test]
fn a_screen_inside_fenced_code_opened_above_is_coloured_as_code() {
    // Fenced code of 12 KiB, under the fence's cap, whose lines look like blocks' starts.
    let code = repeated(RUST, 12 << 10);
    let text = format!(
        "{}```rust\n{code}```\n\n{}",
        repeated(MARKDOWN, 64 << 10),
        repeated(MARKDOWN, 256 << 10)
    );
    let at = text.find("```rust\n/// A point").unwrap() + (8 << 10);
    let early = first_screen(Language::Markdown, &text, screen(&text, at));
    assert!(
        early.iter().any(|(_, h)| *h == Highlight::Keyword),
        "{early:?}"
    );
}

/// Code with an error, whose repair is weighed by its place in what is read, has the same colours from the small parse
/// as from the whole one.
#[test]
fn broken_code_in_a_fence_is_coloured_as_it_is_later() {
    let text = format!(
        "{}```ocaml\n%token let brace = \"}}\"\n```\n\n{}",
        repeated(MARKDOWN, 64 << 10),
        repeated(MARKDOWN, 256 << 10)
    );
    let at = text.find("```ocaml").unwrap();
    let early = first_screen(Language::Markdown, &text, screen(&text, at));
    let code = at..at + "```ocaml\n%token let".len();
    assert!(
        (early.iter()).any(|(range, h)| range.end == code.end && *h == Highlight::Keyword),
        "{early:?}"
    );
}

/// A piece ends before a large fence it meets, so the screen takes more than one: all of it is
/// coloured, to its last line, not only the text above the fence.
#[test]
fn a_screen_that_ends_in_a_large_fence_is_coloured_to_its_end() {
    let line = "fn f() {}\n";
    let text = format!(
        "# A heading\n\nSome *text*.\n\n```rust\n{}```\n\n{}",
        line.repeat(1000),
        repeated(MARKDOWN, 256 << 10)
    );
    let shown = screen(&text, 0);
    assert!(text[shown.clone()].ends_with(line), "it ends in the fence");
    let early = first_screen(Language::Markdown, &text, shown.clone());
    let last = shown.end - line.len();
    for (start, highlight) in [(0, Highlight::Markup), (last, Highlight::Keyword)] {
        assert!(
            early
                .iter()
                .any(|(range, h)| range.start == start && *h == highlight),
            "{highlight:?} at {start} in {early:?}"
        );
    }
}

#[test]
fn a_screen_inside_fenced_code_is_never_coloured_as_markdown() {
    // Fenced code past the fence's cap, which stays plain, of lines that would be headings;
    // a range from 16 KiB above the screen would start inside it.
    let code = repeated("# not a heading\n\nlet x = 1;\n\n", 40 << 10);
    let text = format!(
        "Text.\n\n```rust\n{code}```\n\n{}",
        repeated(MARKDOWN, 256 << 10)
    );
    for at in [20 << 10, 38 << 10] {
        let early = first_screen(Language::Markdown, &text, screen(&text, at));
        assert!(early.is_empty(), "{early:?}");
    }
}

#[test]
fn a_screen_inside_fenced_code_opened_too_far_above_stays_plain() {
    let code = repeated(RUST, 160 << 10);
    let text = format!(
        "Text.\n\n```rust\n{code}```\n\n{}",
        repeated(MARKDOWN, 64 << 10)
    );
    let early = first_screen(Language::Markdown, &text, screen(&text, 140 << 10));
    assert!(early.is_empty(), "{early:?}");
}

#[test]
fn a_screen_inside_a_block_comment_opened_above_is_never_coloured_as_code() {
    // Prose with blank lines, which look like blocks' starts, and code-like lines, in a comment
    // that opened 30 KiB above the screen.
    let prose = "This note says what the code does, and why it does it so.\n\nlet x = 1; fn f() {}\nMore words follow here.\n\n";
    let text = format!(
        "/*\n{}*/\n\n{}",
        repeated(prose, 60 << 10),
        repeated(RUST, 256 << 10)
    );
    first_screen(Language::Rust, &text, screen(&text, 30 << 10));
}

#[test]
fn a_try_that_runs_out_of_time_is_tried_again_and_tries_are_bounded() {
    let text = repeated(RUST, 256 << 10);
    let mut queries = queries(Language::Rust);
    let mut document = stopped(Language::Rust, &text);
    document.first_screen.budget = Duration::ZERO;
    let shown = [screen(&text, 0)];
    let far = Instant::now() + LONG;
    document.paint_first_screen(&mut queries, &shown, far, wall);
    assert!(!document.shows_first_screen());
    assert!(
        document.first_screen_due(&shown),
        "a late try is not tried again"
    );
    document.first_screen.budget = LONG;
    document.paint_first_screen(&mut queries, &shown, far, wall);
    assert!(document.shows_first_screen());
    // Other screens, as a window scrolls, each late: no more than the bound.
    document.first_screen.budget = Duration::ZERO;
    let screens: Vec<_> = (1..20).map(|n| screen(&text, n << 12)).collect();
    for _ in 0..4 {
        document.paint_first_screen(&mut queries, &screens, far, wall);
    }
    assert_eq!(document.first_screen.tries, MOST_TRIES);
    assert!(!document.first_screen_due(&screens));
}

#[test]
fn nothing_is_tried_once_a_tree_is_parsed_nor_for_org() {
    let text = repeated(RUST, 16 << 10);
    let shown = [screen(&text, 0)];
    let mut document = Document::new(Language::Rust, Rope::from(text.as_str()));
    assert_eq!(document.parse(LONG, wall), Parsed::Done);
    assert!(!document.first_screen_due(&shown));
    let org = repeated("* A heading\nSome text.\n\n", 256 << 10);
    let document = Document::new(Language::Org, Rope::from(org.as_str()));
    assert!(!document.first_screen_due(&[screen(&org, 0)]));
}

#[test]
fn an_edit_after_the_first_screen_is_followed_and_painted_over() {
    let text = repeated(RUST, 256 << 10);
    let mut queries = queries(Language::Rust);
    let mut document = stopped(Language::Rust, &text);
    let shown = [screen(&text, 0)];
    document.paint_first_screen(&mut queries, &shown, Instant::now() + LONG, wall);
    assert!(document.shows_first_screen());
    let mut after = Rope::from(text.as_str());
    after.insert(30, "\"open");
    let splice = Splice {
        start: 30,
        old_len: 0,
        new_len: 5,
    };
    document.edit(&[splice], &after);
    assert_eq!(document.highlights().len(), after.len());
    while document.highlight(&mut queries, &shown, LONG, wall) == Highlighted::Paused {}
    let fresh = highlighted(Language::Rust, &after.to_string());
    let all = 0..after.len();
    assert!(
        document
            .highlights()
            .runs(all.clone())
            .eq(fresh.highlights().runs(all))
    );
}

/// An empty node colours nothing, and asking for its parent costs stack and time in a deep tree.
#[test]
fn an_empty_node_is_dropped_though_its_parent_is_whole() {
    let mut parser = tree_sitter::Parser::new();
    let bash = Language::Bash.grammar().unwrap();
    parser.set_language(&bash).unwrap();
    let tree = parser.parse("cat <<A\nA\n", None).unwrap();
    assert!(!tree.root_node().has_error());
    let mut cursor = tree.walk();
    let (mut empty, mut others) = (0, 0);
    loop {
        let node = cursor.node();
        assert_eq!(dropped(node), node.byte_range().is_empty(), "{node:?}");
        if node.byte_range().is_empty() {
            empty += 1;
        } else {
            others += 1;
        }
        if cursor.goto_first_child() {
            continue;
        }
        while !cursor.goto_next_sibling() {
            if !cursor.goto_parent() {
                assert!(empty > 0 && others > 0, "{empty} empty, {others} others");
                return;
            }
        }
    }
}

#[test]
fn an_open_fence_is_found_by_its_marks() {
    let open = |text: &str| open_fence(&Rope::from(text), text.len());
    assert_eq!(open("Text.\n\n```rust\nfn f() {}\n"), Some(7));
    assert_eq!(open("```rust\nfn f() {}\n```\n\nText.\n"), None);
    // A longer close closes it; a shorter one, other marks or words after do not.
    assert_eq!(open("````\na\n`````\n"), None);
    assert_eq!(open("````\na\n```\n"), Some(0));
    assert_eq!(open("~~~\na\n```\n"), Some(0));
    assert_eq!(open("```\na\n``` b\n"), Some(0));
    // Up to three spaces before a fence; four make indented code.
    assert_eq!(open("   ~~~\na\n"), Some(0));
    assert_eq!(open("    ```\na\n"), None);
    // A backtick in a backtick fence's info string makes it no fence.
    assert_eq!(open("``` a`b\nc\n"), None);
    assert_eq!(open("~~~ a`b\nc\n"), Some(0));
}

/// Pieces of Rust and Markdown that a random text is made of: no string or comment runs over
/// lines, nor a Rust block whose lines have no indent, which a range could start inside of and
/// parse cleanly as something else (ADR 0278). A stray `}` is kept: its error is in both trees.
fn pieces(language: Language) -> &'static [&'static str] {
    match language {
        Language::Rust => &[
            "fn f(a: u32) -> u32 {\n    a + 1\n}\n",
            "\n",
            "struct S {\n    x: i32,\n}\n",
            "// a comment\n",
            "let s = \"text\";\n",
            "impl S {\n    fn g(&self) {}\n}\n",
            "}\n",
            "#[derive(Debug)]\n",
            "    x.y(z);\n",
        ],
        _ => &[
            "# Heading\n",
            "\n",
            "Some *text* and `code`.\n",
            "- item\n",
            "```rust\nfn f() {}\n",
            "```\n",
            "> quoted **strong**\n",
            "    indented\n",
            "[a](b) text\n",
        ],
    }
}

proptest! {
    #![proptest_config(cases(16))]

    /// Whatever the text and the screen, the whole parse leaves the highlights a fresh
    /// document's, and what was coloured early, in texts with no string, comment or unindented
    /// block over lines, is coloured so at the end.
    #[test]
    fn the_first_screen_is_never_coloured_otherwise_and_always_painted_over(
        markdown in any::<bool>(),
        chosen in prop::collection::vec(0usize..9, 2000..4000),
        at in 0.0f64..1.0,
    ) {
        let language = if markdown { Language::Markdown } else { Language::Rust };
        let pieces = pieces(language);
        let unit: String = chosen.iter().map(|&i| pieces[i]).collect();
        let text = repeated(&unit, 160 << 10);
        let at = (text.len() as f64 * at) as usize;
        first_screen(language, &text, screen(&text, at));
    }
}
