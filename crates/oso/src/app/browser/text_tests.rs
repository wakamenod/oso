//! A page's text as it is built from the script's answer: its marks, its list of links, its
//! bounds and what a site's text loses.
//!
//! Must not depend on: the app or CEF; these build text only.

use serde_json::json;

use super::*;

fn reading() -> Source {
    let mut editor = oso_core::editor::Editor::default();
    Source {
        buffer: editor.add_page_buffer("*web: example.com*"),
        nonce: "w0rd".into(),
        title: "A \u{202e}title".into(),
        address: "https://example.com/".into(),
        generation: 1,
    }
}

fn answer(mut inner: serde_json::Value) -> Vec<u8> {
    if inner.get("address").is_none() {
        inner["address"] = json!("https://example.com/");
    }
    json!({"result": {"type": "object", "value": inner}})
        .to_string()
        .into_bytes()
}

#[test]
fn the_text_has_its_header_its_marks_and_its_links() {
    let bytes = answer(json!({
        "nonce": "w0rd",
        "parts": ["\n  Hello  ", "\n\n\n\nworld\u{7} ", "link", 1, " [2] ", "\n", 9],
        "links": ["https://a.example/x", ""],
        "cut": false,
    }));
    let built = compose(&bytes, &reading()).unwrap();
    assert_eq!(built.name, "*Page: example.com*");
    assert_eq!(
        built.text,
        "A title\nhttps://example.com/\n\nHello\n\nworld  link[1] [2]\n\nLinks:\n[1] https://a.example/x\n[2] (address too long)\n"
    );
    let mark = |n: usize| -> Vec<&str> {
        (built.marks.iter())
            .filter(|(_, index)| *index == n)
            .map(|(range, _)| &built.text[range.clone()])
            .collect()
    };
    // The page's own "[2]" is no mark; link 9 does not exist.
    assert_eq!(mark(0), ["[1]", "[1] https://a.example/x"]);
    assert_eq!(mark(1), ["[2] (address too long)"]);
}

#[test]
fn an_answer_without_the_word_or_in_another_shape_builds_nothing() {
    let other = answer(json!({"nonce": "else", "parts": [], "links": []}));
    assert!(compose(&other, &reading()).is_err());
    let shapeless = answer(json!({"nonce": "w0rd", "parts": "x", "links": []}));
    assert!(compose(&shapeless, &reading()).is_err());
    assert!(compose(b"not json", &reading()).is_err());
    // Another document than the one the reading began on.
    let moved = answer(
        json!({"nonce": "w0rd", "address": "https://evil.example/", "parts": [], "links": []}),
    );
    assert_eq!(
        compose(&moved, &reading()).err(),
        Some("The page moved on while its text was read")
    );
}

#[test]
fn the_text_is_cut_at_its_bound_with_a_note() {
    let long = "x".repeat(MOST_TEXT);
    let bytes = answer(json!({"nonce": "w0rd", "parts": [long], "links": [], "cut": false}));
    let built = compose(&bytes, &reading()).unwrap();
    assert!(built.text.len() <= MOST_TEXT + 64);
    assert!(
        built
            .text
            .ends_with("[Cut at 4 MiB: the page has more text.]\n")
    );
}

#[test]
fn only_the_marks_are_drawn_as_links() {
    let marks = vec![(10..13, 0), (2..5, 1)];
    let drawn = links_drawn(20, &marks);
    for (at, link) in [
        (0, false),
        (2, true),
        (4, true),
        (5, false),
        (10, true),
        (13, false),
    ] {
        assert_eq!(drawn.at(at) == Some(Highlight::Link), link, "{at}");
    }
}
