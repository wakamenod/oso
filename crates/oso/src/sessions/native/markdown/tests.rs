//! A reply's runs on its row: which replies are highlighted, each line's mark in its own face
//! and its text's runs past it, against what `render` draws.
//!
//! Must not depend on: the syntax threads; highlights are made by hand.

use oso_core::syntax::{Highlight, Highlights};
use proptest::prelude::*;

use super::{MAX_REPLY, MAX_RUNS, highlightable, plain, project};
use crate::sessions::native::render::{Face, tail};
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::native::shown::{LineStart, table_width, walk};

/// Narrow enough that a table's cells wrap.
const WIDTH: usize = 24;

fn reply(text: &str, depth: u8) -> Row {
    Row {
        kind: Kind::Reply {
            text: text.to_owned(),
            streaming: false,
            cut: false,
        },
        depth,
        folded: false,
        gap: false,
        hidden: false,
        worked: None,
        unread: None,
    }
}

/// `text`'s highlights: `Keyword` on each byte range given, the rest plain.
fn marked(text: &str, ranges: &[std::ops::Range<usize>]) -> Highlights {
    let mut highlights = Highlights::new(text.len());
    for range in ranges {
        highlights.replace(range.clone(), [(range.len(), Some(Highlight::Keyword))]);
    }
    highlights
}

/// The highlights `runs` give over `len` bytes.
fn laid(len: usize, runs: &[(usize, Option<Highlight>)]) -> Highlights {
    let mut highlights = Highlights::new(len);
    highlights.replace(0..len, runs.iter().copied());
    highlights
}

/// Checks `runs` over `row` as `render` draws it: each line's mark and each piece that has one
/// in `render`'s face, and the rest as the byte of the reply it shows, a fence's code too
/// unless none of it has a highlight.
fn check(row: &Row, highlights: &Highlights, runs: &[(usize, Option<Highlight>)]) {
    let Kind::Reply { text, .. } = &row.kind else {
        unreachable!()
    };
    let drawn = tail(row, LineStart::default(), WIDTH);
    let total: usize = runs.iter().map(|(len, _)| len).sum();
    assert_eq!(total, drawn.text.len(), "the runs cover the row");
    let on_row = laid(total, runs);
    let drawn_runs = laid(total, &drawn.runs());
    let mut at = 0;
    let mut lines = drawn.text.split_inclusive('\n');
    let width = table_width(row.depth, WIDTH);
    walk(text, LineStart::default(), false, width, |pieces, _| {
        let line = lines.next().expect("a line drawn");
        let shown: usize = pieces.iter().map(|piece| piece.text.len()).sum();
        let mark = line.len() - 1 - shown;
        for byte in at..at + mark {
            assert_eq!(on_row.at(byte), drawn_runs.at(byte), "the mark's face");
        }
        let mut byte = at + mark;
        for piece in pieces {
            for within in 0..piece.text.len() {
                let found = on_row.at(byte + within);
                let face = drawn_runs.at(byte + within);
                let parsed = (piece.from.filter(|_| !piece.name))
                    .and_then(|from| highlights.at(from + within));
                if piece.code.is_some() {
                    assert!(found == parsed || (parsed.is_none() && found == face));
                } else {
                    assert_eq!(found, face.or(parsed));
                }
            }
            byte += piece.text.len();
        }
        let code = pieces.iter().any(|piece| piece.code.is_some());
        let mark = code.then_some(Highlight::SessionCode);
        assert_eq!(on_row.at(byte), mark, "a break is marked in a fence alone");
        at += line.len();
    });
}

#[test]
fn each_line_s_runs_go_past_its_mark() {
    let text = "# Title\nSome `code` here\r\n\n```rust\nfn a() {}\n```";
    let row = reply(text, 0);
    let highlights = marked(text, &[0..7, 13..19, 27..44]);
    let runs = project(&row, &highlights, WIDTH).expect("projected");
    check(&row, &highlights, &runs);
    // A subagent's reply is indented, and so are its marks.
    let row = reply(text, 1);
    check(
        &row,
        &highlights,
        &project(&row, &highlights, WIDTH).expect("projected"),
    );
}

