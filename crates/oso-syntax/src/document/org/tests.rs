//! Tests of Org highlighting (ADR 0228): each class, the markers shown dim, raw blocks left
//! plain, edits that open or close a block far from them, the table following edits, the work a
//! crafted text costs, and random edits against a fresh document.
//!
//! Must not depend on: the worker; these call a document directly.

use std::ops::Range;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Bullet, Checkbox, Code, Comment, Date, Done, Emphasis, Keyword, Link, Markup, OrgHeading,
    OrgMeta, OrgProperty, OrgTitle, PlainEmphasis, Strike, Strong, Table, Tag, Todo, Underline,
    Verbatim,
};
use oso_core::syntax::{OrgClass, OrgLooks, Splice};
use proptest::prelude::*;

use super::super::highlight_tests::{assert_runs, highlighted, runs};
use super::super::tests::{LONG, apply, cases};
use super::super::{Document, Failure, Highlighted, wall};
use super::Table as Lines;
use crate::language::Language;
use crate::queries::Queries;

fn org(text: &str) -> Vec<(String, Highlight)> {
    runs(&highlighted(Language::Org, text))
}

/// The highlight at each byte of `part`, the first time it is in `text`.
fn at(document: &Document, text: &str, part: &str) -> Option<Highlight> {
    let start = text.find(part).unwrap();
    document.highlights().at(start)
}

#[test]
fn headings_take_their_levels_face_with_stars_dim() {
    let text = "* One\n** Two\n*** Three\n******** Eight\n********* Nine\n";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            ("*", OrgMeta),
            (" One", OrgHeading(1)),
            ("**", OrgMeta),
            (" Two", OrgHeading(2)),
            (" Three", OrgHeading(3)),
            (" Eight", OrgHeading(8)),
            ("*********", OrgMeta),
            // Past eight, the levels repeat, as Org's faces do.
            (" Nine", OrgHeading(1)),
        ],
    );
}

#[test]
fn a_headings_todo_and_tags() {
    let runs = org("** TODO Write it :work:home:\n* DONE Done\n");
    assert_runs(
        &runs,
        &[
            ("TODO", Todo),
            (" Write it ", OrgHeading(2)),
            (":work:home:", Tag),
            ("DONE", Done),
            (" Done", OrgHeading(1)),
        ],
    );
}

#[test]
fn keywords_are_dim_but_for_the_titles_value() {
    let text = "#+title: My notes\n#+PROPERTY: header-args :tangle no\n#+author: someone\n";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            ("#+title:", OrgMeta),
            (" My notes", OrgTitle),
            ("#+PROPERTY: header-args :tangle no", OrgMeta),
            ("#+author:", OrgMeta),
        ],
    );
}

#[test]
fn a_keywords_value_that_a_person_reads_is_text() {
    let text = "#+CAPTION: A long one\n  #+Subtitle: B\n#+date:\n\
                #+authors: D\n#+options: toc:nil\n#+title: T\n";
    assert_runs(
        &org(text),
        &[
            ("#+CAPTION:", OrgMeta),
            ("  #+Subtitle:", OrgMeta),
            ("#+date:", OrgMeta),
            // Another key, and a setting.
            ("#+authors: D", OrgMeta),
            ("#+options: toc:nil", OrgMeta),
            ("#+title:", OrgMeta),
            (" T", OrgTitle),
        ],
    );
    let document = highlighted(Language::Org, text);
    for read in ["A long", "B\n"] {
        assert_eq!(at(&document, text, read), None, "{read}");
    }
}

