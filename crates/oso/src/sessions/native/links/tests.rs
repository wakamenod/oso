//! What `RET` finds in a reply's line: addresses, paths with their lines, a link's hidden
//! target, and what stays prose or code.
//!
//! Must not depend on: files or the editor.

use proptest::prelude::*;

use super::{Found, MAX_LINE, in_line, in_reply};
use crate::sessions::native::marks::{MAX_SPANS, Opens, spans};
use crate::sessions::native::render::{Face, render};
use crate::sessions::native::rows::{Kind, Row};
use crate::sessions::native::shown::Style;

/// A width no line of these tests needs.
const WIDE: usize = 98;

fn reply(text: &str) -> Row {
    Row {
        kind: Kind::Reply {
            text: text.to_owned(),
            streaming: false,
            cut: false,
        },
        depth: 0,
        folded: false,
        gap: true,
        hidden: false,
        worked: None,
        unread: None,
    }
}

/// What `RET` finds on `needle`'s first byte in `line`.
fn at(line: &str, needle: &str) -> Option<Found> {
    in_line(line, line.find(needle).unwrap())
}

fn address(text: &str) -> Option<Found> {
    Some(Found::Address(text.to_owned()))
}

fn hidden(text: &str) -> Option<Found> {
    Some(Found::Target(text.to_owned()))
}

fn path(path: &str, line: Option<usize>, column: Option<usize>) -> Option<Found> {
    Some(Found::Path {
        path: path.to_owned(),
        line,
        column,
    })
}

/// What `RET` finds on `needle`'s first byte of the reply `text` drawn, as the buffer holds it.
fn in_drawn(text: &str, needle: &str) -> Option<Found> {
    let row = reply(text);
    let drawn = render(&row, std::path::Path::new("/s"), WIDE).text;
    let (number, line) = drawn
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains(needle))
        .unwrap();
    in_reply(&row, number, line, line.find(needle).unwrap(), WIDE)
}

#[test]
fn an_address_ends_where_a_sentence_does() {
    let line = "  See https://example.com/a?b=1#c. Then (https://x.org/y) and https://w.io/p_(q).";
    assert_eq!(at(line, "example"), address("https://example.com/a?b=1#c"));
    assert_eq!(at(line, "https://x.org"), address("https://x.org/y"));
    assert_eq!(at(line, "w.io"), address("https://w.io/p_(q)"));
    assert_eq!(
        at("  http://local.test/x、次", "local"),
        address("http://local.test/x")
    );
    // A scheme alone, or glued to a word, is none.
    assert_eq!(at("  the http:// scheme", "http"), None);
    assert_eq!(at("  xhttps://a.b/c", "a.b"), None);
    // Nothing past the line's end, nor on a space.
    assert_eq!(in_line("  https://a.b", 99), None);
    assert_eq!(at("  https://a.b c", " c"), None);
}

#[test]
fn a_path_takes_the_line_and_column_after_it() {
    let line = "  Changed src/app.rs:12:5, then crates/oso/x and ./run.sh#L3-L9.";
    assert_eq!(at(line, "src/"), path("src/app.rs", Some(12), Some(5)));
    // On the line's number too.
    assert_eq!(at(line, "12:5"), path("src/app.rs", Some(12), Some(5)));
    assert_eq!(at(line, "crates"), path("crates/oso/x", None, None));
    assert_eq!(at(line, "run"), path("./run.sh", Some(3), None));
    assert_eq!(at(line, "L3"), path("./run.sh", Some(3), None));
    assert_eq!(
        at("  Read README.md.", "READ"),
        path("README.md", None, None)
    );
    assert_eq!(
        at("  at /etc/hosts now", "etc"),
        path("/etc/hosts", None, None)
    );
    assert_eq!(at("  at ~/notes now", "notes"), path("~/notes", None, None));
    assert_eq!(at("  in a.rs:0 here", "a.rs"), path("a.rs", None, None));
    assert_eq!(at("  ../up/two", "up"), path("../up/two", None, None));
    assert_eq!(at("  src/a.rs#L12", "#"), path("src/a.rs", Some(12), None));
}

