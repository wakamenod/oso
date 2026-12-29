//! Tests of Org's src blocks highlighted with their grammars (ADR 0228, step 4): each language
//! word, the words that stay plain, the cap, edits in and around a block against a fresh
//! document, the table's blocks against `oso_core::org::Outline`'s, and crafted bodies at the cap
//! in every grammar within ADR 0111's limits.
//!
//! Must not depend on: the worker; these call a document directly.

use std::ops::Range;

use oso_core::org::{MAX_SRC_BYTES, Outline};
use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{self, Comment, Constant, Keyword, OrgMeta, Strong, Type};
use oso_core::syntax::Splice;
use proptest::prelude::*;

use super::super::highlight_tests::{highlighted, runs};
use super::super::tests::{LONG, cases};
use super::super::{Document, Highlighted, wall};
use super::Table;
use super::src_block::block_language;
use crate::language::Language;
use crate::queries::Queries;

/// A src block of `word` holding `body`, which ends with a line break.
fn block(word: &str, body: &str) -> String {
    format!("#+begin_src {word}\n{body}#+end_src\n")
}

/// Whether `text`'s Org has `part` as `highlight`, as a whole run.
fn has(text: &str, part: &str, highlight: Highlight) -> bool {
    runs(&highlighted(Language::Org, text))
        .iter()
        .any(|(run, found)| run == part && *found == highlight)
}

/// Whether the first `part` of `text`'s Org is plain throughout.
fn plain(text: &str, part: &str) -> bool {
    let document = highlighted(Language::Org, text);
    let at = text.find(part).expect("a part of the text");
    document
        .highlights()
        .runs(at..at + part.len())
        .all(|(_, highlight)| highlight.is_none())
}

/// Each word Org names a language oso parses by, with a body and a run of it its grammar
/// paints.
const WORDS: [(&str, &str, &str, Highlight); 38] = [
    ("emacs-lisp", "(defun f () nil)\n", "defun", Keyword),
    ("elisp", "(defun f () nil)\n", "defun", Keyword),
    ("sh", "echo a # c\n", "# c", Comment),
    ("shell", "echo a # c\n", "# c", Comment),
    ("bash", "echo a # c\n", "# c", Comment),
    ("zsh", "echo a # c\n", "# c", Comment),
    ("toml", "a = 1 # c\n", "# c", Comment),
    ("json", "{\"a\": true}\n", "true", Highlight::Constant),
    ("lua", "local x = 1 -- c\n", "-- c", Comment),
    ("dart", "var a = 1; // c\n", "// c", Comment),
    ("swift", "let a = 1 // c\n", "// c", Comment),
    ("python", "a = 1  # c\n", "# c", Comment),
    ("py", "a = 1  # c\n", "# c", Comment),
    ("python3", "a = 1  # c\n", "# c", Comment),
    ("dockerfile", "FROM a\n", "FROM", Keyword),
    ("docker", "FROM a\n", "FROM", Keyword),
    ("containerfile", "FROM a\n", "FROM", Keyword),
    ("make", "a:\n\tb\n", "a", Highlight::Function),
    ("makefile", "a:\n\tb\n", "a", Highlight::Function),
    ("just", "a:\n  b\n", "a", Highlight::Function),
    ("justfile", "a:\n  b\n", "a", Highlight::Function),
    ("java", "int a = 1; // c\n", "// c", Comment),
    ("kotlin", "val a = 1 // c\n", "// c", Comment),
    ("haskell", "a = 1 -- c\n", "-- c", Comment),
    ("hs", "a = 1 -- c\n", "-- c", Comment),
    ("js", "let a = 1; // c\n", "// c", Comment),
    ("javascript", "let a = 1; // c\n", "// c", Comment),
    ("ts", "type E = number;\n", "E", Type),
    ("typescript", "type E = number;\n", "E", Type),
    ("tsx", "let g: boolean;\n", "boolean", Type),
    ("yaml", "k: v # c\n", "# c", Comment),
    ("html", "<p>x</p> <!-- c -->\n", "<!-- c -->", Comment),
    ("css", "a { color: red; } /* c */\n", "/* c */", Comment),
    ("c", "int x; // c\n", "// c", Comment),
    ("c++", "int x; // c\n", "// c", Comment),
    ("cpp", "int x; // c\n", "// c", Comment),
    ("ruby", "x = 1 # c\n", "# c", Comment),
    ("rust", "let x = 1; // c\n", "// c", Comment),
];

