//! Tests of Kotlin (ADR 0359): its captures, strings and the code in them, words that are keywords
//! in some places only, comments, its fences, the code the grammar does not know, and the odd
//! texts its parser is slow on, which the limits stop. Its definitions are in `defuns`' tests, and
//! the crafted nesting of every grammar is `crafted`'s.
//!
//! Must not depend on: the worker; these call a document directly.

use std::time::Duration;

use oso_core::rope::Rope;
use oso_core::syntax::Highlight::{
    self, Comment, Constant, Function, Keyword, Macro, Property, String, Type,
};
use oso_core::syntax::Splice;

use super::highlight_tests::{assert_runs, highlighted, runs};
use super::lisp_lua_tests::bytes_read;
use super::{Document, Failure, Highlighted, Parsed, wall};
use crate::language::Language;
use crate::queries::Queries;

#[track_caller]
fn assert_kotlin(text: &str, expected: &[(&str, Highlight)]) {
    assert_runs(&runs(&highlighted(Language::Kotlin, text)), expected);
}

#[test]
fn kotlin_declarations() {
    assert_kotlin(
        "#!/usr/bin/env kotlin\n\
         @file:JvmName(\"A\")\n\
         package my.app\n\
         import a.B as C\n\
         import a.max as most\n\
         @Suppress(\"b\") sealed interface Shape<in T : Number> : a.Base<T> where T : Any\n",
        &[
            ("#!/usr/bin/env kotlin", Comment),
            ("@file", Macro),
            ("JvmName", Macro),
            ("\"A\"", String),
            ("package", Keyword),
            ("import", Keyword),
            ("as", Keyword),
            ("C", Type),
            ("import", Keyword),
            ("as", Keyword),
            ("@Suppress", Macro),
            ("\"b\"", String),
            ("sealed", Keyword),
            ("interface", Keyword),
            ("Shape", Type),
            ("in", Keyword),
            ("T", Type),
            ("Number", Type),
            ("Base", Type),
            ("T", Type),
            ("where", Keyword),
            ("T", Type),
            ("Any", Type),
        ],
    );
}

#[test]
fn kotlin_classes_and_functions() {
    assert_kotlin(
        "data class Point(val x: Int = 1, private var name: String?) : Base(x), Drawn by other {\n  \
           constructor(a: Int) : this(a, null)\n  \
           init { check(x) }\n  \
           val area: Double\n    \
             get() = 2.5e3\n  \
           companion object { const val MAX_SIZE = 10_000L }\n\
         }\n\
         enum class Color { RED, Green }\n\
         typealias Handler = (Int) -> Unit\n\
         context(log: Log) fun <T> List<T>.last(vararg a: T): T = a\n",
        &[
            ("data", Keyword),
            ("class", Keyword),
            ("Point", Type),
            ("val", Keyword),
            ("x", Property),
            ("Int", Type),
            ("1", Constant),
            ("private", Keyword),
            ("var", Keyword),
            ("name", Property),
            ("String", Type),
            ("Base", Type),
            ("Drawn", Type),
            ("by", Keyword),
            ("constructor", Keyword),
            ("Int", Type),
            ("this", Keyword),
            ("null", Constant),
            ("init", Keyword),
            ("check", Function),
            ("val", Keyword),
            ("area", Property),
            ("Double", Type),
            ("get", Keyword),
            ("2.5e3", Constant),
            ("companion", Keyword),
            ("object", Keyword),
            ("const", Keyword),
            ("val", Keyword),
            ("MAX_SIZE", Constant),
            ("10_000L", Constant),
            ("enum", Keyword),
            ("class", Keyword),
            ("Color", Type),
            ("RED", Constant),
            ("Green", Constant),
            ("typealias", Keyword),
            ("Handler", Type),
            ("Int", Type),
            ("Unit", Type),
            ("context", Keyword),
            ("Log", Type),
            ("fun", Keyword),
            ("T", Type),
            ("List", Type),
            ("T", Type),
            ("last", Function),
            ("vararg", Keyword),
            ("T", Type),
            ("T", Type),
        ],
    );
}