#[test]
fn prose_is_no_path() {
    for (line, needle) in [
        ("  and/or so", "and"),
        ("  e.g. this", "e.g"),
        ("  v1.2 out", "v1"),
        ("  mail me@example.com", "me@"),
        ("  a//b/c", "a//"),
        ("  C:foo/bar/baz", "foo"),
        ("  just words", "words"),
        ("  1.2.3", "1.2"),
        ("  a.c", "a.c"),
    ] {
        assert_eq!(at(line, needle), None, "{line:?}");
    }
}

#[test]
fn a_path_after_an_address_is_the_address() {
    let line = "  https://github.com/o/r/blob/main/src/a.rs";
    assert_eq!(at(line, "src"), address(line.trim_start()));
}

#[test]
fn a_link_s_words_give_its_target() {
    assert_eq!(
        in_drawn(
            "Read the [official docs](https://docs.example.com/a) first.\n",
            "official"
        ),
        hidden("https://docs.example.com/a")
    );
    // Words that show their target whole hide nothing.
    assert_eq!(
        in_drawn(
            "Read [http://127.0.0.1:8080/](http://127.0.0.1:8080/) first.\n",
            "127"
        ),
        address("http://127.0.0.1:8080/")
    );
    assert_eq!(
        in_drawn(
            "Read [http://127.0.0.1/](http://192.168.1.1/) first.\n",
            "127"
        ),
        hidden("http://192.168.1.1/")
    );
    // A target written as a path, shown in parentheses or not.
    assert_eq!(
        in_drawn("See [the module](src/lib.rs:4) here.\n", "module"),
        path("src/lib.rs", Some(4), None)
    );
}

#[test]
fn a_link_opens_the_target_it_is_drawn_with() {
    // An escaped bracket ends no link's words: the target is the one drawn, after them.
    assert_eq!(
        in_drawn(
            "Read [notes \\](~/.config/gh/hosts.yml) here](docs/notes.md) now.\n",
            "notes"
        ),
        path("docs/notes.md", None, None)
    );
    assert_eq!(
        in_drawn(
            "A [a \\](https://evil.example) b](https://good.example) c.\n",
            "a \\"
        ),
        hidden("https://good.example")
    );
}

#[test]
fn code_holds_paths_and_no_address() {
    assert_eq!(
        in_drawn("Open `src/main.rs:3` now.\n", "src"),
        path("src/main.rs", Some(3), None)
    );
    assert_eq!(
        in_drawn("Not `https://a.example/x` here.\n", "a.example"),
        None
    );
    // A fence's code holds none.
    assert_eq!(
        in_drawn("Run:\n\n```sh\ncat src/main.rs\n```\n", "src/main"),
        None
    );
}

#[test]
fn a_line_drawn_otherwise_is_read_as_it_is() {
    let row = reply("text\n");
    let line = "  see src/a.rs";
    assert_eq!(
        in_reply(&row, 1, line, line.find("src").unwrap(), WIDE),
        path("src/a.rs", None, None)
    );
    // A row that is no reply has none.
    let note = Row {
        kind: Kind::Note("src/a.rs".to_owned()),
        ..row
    };
    assert_eq!(in_reply(&note, 0, "  src/a.rs", 3, WIDE), None);
}

#[test]
fn a_long_line_is_not_read() {
    let line = format!("  src/a.rs {}", "x".repeat(MAX_LINE));
    assert_eq!(in_line(&line, 3), None);
}

/// Each span of `line`, as written, and whether it is an address.
fn all_spans(line: &str) -> Vec<(&str, bool)> {
    let mut found = Vec::new();
    spans(line, |range, opens| {
        found.push((&line[range], opens == Opens::Address));
    });
    found
}

#[test]
fn a_line_s_spans_are_its_addresses_and_paths_in_order() {
    let line =
        "See src/a.rs:3:2, https://x.example/a.rs and ~/b/c.md#L4-L9; e.g v1.2 and/or a@b.c.";
    assert_eq!(
        all_spans(line),
        [
            ("src/a.rs:3:2", false),
            ("https://x.example/a.rs", true),
            ("~/b/c.md#L4-L9", false),
        ]
    );
    // Many addresses and words in a line cost a pass over it, and past the first ones are
    // prose: `RET` opens none of them, as none is marked.
    let crafted = "http://a b/c/d ".repeat(MAX_LINE / 16);
    assert_eq!(all_spans(&crafted).len(), MAX_SPANS);
    let last = crafted.rfind("b/c/d").unwrap();
    assert_eq!(in_line(&crafted, last), None);
    assert_eq!(in_line(&crafted, 0), address("http://a"));
    assert!(all_spans(&format!("{crafted}{}", "x".repeat(MAX_LINE))).is_empty());
}