/// What is drawn at once and what is drawn with the parse agree on underscores: an emphasis is
/// in its face in both, and a name, which the parse reads as one, in none.
#[test]
fn a_name_between_underscores_takes_no_emphasis_of_the_parse() {
    let text = "a __init__ and _b_, __c d__";
    let row = reply(text, 0);
    let parsed = marked(text, &[2..10, 15..18, 20..27]);
    let runs = project(&row, &parsed, WIDTH).expect("projected");
    let drawn = tail(&row, LineStart::default(), WIDTH);
    let (at_once, after) = (
        laid(drawn.text.len(), &drawn.runs()),
        laid(drawn.text.len(), &runs),
    );
    assert!(
        drawn.text.contains("a __init__ and b, c d"),
        "{}",
        drawn.text
    );
    for byte in 0..drawn.text.len() {
        assert_eq!(after.at(byte), at_once.at(byte), "byte {byte}");
    }
}

#[test]
fn a_fence_s_code_is_its_language_s_or_in_code_s_face() {
    let text = "```rust\nfn a\n```\n```zz\nb c\n```";
    let row = reply(text, 0);
    // `fn` is a keyword; the second fence's language gives nothing.
    let runs =
        project(&row, &marked(text, std::slice::from_ref(&(8..10))), WIDTH).expect("projected");
    let drawn = tail(&row, LineStart::default(), WIDTH).text;
    assert_eq!(drawn, "  fn a\n\n  b c\n");
    let on_row = laid(drawn.len(), &runs);
    let at = |shown: &str| on_row.at(drawn.find(shown).expect("drawn"));
    assert_eq!(at("fn"), Some(Highlight::Keyword));
    assert_eq!(at("a\n"), None, "its language's plain text");
    assert_eq!(at("b c"), Some(Highlight::SessionCode), "code's face");
    // Not parsed yet, all of it is.
    let plain = laid(drawn.len(), &plain(&row, WIDTH).expect("a reply"));
    assert_eq!(plain.at(2), Some(Highlight::SessionCode));
}

/// The lines `row` draws whose break is marked as code's, which the band is behind (ADR 0351, step
/// 4): the same in what is drawn at once, what is laid again and what a parse gives.
fn banded(row: &Row) -> Vec<String> {
    let Kind::Reply {
        text, streaming, ..
    } = &row.kind
    else {
        unreachable!()
    };
    let drawn = tail(row, LineStart::default(), WIDTH);
    let of = |runs: &[(usize, Option<Highlight>)]| -> Vec<String> {
        let (on_row, mut at) = (laid(drawn.text.len(), runs), 0);
        (drawn.text.split_inclusive('\n'))
            .filter(|line| {
                at += line.len();
                on_row.at(at - 1) == Some(Highlight::SessionCode)
            })
            .map(|line| line.trim_end_matches('\n').to_owned())
            .collect()
    };
    let at_once = of(&drawn.runs());
    assert_eq!(of(&plain(row, WIDTH).expect("a reply")), at_once);
    // A reply that streams is not parsed.
    if !streaming {
        let parsed = project(row, &marked(text, &[]), WIDTH).expect("projected");
        assert_eq!(of(&parsed), at_once);
    }
    at_once
}

#[test]
fn a_fences_lines_are_marked_for_the_band_and_no_others() {
    let text = "Text `a`.\n\n```rust\nfn a() {\n\n    b()\n}\n```\nText.\n```\n│ c\n```\n";
    // An empty line of the code too, but not the empty lines around it.
    assert_eq!(
        banded(&reply(text, 0)),
        ["  fn a() {", "", "      b()", "  }", "  │ c"]
    );
    // With no line's text: a fence that holds nothing.
    assert!(banded(&reply("a\n```\n```\nb", 0)).is_empty());
    // What is drawn as written, and what is no fence: inline and indented code, a table, a fence in
    // a quote or after a bullet, or with a long info string.
    for text in [
        "`a`\n",
        "a\n\n    b\n",
        "| a | b |\n|---|---|\n| `1` | 2 |\n",
        "> ```\n> a\n> ```\n",
        "- ```\n  a\n  ```\n",
        "```a long info string\na\n```\n",
    ] {
        assert!(banded(&reply(text, 0)).is_empty(), "{text:?}");
    }
}

