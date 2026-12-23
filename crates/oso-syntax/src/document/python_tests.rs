//! Tests of Python (ADR 0347): its captures, strings with code in them, words that are keywords
//! only in places, its fences, and what oso's copy of tree-sitter-python changes. Its definitions
//! are in `defuns`' tests, and the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};

use super::Document;
use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use crate::language::Language;

/// Every byte of the first `part` of `text` is `highlight`, or plain.
#[track_caller]
fn assert_all(document: &Document, text: &str, part: &str, highlight: Option<Highlight>) {
    let at = text.find(part).expect("a part of the text");
    let classes: Vec<_> = (at..at + part.len())
        .map(|byte| document.highlights().at(byte))
        .collect();
    assert!(
        classes.iter().all(|class| *class == highlight),
        "{part:?} as {highlight:?}: {classes:?}"
    );
}

const PYTHON: &str = "#!/usr/bin/env python3\n\
    from a.b import c as d\n\
    LIMIT_2 = 0xFF\n\
    @dataclass(frozen=True)\n\
    @app.route(\"/\")\n\
    class Store(Base, metaclass=Meta):\n    \
        \"\"\"A doc.\n\n    More.\n    \"\"\"\n    \
        count: int = 0\n    \
        async def load(self, urls: list[str], *rest) -> a.Path | None:\n        \
            if x is not None and y not in z: raise ValueError(...)\n        \
            data = await self.fetch(urls, size=1.5)\n        \
            return [Path(i) for i in data.items if not i]  # done\n";

/// What the grammar and the query make of [`PYTHON`].
const PYTHON_RUNS: [(&str, Highlight); 45] = [
    ("#!/usr/bin/env python3", Comment),
    ("from", Keyword),
    ("import", Keyword),
    ("as", Keyword),
    ("LIMIT_2", Constant),
    ("0xFF", Constant),
    ("@dataclass", Macro),
    ("frozen", Property),
    ("True", Constant),
    ("@", Macro),
    ("route", Macro),
    ("\"/\"", String),
    ("class", Keyword),
    ("Store", Type),
    ("Base", Type),
    ("metaclass", Property),
    ("Meta", Type),
    ("\"\"\"A doc.", String),
    ("    More.", String),
    ("    \"\"\"", String),
    ("int", Type),
    ("0", Constant),
    ("async", Keyword),
    ("def", Keyword),
    ("load", Function),
    ("list", Type),
    ("str", Type),
    ("Path", Type),
    ("None", Constant),
    ("if", Keyword),
    ("is not", Keyword),
    ("and", Keyword),
    ("not in", Keyword),
    ("raise", Keyword),
    ("ValueError", Type),
    ("...", Constant),
    ("await", Keyword),
    ("fetch", Function),
    ("size", Property),
    ("1.5", Constant),
    ("return", Keyword),
    ("for", Keyword),
    ("in", Keyword),
    ("items", Property),
    ("# done", Comment),
];

#[test]
fn python_captures() {
    let document = highlighted(Language::Python, PYTHON);
    assert_runs(&runs(&document), &PYTHON_RUNS);
    // Variables, parameters, `self`, operators and punctuation are plain.
    for part in ["self", "urls", "rest", "data = ", "->"] {
        assert_all(&document, PYTHON, part, None);
    }
}

#[test]
fn the_code_in_an_f_string_is_code() {
    let text = "a = f\"x {name} {{y}} {g(1)!r:>{w}} \\n z\" + rb'\\d{2}'\n";
    let document = highlighted(Language::Python, text);
    assert_all(&document, text, "f\"x ", Some(String));
    assert_all(&document, text, "name", None);
    assert_all(&document, text, "{{y}}", Some(String));
    assert_all(&document, text, "g", Some(Function));
    assert_all(&document, text, "1", Some(Constant));
    assert_all(&document, text, " \\n z\"", Some(String));
    assert_all(&document, text, "rb'\\d{2}'", Some(String));
}

#[test]
fn soft_keywords_are_names_elsewhere() {
    let text = "match a:\n    case B(c=1): pass\ntype D = int\nmatch = case + type\n";
    let document = highlighted(Language::Python, text);
    for part in ["match a", "case B", "type D"] {
        assert_all(
            &document,
            text,
            part.split(' ').next().unwrap(),
            Some(Keyword),
        );
    }
    let names = text.rfind("match").unwrap();
    assert!((names..text.len()).all(|at| document.highlights().at(at).is_none()));
    let text = "print(a)\nexec(b)\n";
    let document = highlighted(Language::Python, text);
    assert_all(&document, text, "print", Some(Function));
    assert_all(&document, text, "exec", Some(Function));
}

#[test]
fn python_fences_take_its_grammar() {
    for tag in ["python", "py", "Python3"] {
        let text = format!("Text.\n\n```{tag}\nif f(1): pass  # c\n```\n");
        let runs = runs(&highlighted(Language::Markdown, &text));
        assert_runs(
            &runs,
            &[
                ("if", Keyword),
                ("f", Function),
                ("1", Constant),
                ("pass", Keyword),
                ("# c", Comment),
            ],
        );
    }
}

/// Blocks nested past what the scanner has room to save: tree-sitter-python 0.25.0 as published
/// wrote past its buffer, and the process ended (oso's copy). Some open strings make each parity
/// of the room left.
#[test]
fn blocks_nested_past_the_scanners_room_are_read() {
    use std::fmt::Write as _;
    for open in ["", "f\"{", "f'{f\"{"] {
        let mut text = std::string::String::new();
        for depth in 0..600 {
            writeln!(text, "{}if a:", " ".repeat(depth)).unwrap();
        }
        writeln!(text, "{}{open}b", " ".repeat(600)).unwrap();
        let document = highlighted(Language::Python, &text);
        assert_all(&document, &text, "if", Some(Keyword));
    }
}

/// The crafted texts that made tree-sitter-python 0.25.0's scanner read on to the end from every
/// line, 32 KiB each: oso's copy reads 4,096 characters of comments ahead, so a byte about 2,048
/// times at most, where the scanner as published read it 4,096 times or more, and twice as many in
/// a text twice as long.
#[test]
fn crafted_python_is_read_a_bounded_number_of_times() {
    const BYTES: usize = 32 << 10;
    let deep: std::string::String = (0..100)
        .map(|depth| format!("{}if a:\n", " ".repeat(depth)))
        .collect();
    for (start, atom) in [
        ("a = 1\n", "#\n"),
        ("a = 1\n", "# b\n"),
        (deep.as_str(), "#\n"),
        ("a = 1\n", "\\\n"),
    ] {
        let text = format!("{start}{}", atom.repeat(BYTES / atom.len()));
        let read = bytes_read(Language::Python, &text);
        assert!(
            read <= 2_100 * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
}

/// A block ends where the next statement starts, with a few comments between and with more than
/// the scanner looks past (oso's copy).
#[test]
fn a_block_ends_after_any_length_of_comments() {
    for count in [2, 2000] {
        let text = format!("def f():\n    a\n{}b = 1\n", "# c\n".repeat(count));
        let document = highlighted(Language::Python, &text);
        let defuns: Vec<_> = document.defuns().iter().collect();
        assert_eq!(defuns.len(), 1);
        assert!(defuns[0].range.end < text.len() - "b = 1\n".len() + 1);
        assert_all(&document, &text, "b =", None);
    }
}
