//! Tests of Kotlin's rules (ADR 0359): text as its official conventions write it is a fixed point
//! of them, asked as a whole and line by line, new lines, raw strings and comments, what the rules
//! leave to the person, and the answer past the budget.
//!
//! Must not depend on: `buffer` or `editor`; they run on ropes alone.

use std::time::Duration;

use super::tests::{misindented, new_lines, reindented};
use super::{Answer, Budget, Line, Settings, kotlin};
use crate::display_map::TabWidth;
use crate::rope::Rope;
use crate::test_time::costs_its_length;

#[track_caller]
fn fixed(text: &str) {
    assert_eq!(misindented(kotlin, text), [], "{text}");
    // Each line alone too, its anchor looked for from there.
    let rope = Rope::from(text);
    for (row, line) in text.split('\n').enumerate() {
        let answer = kotlin(
            &rope,
            Settings::default(),
            &[Line::Row(row)],
            &mut Budget::new(),
        )[0];
        let written = super::pass::measure(line, TabWidth::default());
        if let Answer::Column(column) = answer
            && !written.blank
        {
            assert_eq!(column, written.column, "line {row} alone: {line}");
        }
    }
}

/// The column of a new line where `|` is in `marked`, or none to keep.
#[track_caller]
fn new_line(marked: &str) -> Option<usize> {
    let at = marked.find('|').expect("a mark");
    let text = marked.replacen('|', "", 1);
    match new_lines(kotlin, &text, &[at])[0] {
        Answer::Column(column) => Some(column),
        Answer::Keep => None,
    }
}

#[test]
fn declarations_go_one_level_in() {
    fixed(
        r#"@file:JvmName("Tides")

package harbour.tides

import kotlin.math.max

/**
 * The high waters.
 */
@Deprecated("since 2.1")
sealed class TideTable<out T : Reading>(
    private val days: List<T>,
    @Suppress("unused")
    val name: String,
    @JvmField
    @Volatile
    var count: Int = 0,
) : Report(),
    Closeable {
    companion object {
        const val MAX_DAYS = 0x1F
    }

    enum class Phase {
        NEAP,
        SPRING {
            override fun next() = NEAP
        };

        abstract fun next(): Phase
    }

    var datum: Double? = null
        private set

    val byName: Map<String, T>
        get() = days.associateBy { it.name }

    val highest: Double
        @JvmName("highest") get() {
            return days.maxOf { it.level }
        }

    constructor(name: String) : this(emptyList(), name) {
        check(name)
    }

    fun <R> all(
        first: R,
        then: (T) -> R,
    ): List<R>
        where R : Any {
        return days.map(then)
    }

    fun top(): Double =
        days.maxOf { it.level }
}

fun last() = 1
"#,
    );
}

#[test]
fn statements_and_what_goes_on() {
    fixed(
        r#"fun main() {
    val total = first +
        second -
        third
    val text = days
        .filter { it.level > 0 }
        ?.map {
            it.name
        }
        ?: "none"
    val whole =
        if (a) {
            b
        } else {
            c
        }
    val part = if (a)
        b
    else
        c
    if (a &&
        b
    ) {
        c()
    } else if (d) {
        e()
    }
    call(
        a,
        b = listOf(
            1,
            2,
        ),
    ) { x, y ->
        x + y
    }
    val narrow =
        @Suppress("UNCHECKED_CAST")
        (a as List<String>)
    when (val found = find()) {
        is Reading if found.level > 0 -> text
        NEAP,
        SPRING ->
            low()
        in days -> {
            high()
        }
        else -> throw IllegalStateException(
            "no tide",
        )
    }
    do {
        a++
    } while (a < 3)
    try {
        a()
    } catch (e: Exception) {
        b()
    } finally {
        c()
    }
    outer@ for (day in days) {
        if (day.level < 0) continue@outer
        return@main
    }
}
"#,
    );
}

#[test]
fn an_else_goes_to_its_own_if() {
    fixed(
        "fun f() {\n    if (a)\n        if (b)\n            c()\n        else\n            d()\n    else if (e)\n        f()\n    else\n        g()\n    h()\n}\n",
    );
    fixed(
        "fun f() {\n    if (a)\n        @Suppress(\"x\")\n        b()\n    else\n        c()\n    d()\n}\n",
    );
}

