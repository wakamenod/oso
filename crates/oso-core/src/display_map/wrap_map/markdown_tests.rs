//! Tests of a Markdown buffer's scaled rows (ADR 0246, PR 7): rows kept through edits, with
//! the splices of the lines an edit rescaled past those it touched, are those a wrap from
//! scratch gives, as typing or taking away a fence moves headings into or out of code.
//!
//! Must not depend on: windows or the renderer.
//!
//! - The edits are the rope's, which take in the chunks they rebuilt, as a buffer's are; the
//!   tests' chunks are small, so a line a few dozen bytes off is past them.

use proptest::prelude::*;

use super::fit::Columns;
use super::height_tests::check;
use super::heights::Weights;
use super::scaled_tests::{Shape, reference, shape, wrap_of};
use super::{Splice, WrapSnapshot};
use crate::display_map::{DisplayMap, EditKind, Headings, TabWidth};
use crate::rope::{Rope, RopeEdit};

const COLUMNS: Option<Columns> = Some(Columns {
    base: 12,
    scaled: 9,
});

fn markdown_map(text: &str) -> (Rope, DisplayMap) {
    let rope = Rope::from(text);
    let mut map = DisplayMap::new(&rope, TabWidth::new(4));
    map.set_scaled(&rope, Some(Headings::Markdown));
    (rope, map)
}

/// Replaces `range` of the text with `insert` and brings `wrap` along with the edit's splice
/// and those of the lines it rescaled, as a buffer does. The rows kept, and a fresh wrap's.
fn edit(
    (rope, map): (&mut Rope, &mut DisplayMap),
    wrap: &mut WrapSnapshot,
    range: std::ops::Range<usize>,
    insert: &str,
) -> (Vec<Shape>, Vec<Shape>) {
    let before = map.snapshot();
    let edit = rope.replace(range.clone(), insert);
    let rescaled = map.sync_replaced(rope, &edit, range, insert.len(), EditKind::Spliced);
    let after = map.snapshot();
    let mut splices = vec![Splice {
        before,
        after: after.clone(),
        edit,
    }];
    for lines in rescaled {
        let edit = RopeEdit {
            old: lines.clone(),
            new: lines,
        };
        splices.push(Splice {
            before: after.clone(),
            after: after.clone(),
            edit,
        });
    }
    for splice in &splices {
        *wrap = wrap.edited(&splice.before, &after, &splice.edit);
    }
    (shape(wrap, &after), reference(&after, COLUMNS))
}

#[test]
fn a_fence_typed_far_above_takes_a_heading_into_code_in_the_same_edit() {
    let filler = "filler\n".repeat(8);
    let text = format!("{filler}# aaaa bbbb cccc\n```\n");
    let (mut rope, mut map) = markdown_map(&text);
    let heading = map.snapshot().offset_to_display_point(filler.len()).row;
    assert!(
        map.snapshot().line_scaled(heading),
        "a block that never closes holds no code"
    );
    let mut wrap = wrap_of(&map.snapshot(), COLUMNS);
    let (kept, fresh) = edit((&mut rope, &mut map), &mut wrap, 0..0, "```\n");
    assert!(!map.snapshot().line_scaled(heading + 1), "in code now");
    assert_eq!(kept, fresh);
    // And out again as the fence goes.
    let (kept, fresh) = edit((&mut rope, &mut map), &mut wrap, 0..4, "");
    assert!(map.snapshot().line_scaled(heading));
    assert_eq!(kept, fresh);
}

#[test]
fn an_underline_typed_scales_the_line_over_it_in_the_same_edit() {
    for pad in 20..40 {
        let text = format!("{}\nTitle aaaa bbbb cccc\n\nbody\n", "x".repeat(pad));
        let (mut rope, mut map) = markdown_map(&text);
        let mut wrap = wrap_of(&map.snapshot(), COLUMNS);
        let under = text.find("\n\n").unwrap_or_default() + 1;
        let (kept, fresh) = edit((&mut rope, &mut map), &mut wrap, under..under, "==");
        assert!(map.snapshot().line_scaled(1), "{pad}");
        assert_eq!(kept, fresh, "{pad}");
    }
}

