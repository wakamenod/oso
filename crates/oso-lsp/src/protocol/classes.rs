//! The classes of libraries that jdtls names with a `jdt:` URI (ADR 0356, step 7): which URIs are
//! one, the name a person reads for it, and the place in one that a definition's answer gives. The
//! URI holds paths of this computer, so it is shown and logged nowhere, and it is never read as a
//! path: only the server that gave it gets it back. A description's link to one is its words.
//!
//! Must not depend on: `server`, threads or processes; this reads values.

use serde_json::Value;

use super::located::{Located, items, one};
use super::shown;

/// What the URI of a class starts with.
const CLASS: &str = "jdt://contents/";

/// Whether `uri` names a class of a library.
pub(super) fn is_class(uri: &str) -> bool {
    uri.starts_with(CLASS) && !uri.chars().any(char::is_control)
}

/// The first place in a class that the answer `result` names.
pub(crate) fn class_place(result: &Value) -> Option<Located> {
    let mut places = items(result).iter().filter_map(one);
    places.find(|place| is_class(&place.uri))
}

/// The name of the class at `uri`, `ArrayList.java (java.base)`: its file and the module or jar it
/// is in, on one line, cut, with its invisible characters as `\u{…}`.
pub(crate) fn class_name(uri: &str) -> String {
    let path = uri.strip_prefix(CLASS).unwrap_or_default();
    let path = path.split(['?', '#']).next().unwrap_or_default();
    let mut parts = path.split('/').map(decoded);
    let within = parts.next().unwrap_or_default();
    let file = parts.next_back().filter(|file| !file.is_empty());
    let file = file.unwrap_or_else(|| "class".to_owned());
    shown(&if within.is_empty() {
        file
    } else {
        format!("{file} ({within})")
    })
}

/// `markdown` with each link to a `jdt:` address as its words alone: the address is long, holds
/// paths of this computer, and opens nothing. One cut off before its end goes up to its line's.
pub(super) fn without_class_links(markdown: String) -> String {
    let mut rest = markdown.as_str();
    let mut out = String::new();
    while let Some(at) = rest.find("](") {
        let (words, target) = (&rest[..at], &rest[at + 2..]);
        let address = target.trim_start_matches('<').as_bytes();
        if !(address.get(..4)).is_some_and(|scheme| scheme.eq_ignore_ascii_case(b"jdt:")) {
            out.push_str(&rest[..at + 2]);
            rest = target;
            continue;
        }
        out.push_str(words);
        if let Some(open) = opener(&out) {
            out.remove(open);
        }
        rest = &target[target_len(target)..];
    }
    if rest.len() == markdown.len() {
        return markdown;
    }
    out.push_str(rest);
    out
}

/// Where the `[` is that a `]` after `text` closes, on its last line.
fn opener(text: &str) -> Option<usize> {
    let mut closed = 0;
    for (at, byte) in text.bytes().enumerate().rev() {
        match byte {
            b'\n' => return None,
            b']' => closed += 1,
            b'[' if closed == 0 => return Some(at),
            b'[' => closed -= 1,
            _ => {}
        }
    }
    None
}

/// The length of a link's target at the start of `text`, with the `)` that closes it, or up to
/// the line's end.
fn target_len(text: &str) -> usize {
    let mut open = 0;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'\n' => return at,
            b'(' => open += 1,
            b')' if open == 0 => return at + 1,
            b')' => open -= 1,
            _ => {}
        }
    }
    text.len()
}

/// `part` with each `%XX` as its byte, what is no UTF-8 replaced.
fn decoded(part: &str) -> String {
    let hex = |byte: Option<&u8>| byte.and_then(|&byte| char::from(byte).to_digit(16));
    let bytes = part.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        let pair = (hex(bytes.get(at + 1)), hex(bytes.get(at + 2)));
        if let (b'%', (Some(high), Some(low))) = (byte, pair) {
            out.push(u8::try_from(high * 16 + low).unwrap_or(b'?'));
            at += 3;
        } else {
            out.push(byte);
            at += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_class_is_named_by_its_file_and_its_module_or_jar() {
        for (uri, name) in [
            (
                "jdt://contents/java.base/java.util/ArrayList.java?=p/%5C/opt%5C/jrt-fs.jar",
                "ArrayList.java (java.base)",
            ),
            (
                "jdt://contents/a%20b.jar/priv/%E3%81%82.class#x",
                "\u{3042}.class (a b.jar)",
            ),
            ("jdt://contents/", "class"),
            ("jdt://contents/m.jar", "class (m.jar)"),
            (
                "jdt://contents/m/p/A%0A%E2%80%AE%zz%.java",
                "A \\u{202e}%zz%.java (m)",
            ),
        ] {
            assert_eq!(class_name(uri), name, "{uri}");
        }
    }

    #[test]
    fn a_link_to_a_class_is_its_words() {
        for (markdown, words) in [
            (
                "Source: *[Java 26 (module: java.base)](jdt://contents/java.base/A.class?=p/%5C/opt#2)*\n",
                "Source: *Java 26 (module: java.base)*\n",
            ),
            // Brackets in the words, parentheses in the address, a title, `<…>`, capitals.
            (
                "a [get(Object[] b)](jdt://c/A(B).class) c",
                "a get(Object[] b) c",
            ),
            ("[A](jdt://c/A \"in (b)\"), [B](<JDT://c/B>)", "A, B"),
            // Other links stay, before, between and after.
            (
                "[a](https://a.b) [A](jdt://c/A) [b](file:///b) [B](jdt:B) [c](d)",
                "[a](https://a.b) A [b](file:///b) B [c](d)",
            ),
            // Cut off, or with no `[` before it.
            ("[A](jdt://c/A", "A"),
            ("[A](jdt://c/A\nb](jdt:x) c", "A\nb c"),
            ("](jdt:", ""),
            (
                "\u{3042}[\u{3044}](jdt:\u{3046})\u{3048}",
                "\u{3042}\u{3044}\u{3048}",
            ),
            (
                "no links: jdt, a[0](1), [jdt](x)",
                "no links: jdt, a[0](1), [jdt](x)",
            ),
        ] {
            assert_eq!(
                without_class_links(markdown.to_owned()),
                words,
                "{markdown}"
            );
        }
    }

    #[test]
    fn only_a_uri_of_a_class_s_contents_is_one() {
        assert!(is_class(
            "jdt://contents/java.base/java.lang/String.java?=p"
        ));
        for uri in [
            "file:///a/B.java",
            "jdt:",
            "jdt://other/a",
            "JDT://contents/a",
            "jdt://contents/a\nb",
            "http://contents/a",
        ] {
            assert!(!is_class(uri), "{uri}");
        }
    }

    #[test]
    fn the_first_class_of_an_answer_is_its_place() {
        let range =
            json!({"start": {"line": 3, "character": 1}, "end": {"line": 3, "character": 2}});
        let at = |uri: &str| json!({"uri": uri, "range": range});
        let answer = json!([
            at("file:///a.java"),
            at("jdt://contents/m/p/A.java"),
            at("jdt://contents/m/p/B.java")
        ]);
        let place = class_place(&answer).unwrap();
        assert_eq!(
            (place.uri.as_str(), place.start.line),
            ("jdt://contents/m/p/A.java", 3)
        );
        assert_eq!(
            class_place(&at("jdt://contents/m/p/B.java")).unwrap().uri,
            "jdt://contents/m/p/B.java"
        );
        assert!(class_place(&json!([at("file:///a.java")])).is_none());
        assert!(class_place(&Value::Null).is_none());
    }
}
