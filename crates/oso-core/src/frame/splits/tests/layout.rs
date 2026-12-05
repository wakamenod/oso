//! The property of the window tree's layout (ADR 0112): whatever is done to the tree, the
//! layout tiles the frame. Its cases are run as two tests of half each, side by side.
//!
//! Must not depend on: `editor`; the tree is tested with plain ids and sizes.

use proptest::prelude::*;

use super::*;

/// What the person does to the tree.
#[derive(Clone, Debug)]
enum Op {
    Split(usize, bool),
    Remove(usize),
    Resize(usize, bool, isize),
    Balance,
    Frame(usize, usize),
    Pair(usize, bool),
    Turn(usize, bool),
    Break(usize),
    Unpair(usize),
    Aside(usize, usize),
    RemoveToNext(usize),
    Below(u8),
}

fn op() -> impl Strategy<Value = Op> {
    prop_oneof![
        (0usize..8, any::<bool>()).prop_map(|(w, across)| Op::Split(w, across)),
        (0usize..8).prop_map(Op::Remove),
        (0usize..8, any::<bool>(), -300isize..300).prop_map(|(w, a, c)| Op::Resize(w, a, c)),
        Just(Op::Balance),
        (0usize..40, 0usize..100).prop_map(|(r, c)| Op::Frame(r, c)),
        (0usize..8, any::<bool>()).prop_map(|(w, across)| Op::Pair(w, across)),
        (0usize..8, any::<bool>()).prop_map(|(w, across)| Op::Turn(w, across)),
        (0usize..8).prop_map(Op::Break),
        (0usize..8).prop_map(Op::Unpair),
        (0usize..8, 0usize..60).prop_map(|(w, c)| Op::Aside(w, c)),
        (0usize..8).prop_map(Op::RemoveToNext),
        (0u8..=100).prop_map(Op::Below),
    ]
}

proptest! {
    // Half the cases each, so that the two halves run side by side.
    #![proptest_config(ProptestConfig {
        cases: ProptestConfig::default().cases.div_ceil(2),
        ..ProptestConfig::default()
    })]

    /// The first half of the cases of [`layout_tiles_the_frame`].
    #[test]
    fn prop_the_layout_tiles_the_frame_first_half(ops in prop::collection::vec(op(), 0..40), gutter in 0usize..6) {
        layout_tiles_the_frame(ops, gutter)?;
    }

    /// The second half of the cases of [`layout_tiles_the_frame`].
    #[test]
    fn prop_the_layout_tiles_the_frame_second_half(ops in prop::collection::vec(op(), 0..40), gutter in 0usize..6) {
        layout_tiles_the_frame(ops, gutter)?;
    }
}

/// Whatever is done, every cell of the tiled area is one window's and no two windows
/// overlap; the layout shows each window of the tree once in its order, keeps the kept
/// one shown, gives each shown window a column and a row of text, and a row and a
/// modeline while all fit. `hit` and `neighbour` agree with the cells, a frame resized
/// and back lays out the same, and a removal shrinks none of the windows left but by a
/// divider it no longer draws. A pair's windows are shown together or not at all, and
/// share its cells (ADR 0122).
fn layout_tiles_the_frame(ops: Vec<Op>, gutter: usize) -> Result<(), TestCaseError> {
    let mut run = Run {
        splits: Splits::new(A),
        next: 1,
        size: size(31, 90),
        gutter,
    };
    for op in ops {
        run.apply(op)?;
        run.check()?;
    }
    Ok(())
}

/// The tree the property changes, and the frame it lays it out in.
struct Run {
    splits: Splits,
    /// The id of the next window made.
    next: u64,
    size: FrameSize,
    gutter: usize,
}

impl Run {
    fn lay(&self, size: FrameSize, keep: WindowId) -> FrameLayout {
        layout(size, &self.splits, keep, |_| self.gutter)
    }

    /// Counts a window as made when `made` is.
    fn made<E>(&mut self, made: Result<(), E>) {
        if made.is_ok() {
            self.next += 1;
        }
    }

