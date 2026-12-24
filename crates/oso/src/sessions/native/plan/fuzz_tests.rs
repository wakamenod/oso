//! A plan's fuzz target (ADR 0353, step 5): plans made at random, of Markdown's marks, links of every form,
//! what looks like oso's own rows and characters a display does not print. Whatever they are, all of a plan
//! is drawn, in order, but for its marks, and nothing of it is read that was not shown.
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only. What a mark is, they
//! say themselves, from the plan's text: never from what `shown` read.
//!
//! It runs in `just ci` with proptest's default cases. For a long run:
//! `PROPTEST_CASES=200000 cargo test -p oso --release sessions::native::plan::fuzz_tests`.

use std::ops::Range;

use proptest::prelude::*;

use super::drawn::{Drawn, Stretch};
use super::{Asked, Look, Plan};
use crate::sessions::native::request::body::BASE;

/// What a table between rules is drawn with.
const BOX: &str = "┌┬┐├┼┤└┴┘─│↩";

/// What plans are made of.
const PIECES: [&str; 86] = [
    "a",
    "word ",
    "rm -rf ",
    "é",
    "字",
    "한",
    "👩\u{200d}👩",
    "1",
    "x",
    " ",
    "  ",
    "    ",
    "\t",
    "\n",
    "\n\n",
    "\n",
    "\n",
    "*",
    "**",
    "***",
    "_",
    "__",
    "`",
    "``",
    "~",
    "~~",
    "~~gone~~",
    "# ",
    "### ",
    "#",
    "- ",
    "* ",
    "+ ",
    "1. ",
    "- [ ] ",
    "- [x] ",
    "> ",
    ">> ",
    ">",
    "---\n",
    "***\n",
    "___",
    "===\n",
    "```\n",
    "```\n",
    "```rust\n",
    "```rm-rf\n",
    "``` a b\n",
    "~~~\n",
    "~~~sh\n",
    "[",
    "](",
    ")",
    "[a](b)",
    "[a](https://a.b)",
    "[https://a.b](https://a.b)",
    "[**a**](https://c.d)",
    "[a](https://a.b \"title\")",
    "[a][ref]",
    "[ref]: https://e.f 'title'\n",
    "![alt](pic.png)",
    "[![i](p.png)](https://g.h)",
    "<https://a.b>",
    "https://a.b/c_d_e",
    "[a](https://a.b/\\)c)",
    "[a](https://аpple.com)",
    "<b>",
    "<!-- hidden -->",
    "| a | b |\n",
    "|---|:-:|\n",
    "|-|-|\n",
    "| 字 | c\\|d |\n",
    "| [a](https://a.b) | **c** |\n",
    "\n| a | b |\n|---|---|\n| [w](https://a.b/long/way) | ~~d~~ |\n",
    "│ ",
    "• ",
    "▸ $ Bash",
    "⚠ ",
    " y  approve",
    "\\",
    "\\*",
    "\u{301}",
    "\u{202e}",
    "\u{200b}",
    "\u{2028}",
    BASE,
];

fn plan() -> impl Strategy<Value = String> {
    let pieces = prop::sample::select(&PIECES[..]);
    let few = || prop::collection::vec(pieces.clone(), 0..8).prop_map(|pieces| pieces.concat());
    prop_oneof![
        12 => prop::collection::vec(pieces.clone(), 0..40).prop_map(|pieces| pieces.concat()),
        4 => (few(), table(), few()).prop_map(|(over, table, under)| over + &table + &under),
        1 => ".{0,60}",
        1 => (prop::sample::select(&PIECES[..]), 1usize..400).prop_map(|(piece, times)| piece.repeat(times)),
    ]
}

/// A table, with a blank line around it, of as many cells in each row.
fn table() -> impl Strategy<Value = String> {
    const CELLS: [&str; 12] = [
        "",
        "a",
        "two words",
        "字",
        "[the docs](https://a.b/c)",
        "[https://a.b](https://a.b)",
        "[a](b)",
        "[a][r]",
        "**b** and `c`",
        "~~d~~",
        "[x]",
        "e\\|f",
    ];
    let cell = prop::sample::select(&CELLS[..]);
    (1usize..4)
        .prop_flat_map(move |columns| {
            let row = prop::collection::vec(cell.clone(), columns);
            prop::collection::vec(row, 1..5)
        })
        .prop_map(|rows| {
            let mut out = String::from("\n\n");
            for (at, row) in rows.iter().enumerate() {
                out.extend(["| ", &row.join(" | "), " |\n"]);
                if at == 0 {
                    out.extend(["|", &"---|".repeat(row.len()), "\n"]);
                }
            }
            out + "\n"
        })
}