#[test]
fn a_new_line_goes_where_what_comes_next_would() {
    for (marked, column) in [
        ("class A {|", 4),
        ("class A(|", 4),
        ("class A(|)", 0),
        ("class A(val b: Int,|)", 4),
        ("@Override|", 0),
        ("@A(x = 1)|", 0),
        ("class A(\n    @B|", 4),
        ("import a.b|", 0),
        ("import a.*|", 0),
        ("val x =|", 4),
        ("val x = 1|", 0),
        ("val x: Map<A, B>|", 0),
        ("val x = a +|", 4),
        ("val x = a ?:|", 4),
        ("val x = a!!|", 0),
        ("var x: Int?|", 0),
        ("x++|", 0),
        ("f(a,|", 4),
        ("f { x ->|", 4),
        ("f(a) {|", 4),
        ("if (a)|", 4),
        ("if (a) {|", 4),
        ("if (a) b()\nelse|", 4),
        ("for (a in b)|", 4),
        ("do {\n    a()\n} while (b)|", 0),
        ("when (x) {|", 4),
        ("when (x) {\n    1 ->|", 8),
        ("when (x) {\n    1 -> f()|", 4),
        ("fun f() =|", 4),
        ("fun f(): Int|", 0),
        ("enum class A {\n    B,|", 4),
        ("val c = '{'|", 0),
        ("val c = '\\''|", 0),
        ("val s = \"{ \\\" (\"|", 0),
        ("val s = \"${f(\"{\")}\"|", 0),
        ("val `a {` = 1|", 0),
        ("a() // {|", 0),
        ("f(/* { /* ( */ */|", 4),
    ] {
        assert_eq!(new_line(marked), Some(column), "{marked:?}");
    }
}

#[test]
fn lines_in_a_raw_string_stay_and_a_new_one_follows_them() {
    let text =
        "val x = \"\"\"\n  a {\n        ${f(\"\"\"b\"\"\")} (\n   \"\"\".trimIndent()\nval y = 1";
    assert_eq!(
        reindented(kotlin, text),
        [Some(0), None, None, None, Some(0)]
    );
    assert_eq!(new_line("val x = \"\"\"|"), Some(4));
    assert_eq!(new_line("val x = \"\"\"\n      a {|"), Some(6));
}

/// A comment's `*` lines follow its start; any other, as a drawing's, keeps its place.
#[test]
fn a_comments_lines() {
    let text = "/**\n* a\n     b\n*/\nclass A {\n/* x /* y\n* z */ */\n// z\n}";
    assert_eq!(
        reindented(kotlin, text),
        [
            Some(0),
            Some(1),
            None,
            Some(1),
            Some(0),
            Some(4),
            Some(5),
            Some(4),
            Some(0)
        ]
    );
    assert_eq!(new_line("/*\n     a|"), Some(5));
}

#[test]
fn text_with_no_indentation_is_indented_whole() {
    let text = "class A(\nval b: Int,\n) {\n@B\nfun f() {\nif (a)\nreturn b\n.c()\nwhen (d) {\n1 ->\ng { x ->\nh()\n}\n}\n}\n}";
    assert_eq!(
        reindented(kotlin, text),
        [0, 4, 0, 4, 4, 8, 12, 16, 8, 12, 16, 20, 16, 8, 4, 0].map(Some)
    );
}

/// What only a later line would tell (ADR 0359, "As built").
#[test]
fn what_is_left_to_the_person() {
    // An annotation on a line of its own, of a `get` that comes after it.
    let text = "val a: Int\n    @JvmName(\"a\")\n    get() = 1";
    assert_eq!(misindented(kotlin, text), [(1, 0, 4), (2, 0, 4)]);
}

/// Crafted lines cost their length: brackets past the depth kept, annotations before what may be a
/// `get`, strings, templates and comments that never close, and chains of headers with no body.
#[test]
fn crafted_lines_cost_their_length() {
    for piece in [
        "(",
        "{",
        "}",
        "@a(",
        "@a ",
        "@a get,",
        "[@a get(],",
        "val a;@a get(];",
        "a@",
        "\"${",
        "\"\"\"${",
        "/*",
        "`",
        "if (a) ",
        "else ",
        "do ",
        "if (a) b else ",
        "when {",
        "a -> ",
        "a?.",
    ] {
        let text = |part| {
            let line = piece.repeat(60_000 / piece.len() / part);
            Rope::from(format!("val x = 1\n{line}\n").as_str())
        };
        let answers = costs_its_length(Duration::from_millis(250), piece, text, |rope| {
            let asked = [Line::New(rope.len())];
            kotlin(rope, Settings::default(), &asked, &mut Budget::new())
        });
        assert_eq!(answers.len(), 1);
    }
}

#[test]
fn past_the_budget_a_line_goes_by_the_one_before() {
    for (marked, column) in [("  f {|", 6), ("  f(|)", 2), ("      a|}", 2), ("  a|", 2)] {
        let at = marked.find('|').expect("a mark");
        let rope = Rope::from(marked.replacen('|', "", 1).as_str());
        let mut budget = Budget::with_limit(0);
        let answer = kotlin(&rope, Settings::default(), &[Line::New(at)], &mut budget)[0];
        assert_eq!(answer, Answer::Column(column), "{marked:?}");
    }
    let nested = "(".repeat(300);
    let rope = Rope::from(nested.as_str());
    let line = [Line::New(nested.len())];
    assert_eq!(
        kotlin(&rope, Settings::default(), &line, &mut Budget::new()),
        [Answer::Column(4)]
    );
}