#[test]
fn each_language_word_takes_its_grammar() {
    for (word, body, part, highlight) in WORDS {
        let text = format!("* Notes\n{}", block(word, body));
        assert!(
            has(&text, part, highlight),
            "{word}: {part:?} as {highlight:?}"
        );
        // Its delimiters are still Org's.
        assert!(
            has(&text, &format!("#+begin_src {word}"), OrgMeta),
            "{word}"
        );
        assert!(has(&text, "#+end_src", OrgMeta), "{word}");
    }
    assert!(has(&block("go", "x := 1 // c\n"), "// c", Comment));
}

#[test]
fn a_language_word_ignores_ascii_case_and_header_arguments() {
    let text = format!(
        "{}{}{}",
        block("EMACS-LISP :tangle init.el", "(defun f () nil)\n"),
        block("C++", "int x; // c\n"),
        block("Sh :results output", "echo a # c\n"),
    );
    assert!(has(&text, "defun", Keyword));
    assert!(has(&text, "// c", Comment));
    assert!(has(&text, "# c", Comment));
    // Indented, as Org's own editing indents a block in a list.
    let indented = "- item\n  #+begin_src rust\n  fn f() {} // c\n  #+end_src\n";
    assert!(has(indented, "// c", Comment));
}

#[test]
fn other_words_and_no_word_stay_plain() {
    for word in [
        "",
        "markdown",
        "pycon",
        "lisp",
        "rs",
        "golang",
        "yml",
        "javascripts",
        "csh",
        "emacs-lisp-but-far-too-long",
    ] {
        let text = block(word, "fn f() {} // c\n");
        assert!(plain(&text, "fn f() {} // c"), "{word:?}");
        assert_eq!(block_language(word), None, "{word:?}");
    }
    // Other raw blocks too.
    for kind in ["example", "export", "quote"] {
        let text = format!("#+begin_{kind} rust\nfn f() {{}} // c\n#+end_{kind}\n");
        assert!(plain(&text, "fn f() {} // c"), "{kind}");
    }
}

/// The largest block the plan was sized for: 17.6 KB of JSON, past a Markdown fence's cap.
#[test]
fn a_large_json_block_is_highlighted() {
    let entries: Vec<String> = (0..800)
        .map(|n| format!("  \"key{n:04}\": \"value\""))
        .collect();
    let body = format!("{{\n{}\n}}\n", entries.join(",\n"));
    let text = format!("* Data\n{}Text *after*.\n", block("json", &body));
    assert!((17_000..18_500).contains(&body.len()), "{}", body.len());
    assert!(body.len() > 16 << 10, "past a fence's cap");
    let document = highlighted(Language::Org, &text);
    let last = text.rfind("\"value\"").unwrap();
    assert_eq!(document.highlights().at(last), Some(Highlight::String));
    let first = text.find("\"key0000\"").unwrap();
    assert!(document.highlights().at(first).is_some());
    assert_eq!(at(&document, &text, "*after*"), Some(OrgMeta));
}

fn at(document: &Document, text: &str, part: &str) -> Option<Highlight> {
    document.highlights().at(text.find(part).unwrap())
}

#[test]
fn a_block_past_the_cap_stays_plain() {
    let line = "x = 1 # c\n";
    // The cap counts both delimiter lines, from the first's start to the second's end.
    let delimiters = "#+begin_src ruby\n".len() + "#+end_src".len();
    let lines = |bytes: usize| line.repeat(bytes / line.len());
    let under = block("ruby", &lines(MAX_SRC_BYTES - delimiters));
    assert!(under.len() - 1 <= MAX_SRC_BYTES);
    assert!(has(&under, "# c", Comment));
    let next = block("ruby", "y = 2 # d\n");
    let over = format!(
        "{}{next}",
        block("ruby", &(lines(MAX_SRC_BYTES - delimiters) + line))
    );
    assert!(plain(&over, "x = 1 # c"), "past the cap");
    assert!(has(&over, "#+begin_src ruby", OrgMeta), "its delimiters");
    assert!(has(&over, "# d", Comment), "the next block");
}

/// A literal noweb reference in a block with no `:noweb` is code like any other: the text is
/// read as the grammar reads it, and nothing is left out or added.
#[test]
fn a_literal_noweb_reference_is_left_as_code() {
    let text = block("emacs-lisp", "(setq a '<<f>>) ; c\n");
    let document = highlighted(Language::Org, &text);
    assert_eq!(document.text.to_string(), text);
    assert!(has(&text, "; c", Comment));
    assert!(has(&text, "setq", Keyword));
    // No Org markup is read inside a body.
    let reference = text.find("<<f>>").unwrap();
    assert!(
        document
            .highlights()
            .runs(reference..reference + 5)
            .all(|(_, highlight)| highlight != Some(OrgMeta)),
    );
}