fn look() -> impl Strategy<Value = Look> {
    (1usize..200, prop::bool::weighted(0.2)).prop_map(|(width, written)| Look { width, written })
}

fn drawn(plan: &str, look: Look) -> Drawn {
    let asked = Asked {
        plan: plan.to_owned(),
        cut: false,
        others: None,
    };
    Drawn::new(&asked, look)
}

/// Whether `text`, of the plan and not drawn, is marks alone, a line at a time: the fence of some code, or
/// what is around a word. `~~`, a `#`, a `>` or a `|` is never one that goes.
fn marks(text: &str) -> bool {
    text.split('\n').all(|line| {
        let line = line.trim_matches([' ', '\t']);
        let fence = line.len() >= 3 && line.chars().all(|c| c == '~');
        fence || line.chars().all(|c| "*_`[]( ".contains(c))
    })
}

/// Whether oso's `signs` stand for `text`, of the plan.
fn signs(signs: &str, text: &str) -> bool {
    let signs = signs.trim_end_matches('\n');
    let rule = signs.trim_matches(' ');
    let text = text.trim_matches(['\n', ' ', '\t']);
    if !rule.is_empty() && rule.chars().all(|c| c == '─') {
        let mark = text.chars().next().unwrap();
        let of = |c: char| c == mark || c == ' ';
        return "-*_".contains(mark) && text.chars().all(of) && text.matches(mark).count() >= 3;
    }
    let left = text.trim_start_matches(['>', ' ']);
    let bars = text[..text.len() - left.len()].matches('>').count();
    if signs.matches('│').count() != bars {
        return false;
    }
    match signs.trim_start_matches(['│', ' ']) {
        "" if signs == " (" => marks(left) && left.contains("]("),
        "" => marks(left),
        // Emphasis may start right after.
        "• " => left.starts_with(['-', '*']) && marks(&left[1..]),
        // A link's end.
        "(" => marks(left) && left.contains("]("),
        _ => false,
    }
}

/// Whether the box `drawn` holds all the words of `table`, in order where no cell of it is wrapped.
fn holds(drawn: &str, table: &str) -> bool {
    let kept = |c: &char| !"*_`[]\\| \t\n".contains(*c) && !BOX.contains(*c);
    let rows = table.split_inclusive('\n').enumerate();
    // The line of dashes is marks alone.
    let dashes = table.split('\n').nth(1).unwrap_or_default();
    let written = rows
        .filter(|(at, _)| *at != 1)
        .flat_map(|(_, row)| row.chars());
    let (mut written, mut shown): (Vec<char>, Vec<char>) = (
        written.filter(kept).collect(),
        drawn.chars().filter(kept).collect(),
    );
    let lines = drawn
        .lines()
        .filter(|line| line.trim_start().starts_with('│'));
    if lines.count() + 1 > table.trim_end_matches('\n').split('\n').count() {
        written.sort_unstable();
        shown.sort_unstable();
    }
    dashes.chars().all(|c| "|:- \t".contains(c)) && written == shown
}

/// All of `plan` is in `drawn`, in order, but its marks, and what is not of it is oso's.
fn whole(plan: &str, drawn: &Drawn) {
    let text = &drawn.out.text;
    let (mut at, mut from) = (0, 0);
    let mut own = String::new();
    for Stretch {
        drawn,
        plan: of,
        same,
    } in &drawn.stretches
    {
        assert!(drawn.start >= at && of.start >= from, "in order");
        let (shown, written) = (&text[drawn.clone()], &plan[of.clone()]);
        assert!(
            marks(&plan[from..of.start]),
            "not drawn: {:?}",
            &plan[from..of.start]
        );
        assert!(
            match same {
                true => shown == written,
                false if shown.contains('┌') => holds(shown, written),
                false => signs(shown, written),
            },
            "{shown:?} for {written:?}"
        );
        own.push_str(&text[at..drawn.start]);
        own.push('\0');
        (at, from) = (drawn.end, of.end);
    }
    assert!(marks(&plan[from..]), "not drawn: {:?}", &plan[from..]);
    own.push_str(&text[at..]);
    let own = own.replace(BASE, "").replace("│ ", "");
    assert!(
        own.chars().all(|c| matches!(c, ' ' | '\n' | '\0')),
        "{own:?}"
    );
}