/// In a reply the band comes with each line, as nothing is below the last one (ADR 0351, as
/// amended).
#[test]
fn a_fence_that_is_not_closed_is_marked_line_by_line() {
    let streams = |text: &str| {
        let mut row = reply(text, 0);
        if let Kind::Reply { streaming, .. } = &mut row.kind {
            *streaming = true;
        }
        banded(&row)
    };
    assert_eq!(streams("a\n```rust\nfn a"), ["  fn a"]);
    assert_eq!(streams("a\n```rust\nfn a\n\nb"), ["  fn a", "", "  b"]);
    // The line that opens it is not known to until it ends.
    assert!(streams("a\n```ru").is_empty());
    // Ended with its fence open, the rest is code.
    assert_eq!(banded(&reply("a\n```\nb\nc", 0)), ["  b", "  c"]);
}

#[test]
fn an_empty_reply_draws_nothing() {
    let row = reply("", 0);
    let runs = project(&row, &Highlights::new(0), WIDTH).expect("projected");
    check(&row, &Highlights::new(0), &runs);
}

#[test]
fn a_blank_line_has_no_mark_and_no_row_ends_in_a_space() {
    let text = "# A\n\n\r\nb";
    for depth in [0, 1] {
        let row = reply(text, depth);
        let drawn = tail(&row, LineStart::default(), WIDTH).text;
        assert!(drawn.lines().all(|line| !line.ends_with(' ')), "{drawn:?}");
        let highlights = marked(text, &[0..1, 1..3]);
        let runs = project(&row, &highlights, WIDTH).expect("projected");
        check(&row, &highlights, &runs);
        assert!(runs.iter().all(|(len, _)| *len > 0), "no empty run");
    }
    assert_eq!(
        tail(&reply(text, 1), LineStart::default(), WIDTH).text,
        "│   A\n│\n│\n│   b\n"
    );
    assert_eq!(tail(&reply("", 1), LineStart::default(), WIDTH).text, "");
}

#[test]
fn only_a_whole_reply_within_the_limit_is_highlighted() {
    let streaming = Row {
        kind: Kind::Reply {
            text: "a".into(),
            streaming: true,
            cut: false,
        },
        depth: 0,
        folded: false,
        gap: false,
        hidden: false,
        worked: None,
        unread: None,
    };
    assert_eq!(highlightable(&streaming), None);
    let cut = Row {
        kind: Kind::Reply {
            text: "a".into(),
            streaming: false,
            cut: true,
        },
        ..streaming.clone()
    };
    assert_eq!(highlightable(&cut), None);
    let note = Row {
        kind: Kind::Note("a".into()),
        ..streaming
    };
    assert_eq!(highlightable(&note), None);
    let at_limit = "a".repeat(MAX_REPLY);
    assert!(highlightable(&reply(&at_limit, 0)).is_some());
    let past = "a".repeat(MAX_REPLY + 1);
    assert_eq!(highlightable(&reply(&past, 0)), None);
    assert_eq!(
        project(&reply(&past, 0), &Highlights::new(past.len()), WIDTH),
        None
    );
}

#[test]
fn highlights_of_another_text_or_too_many_runs_leave_it_plain() {
    let row = reply("abc", 0);
    assert_eq!(
        project(&row, &Highlights::new(2), WIDTH),
        None,
        "another length"
    );
    // Every other byte highlighted, on one line within the byte limit: past the runs' limit.
    let text = "ab".repeat(MAX_REPLY / 2);
    let ranges: Vec<_> = (0..MAX_REPLY / 2).map(|at| 2 * at..2 * at + 1).collect();
    let highlights = marked(&text, &ranges);
    assert!(highlightable(&reply(&text, 0)).is_some());
    assert!(2 * ranges.len() >= MAX_RUNS);
    assert_eq!(project(&reply(&text, 0), &highlights, WIDTH), None);
    // A quarter as many fit.
    let text = "ab".repeat(MAX_REPLY / 8);
    let ranges: Vec<_> = (0..MAX_REPLY / 8).map(|at| 2 * at..2 * at + 1).collect();
    let highlights = marked(&text, &ranges);
    assert!(project(&reply(&text, 0), &highlights, WIDTH).is_some());
}

