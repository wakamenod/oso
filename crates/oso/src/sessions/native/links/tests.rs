//! What `RET` finds in a reply's line: addresses, paths with their lines, a link's hidden
//! target, and what stays prose or code.
//!
//! Must not depend on: files or the editor.

use proptest::prelude::*;

use super::{Found, MAX_LINE, in_line, in_reply};
use crate::sessions::native::render::render;
use crate::sessions::native::rows::{Kind, Row};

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
    }
}

/// What `RET` finds on `needle`'s first byte in `line`.
fn at(line: &str, needle: &str) -> Option<Found> {
    in_line(line, line.find(needle).unwrap())
}

fn address(text: &str) -> Option<Found> {
    Some(Found::Address(text.to_owned()))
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
        address("https://docs.example.com/a")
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
        address("https://good.example")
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

proptest! {
    /// Any line and column: no panic, and what is found is in the line.
    #[test]
    fn any_line_finds_what_it_holds(line in "[ -~、。（）ａ-ｚ]{0,80}", column in 0usize..90) {
        match in_line(&line, column) {
            Some(Found::Address(text)) => prop_assert!(line.contains(&text)),
            Some(Found::Path { path, .. }) => prop_assert!(line.contains(&path)),
            None => {}
        }
        let row = reply(&line);
        let _ = in_reply(&row, 1, &line, column, WIDE);
    }
}
