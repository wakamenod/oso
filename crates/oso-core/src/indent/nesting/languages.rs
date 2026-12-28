//! The languages of brackets and tags (ADR 0164): the dialect each is read in, and the lines that are
//! anchors in it.
//!
//! Must not depend on: `buffer`; it reads a line's first bytes.

use super::super::pass::starts_with_word;
use super::{Dialect, Language};

/// CSS: anchors are the rules and at-rules that start at column 0.
pub(in crate::indent) struct Css;

impl Language for Css {
    const DIALECT: Dialect = Dialect::Css;

    fn is_anchor(line: &[u8]) -> bool {
        matches!(
            line.first(),
            Some(b'a'..=b'z' | b'A'..=b'Z' | b'.' | b'#' | b'@' | b':' | b'[' | b'}' | b'&')
        )
    }
}

/// JSON: the document's own bracket at column 0 is its only anchor.
pub(in crate::indent) struct Json;

impl Language for Json {
    const DIALECT: Dialect = Dialect::Json;

    fn is_anchor(line: &[u8]) -> bool {
        matches!(line.first(), Some(b'{' | b'['))
    }
}

/// The words a JavaScript or TypeScript line starts with at column 0 that make it an anchor,
/// beside `@` and `}`.
const SCRIPT_WORDS: [&[u8]; 14] = [
    b"import",
    b"export",
    b"function",
    b"class",
    b"const",
    b"let",
    b"var",
    b"interface",
    b"type",
    b"enum",
    b"declare",
    b"namespace",
    b"async",
    b"abstract",
];

fn is_script_anchor(line: &[u8]) -> bool {
    match line.first() {
        Some(b'}' | b'@') => true,
        Some(b'a'..=b'v') => SCRIPT_WORDS.iter().any(|word| starts_with_word(line, word)),
        _ => false,
    }
}

/// TypeScript, with no JSX.
pub(in crate::indent) struct TypeScript;

impl Language for TypeScript {
    const DIALECT: Dialect = Dialect::Script { jsx: false };

    fn is_anchor(line: &[u8]) -> bool {
        is_script_anchor(line)
    }
}

/// JavaScript and TSX, with JSX.
pub(in crate::indent) struct JavaScript;

impl Language for JavaScript {
    const DIALECT: Dialect = Dialect::Script { jsx: true };

    fn is_anchor(line: &[u8]) -> bool {
        is_script_anchor(line)
    }
}

/// The words a Go line starts with at column 0 that make it an anchor, beside `}` and `)`.
const GO_WORDS: [&[u8]; 6] = [b"func", b"type", b"var", b"const", b"import", b"package"];

/// Go.
pub(in crate::indent) struct Go;

impl Language for Go {
    const DIALECT: Dialect = Dialect::Go;

    fn is_anchor(line: &[u8]) -> bool {
        matches!(line.first(), Some(b'}' | b')'))
            || GO_WORDS.iter().any(|word| starts_with_word(line, word))
    }
}

/// HTML: an element's tag, an end tag or a doctype at column 0 is an anchor.
pub(in crate::indent) struct Html;

impl Language for Html {
    const DIALECT: Dialect = Dialect::Html;

    fn is_anchor(line: &[u8]) -> bool {
        line.first() == Some(&b'<')
            && matches!(line.get(1), Some(b'a'..=b'z' | b'A'..=b'Z' | b'/' | b'!'))
    }
}

/// A Vue component (ADR 0367): its parts' tags are its anchors, as a part's code is another language.
pub(in crate::indent) struct Vue;

impl Language for Vue {
    const DIALECT: Dialect = Dialect::Html;
    const VUE: bool = true;

    fn is_anchor(line: &[u8]) -> bool {
        line.strip_prefix(b"<")
            .is_some_and(|after| crate::vue::tag_at(after).is_some())
    }
}

/// The HTML of a Blade template (ADR 0372), with its Blade taken out by [`super::super::blade`].
pub(in crate::indent) struct Template;

impl Language for Template {
    const DIALECT: Dialect = Dialect::Html;
    const BLADE: bool = true;

    fn is_anchor(line: &[u8]) -> bool {
        Html::is_anchor(line)
    }
}