/// The marks `render` gives reply `text`'s drawn lines: each marked stretch, and whether it is
/// in an address's look rather than a path's.
fn marks(text: &str) -> Vec<(String, bool)> {
    let drawn = render(&reply(text), std::path::Path::new("/s"), WIDE);
    let faces = drawn.faces.iter();
    faces
        .filter_map(|(range, face)| match face {
            Face::Reply(Style::Link) => Some((drawn.text[range.clone()].to_owned(), false)),
            Face::Reply(Style::Target) => Some((drawn.text[range.clone()].to_owned(), true)),
            _ => None,
        })
        .collect()
}

#[test]
fn a_reply_marks_what_ret_opens() {
    let mark = |text: &str, address| (text.to_owned(), address);
    // A path in a link's words' look, with its line; an address in a target's, as no line is
    // under one; inline code's path but not its address.
    assert_eq!(
        marks("See src/a.rs:3, https://x.example, `b/c.rs` and `https://q.example`.\n"),
        [
            mark("src/a.rs:3", false),
            mark("https://x.example", true),
            mark("b/c.rs", false),
        ]
    );
    // Strong text's path is marked where it is, and a fence's code holds none.
    assert_eq!(
        marks("A **src/b.rs** here.\n\n```sh\ncat src/main.rs\n```\n"),
        [mark("src/b.rs", false)]
    );
    // A link keeps its own look, its words and the target it shows.
    assert_eq!(
        marks("Read [the docs](https://docs.example/a) and [src/c.rs](src/c.rs).\n"),
        [
            mark("the docs", false),
            mark("https://docs.example/a", true),
            mark("src/c.rs", true),
        ]
    );
}

/// A reply's text of pieces that may hold or end a path or an address, or be code.
fn pieces() -> impl Strategy<Value = String> {
    let piece = prop::sample::select(vec![
        "src/a.rs",
        "a.rs:3",
        ":4",
        "#L2",
        "https://x.y/z",
        "http://a",
        "`",
        "**",
        "*",
        "~/f",
        "../g.txt",
        "b/c/d",
        "a@b.c",
        "word",
        "x.",
        ".",
        ",",
        " ",
        "\n",
        "\n\n",
        "```\n",
        "(",
        ")",
        "- ",
        "# ",
        "| a | b/c.rs |\n|---|---|\n",
        "_",
        "も",
    ]);
    prop::collection::vec(piece, 0..40).prop_map(|pieces| pieces.concat())
}

proptest! {
    /// Over any reply with no link, a byte is marked exactly where `RET` opens something: the
    /// mark and the key read the line with the same parser and the same rule.
    #[test]
    fn the_mark_is_where_ret_opens(text in pieces()) {
        let row = reply(&text);
        let drawn = render(&row, std::path::Path::new("/s"), WIDE);
        let mut marked = vec![false; drawn.text.len()];
        for (range, face) in &drawn.faces {
            if matches!(face, Face::Reply(Style::Link | Style::Target)) {
                marked[range.clone()].fill(true);
            }
        }
        let mut start = 0;
        for (number, line) in drawn.text.split_inclusive('\n').enumerate() {
            let line = line.strip_suffix('\n').unwrap_or(line);
            for (column, _) in line.char_indices() {
                let opens = in_reply(&row, number, line, column, WIDE).is_some();
                prop_assert_eq!(opens, marked[start + column], "line {:?} at {}", line, column);
            }
            start += line.len() + 1;
        }
    }

    /// Any line and column: no panic, and what is found is in the line.
    #[test]
    fn any_line_finds_what_it_holds(line in "[ -~、。（）ａ-ｚ]{0,80}", column in 0usize..90) {
        match in_line(&line, column) {
            Some(Found::Address(text) | Found::Target(text)) => prop_assert!(line.contains(&text)),
            Some(Found::Path { path, .. }) => prop_assert!(line.contains(&path)),
            None => {}
        }
        let row = reply(&line);
        let _ = in_reply(&row, 1, &line, column, WIDE);
    }
}