    /// Does `op` to the tree, laid out as it is.
    fn apply(&mut self, op: Op) -> Result<(), TestCaseError> {
        let windows: Vec<WindowId> = self.splits.iter().collect();
        let frame = self.lay(self.size, windows[0]);
        let pick = |i: usize| windows[i % windows.len()];
        let way = |across: bool| if across { Way::Across } else { Way::Down };
        let new = WindowId::new(self.next);
        match op {
            Op::Split(w, across) => {
                let made = self.splits.split(pick(w), way(across), new, &frame);
                self.made(made);
            }
            Op::Remove(w) => self.remove(pick(w), &windows, &frame)?,
            Op::Resize(w, across, cells) => {
                let moved = self.splits.resize(pick(w), way(across), cells, &frame);
                prop_assert!(moved.unsigned_abs() <= cells.unsigned_abs());
                prop_assert!(moved == 0 || moved.signum() == cells.signum());
            }
            Op::Balance => self.splits.balance(),
            Op::Frame(r, c) => self.size = size(r, c),
            Op::Pair(w, across) => {
                let made = self.splits.pair(pick(w), way(across), new, &frame);
                self.made(made);
            }
            Op::Turn(w, across) => {
                let _ = self.splits.turn(pick(w), way(across), &frame);
            }
            Op::Break(w) => {
                self.splits.break_pair(pick(w), &frame);
            }
            Op::Unpair(w) => {
                self.splits.unpair(pick(w));
            }
            Op::Aside(w, c) => {
                let made = self
                    .splits
                    .split_aside(pick(w), new, Way::Across, c, &frame);
                self.made(made);
            }
            Op::RemoveToNext(w) => {
                let alone = self.splits.only(pick(w)).iter().count() == windows.len();
                prop_assert_eq!(self.splits.remove_toward_next(pick(w), &frame), !alone);
            }
            Op::Below(share) => {
                let share = crate::frame::Percent::new(share);
                let made = self.splits.split_below_all(new, share, &frame);
                self.made(made);
            }
        }
        Ok(())
    }

    /// Removes `window` from the tree of `windows`, laid out as `frame`.
    fn remove(
        &mut self,
        window: WindowId,
        windows: &[WindowId],
        frame: &FrameLayout,
    ) -> Result<(), TestCaseError> {
        // The only window or pair stays.
        let alone = self.splits.only(window).iter().count() == windows.len();
        let removed = self.splits.remove(window, frame);
        prop_assert_eq!(removed, !alone);
        let after = self.lay(self.size, windows[0]);
        let all_shown = frame.windows().iter().all(|(_, r)| shown(r.outer()));
        if !(removed && all_shown && window != windows[0]) {
            return Ok(());
        }
        // The columns beside its divider: a window held at its smallest keeps a column for
        // its divider, which it no longer draws once the removal leaves it at the right
        // edge, where its weight lays it out again.
        let beside = |r: &WindowRegions| r.outer().columns - r.divider.map_or(0, |d| d.columns);
        for (id, regions) in after.windows() {
            let Some(before) = frame.regions(*id) else {
                continue;
            };
            let (old, new) = (before.outer(), regions.outer());
            // A run that takes the cells grows its windows in proportion, so they may
            // move, but none gets smaller.
            prop_assert!(
                new.rows >= old.rows && beside(regions) >= beside(before),
                "{:?} shrank from {:?} to {:?}",
                id,
                old,
                new
            );
        }
        Ok(())
    }

    /// Checks the tree's layout, the window in its middle kept.
    fn check(&self) -> Result<(), TestCaseError> {
        let windows: Vec<WindowId> = self.splits.iter().collect();
        let keep = windows[windows.len() / 2];
        let frame = self.lay(self.size, keep);
        let laid: Vec<WindowId> = frame.windows().iter().map(|(id, _)| *id).collect();
        prop_assert_eq!(&laid, &windows);
        let FrameSize { rows, columns } = self.size;
        let resized = self.lay(size(rows / 2 + 3, columns * 2 + 1), keep);
        prop_assert!(resized.windows().len() == frame.windows().len());
        prop_assert_eq!(&self.lay(self.size, keep), &frame);
        let owners = owners(&frame, columns)?;
        prop_assert_eq!(frame.hit(frame.echo.row, 0), None);
        self.check_pairs(&frame, keep)?;
        let multiple = frame
            .windows()
            .iter()
            .filter(|(_, r)| shown(r.outer()))
            .count()
            > 1;
        for (id, regions) in frame.windows() {
            check_window(
                &frame,
                &owners,
                columns,
                (*id, regions),
                *id == keep,
                multiple,
            )?;
        }
        Ok(())
    }

