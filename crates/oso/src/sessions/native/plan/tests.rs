//! A plan's text as drawn, and what of it stays read (ADR 0353, "A plan").
//!
//! Must not depend on: the app or the clock; the tests give what is in view, and the times.

use std::ops::Range;
use std::time::Instant;

use super::*;
use crate::sessions::native::request::reading::{READ_AFTER, Row};

const WIDE: Look = Look {
    width: 100,
    written: false,
};
const WRITTEN: Look = Look {
    width: 100,
    written: true,
};

fn asked(plan: &str) -> Asked {
    Asked {
        plan: plan.to_owned(),
        cut: false,
        others: None,
    }
}

fn text(plan: &str, look: Look) -> String {
    Plan::new(asked(plan), look).text().text.clone()
}

/// The lines of `plan`'s text that hold one of `lines` were on screen for long enough.
fn read(plan: &mut Plan, lines: &[&str]) {
    let mut start = 0;
    let mut rows = Vec::new();
    for (at, line) in plan.text().text.split_inclusive('\n').enumerate() {
        let end = start + line.len();
        if lines.iter().any(|words| line.contains(words)) {
            rows.push(Row {
                start,
                end,
                at,
                cells: line.len(),
                under: None,
            });
        }
        start = end;
    }
    let view = View {
        columns: 1000,
        wraps: true,
        attended: true,
        rows,
        ..View::default()
    };
    let now = Instant::now();
    plan.look(&View::default(), true, now);
    plan.look(&view, true, now);
    plan.look(&view, true, now + READ_AFTER);
}

/// The lines of `plan`'s text not read whole.
fn unread(plan: &Plan) -> Vec<&str> {
    let mut start = 0;
    let lines = plan.text().text.split_inclusive('\n');
    lines
        .filter(|line| {
            let row = start..start + line.len();
            start = row.end;
            let read = plan.reading().ranges();
            !(read.iter()).any(|read| read.start <= row.start && row.end <= read.end)
        })
        .map(|line| line.trim_matches([' ', '\n']))
        .collect()
}

#[test]
fn a_plan_is_drawn_as_a_reply_with_every_word() {
    let plan =
        "# Do it\n\n- **first** [the docs](https://a.b/c)\n\n```rust\nlet a = 1;\n```\nThen `x`.\n";
    assert_eq!(
        text(plan, WIDE),
        "  # Do it\n\n  • first the docs (https://a.b/c)\n\n  rust\n  let a = 1;\n\n  Then x."
    );
    assert_eq!(
        text(plan, WRITTEN),
        "  # Do it\n\n  - **first** [the docs](https://a.b/c)\n\n  ```rust\n  let a = 1;\n  ```\n  Then `x`."
    );
}

#[test]
fn a_link_shows_its_target_whatever_its_words_are() {
    let table = "| a |\n|---|\n| [d](https://a.b) |";
    assert!(text(table, WIDE).contains("│ d (https://a.b) │"));
    for (plan, shown) in [
        ("[d](https://a.b)", "  d (https://a.b)"),
        ("[https://a.b](https://a.b)", "  https://a.b (https://a.b)"),
        ("[d](https://\u{430}.b)", "  d (https://\u{430}.b)"),
    ] {
        assert_eq!(text(plan, WIDE), shown);
    }
    for plan in [
        "[d](https://a.b \"a title\")",
        "[d][r]",
        "[r]: https://a.b 'a title'",
        "![d](p.png)",
        "<https://a.b>",
        "[d](https://a.b/\\)c)",
        "<!-- a comment -->",
    ] {
        assert_eq!(text(plan, WIDE), format!("  {plan}"));
    }
    // In a narrow box it goes on in the next rows, whole.
    let target = "https://a.b/one/two/three/four";
    let narrow = Look { width: 24, ..WIDE };
    let boxed = text(&format!("| a |\n|---|\n| [d]({target}) |"), narrow);
    assert!(boxed.contains('┌') && !boxed.contains('…'), "{boxed}");
    let kept: String = boxed
        .chars()
        .filter(|c| !"┌─┐├┤└┘│↩ \n".contains(*c))
        .collect();
    assert_eq!(kept, format!("ad({target})"));
}

