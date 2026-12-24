//! Tests of what a Makefile's lines are (ADR 0349): rules and what only looks like one, what a
//! recipe goes on over, `define`, `.RECIPEPREFIX`, joined lines, and the bounds.
//!
//! Must not depend on: `buffer`; it reads a rope.

use proptest::prelude::*;

use super::*;

/// What is at the end of each line of `text`.
fn all(text: &str) -> Vec<Option<MakePlace>> {
    let rope = Rope::from(text);
    let mut at = 0;
    let ends: Vec<usize> = text
        .split_inclusive('\n')
        .map(|line| {
            at += line.len();
            at - usize::from(line.ends_with('\n'))
        })
        .collect();
    places(&rope, &ends, &mut Budget::with_limit(usize::MAX))
}

/// What the last line of `text` is.
fn last(text: &str) -> MakePlace {
    all(text).pop().flatten().expect("a line")
}

#[test]
fn rules_and_what_only_looks_like_one() {
    for rule in [
        "all:",
        "all: a b",
        "a b: c",
        "%.o: %.c | dir",
        "a:: b",
        "a b &: c",
        "$(OBJS): %.o: %.c",
        "$(a:.c=.o): b",
        "a: $(b:c=d)",
        "a: ; echo x=1",
        "a: # b=1",
        "a: b \\\n  c",
        "a \\\n  b: c",
        ".DEFAULT:",
        ".PHONY a: b",
        "export: a",
        "  a: b",
        "a:\r",
    ] {
        // A line at the start alone: `$` starts a rule only after a word.
        let line = last(rule).line;
        let expected = if rule.starts_with('$') {
            MakeLine::Other
        } else {
            MakeLine::Rule
        };
        assert_eq!(line, expected, "{rule:?}");
    }
    for other in [
        "A = b:c",
        "A := b",
        "A ::= b",
        "A :::= b",
        "A ?= b",
        "A != b",
        "A$(b c) += d",
        "a: B = c",
        "a: B := c",
        "a: export B := c",
        ".PHONY: a",
        ".PHONY .SILENT: a",
        "include a:b",
        "-include a",
        "export A",
        "override A = b",
        "vpath %.c a:b",
        "ifeq ($(a),b:c)",
        "endif",
        "# a: b",
        "$(eval a: b)",
        "echo",
    ] {
        assert_eq!(last(other).line, MakeLine::Other, "{other:?}");
    }
}

#[test]
fn a_recipe_goes_on_over_blanks_comments_and_conditionals() {
    for between in [
        "",
        "\n",
        "# b\n",
        "ifdef A\n",
        "else\n",
        "endif\n",
        "\tb\n",
        "  b\n",
    ] {
        let place = last(&format!("a:\n{between}\tc"));
        assert_eq!(place.line, MakeLine::Recipe, "{between:?}");
        assert!(place.in_recipe, "{between:?}");
    }
    for ends in [
        "A = b\n",
        "include b\n",
        ".PHONY: a\n",
        "a: B = c\n",
        "$(eval b)\n",
    ] {
        let place = last(&format!("a:\n\tb\n{ends}\tc"));
        assert_eq!(place.line, MakeLine::Other, "{ends:?}");
        assert!(!place.in_recipe, "{ends:?}");
    }
}

#[test]
fn a_recipe_line_with_no_tab_is_told_from_an_assignment() {
    for untabbed in [
        "    b",
        "b",
        "    echo \"b=c\"",
        "    curl https://b?c=d",
        "  b: c",
    ] {
        let place = last(&format!("a:\n{untabbed}"));
        assert_eq!(place.line, MakeLine::Untabbed, "{untabbed:?}");
    }
    for other in [
        "    B = c",
        "    ifdef B",
        "    # b",
        "    include b",
        "$(info b)",
    ] {
        assert_eq!(
            last(&format!("a:\n{other}")).line,
            MakeLine::Other,
            "{other:?}"
        );
    }
    assert_eq!(last("    b").line, MakeLine::Other);
    assert_eq!(last("a:\n  ").line, MakeLine::Blank);
}

#[test]
fn a_defines_body_is_its_own() {
    let text = "a:\ndefine B =\nc:\n\td\ndefine E\nendef\n\tendef\nendef\nf:\n\tg";
    let lines: Vec<_> = all(text)
        .into_iter()
        .map(|place| place.unwrap().line)
        .collect();
    let mut expected = vec![MakeLine::Rule, MakeLine::Other];
    expected.extend([MakeLine::Defined; 6]);
    expected.extend([MakeLine::Rule, MakeLine::Recipe]);
    assert_eq!(lines, expected);
    assert_eq!(last("override define A\nb:").line, MakeLine::Defined);
    // A variable of that name opens nothing.
    assert_eq!(last("define = a\nb:").line, MakeLine::Rule);
}

#[test]
fn joined_lines_are_one() {
    let place = last("a:\n\tb \\\nc \\\r\n  d");
    assert_eq!(
        place,
        MakePlace {
            line: MakeLine::Recipe,
            in_recipe: true,
            goes_on: true,
            head: 3
        }
    );
    // Two backslashes join nothing.
    assert!(!last("a:\n\tb \\\\\n\tc").goes_on);
    assert_eq!(last("A = b \\\n  c: d").line, MakeLine::Other);
}

#[test]
fn a_recipe_prefix_within_reach_leaves_every_line_unknown() {
    assert_eq!(all(".RECIPEPREFIX = >\na:\n> b")[1..], [None, None]);
    let far = "# a line of the usual length\n".repeat(LINE_LOOKBACK / 20);
    let rope = Rope::from(format!(".RECIPEPREFIX = >\n{far}a:").as_str());
    let place = places(&rope, &[rope.len()], &mut Budget::new());
    assert_eq!(place[0].map(|place| place.line), Some(MakeLine::Rule));
}

#[test]
fn past_the_budget_nothing_is_known() {
    let text = "a:\n\tb\n".repeat(100);
    let rope = Rope::from(text.as_str());
    let mut budget = Budget::with_limit(50);
    assert_eq!(places(&rope, &[rope.len()], &mut budget), [None]);
    assert!(budget.is_spent());
}

proptest! {
    /// Asking about every place at once says what asking about each alone does.
    #[test]
    fn one_pass_answers_as_many_do(lines in prop::collection::vec(
        prop::sample::select(vec![
            "a:", "a: b", "\tc", "    c", "", "\t", "# d", "ifdef A", "endif", "A = b", "a: b \\",
            "\tc \\", "define A", "endef", ".PHONY: a", "é:", "\tc\r", "\\", "\\\r",
        ]), 0..24)
    ) {
        let text = lines.join("\n");
        let rope = Rope::from(text.as_str());
        let ats: Vec<usize> = (0..=text.len()).filter(|&at| text.is_char_boundary(at)).collect();
        let together = places(&rope, &ats, &mut Budget::with_limit(usize::MAX));
        for (&at, place) in ats.iter().zip(together) {
            let alone = places(&rope, &[at], &mut Budget::with_limit(usize::MAX));
            prop_assert_eq!(place, alone[0]);
        }
    }
}
