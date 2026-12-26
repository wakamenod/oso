//! The classes of libraries that a server names with a URI of its own: jdtls's `jdt:` (ADR 0356,
//! step 7), kotlin-lsp's `jar:` and `jrt:` (ADR 0359, step 6). Which URIs are one, how its text is
//! asked for and read, the name a person reads for it, and the place in one that a definition's
//! answer gives. The URI holds paths of this computer, so it is shown and logged nowhere, and it is
//! never read as a path: only the server that gave it gets it back. A description's link to one is
//! its words.
//!
//! Must not depend on: `server`, threads or processes; this reads values.

use serde_json::{Value, json};

use crate::json::string;

use super::located::{Located, items, one};
use super::shown;

/// How a server names the classes of libraries and gives their text. oso holds each as a constant
/// and takes none from a server.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassText {
    /// `jdt://contents/…`, by the request `java/classFileContents`: jdtls (ADR 0356).
    Contents,
    /// `jar:///….jar!/…` and `jrt:///…!/…`, by the command `decompile`: kotlin-lsp (ADR 0359).
    /// It answers about a place in one only while that is open to it.
    Decompile,
}

/// What the URI of a class of jdtls's starts with.
const CONTENTS: &str = "jdt://contents/";
/// And of kotlin-lsp's: in a jar, and in a Java's own modules.
const JAR: &str = "jar:///";
const JRT: &str = "jrt:///";
/// What stands there between the jar, or the Java, and the path in it.
const WITHIN: &str = "!/";
/// kotlin-lsp's command for a text.
const DECOMPILE: &str = "decompile";
/// The longest name of a language read.
const LANGUAGE_BYTES_MAX: usize = 32;

impl ClassText {
    /// Whether `uri` names a class of a library in this way.
    fn names(self, uri: &str) -> bool {
        let formed = match self {
            Self::Contents => uri.starts_with(CONTENTS),
            Self::Decompile => {
                (uri.starts_with(JAR) || uri.starts_with(JRT)) && uri.contains(WITHIN)
            }
        };
        formed && !uri.chars().any(char::is_control)
    }

    /// The first place in a class that the answer `result` names.
    pub(crate) fn place(self, result: &Value) -> Option<Located> {
        let mut places = items(result).iter().filter_map(one);
        places.find(|place| self.names(&place.uri))
    }

    /// The command the server must have declared for this, if it is one.
    pub(crate) fn command(self) -> Option<&'static str> {
        match self {
            Self::Contents => None,
            Self::Decompile => Some(DECOMPILE),
        }
    }

    /// The request for the text of the class at `uri`: its method and its parameters.
    pub(crate) fn request(self, uri: &str) -> (&'static str, Value) {
        match self {
            Self::Contents => ("java/classFileContents", json!({"uri": uri})),
            Self::Decompile => (
                "workspace/executeCommand",
                json!({"command": DECOMPILE, "arguments": [uri]}),
            ),
        }
    }

    /// The text that the request's answer `result` gives, empty for none, and the name of its
    /// language, as a server spells it, empty for one it does not say.
    pub(crate) fn read(self, result: &Value) -> (&str, &str) {
        match self {
            Self::Contents => (result.as_str().unwrap_or_default(), "java"),
            Self::Decompile => {
                let code = result.get("code").and_then(Value::as_str);
                let language = result.get("language");
                let language = language.and_then(|name| string(name, LANGUAGE_BYTES_MAX));
                (code.unwrap_or_default(), language.unwrap_or_default())
            }
        }
    }

    /// Whether a class must be open to the server for an ask about it.
    pub(crate) fn asks_open(self) -> bool {
        self == Self::Decompile
    }
}

/// Whether `uri` names a class of a library, in any way.
pub(super) fn is_class(uri: &str) -> bool {
    ClassText::Contents.names(uri) || ClassText::Decompile.names(uri)
}

/// The name of the class at `uri`, `ArrayList.java (java.base)`: its file and the module or jar it
/// is in, on one line, cut, with its invisible characters as `\u{…}`.
pub(crate) fn class_name(uri: &str) -> String {
    // The path in the jar has no `!/`, but a folder above the jar may.
    let path = if let Some(path) = uri.strip_prefix(CONTENTS) {
        path.split(['?', '#']).next().unwrap_or_default()
    } else if let Some((jar, _)) = (uri.strip_prefix(JAR)).and_then(|uri| uri.rsplit_once(WITHIN)) {
        let folders = jar.rfind('/').map_or(0, |at| at + 1);
        uri.get(JAR.len() + folders..).unwrap_or_default()
    } else {
        uri.rsplit_once(WITHIN).map_or("", |(_, path)| path)
    };
    let mut parts = path.split('/').map(decoded);
    let within = parts.next().unwrap_or_default();
    let within = within.strip_suffix('!').unwrap_or(&within);
    let file = parts.next_back().filter(|file| !file.is_empty());
    let file = file.unwrap_or_else(|| "class".to_owned());
    shown(&if within.is_empty() {
        file
    } else {
        format!("{file} ({within})")
    })
}

