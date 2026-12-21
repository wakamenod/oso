//! Tests of the moves by a diff's hunks and files, back and forth, and their budget.
//!
//! Must not depend on: `buffer`, `window` or `editor`; these move a selection over a rope.

use super::{DiffEdge, DiffMotion, move_by_diff};
use crate::motion::WalkBudget;
use crate::rope::Rope;
use crate::selection::Selection;

const PATCH: &str = "\
Subject: x
diff --git a/a b/a
--- a/a
+++ b/a
@@ -1,2 +1,2 @@
-a
+b
@@ -9 +9 @@
-c
+d
diff --git a/e b/e
index 1..2 100644
--- a/e
+++ b/e
@@ -1 +1 @@
--- not a header
+++ nor this
";

/// Where a cursor at `row`, `column` goes by `n` of `motion`: its row and column, and the edge.
fn moved(
    row: usize,
    column: usize,
    motion: DiffMotion,
    n: isize,
) -> ((usize, usize), Result<(), DiffEdge>) {
    let text = Rope::from(PATCH);
    let mut selection = Selection::at(text.line_start(row) + column);
    let result = move_by_diff(&text, &mut selection, motion, n, &mut WalkBudget::new());
    let point = text.offset_to_point(selection.cursor);
    ((point.row, point.column), result)
}

#[test]
fn hunks_are_their_headers() {
    use DiffMotion::Hunk;
    assert_eq!(moved(0, 0, Hunk, 1), ((4, 0), Ok(())));
    assert_eq!(moved(4, 0, Hunk, 1), ((7, 0), Ok(())));
    assert_eq!(moved(0, 0, Hunk, 3), ((14, 0), Ok(())));
    // Past the last, as far as there is, and the edge said.
    assert_eq!(moved(7, 0, Hunk, 5), ((14, 0), Err(DiffEdge::Next(Hunk))));
    // Back from inside a hunk, its own header first; from its start, the one before.
    assert_eq!(moved(9, 1, Hunk, -1), ((7, 0), Ok(())));
    assert_eq!(moved(7, 0, Hunk, -1), ((4, 0), Ok(())));
    assert_eq!(moved(7, 3, Hunk, -1), ((7, 0), Ok(())));
    assert_eq!(
        moved(2, 0, Hunk, -1),
        ((2, 0), Err(DiffEdge::Previous(Hunk)))
    );
}

#[test]
fn files_start_at_their_first_header_line() {
    use DiffMotion::File;
    assert_eq!(moved(0, 0, File, 1), ((1, 0), Ok(())));
    assert_eq!(moved(1, 0, File, 1), ((10, 0), Ok(())));
    // A removed `-- ` right above an added `++ ` reads as a header when lines are read from the
    // cursor outwards: a known limit of the moves, which no pass from the first line guides.
    assert_eq!(moved(10, 0, File, 1), ((15, 0), Ok(())));
    assert_eq!(moved(12, 2, File, -1), ((10, 0), Ok(())));
    assert_eq!(moved(10, 0, File, -1), ((1, 0), Ok(())));
    assert_eq!(
        moved(1, 0, File, -1),
        ((1, 0), Err(DiffEdge::Previous(File)))
    );
    assert_eq!(
        moved(6, 0, File, -2),
        ((1, 0), Err(DiffEdge::Previous(File)))
    );
}

#[test]
fn a_spent_budget_stops_where_the_last_step_left() {
    let text = format!("@@ -1 +1 @@\n{}@@ -9 +9 @@\n", " x\n".repeat(20_000));
    let text = Rope::from(text.as_str());
    let mut selection = Selection::at(0);
    let mut budget = WalkBudget::with_limit(1 << 12);
    let result = move_by_diff(&text, &mut selection, DiffMotion::Hunk, 1, &mut budget);
    assert_eq!((selection.cursor, result), (0, Ok(())));
    assert!(budget.is_spent());
}