#[test]
fn kotlin_statements() {
    assert_kotlin(
        "fun main() {\n  \
           val (a, b) = Point(1, null)\n  \
           outer@ for (i in 0 until 10) if (i !in x) continue@outer else break\n  \
           val s = when (a) { is Int, in 1..2 -> this@Main; else -> throw Error('c') } ?: return\n  \
           try { a?.b!!.c(name = 0x1F) } catch (e: Failure) { return@main }\n  \
           list.map { it as? Int }.forEach(::println)\n  \
           `odd name`()\n  \
           Color.RED.rgb\n\
         }\n",
        &[
            ("fun", Keyword),
            ("main", Function),
            ("val", Keyword),
            ("Point", Type),
            ("1", Constant),
            ("null", Constant),
            ("outer@", Property),
            ("for", Keyword),
            ("in", Keyword),
            ("0", Constant),
            ("until", Function),
            ("10", Constant),
            ("if", Keyword),
            ("in", Keyword),
            ("continue@", Keyword),
            ("outer", Property),
            ("else", Keyword),
            ("break", Keyword),
            ("val", Keyword),
            ("when", Keyword),
            ("is", Keyword),
            ("Int", Type),
            ("in", Keyword),
            ("1", Constant),
            ("2", Constant),
            ("this@", Keyword),
            ("Main", Type),
            ("else", Keyword),
            ("throw", Keyword),
            ("Error", Type),
            ("'c'", String),
            ("return", Keyword),
            ("try", Keyword),
            ("b", Property),
            ("c", Function),
            ("name", Property),
            ("0x1F", Constant),
            ("catch", Keyword),
            ("Failure", Type),
            ("return@", Keyword),
            ("main", Property),
            ("map", Function),
            ("as?", Keyword),
            ("Int", Type),
            ("forEach", Function),
            ("println", Function),
            ("`odd name`", Function),
            ("Color", Type),
            ("RED", Constant),
            ("rgb", Property),
        ],
    );
}

/// The grammar hides a string's quotes: the string is one whole, less the code in it.
#[test]
fn the_code_in_a_kotlin_string_is_code() {
    assert_kotlin(
        "val a = \"x ${b.c(1) + d} $e \\$f ${if (g) \"h\" else \"\"}\"\n\
         val i = \"\"\"j \"k\" $l\n  ${m}\"\"\"\n\
         val n = $$\"\"\"$o $$p\"\"\"\n",
        &[
            ("val", Keyword),
            ("\"x ", String),
            ("c", Function),
            ("1", Constant),
            (" ", String),
            (" \\$f ", String),
            ("if", Keyword),
            ("\"h\"", String),
            ("else", Keyword),
            ("\"\"", String),
            ("\"", String),
            ("val", Keyword),
            ("\"\"\"j \"k\" ", String),
            ("  ", String),
            ("\"\"\"", String),
            ("val", Keyword),
            ("$$\"\"\"$o ", String),
            ("\"\"\"", String),
        ],
    );
}

/// A word such as `data` or `get` is a keyword only where Kotlin reads it as one.
#[test]
fn kotlins_soft_keywords_are_names_too() {
    assert_kotlin(
        "val data = open(value)\nval inner = data.get(set)\n",
        &[
            ("val", Keyword),
            ("open", Function),
            ("val", Keyword),
            ("get", Function),
        ],
    );
}

#[test]
fn nothing_inside_a_kotlin_comment_is_captured() {
    assert_kotlin(
        "/* a /* 'b' class C */ \"d\" */ val x = 1 // val 'y' 2\n/** [Z] @param x */\nval w = 1\n",
        &[
            ("/* a /* 'b' class C */ \"d\" */", Comment),
            ("val", Keyword),
            ("1", Constant),
            ("// val 'y' 2", Comment),
            ("/** [Z] @param x */", Comment),
            ("val", Keyword),
            ("1", Constant),
        ],
    );
}

#[test]
fn kotlin_fences_take_its_grammar() {
    for tag in ["kotlin", "Kotlin", "kt", "kts"] {
        let text = format!("Text.\n\n```{tag}\nval a = f(\"b\") // c\n```\n");
        assert_runs(
            &runs(&highlighted(Language::Markdown, &text)),
            &[
                ("val", Keyword),
                ("f", Function),
                ("\"b\"", String),
                ("// c", Comment),
            ],
        );
    }
}