#[test]
fn plain_is_what_the_row_draws() {
    for text in [
        "one\ntwo",
        "",
        "a\r\n\nb\n",
        "x\r",
        "# a `b`\n- c\n```\nd\n```",
        "```\n```",
        "| a | `b` **c** [d](e) |\n|--:|---|\n| 日本語の説明文 | f g h i j k l |\n\nm",
        // What `RET` opens keeps its mark (ADR 0207), but in a fence's code.
        "See src/a.rs:3, https://x.example and `b/c.rs` **d/e/f.md**.\n> g/h.rs\n```\ncat i/j.rs\n```",
    ] {
        for depth in 0..2 {
            let row = Row {
                gap: depth == 1,
                hidden: false,
                worked: None,
                unread: None,
                ..reply(text, depth)
            };
            let drawn = tail(&row, LineStart::default(), WIDTH);
            let runs = plain(&row, WIDTH).expect("a reply");
            let total: usize = runs.iter().map(|(len, _)| len).sum();
            assert_eq!(total, drawn.text.len(), "{text:?}");
            let (plain, faces) = (laid(total, &runs), laid(total, &drawn.runs()));
            assert!(
                plain.runs(0..total).eq(faces.runs(0..total)),
                "{text:?} at depth {depth}"
            );
        }
    }
    let note = Row {
        kind: Kind::Note("a".into()),
        depth: 0,
        folded: false,
        gap: false,
        hidden: false,
        worked: None,
        unread: None,
    };
    assert_eq!(plain(&note, WIDTH), None);
}

proptest! {
    /// Whatever the text, its line breaks and its highlights, the runs lie where `render` puts
    /// each byte.
    #[test]
    fn the_runs_lie_where_render_puts_each_byte(
        text in "(\r|\n|\r\n|a|é|●|`|```|```rust\n| |# |- |\\*|> |---|[|] é [|] `b` [|]\n[|]-[|]-[|]\n|[|] a 日本語 b c d){0,40}",
        depth in 0u8..2,
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..8),
    ) {
        let mut at: Vec<usize> = cuts
            .iter()
            .map(|cut| text.floor_char_boundary(cut.index(text.len() + 1)))
            .collect();
        at.sort_unstable();
        let ranges: Vec<_> = at.chunks(2).filter(|pair| pair.len() == 2).map(|pair| pair[0]..pair[1]).collect();
        let highlights = marked(&text, &ranges);
        let row = reply(&text, depth);
        let runs = project(&row, &highlights, WIDTH).expect("projected");
        check(&row, &highlights, &runs);
    }
}

#[test]
fn many_short_lines_count_their_marks_and_breaks_as_runs() {
    // Each line is a mark, a byte and a break: a third of the runs' limit in lines passes it.
    let text = "a\n".repeat(MAX_RUNS / 3 + 1);
    assert!(text.len() <= MAX_REPLY);
    assert_eq!(
        project(&reply(&text, 0), &Highlights::new(text.len()), WIDTH),
        None
    );
    let text = "a\n".repeat(MAX_RUNS / 4);
    assert!(project(&reply(&text, 0), &Highlights::new(text.len()), WIDTH).is_some());
}

#[test]
fn a_highlighted_reply_keeps_the_marks_of_what_ret_opens() {
    use crate::sessions::native::shown::Style;
    let text = "Open src/a.rs or https://x.example, not `https://y.example`.";
    let row = reply(text, 0);
    let runs = project(&row, &laid(text.len(), &[]), WIDTH).expect("projected");
    let drawn = tail(&row, LineStart::default(), WIDTH).text;
    let mut at = 0;
    let mut marked = Vec::new();
    for (len, highlight) in runs {
        let face = |style| Some(Face::Reply(style).highlight());
        if highlight == face(Style::Link) || highlight == face(Style::Target) {
            marked.push(&drawn[at..at + len]);
        }
        at += len;
    }
    assert_eq!(marked, ["src/a.rs", "https://x.example"]);
}