    /// A pair's windows show together, and share their cells while all windows show.
    fn check_pairs(&self, frame: &FrameLayout, keep: WindowId) -> Result<(), TestCaseError> {
        let every_shown = frame.windows().iter().all(|(_, r)| shown(r.outer()));
        for [a, b] in self.splits.pairs() {
            let (a_cells, b_cells) = (outer(frame, a), outer(frame, b));
            // Together, but in an area too small for both, where the first keeps it.
            let lone = if shown(a_cells) { a_cells } else { b_cells };
            let too_small = match self.splits.pair_way(a) {
                Some(Way::Down) => lone.rows < 4,
                _ => lone.columns < 4,
            };
            if keep != a && keep != b && !too_small {
                prop_assert_eq!(shown(a_cells), shown(b_cells), "a pair shows together");
            }
            if every_shown {
                let across = a_cells.row == b_cells.row
                    && a_cells.rows == b_cells.rows
                    && a_cells.columns.abs_diff(b_cells.columns) <= 1;
                let down = a_cells.column == b_cells.column
                    && a_cells.columns == b_cells.columns
                    && a_cells.rows.abs_diff(b_cells.rows) <= 1;
                prop_assert!(
                    across || down,
                    "a pair shares its cells: {:?} {:?}",
                    a_cells,
                    b_cells
                );
            }
        }
        Ok(())
    }
}

/// The window of each cell of `frame`'s tiled area, `columns` wide, row by row, checked to
/// be exactly one and the one `hit` says: each window's cells are marked in the grid, in
/// time with the cells.
fn owners(frame: &FrameLayout, columns: usize) -> Result<Vec<Option<WindowId>>, TestCaseError> {
    let tiled = frame.echo.row;
    let mut owners: Vec<Option<WindowId>> = vec![None; tiled * columns];
    for (id, regions) in frame.windows() {
        let o = regions.outer();
        for row in o.row..(o.row + o.rows).min(tiled) {
            for column in o.column..(o.column + o.columns).min(columns) {
                let owner = &mut owners[row * columns + column];
                prop_assert!(
                    owner.is_none(),
                    "cell {},{} in {:?} and {:?}",
                    row,
                    column,
                    owner,
                    id
                );
                *owner = Some(*id);
            }
        }
    }
    for row in 0..tiled {
        for column in 0..columns {
            let owner = owners[row * columns + column];
            prop_assert!(owner.is_some(), "cell {},{} in no window", row, column);
            prop_assert_eq!(frame.hit(row, column).map(|h| h.window), owner);
        }
    }
    Ok(owners)
}

/// Checks one window of `frame`, whose tiled cells' `owners` are checked, `columns` wide.
fn check_window(
    frame: &FrameLayout,
    owners: &[Option<WindowId>],
    columns: usize,
    (id, regions): (WindowId, &WindowRegions),
    kept: bool,
    multiple: bool,
) -> Result<(), TestCaseError> {
    let tiled = frame.echo.row;
    let o = regions.outer();
    prop_assert_eq!(
        regions.gutter.columns + regions.text.columns + regions.divider.map_or(0, |d| d.columns),
        o.columns
    );
    if kept && tiled > 0 && columns > 0 {
        prop_assert!(shown(o), "the kept window shows");
    }
    if !shown(o) {
        return Ok(());
    }
    prop_assert!(regions.text.columns >= 1 && regions.text.rows >= 1);
    if let Some(divider) = regions.divider {
        prop_assert!(
            divider.column + 1 < columns,
            "a divider has a window to its right"
        );
    }
    if multiple && tiled >= 2 {
        prop_assert_eq!(regions.modeline.rows, 1);
    }
    // The window past each edge, as `hit` finds it, is the neighbour there: in the tiled
    // area, the owner `hit` was found to give.
    for side in [Side::Left, Side::Right, Side::Up, Side::Down] {
        let cells = match side {
            Side::Left | Side::Right => o.row..o.row + o.rows,
            Side::Up | Side::Down => o.column..o.column + o.columns,
        };
        for cell in cells {
            let past = match side {
                Side::Left => o.column.checked_sub(1).map(|c| (cell, c)),
                Side::Right => Some((cell, o.column + o.columns)),
                Side::Up => o.row.checked_sub(1).map(|r| (r, cell)),
                Side::Down => Some((o.row + o.rows, cell)),
            };
            let there = past.and_then(|(r, c)| {
                if r < tiled && c < columns {
                    owners[r * columns + c]
                } else {
                    frame.hit(r, c).map(|h| h.window)
                }
            });
            prop_assert_eq!(frame.neighbour(id, side, cell), there);
        }
    }
    Ok(())
}

fn shown(cells: CellRect) -> bool {
    cells.rows > 0 && cells.columns > 0
}