#[test]
fn a_spent_edit_that_unscales_a_heading_past_its_first_row_weighs_the_row_kept() {
    // A break typed in the setext heading's last row: its text is no longer over the
    // underline. With the budget spent, the line's first row, which a kept row would hold,
    // is no longer scaled.
    let columns = Some(Columns {
        base: 10,
        scaled: 6,
    });
    let text = "~~~~\n~~~~\n~~~~\nTitle aaa bbb ccc\n===\ntext\n===\ntext";
    let (mut rope, mut map) = markdown_map(text);
    let before = map.snapshot();
    assert!(before.line_scaled(3));
    let wrap = wrap_of(&before, columns);
    let at = text.find("bb ccc").unwrap_or_default();
    assert!(
        wrap.row_of(&before, at) > wrap.row_of(&before, at - 10),
        "past its first row"
    );
    let edit = rope.replace(at..at, "\n");
    let rescaled = map.sync_replaced(&rope, &edit, at..at, 1, EditKind::Spliced);
    assert!(rescaled.is_empty(), "the edit's own line");
    let after = map.snapshot();
    assert!(!after.line_scaled(3), "no longer over the underline");
    assert!(after.line_scaled(4));
    let (spent, stale) = wrap.edited_within(&before, &after, &edit, &mut 0);
    assert!(
        stale.is_some_and(|stale| stale.start <= at - 10),
        "from the line's start"
    );
    let weights = Weights {
        row: 10,
        scaled: 12,
    };
    let tops = check(&spent, &after, weights).map_err(|error| error.to_string());
    assert_eq!(tops, Ok(vec![0, 10, 20, 30, 40, 52, 62, 74, 84]));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn markdown_rows_follow_edits_as_a_reference(
        lines in prop::collection::vec(
            prop_oneof![
                Just("# aaa bbb ccc ddd"),
                Just("Title aaa bbb ccc"),
                Just("==="),
                Just("```"),
                Just("~~~~"),
                Just("text"),
                Just(""),
            ],
            0..12,
        ),
        edits in prop::collection::vec(
            (any::<usize>(), 0usize..6, "[#`~=a \n]{1,5}"),
            1..8,
        ),
        columns in prop_oneof![
            Just(None),
            (10usize..24, 60usize..100).prop_map(|(base, percent)| Some(Columns {
                base,
                scaled: base * percent / 100,
            })),
        ],
        budget in 0usize..40,
    ) {
        let weights = Weights { row: 10, scaled: 12 };
        let text = lines.join("\n");
        let (mut rope, mut map) = markdown_map(&text);
        let mut wrap = wrap_of(&map.snapshot(), columns);
        let mut budgeted = wrap.clone();
        for (at, len, insert) in edits {
            let start = at % (rope.len() + 1);
            let end = (start + len).min(rope.len());
            let before = map.snapshot();
            let edit = rope.replace(start..end, &insert);
            let rescaled = map.sync_replaced(&rope, &edit, start..end, insert.len(), EditKind::Spliced);
            let after = map.snapshot();
            let mut splices = vec![(before, edit)];
            for lines in rescaled {
                let edit = RopeEdit { old: lines.clone(), new: lines };
                splices.push((after.clone(), edit));
            }
            for (before, edit) in &splices {
                wrap = wrap.edited(before, &after, edit);
                let mut left = budget;
                budgeted = budgeted.edited_within(before, &after, edit, &mut left).0;
            }
            let fresh = wrap_of(&after, columns);
            prop_assert_eq!(shape(&wrap, &after), reference(&after, columns), "kept");
            prop_assert_eq!(wrap.tree.summary(), fresh.tree.summary());
            let tops = check(&wrap, &after, weights).map_err(|e| TestCaseError::fail(format!("kept: {e}")))?;
            prop_assert_eq!(check(&fresh, &after, weights).map_err(|e| TestCaseError::fail(format!("fresh: {e}")))?, tops, "pixels kept");
            check(&budgeted, &after, weights).map_err(|e| TestCaseError::fail(format!("budgeted: {e}")))?;
        }
    }
}