/// `before` highlighted, then edited by replacing `old` bytes at `at` with `new`, and
/// highlighted again, has the highlights of a fresh document of the text after.
#[track_caller]
fn edit_matches_fresh(before: &str, at: usize, old: usize, new: &str) {
    let mut document = highlighted(Language::Org, before);
    let after = format!("{}{new}{}", &before[..at], &before[at + old..]);
    let splice = Splice {
        start: at,
        old_len: old,
        new_len: new.len(),
    };
    document.edit(&[splice], &Rope::from(after.as_str()));
    let done = document.highlight(&mut Queries::new(), &[], LONG, wall);
    assert_eq!(done, Highlighted::Done);
    let fresh = highlighted(Language::Org, &after);
    assert_eq!(all_runs(&document), all_runs(&fresh), "{after:?}");
}

type Runs = Vec<(Range<usize>, Option<Highlight>)>;

fn all_runs(document: &Document) -> Runs {
    let highlights = document.highlights();
    highlights.runs(0..highlights.len()).collect()
}

#[test]
fn typing_an_end_inside_a_block_highlights_again() {
    let text = "* T\n#+begin_src rust\nfn f() {}\n/* a\n*b* c\n*/\n#+end_src\nText.\n";
    let at = text.find("/* a").unwrap();
    // The comment's opener is left outside the block, and `*b*` is Org's again.
    edit_matches_fresh(text, at, 0, "#+end_src\n");
    let mut document = highlighted(Language::Org, text);
    let after = format!("{}#+end_src\n{}", &text[..at], &text[at..]);
    document.edit(
        &[Splice {
            start: at,
            old_len: 0,
            new_len: 10,
        }],
        &Rope::from(after.as_str()),
    );
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
    let bold = after.find("*b*").unwrap();
    assert_eq!(document.highlights().at(bold + 1), Some(Strong));
}

#[test]
fn edits_inside_and_around_a_block_highlight_it_again() {
    let text = "* T\n#+begin_src rust\nfn f() {}\nfn g() {}\nfn h() {}\n#+end_src\n\nText *a*.\n";
    let body = text.find("fn f").unwrap();
    // A block comment opened on the first line reaches to the block's end.
    edit_matches_fresh(text, body, 0, "/* ");
    // The word names another language, then none oso parses, then none at all.
    let word = text.find("rust").unwrap();
    edit_matches_fresh(text, word, 4, "toml");
    edit_matches_fresh(text, word, 4, "text");
    edit_matches_fresh(text, word - 1, 5, "");
    // The opening line goes, and the body is Org.
    edit_matches_fresh(text, word - 12, 17, "");
    // The closing line goes, and the block is not one.
    let close = text.find("#+end_src").unwrap();
    edit_matches_fresh(text, close, 10, "");
    // A heading inside ends it, as Org reads one.
    edit_matches_fresh(text, body, 0, "* H\n");
    // A new block opens above.
    edit_matches_fresh(text, 4, 0, "#+begin_src sh\necho\n#+end_src\n");
}

#[test]
fn a_block_grown_past_the_cap_is_plain_again() {
    let text = "#+begin_src rust\nfn f() {}\n#+end_src\n";
    let inside = text.find('}').unwrap() + 1;
    let grown = format!("\n{}", "fn g() {}\n".repeat(MAX_SRC_BYTES / 10));
    edit_matches_fresh(text, inside, 0, &grown);
}

/// Pieces of Org with src blocks, for the property tests.
const PIECES: [&str; 14] = [
    "* ",
    "\n",
    "\r\n",
    "#+begin_src ",
    "#+BEGIN_SRC rust\n",
    "#+begin_src emacs-lisp :tangle x\n",
    "#+begin_src\n",
    "#+end_src\n",
    "  #+end_src\n",
    "#+begin_example\n",
    "#+end_example\n",
    "sh",
    "(f /* \"x\" ",
    "日本",
];

fn org_text() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::sample::select(PIECES.to_vec()), 0..40)
        .prop_map(|pieces| pieces.concat())
}