#[test]
fn a_src_blocks_lines_are_dim_and_its_body_its_languages() {
    let text = "#+begin_src rust :tangle ~/a.rs\nlet *x* = =y=;\n#+end_src\nAfter *bold*.\n";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            ("#+begin_src rust :tangle ~/a.rs", OrgMeta),
            ("#+end_src", OrgMeta),
            ("bold", Strong),
        ],
    );
    // Its language's, with no Org markup (step 4).
    assert_runs(&runs, &[("let", Keyword)]);
    let document = highlighted(Language::Org, text);
    let body = text.find("*x*").unwrap()..text.find(";\n").unwrap();
    assert!(
        document
            .highlights()
            .runs(body)
            .all(|(_, class)| !matches!(class, Some(Strong | Verbatim | OrgMeta))),
        "{runs:?}"
    );
}

#[test]
fn raw_blocks_hold_no_markup_and_others_hold_org() {
    let text = "#+BEGIN_EXAMPLE\n- not a *list*\n#+END_EXAMPLE\n\
                #+begin_quote\n- a *list*\n#+end_quote\n";
    let document = highlighted(Language::Org, text);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[("#+BEGIN_EXAMPLE", OrgMeta), ("#+end_quote", OrgMeta)],
    );
    assert_eq!(at(&document, text, "- not"), None);
    assert_eq!(at(&document, text, "list*\n#+END"), None);
    assert_eq!(at(&document, text, "- a"), Some(Bullet));
    assert_eq!(at(&document, text, "list*\n#+end_q"), Some(Strong));
}

#[test]
fn an_unclosed_block_is_text() {
    let text = "#+begin_src sh\necho *hi*\n* Heading\n";
    let document = highlighted(Language::Org, text);
    assert_eq!(at(&document, text, "#+begin"), None);
    assert_eq!(at(&document, text, "hi*"), Some(Strong));
}

#[test]
fn drawers_are_dim_and_property_keys_stand_out() {
    let text = "* H\n:PROPERTIES:\n:ID: abc\n:header-args: :tangle no\n:END:\n\
                :LOGBOOK:\nsome *note*\n:END:\n";
    let document = highlighted(Language::Org, text);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            (":PROPERTIES:", OrgMeta),
            (":ID:", OrgProperty),
            (":header-args:", OrgProperty),
            (":END:", OrgMeta),
            (":LOGBOOK:", OrgMeta),
            ("note", Strong),
        ],
    );
    assert_eq!(at(&document, text, "abc"), None);
}

#[test]
fn list_items_bullets_and_checkboxes() {
    let text = "- one\n+ two\n  * three\n1. four\n2) [X] five\n- [ ] six\n- [-] seven\n";
    let document = highlighted(Language::Org, text);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            ("1.", Bullet),
            ("2)", Bullet),
            ("[X]", Checkbox),
            ("[ ]", Checkbox),
            ("[-]", Checkbox),
        ],
    );
    for bullet in ["- one", "+ two", "* three"] {
        assert_eq!(at(&document, text, bullet), Some(Bullet), "{bullet}");
    }
    assert_eq!(at(&document, text, "one"), None);
}

#[test]
fn tables_comments_and_rules() {
    let text = "| a | *b* |\n|---+---|\n# a comment\n-----\n";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            ("| a | ", Table),
            ("b", Strong),
            ("|---+---|", Table),
            ("# a comment", Comment),
            ("-----", Markup),
        ],
    );
}

#[test]
fn emphasis_and_code_with_their_markers_dim() {
    let text = "a *b* /c/ _d_ +e+ =f= ~g~ *x /y/ z*\n";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            ("*", OrgMeta),
            ("b", Strong),
            ("c", PlainEmphasis),
            ("d", Underline),
            ("e", Strike),
            ("f", Verbatim),
            ("g", Code),
            ("x ", Strong),
            // Italic inside bold, as Emacs (ADR 0228, step 13).
            (
                "y",
                Highlight::OrgNested {
                    class: OrgClass::PlainEmphasis,
                    around: OrgLooks {
                        strong: true,
                        ..OrgLooks::default()
                    },
                },
            ),
            (" z", Strong),
        ],
    );
}