/// Crafted text the parser is not slow on is read a bounded number of times.
#[test]
fn crafted_kotlin_is_read_a_bounded_number_of_times() {
    const BYTES: usize = 8 << 10;
    for atom in [
        "@",
        "@A(",
        "/*",
        "\"",
        "\"\"\"",
        "\"$a",
        "\"${",
        "'",
        "`",
        "a<",
        "{",
        "(",
        "a.",
        "/**/\n",
        "class A\n@B(",
        "a()\n@B(",
    ] {
        let text = atom.repeat(BYTES / atom.len());
        let read = bytes_read(Language::Kotlin, &text);
        assert!(
            read <= 16 * text.len(),
            "{atom:?}: {read} bytes read for {}",
            text.len()
        );
    }
}

/// Highlights `document` in the worker's slices until it is done or stopped.
fn run(document: &mut Document) -> Highlighted {
    let mut queries = Queries::new();
    loop {
        match document.highlight(&mut queries, &[], Duration::from_millis(20), wall) {
            Highlighted::Paused => continue,
            done => return done,
        }
    }
}

/// The odd texts Kotlin's parser is slow on (ADR 0359): the limits stop each, here far shorter
/// ones than the worker's. The text stays plain, and an edit starts no new try.
#[test]
fn the_limits_stop_kotlins_slow_texts() {
    let short = Duration::from_millis(200);
    let stopped = Highlighted::Failed(Failure::TooSlow);
    let slow = "+;".repeat(4 << 10);
    for text in [
        slow.clone(),
        "a@}".repeat(2 << 10),
        "a()\n@B(return@".repeat(18 << 10),
    ] {
        let mut document = Document::new(Language::Kotlin, Rope::from(text.as_str()));
        document.limits = (short, short, short);
        assert_eq!(run(&mut document), stopped, "{:?}", &text[..8]);
        let splice = Splice {
            start: 0,
            old_len: 0,
            new_len: 1,
        };
        document.edit(&[splice], &Rope::from(format!("x{text}").as_str()));
        assert_eq!(run(&mut document), stopped, "{:?}", &text[..8]);
        let highlights = document.highlights();
        assert_eq!(highlights.runs(0..text.len()).count(), 1);
        assert_eq!(highlights.at(0), None);
    }
    // In a fence, that fence alone stays plain: a piece too slow for any slice.
    let text = format!("# T\n\n```kotlin\n{slow}\n```\n");
    let mut document = Document::new(Language::Markdown, Rope::from(text.as_str()));
    assert_eq!(run(&mut document), Highlighted::Done);
    assert!(document.highlights().at(0).is_some(), "the heading");
    assert_eq!(document.highlights().at(text.find("+;").unwrap()), None);
}

/// A run of `$` makes the scanner read on to the end from each (ADR 0359): the parser's own time
/// is small, so a line of the longest highlighted is still in colour.
#[test]
fn a_long_run_of_dollars_in_kotlin_is_still_highlighted() {
    let text = format!("val a = 1\n{}\n", "$".repeat(8 << 10));
    let mut document = Document::new(Language::Kotlin, Rope::from(text.as_str()));
    assert_eq!(run(&mut document), Highlighted::Done);
    assert_eq!(document.highlights().at(0), Some(Keyword));
}

/// Annotations with arguments above generic functions, which the parser reads two ways: it compares
/// the two trees, and oso's copy of tree-sitter passes over what they share (`patches/README.md`).
/// Without that, half a megabyte took more than the first parse's limit.
#[test]
fn many_annotated_functions_in_kotlin_are_parsed_in_time() {
    let function = "@Since(\"1.4\")\n@OptIn(a.Inference::class)\n@Chosen\n@a.Named(\"mapAll\")\n\
                    inline fun <T, R> Array<out T>.map(to: (T) -> List<R>): List<R> {\n    \
                    return all(to)\n}\n\n";
    let text = function.repeat((512 << 10) / function.len());
    let mut document = Document::new(Language::Kotlin, Rope::from(text.as_str()));
    let done = document.parse(Duration::from_secs(60), || None);
    assert_eq!(done, Parsed::Done);
}