/// The schemes of the links that are their words alone: those of classes, and `command:`, which
/// asks an editor to run a command, as kotlin-lsp's links to classes do.
const DROPPED: [&str; 4] = ["jdt:", "jar:", "jrt:", "command:"];

/// Whether the link's target at the start of `target` is of a scheme in [`DROPPED`].
fn is_dropped(target: &str) -> bool {
    let address = target.trim_start_matches('<').as_bytes();
    DROPPED.iter().any(|scheme| {
        (address.get(..scheme.len()))
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme.as_bytes()))
    })
}

/// `markdown` with each link of a scheme in [`DROPPED`] as its words alone: the address is long,
/// holds paths of this computer, and opens nothing. One cut off before its end goes up to its
/// line's.
pub(super) fn without_class_links(markdown: String) -> String {
    let mut rest = markdown.as_str();
    let mut out = String::new();
    while let Some(at) = rest.find("](") {
        let (words, target) = (&rest[..at], &rest[at + 2..]);
        if !is_dropped(target) {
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
            (
                "jar:///a/.gradle/b%20c/kotlin-stdlib-2.5.0.jar!/kotlin/io/ConsoleKt.class",
                "ConsoleKt.class (kotlin-stdlib-2.5.0.jar)",
            ),
            ("jar:///odd!/a#b/c%20d.jar!/B.kt", "B.kt (c d.jar)"),
            ("jar:///C:/m.jar!/", "class (m.jar)"),
            (
                "jrt:///opt/jdk/Home!/java.base/java/util/ArrayList.class",
                "ArrayList.class (java.base)",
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
            (
                "From: [`a.B`](command:x.go?%5B%22jar%3A%2F%2F%2Fopt%22%2C3%5D)\n[C](jar:///c.jar!/C) [D](JRT:///d!/m/D)",
                "From: `a.B`\nC D",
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
    fn only_a_uri_of_the_server_s_own_form_is_a_class() {
        let contents = "jdt://contents/java.base/java.lang/String.java?=p";
        let jar = "jar:///a/m.jar!/p/A.class";
        let jrt = "jrt:///opt/jdk!/java.base/java/lang/String.class";
        for uri in [contents, jar, jrt] {
            let of = |way: ClassText| way.names(uri);
            assert_eq!(of(ClassText::Contents), uri == contents, "{uri}");
            assert_eq!(of(ClassText::Decompile), uri != contents, "{uri}");
            assert!(is_class(uri), "{uri}");
        }
        for uri in [
            "file:///a/B.java",
            "jdt:",
            "jdt://other/a",
            "JDT://contents/a",
            "jdt://contents/a\nb",
            "http://contents/a",
            "file:///a/m.jar!/p/A.class",
            "jar:file:///a/m.jar!/p/A.class",
            "jar://host/m.jar!/p/A.class",
            "jar:///a/m.jar",
            "jrt:///a\u{7}!/p/A.class",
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
            at("jar:///m.jar!/p/A.class"),
            at("jdt://contents/m/p/A.java"),
            at("jdt://contents/m/p/B.java")
        ]);
        let place = |way: ClassText, answer: &Value| way.place(answer).map(|place| place.uri);
        let found = ClassText::Contents.place(&answer).unwrap();
        assert_eq!(
            (found.uri.as_str(), found.start.line),
            ("jdt://contents/m/p/A.java", 3)
        );
        assert_eq!(
            place(ClassText::Decompile, &answer).unwrap(),
            "jar:///m.jar!/p/A.class"
        );
        let alone = at("jdt://contents/m/p/B.java");
        assert_eq!(
            place(ClassText::Contents, &alone).unwrap(),
            "jdt://contents/m/p/B.java"
        );
        assert_eq!(place(ClassText::Decompile, &alone), None);
        assert_eq!(
            place(ClassText::Contents, &json!([at("file:///a.java")])),
            None
        );
        assert_eq!(place(ClassText::Contents, &Value::Null), None);
    }

    #[test]
    fn a_text_is_read_as_its_server_gives_it() {
        assert_eq!(
            ClassText::Contents.read(&json!("class A {}")),
            ("class A {}", "java")
        );
        for (answer, read) in [
            (
                json!({"code": "class A", "language": "kotlin"}),
                ("class A", "kotlin"),
            ),
            (json!({"code": "class A"}), ("class A", "")),
            (json!({"language": "kotlin"}), ("", "kotlin")),
            (json!("class A"), ("", "")),
            (Value::Null, ("", "")),
        ] {
            assert_eq!(ClassText::Decompile.read(&answer), read, "{answer}");
        }
    }
}