proptest! {
    #![proptest_config(cases(64))]

    /// The table's blocks are `Outline`'s, those in a language oso parses.
    #[test]
    fn the_tables_blocks_are_the_outlines(text in org_text()) {
        let rope = Rope::from(text.as_str());
        let (table, _) = Table::read(&rope);
        let outline: Vec<_> = Outline::new(&rope)
            .src_blocks
            .into_iter()
            .filter_map(|src| {
                let word = &text[src.language?];
                Some((src.range, src.body, block_language(word)?))
            })
            .collect();
        let found: Vec<_> = table
            .src()
            .iter()
            .map(|src| (src.block.clone(), src.body.clone(), src.language))
            .collect();
        prop_assert_eq!(found, outline);
    }

    /// Any piece inserted anywhere in a text of blocks highlights as a fresh document does.
    #[test]
    fn an_edit_highlights_as_a_fresh_document(
        text in org_text(),
        piece in prop::sample::select(PIECES.to_vec()),
        at in any::<prop::sample::Index>(),
    ) {
        let bounds: Vec<usize> = (0..=text.len()).filter(|&n| text.is_char_boundary(n)).collect();
        let at = bounds[at.index(bounds.len())];
        let mut document = highlighted(Language::Org, &text);
        let after = format!("{}{piece}{}", &text[..at], &text[at..]);
        let splice = Splice { start: at, old_len: 0, new_len: piece.len() };
        document.edit(&[splice], &Rope::from(after.as_str()));
        prop_assert_eq!(
            document.highlight(&mut Queries::new(), &[], LONG, wall),
            Highlighted::Done
        );
        let fresh = highlighted(Language::Org, &after);
        prop_assert_eq!(all_runs(&document), all_runs(&fresh));
    }
}

/// A block in a CRLF file, blocks on consecutive lines and one at the text's end with no line
/// break after it are each highlighted, with the bodies `Outline` gives them.
#[test]
fn crlf_touching_and_last_blocks_are_highlighted() {
    let crlf = "#+begin_src ruby\r\nx = 1 # c\r\n#+end_src\r\n";
    let touching = format!(
        "{}{}",
        block("ruby", "x = 1 # c\n"),
        block("sh", "echo # d\n")
    );
    let last = "#+begin_src ruby\nx = 1 # c\n#+end_src";
    for text in [crlf, &touching, last] {
        // Ruby's comment takes a `\r` in, as in a `.rb` file: a part away from the break.
        assert!(has(text, "1", Constant), "{text:?}");
        let rope = Rope::from(text);
        let (table, _) = Table::read(&rope);
        let outline = Outline::new(&rope);
        let bodies: Vec<_> = table.src().iter().map(|src| src.body.clone()).collect();
        let expected: Vec<_> = outline
            .src_blocks
            .iter()
            .map(|src| src.body.clone())
            .collect();
        assert_eq!(bodies, expected, "{text:?}");
    }
    assert!(has(&touching, "# d", Comment));
}

/// A block with no body gives its grammar nothing to parse: given no ranges, a parser would
/// read the whole text.
#[test]
fn an_empty_block_parses_nothing() {
    let text = "#+begin_src rust\n#+end_src\nfn f() {} // c\n#+begin_src rust\r\n#+end_src\n";
    let runs = runs(&highlighted(Language::Org, text));
    assert!(
        runs.iter().all(|(_, class)| matches!(class, OrgMeta)),
        "{runs:?}"
    );
}

/// A piece holds one block, or the blocks within its own bytes: one it starts inside is the
/// piece alone, and one that runs past its end is the next piece's.
#[test]
fn a_piece_holds_one_block_or_those_within_it() {
    let first = block("ruby", &"x = 1 # c\n".repeat(100));
    let second = block("ruby", &"y = 2 # d\n".repeat(100));
    let text = format!("{first}Text.\n{second}");
    let mut document = Document::new(Language::Org, Rope::from(text.as_str()));
    assert_eq!(document.parse(LONG, wall), super::super::Parsed::Done);
    let mut queries = Queries::new();
    assert!(queries.prepare(crate::queries::Kind::Highlights(Language::Ruby)));
    let deadline = std::time::Instant::now() + LONG;
    let second_start = first.len() + "Text.\n".len();
    // From inside the first block, into the second: the first block alone.
    let inside = first.len() - 30;
    let (painted, _) = document.highlight_piece(&mut queries, inside..second_start + 50, deadline);
    assert_eq!(painted, 0..first.len());
    // From before the second block, into it: up to its first line.
    let before = first.len();
    let (painted, _) = document.highlight_piece(&mut queries, before..second_start + 50, deadline);
    assert_eq!(painted, before..second_start);
    // From the second block's first line, past its end: the block alone.
    let (painted, _) = document.highlight_piece(&mut queries, second_start..text.len(), deadline);
    assert_eq!(painted, second_start..text.len());
}
