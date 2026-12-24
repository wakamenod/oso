//! What a plan costs to draw, printed to be read: run by hand, in release
//! (`cargo test -p oso --release plan::measure_tests -- --ignored --nocapture`).
//!
//! Must not depend on: the app; the tests give the plans.

use super::*;
use crate::sessions::native::request::measure_tests::times;
use crate::sessions::native::request::reading::{READ_AFTER, Row};

/// The most a plan holds.
const MOST: usize = 64 << 10;

fn upto(text: &str) -> String {
    text.repeat(MOST / text.len())
}

fn table(columns: usize, cell: &str, rows: usize) -> String {
    let row = |cell: &str| format!("|{}\n", format!(" {cell} |").repeat(columns));
    format!("{}{}{}", row("head"), row("---"), row(cell).repeat(rows))
}

/// Plans of the sizes seen and some made to cost much.
pub(crate) fn plans() -> Vec<(&'static str, String)> {
    let real = "## Step\n\n- **Read** `src/a.rs` and [the docs](https://a.b/c)\n- [ ] then *test* it\n\n```rust\nlet a = 1;\n```\n";
    vec![
        ("60 lines", real.repeat(6)),
        ("2000 lines", real.repeat(200)),
        ("2000 lines and more, short", upto("- **a** b\n")),
        (
            "prose of 64 KiB",
            upto("The token is compared before it is trimmed.\n\n"),
        ),
        (
            "Japanese",
            upto("- **確認** した `a` を [資料](https://a.b) で読む。\n"),
        ),
        ("a wide table", table(12, "`a` word", 100)),
        ("a table of 1300 rows", table(4, "word word", 1300)),
        (
            "a table of wrapped cells",
            table(
                6,
                "[the docs](https://a.b/one/two/three) and more words",
                150,
            ),
        ),
        ("many tables", upto("| a | b |\n|---|---|\n| c | d |\n\n")),
        ("empty lines", upto("\n")),
        ("fences", upto("```a\nb\n```\n")),
        ("stars", upto("*a* ")),
        ("open stars", upto("**a ")),
        ("links", upto("[a](b) ")),
        (
            "one line of 16 KiB",
            upto(&format!("{}\n", "*a* `b` [c](d) ".repeat(1000))),
        ),
        ("marks that join", upto("\u{301}\n")),
        ("emoji", upto("👩\u{200d}👩 ")),
        ("one word", upto("x")),
        ("DEL", upto("\u{7f}")),
    ]
}

#[test]
#[ignore = "a timing to read, run by hand in release"]
#[expect(clippy::disallowed_macros, reason = "the timing is printed to be read")]
fn what_a_plan_costs() {
    for (what, plan) in plans() {
        let asked = Asked {
            plan,
            cut: false,
            others: None,
        };
        for width in [40, 100] {
            let look = Look {
                width,
                written: false,
            };
            let mut plan = Plan::new(asked.clone(), look);
            let lines = plan.text().text.lines().count();
            eprintln!(
                "{what} at {width}: {} bytes, {} lines, {lines} drawn, {} faces\n  made {}",
                asked.plan.len(),
                asked.plan.lines().count(),
                plan.text().faces.len(),
                times(|| drop(Plan::new(asked.clone(), look))),
            );
            let mut wide = false;
            let again = times(|| {
                wide = !wide;
                plan.draw(Look {
                    width: width - usize::from(wide),
                    written: false,
                });
            });
            eprintln!("  drawn anew {again}");
            // Every other line of it read: the most ranges there can be.
            let text = plan.text().text.clone();
            let mut start = 0;
            let rows = text.split_inclusive('\n').enumerate().map(|(at, line)| {
                let row = Row {
                    start,
                    end: start + line.len(),
                    at,
                    cells: 1,
                    under: None,
                };
                start = row.end;
                row
            });
            let view = View {
                columns: 1000,
                wraps: true,
                attended: true,
                rows: rows.step_by(2).collect(),
                ..View::default()
            };
            let now = Instant::now();
            plan.look(&view, true, now);
            plan.look(&view, true, now + READ_AFTER);
            let ranges = plan.reading().ranges().len();
            let mut written = false;
            let turned = times(|| {
                written = !written;
                plan.draw(Look { width, written });
            });
            eprintln!("  turned with {ranges} ranges read {turned}");
        }
    }
}