#[test]
fn emphasis_with_a_letter_no_font_slants_keeps_a_colour() {
    let within = |class, strong, emphasis| Highlight::OrgNested {
        class,
        around: OrgLooks {
            strong,
            emphasis,
            ..OrgLooks::default()
        },
    };
    let text = "a /\u{4fdd}/ *b /\u{7559}/ c* /\u{65e5} *d* e/ \u{672c} /f/\n";
    assert_runs(
        &org(text),
        &[
            ("\u{4fdd}", Emphasis),
            ("b ", Strong),
            ("\u{7559}", within(OrgClass::Emphasis, true, false)),
            ("\u{65e5} ", Emphasis),
            // Strong text in it keeps its colour, and is bold and italic.
            ("d", within(OrgClass::Emphasis, true, true)),
            (" e", Emphasis),
            // A letter outside it says nothing of it.
            ("f", PlainEmphasis),
        ],
    );
}

#[test]
fn links_show_their_description_and_dim_the_rest() {
    let text = "See [[https://example.com][the site]], [[file:a.org]] and https://oso.dev/x.\n";
    let document = highlighted(Language::Org, text);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[
            ("[[https://example.com][", OrgMeta),
            ("the site", Link),
            ("]]", OrgMeta),
            ("file:a.org", Link),
            ("https://oso.dev/x", Link),
        ],
    );
}

#[test]
fn timestamps_but_not_in_code_or_links() {
    let text = "Due <2026-12-05 Sat 10:00> or [2026-12-06]; ~<2026-01-01>~ \
                [[<2026-01-02>][x]] <2026-1-1> [2026-12-07 <x>]\n";
    let document = highlighted(Language::Org, text);
    let runs = runs(&document);
    assert_runs(
        &runs,
        &[("<2026-12-05 Sat 10:00>", Date), ("[2026-12-06]", Date)],
    );
    assert_eq!(at(&document, text, "<2026-01-01>"), Some(Code));
    // A described link's target is dim, a timestamp or not.
    assert_eq!(at(&document, text, "2026-01-02"), Some(OrgMeta));
    assert_eq!(at(&document, text, "<2026-1-1>"), None);
    assert_eq!(at(&document, text, "[2026-12-07"), None);
}

#[test]
fn crlf_lines_and_a_last_line_with_no_break() {
    let text = "* Title\r\n#+title: x\r\n:PROPERTIES:\r\n:A: b\r\n:END:\r\n- [ ] item";
    let runs = org(text);
    assert_runs(
        &runs,
        &[
            (" Title", OrgHeading(1)),
            (" x", OrgTitle),
            (":A:", OrgProperty),
            ("[ ]", Checkbox),
        ],
    );
    let highlights = highlighted(Language::Org, text);
    for (at, _) in text.match_indices(['\r', '\n']) {
        // A line's highlights end before its break, `\r` included.
        assert_eq!(highlights.highlights().at(at), None, "{at}");
    }
}

/// Edits `text` with `splices` and their new text, then highlights `document` to the end.
fn edit(document: &mut Document, text: &Rope, batch: &[(Splice, String)]) -> Rope {
    let after = apply(text, batch);
    let splices: Vec<Splice> = batch.iter().map(|(splice, _)| *splice).collect();
    document.edit(&splices, &after);
    assert_eq!(
        document.highlight(&mut Queries::new(), &[], LONG, wall),
        Highlighted::Done
    );
    after
}

fn insert(at: usize, new: &str) -> (Splice, String) {
    (
        Splice {
            start: at,
            old_len: 0,
            new_len: new.len(),
        },
        new.to_owned(),
    )
}

