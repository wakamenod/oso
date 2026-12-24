//! Tests of motion by a Makefile's rules, a Dockerfile's stages and a Justfile's recipes (ADR
//! 0349).
//!
//! Must not depend on: `window` or `word`.

use super::*;

#[test]
fn a_rule_and_a_recipe_end_before_the_next_line_at_the_margin() {
    let make = |case| go(Table::Makefile, case, END, 1);
    assert_eq!(
        make("a: b\n\t|c \\\nd\n\n# e\n\tf\n\nG = h\n"),
        "a: b\n\tc \\\nd\n\n# e\n\tf\n|\nG = h\n"
    );
    // A conditional at the margin ends it, until the tree tells (ADR 0349).
    assert_eq!(
        make("a:\n\t|b\nifdef C\n\td\nendif\n"),
        "a:\n\tb\n|ifdef C\n\td\nendif\n"
    );
    assert_eq!(
        go(Table::Makefile, "a:\n\tb\nC := d\n|", BEGIN, 1),
        "|a:\n\tb\nC := d\n"
    );
    assert_eq!(
        go(
            Table::Just,
            "a b='c':\n    |d\n\n    e\n\nf := 'g'\n",
            END,
            1
        ),
        "a b='c':\n    d\n\n    e\n|\nf := 'g'\n"
    );
}

#[test]
fn a_stage_ends_before_the_next_from() {
    assert_eq!(
        go(
            Table::Dockerfile,
            "ARG A\nFROM b AS c\n|RUN d\n\n# E.\nfrom f\nRUN g\n",
            END,
            1
        ),
        "ARG A\nFROM b AS c\nRUN d\n|\n# E.\nfrom f\nRUN g\n"
    );
    assert_eq!(
        bounds(Table::Dockerfile, "FROM a\n\n# B.\nFROM b\n|RUN c\n"),
        "FROM a\n\n[# B.\nFROM b\nRUN c\n]"
    );
}