#[test]
fn plans_that_say_different_things_do_not_look_the_same() {
    for (one, other) in [
        ("a ~~b~~ c", "a b c"),
        ("- [ ] a", "- [x] a"),
        ("- [ ] a", "- a"),
        ("> a", "a"),
        (">> a", "> a"),
        ("# a", "## a"),
        ("### a", "a"),
        ("# a", "**a**"),
        ("- a\n  - b", "- a\n- b"),
        ("1. a", "- a"),
        ("# a **b**", "# a b"),
        ("**a *b* c**", "**a b c**"),
        ("| a |\n|---|\n| ~~b~~ |", "| a |\n|---|\n| b |"),
        ("| **a** |\n|---|\n| b |", "| a |\n|---|\n| b |"),
        ("```sh\na\n```", "```\na\n```"),
        ("`a`", "a"),
        ("*a*", "**a**"),
        ("• a", "- a"),
        ("│ a", "> a"),
        ("────────────────────────────────", "---"),
    ] {
        let (one, other) = (Plan::new(asked(one), WIDE), Plan::new(asked(other), WIDE));
        assert_ne!(one.text(), other.text());
    }
}

#[test]
fn a_plan_that_draws_nothing_or_holds_a_carriage_return_is_as_written() {
    assert_eq!(text("```\n```", WIDE), "  ```\n  ```");
    assert_eq!(text("**a**\r\nb", WIDE), "  **a**\r \n  b");
    assert_eq!(text("", WIDE), "\n");
    assert_eq!(text("a\n\n", WIDE), "  a\n\n");
    // What would join the spaces before it has a base of its own.
    assert_eq!(text("\u{301}a", WIDE), format!("  {}\u{301}a", '\u{25cc}'));
}

#[test]
fn what_was_read_stays_read_at_another_width() {
    let mut plan = Plan::new(asked("# one\n\n- two\n- **three**\n\nfour"), WIDE);
    read(&mut plan, &["one", "two"]);
    assert_eq!(unread(&plan), ["", "• three", "", "four"]);
    // With no table it is as it was drawn.
    assert!(!plan.draw(Look { width: 9, ..WIDE }));
    assert_eq!(unread(&plan), ["", "• three", "", "four"]);
    plan.draw(WRITTEN);
    assert_eq!(unread(&plan), ["", "- **three**", "", "four"]);
    read(&mut plan, &["three", "four"]);
    plan.draw(WIDE);
    assert!(!plan.reading().all_read());
    let whole = plan.text().text.clone();
    let lines: Vec<&str> = whole.split_inclusive('\n').collect();
    read(&mut plan, &lines);
    assert!(plan.reading().all_read() && plan.reading().may_ask());
    plan.draw(WRITTEN);
    assert!(plan.reading().all_read());
    // Not before it is seen so.
    assert!(!plan.reading().allows());
}

#[test]
fn a_table_is_read_once_all_of_its_rows_were() {
    let table = "x\n\n| a | b |\n|---|---|\n| c | [d](https://a.b) |\n\ny";
    let mut plan = Plan::new(asked(table), WIDE);
    read(&mut plan, &["x", "a", "c", "y", "┌"]);
    assert!(plan.draw(Look { width: 60, ..WIDE }));
    assert!(
        unread(&plan).iter().any(|line| line.contains("│ a")),
        "all of it again"
    );
    read(&mut plan, &["┌", "├", "a", "c", "└"]);
    plan.draw(WRITTEN);
    assert!(
        !unread(&plan).iter().any(|line| line.contains('|')),
        "{:?}",
        unread(&plan)
    );
}