fn has(ranges: &[Range<usize>], at: usize) -> bool {
    ranges.iter().any(|range| range.contains(&at))
}

/// `text` as rows cut where `cuts` says, those that `kept` says, one with the next where they meet.
fn rows(text: &str, cuts: &[prop::sample::Index], kept: &[bool]) -> Vec<Range<usize>> {
    let mut ends: Vec<usize> = (cuts.iter())
        .map(|cut| text.floor_char_boundary(cut.index(text.len() + 1)))
        .chain(text.match_indices('\n').map(|(at, _)| at + 1))
        .chain([0, text.len()])
        .collect();
    ends.sort_unstable();
    ends.dedup();
    let mut rows: Vec<Range<usize>> = Vec::new();
    for (pair, _) in (ends.windows(2).zip(kept.iter().cycle())).filter(|(_, kept)| **kept) {
        match rows.last_mut() {
            Some(last) if last.end == pair[0] => last.end = pair[1],
            _ => rows.push(pair[0]..pair[1]),
        }
    }
    rows
}

/// A byte of the plan is read if and only if the byte that shows it was, and what stands for bytes shows
/// all of them or none. A mark that is not drawn is read with the text on both its sides.
fn exact(drawn: &Drawn, rows: &[Range<usize>], read: &[Range<usize>]) {
    for Stretch { drawn, plan, same } in &drawn.stretches {
        if *same {
            for (at, of) in drawn.clone().zip(plan.clone()) {
                assert_eq!(has(rows, at), has(read, of), "byte {of}");
            }
        } else {
            let all = drawn.clone().all(|at| has(rows, at));
            assert!(plan.clone().all(|of| has(read, of) == all), "{plan:?}");
        }
    }
    for pair in drawn.stretches.windows(2) {
        let (one, next) = (pair[0].plan.end, pair[1].plan.start);
        let both = has(read, one - 1) && has(read, next);
        assert!((one..next).all(|of| has(read, of) == both), "{one}..{next}");
    }
}

proptest! {
    #[test]
    fn all_of_a_plan_is_drawn_but_its_marks(plan in plan(), look in look()) {
        whole(&plan, &drawn(&plan, look));
        let asked = Asked { plan, cut: false, others: None };
        prop_assert!(!Plan::new(asked, look).reading().all_read(), "before a look");
    }

    #[test]
    fn what_was_read_is_what_was_shown(
        plan in plan(),
        (one, other) in (look(), look()),
        cuts in prop::collection::vec(any::<prop::sample::Index>(), 0..12),
        kept in prop::collection::vec(any::<bool>(), 1..9),
    ) {
        let first = drawn(&plan, one);
        let all = 0..first.out.text.len();
        if !plan.is_empty() {
            prop_assert_eq!(first.bytes_of(&[all]), vec![0..plan.len()]);
        }
        prop_assert!(first.bytes_of(&first.rows_of(&[])).is_empty());
        let shown = rows(&first.out.text, &cuts, &kept);
        let read = first.bytes_of(&shown);
        exact(&first, &shown, &read);

        // At another width, or as written.
        let second = drawn(&plan, other);
        let moved = second.rows_of(&read);
        for Stretch { drawn, plan, same } in &second.stretches {
            for (at, of) in drawn.clone().zip(plan.clone()).filter(|_| *same) {
                prop_assert_eq!(has(&moved, at), has(&read, of));
            }
            if !same {
                let all = plan.clone().all(|of| has(&read, of));
                prop_assert!(drawn.clone().all(|at| has(&moved, at) == all));
            }
        }
        let again = second.bytes_of(&moved);
        for (at, c) in plan.char_indices() {
            // Nothing is read but marks beside what was, and nothing is lost but part of what a box or a
            // sign stands for.
            let stands = second.stretches.iter().any(|of| !of.same && of.plan.contains(&at));
            prop_assert!(!has(&again, at) || has(&read, at) || "*_`[]( ~\t\n".contains(c));
            prop_assert!(has(&again, at) || !has(&read, at) || stands || "*_`[]( ~\t\n".contains(c));
        }
    }
}
