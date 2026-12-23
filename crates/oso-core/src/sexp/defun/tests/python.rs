//! Tests of motion by Python's defuns, which end by indentation (ADR 0347).
//!
//! Must not depend on: `window` or `word`.

use super::*;

#[test]
fn a_python_defun_ends_by_its_indentation() {
    let end = |case| go(Table::Python, case, END, 1);
    // Before the blank lines and the comment above what follows.
    assert_eq!(
        end("def a():\n    |b()\n\n    # In a.\n    c()\n\n\n# Of d.\nd()\n"),
        "def a():\n    b()\n\n    # In a.\n    c()\n|\n\n# Of d.\nd()\n"
    );
    // A comment to the left of the body ends nothing.
    assert_eq!(
        end("def a():\n    |b()\n# Off.\n    c()\nd()\n"),
        "def a():\n    b()\n# Off.\n    c()\n|d()\n"
    );
    // Lines in brackets and after a backslash start no statement.
    assert_eq!(
        end("def a(\n    |b,\n) -> C:\n    d = [\n1,\n]\n    e = 1 + \\\n2\n    f()\ng()\n"),
        "def a(\n    b,\n) -> C:\n    d = [\n1,\n]\n    e = 1 + \\\n2\n    f()\n|g()\n"
    );
    // A bracket in a string or a comment is not one.
    assert_eq!(
        end("def a():\n    |b = '('  # (\nc()\n"),
        "def a():\n    b = '('  # (\n|c()\n"
    );
    // Nor does a backslash in a comment join the next line, as one of code does over a `\r`.
    assert_eq!(
        end("def a():\n    |b()  # c\\\nd()\n"),
        "def a():\n    b()  # c\\\n|d()\n"
    );
    assert_eq!(
        end("def a():\r\n    |b = \\\r\n1\r\nd()\r\n"),
        "def a():\r\n    b = \\\r\n1\r\n|d()\r\n"
    );
    // On one line, and at the buffer's end.
    assert_eq!(end("|def a(): b()\nc()\n"), "def a(): b()\n|c()\n");
    assert_eq!(end("|def a():\n    b()"), "def a():\n    b()|");
    // A method, then its class from after the last one.
    let class = "class A:\n    def b(self):\n        |c()\n\n    d = 1\n\ne()\n";
    assert_eq!(
        end(class),
        "class A:\n    def b(self):\n        c()\n|\n    d = 1\n\ne()\n"
    );
    assert_eq!(
        go(Table::Python, class, END, 2),
        "class A:\n    def b(self):\n        c()\n\n    d = 1\n|\ne()\n"
    );
}

#[test]
fn bounds_take_in_pythons_decorators_just_above() {
    assert_eq!(
        bounds(
            Table::Python,
            "class A:\n    b = 1\n    # One.\n    @c\n    @d(e=1)\n    def f(self):\n        |g()\n"
        ),
        "class A:\n    b = 1\n[    # One.\n    @c\n    @d(e=1)\n    def f(self):\n        g()\n]"
    );
}

/// What the lines alone cannot tell in Python, until the definitions query does (ADR 0347).
#[test]
fn pythons_lines_alone_miss_what_spans_them() {
    // A docstring's line at the margin ends the defun.
    assert_eq!(
        go(
            Table::Python,
            "def a():\n    |\"\"\"B\nc\n\"\"\"\n    d()\n",
            END,
            1
        ),
        "def a():\n    \"\"\"B\n|c\n\"\"\"\n    d()\n"
    );
}

/// One over several lines too, which ends with a bracket; a body that does is not one.
#[test]
fn bounds_take_in_pythons_decorators_over_lines() {
    let bounds = |case| bounds(Table::Python, case);
    assert_eq!(
        bounds("b = 1\n# One.\n@c\n@d(\n    e=1,\n)\n@f(g,\n   h=(2))\ndef i():\n    |j()\n"),
        "b = 1\n[# One.\n@c\n@d(\n    e=1,\n)\n@f(g,\n   h=(2))\ndef i():\n    j()\n]"
    );
    assert_eq!(
        bounds("@a\ndef b():\n    c()\ndef d():\n    |e()\n"),
        "@a\ndef b():\n    c()\n[def d():\n    e()\n]"
    );
    assert_eq!(
        bounds("b = c(\n    1,\n)\ndef d():\n    |e()\n"),
        "b = c(\n    1,\n)\n[def d():\n    e()\n]"
    );
}