#[test]
fn a_target_on_a_row_not_shown_is_not_read() {
    let mut plan = Plan::new(asked("[the docs](https://a.b/c) x"), WIDE);
    let words = "  the docs (".len();
    let row = Row {
        start: 0,
        end: words,
        at: 0,
        cells: words,
        under: None,
    };
    let view = View {
        columns: 100,
        wraps: true,
        attended: true,
        rows: vec![row],
        ..View::default()
    };
    let now = Instant::now();
    plan.look(&view, true, now);
    plan.look(&view, true, now + READ_AFTER);
    let read = plan.drawn.bytes_of(plan.reading().ranges());
    assert_eq!(
        read,
        vec![Range {
            start: 0,
            end: "[the docs](".len()
        }]
    );
    plan.draw(WRITTEN);
    assert_eq!(plan.reading().unread(), Some("  [the docs](".len()));
}

#[test]
fn no_plan_is_read_before_it_was_looked_at() {
    for plan in [
        "",
        "\n",
        "\n\n",
        " ",
        "```\n```",
        "---",
        "a",
        "| a |\n|---|",
    ] {
        for look in [WIDE, WRITTEN] {
            let mut plan = Plan::new(asked(plan), look);
            assert!(!plan.reading().all_read());
            // Nor once it is drawn anew.
            plan.draw(Look { width: 30, ..look });
            assert!(!plan.reading().all_read());
            let len = plan.text().text.len();
            let row = Row {
                start: 0,
                end: len,
                at: 0,
                cells: 1,
                under: None,
            };
            let view = View {
                columns: 100,
                wraps: true,
                attended: true,
                rows: vec![row],
                ..View::default()
            };
            let now = Instant::now();
            plan.look(&view, true, now);
            assert!(!plan.reading().allows(), "after one frame");
            plan.look(&view, true, now + READ_AFTER);
            assert!(plan.reading().allows());
        }
    }
}

#[test]
fn a_plan_not_all_shown_is_never_all_read() {
    let others = Rendered {
        text: "  mode auto".to_owned(),
        ..Rendered::default()
    };
    for (cut, hidden) in [
        (true, Hidden::Nothing),
        (false, Hidden::Lines(3)),
        (false, Hidden::Nothing),
    ] {
        let others = Some((others.clone(), hidden));
        let plan = "a".to_owned();
        let mut plan = Plan::new(Asked { plan, cut, others }, WIDE);
        assert!(plan.text().text.ends_with("beside the plan:\n  mode auto"));
        read(&mut plan, &["a"]);
        let whole = !cut && hidden == Hidden::Nothing;
        assert_eq!(plan.reading().all_read(), whole);
        plan.draw(WRITTEN);
        assert_eq!(plan.reading().all_read(), whole);
    }
    // The fields are read as the plan is.
    let others = Some((others, Hidden::Nothing));
    let mut plan = Plan::new(
        Asked {
            others,
            ..asked("b")
        },
        WIDE,
    );
    read(&mut plan, &["b"]);
    plan.draw(WRITTEN);
    assert_eq!(unread(&plan), ["mode auto"]);
}

/// A place in the plan is found again however it is drawn: the line that shows it, or the next one shown.
#[test]
fn a_place_is_the_same_as_drawn_and_as_written() {
    let source = "# one\n\n- **two**\n\n| a | b |\n|---|---|\n| c | d |\n\nlast";
    let mut plan = Plan::new(asked(source), WIDE);
    let line = |plan: &Plan, at: usize| plan.text().text[at..].lines().next().unwrap().to_owned();
    for (words, drawn, written) in [
        ("one", "# one", "# one"),
        ("two", "• two", "- **two**"),
        ("last", "last", "last"),
    ] {
        for (look, shows) in [(WIDE, drawn), (WRITTEN, written)] {
            plan.draw(look);
            let at = plan.line_of(source.find(words).unwrap());
            assert_eq!(line(&plan, at).trim_start(), shows);
            let back = plan.byte_at(plan.text().text.find(words).unwrap());
            assert_eq!(back, source.find(words).unwrap(), "{words}");
        }
    }
    // A table's box is one place, its first line.
    plan.draw(WIDE);
    let at = plan.line_of(source.find("| c").unwrap());
    assert!(line(&plan, at).contains('┌'), "{}", line(&plan, at));
    assert_eq!(plan.byte_at(at + 5), source.find("| a").unwrap());
    // Past the end is its last line.
    assert_eq!(line(&plan, plan.line_of(9999)).trim_start(), "last");
}