#[test]
fn closing_a_block_far_away_highlights_its_body_again() {
    let body = "*a* b\n".repeat(2000);
    let source = format!("#+begin_src sh\n{body}* Heading\n");
    let mut text = Rope::from(source.as_str());
    let mut document = highlighted(Language::Org, &source);
    let last = source.rfind("*a*").unwrap() + 1;
    assert_eq!(document.highlights().at(last), Some(Strong));
    // Its end, typed before the heading, makes the lines a block's body.
    let end = source.find("* Heading").unwrap();
    text = edit(&mut document, &text, &[insert(end, "#+end_src\n")]);
    // Bash's now (step 4): no Org markup.
    assert_ne!(document.highlights().at(last), Some(Strong));
    assert_ne!(document.highlights().at(last - 1), Some(OrgMeta));
    assert_eq!(document.highlights().at(0), Some(OrgMeta));
    // And taking it out makes them Org again.
    let batch = [(
        Splice {
            start: end,
            old_len: "#+end_src\n".len(),
            new_len: 0,
        },
        String::new(),
    )];
    edit(&mut document, &text, &batch);
    assert_eq!(document.highlights().at(last), Some(Strong));
    assert_eq!(document.highlights().at(0), None);
}

#[test]
fn a_heading_typed_far_above_closes_nothing_but_its_line_changes() {
    let source = format!("{}:PROPERTIES:\n:A: b\n:END:\n", "text\n".repeat(500));
    let mut text = Rope::from(source.as_str());
    let mut document = highlighted(Language::Org, &source);
    let key = source.find(":A:").unwrap();
    assert_eq!(document.highlights().at(key), Some(OrgProperty));
    text = edit(&mut document, &text, &[insert(0, "* ")]);
    assert_eq!(document.highlights().at(0), Some(OrgMeta));
    assert_eq!(document.highlights().at(key + 2), Some(OrgProperty));
    // A heading between the drawer's lines ends it: neither is a drawer's line now.
    let inside = text.to_string().find(":A:").unwrap();
    edit(&mut document, &text, &[insert(inside, "* H\n")]);
    let after = document.text.to_string();
    assert_eq!(at(&document, &after, ":PROPERTIES:"), None);
    assert_eq!(at(&document, &after, ":A: b"), None);
}

#[test]
fn the_table_marks_only_lines_that_changed_kind() {
    let source = "* A\n#+begin_src\nx\n#+end_src\ntext\n- item\n";
    let text = Rope::from(source);
    let (old, _) = Lines::read(&text);
    assert!(old.changed(&old).is_empty());
    // A line of plain text in front moves every entry, and mapped, they match again.
    let batch = [insert(0, "plain\n")];
    let after = apply(&text, &batch);
    let mut mapped = old.clone();
    mapped.map(&[batch[0].0]);
    let (new, _) = Lines::read(&after);
    assert_eq!(new.changed(&mapped), Vec::<Range<usize>>::new());
    // Taking out `#+end_src` changes its lines and the body's.
    let end = source.find("#+end_src").unwrap();
    let batch = [(
        Splice {
            start: end,
            old_len: "#+end_src\n".len(),
            new_len: 0,
        },
        String::new(),
    )];
    let after = apply(&text, &batch);
    let mut mapped = old;
    mapped.map(&[batch[0].0]);
    let (new, _) = Lines::read(&after);
    let changed = new.changed(&mapped);
    let begin = source.find("#+begin_src").unwrap();
    assert!(
        changed.iter().any(|range| range.start == begin),
        "{changed:?}"
    );
    let x = source.find("x\n").unwrap();
    assert!(
        changed.iter().any(|range| range.contains(&x)),
        "{changed:?}"
    );
}

/// The crafted texts of step 2, highlighted to the end: each reads its lines once a pass, and
/// paints each piece with no read past it.
#[test]
fn crafted_texts_read_each_line_once_a_pass() {
    let bytes = 2 << 20;
    let texts = [
        "- \n".repeat(bytes / 3),
        "#+begin_x\n".repeat(bytes / 10),
        (0..bytes / 16)
            .map(|n| format!("#+begin_{n}\n"))
            .collect::<String>(),
        "*".repeat(100_000) + " deep\n",
        "* h\n".repeat(bytes / 4),
        ":A:\n".repeat(bytes / 4),
        format!("{}\n", "*a* ".repeat(16 << 10 >> 2)),
    ];
    for text in texts {
        let rope = Rope::from(text.as_str());
        let (_, lines) = Lines::read(&rope);
        assert_eq!(lines, rope.line_count(), "{}", &text[..20]);
        let highlight = || {
            // The long lines too: a text with one is plain, but the parser bounds them anyway.
            let mut document = Document::with_long_lines(Language::Org, rope.clone());
            let mut queries = Queries::new();
            let mut slices = 0;
            loop {
                slices += 1;
                match document.highlight(&mut queries, &[], super::super::tests::LONG, wall) {
                    Highlighted::Paused if slices < 1000 => {}
                    done => break done,
                }
            }
        };
        // Its limits are on the wall clock here, and a busy machine may hold up one piece past them. A text
        // that is too slow by itself is so in every try.
        let too_slow = Highlighted::Failed(Failure::TooSlow);
        let done = (0..5).map(|_| highlight()).find(|done| *done != too_slow);
        assert_eq!(done, Some(Highlighted::Done), "{}", &text[..20]);
    }
}

/// Pieces Org's edits are made of: a heading, block and drawer lines, markup, a timestamp, a
/// bullet and line breaks.
const PIECES: [&str; 16] = [
    "* ",
    "\n",
    "#+begin_src sh\n",
    "#+end_src\n",
    "#+begin_quote\n",
    "#+end_quote\n",
    ":PROPERTIES:\n",
    ":END:\n",
    ":K: v\n",
    "*",
    "=",
    "[[a][b]]",
    "<2026-12-05>",
    "- [ ] ",
    "| a |",
    "日本",
];

const SEED: &str = "* A\n#+title: x\n:PROPERTIES:\n:ID: 1\n:END:\n\
                    #+begin_src sh\necho *a*\n#+end_src\n- [ ] *b* =c=\n| t |\n** B\ntext\n";

fn batch(text: &str, drawn: &[(u32, usize, Vec<usize>)]) -> Vec<(Splice, String)> {
    let floor = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let mut starts: Vec<_> = drawn
        .iter()
        .map(|(at, old, pieces)| {
            let new: String = pieces.iter().map(|&i| PIECES[i]).collect();
            (floor(text.len() * *at as usize / 10_000), *old, new)
        })
        .collect();
    starts.sort_by_key(|(start, ..)| *start);
    let mut out = Vec::new();
    let mut end = 0;
    for (start, old, new) in starts {
        let start = start.max(end);
        let old_end = floor(start + old).max(start);
        out.push((
            Splice {
                start,
                old_len: old_end - start,
                new_len: new.len(),
            },
            new,
        ));
        end = old_end;
    }
    out
}

proptest! {
    #![proptest_config(cases(48))]

    /// Highlighting again what the edits and the pass changed gives what highlighting all does,
    /// always: Org has no error recovery to differ by.
    #[test]
    fn incremental_highlights_match_fresh_ones(
        batches in prop::collection::vec(
            prop::collection::vec(
                (0u32..=10_000, 0usize..60, prop::collection::vec(0..PIECES.len(), 0..5)),
                1..5,
            ),
            1..8,
        ),
    ) {
        let mut text = Rope::from(SEED.repeat(40).as_str());
        let mut document = highlighted(Language::Org, &text.to_string());
        for drawn in batches {
            let batch = batch(&text.to_string(), &drawn);
            text = edit(&mut document, &text, &batch);
            let fresh = highlighted(Language::Org, &text.to_string());
            let all = |document: &Document| {
                let highlights = document.highlights();
                highlights.runs(0..highlights.len()).collect::<Vec<_>>()
            };
            prop_assert_eq!(all(&document), all(&fresh));
        }
    }
}
