//! Tests of cards in pixels (ADR 0298, "Pixel gaps"): cells and chrome add up to the surface,
//! no two cards' pixels meet, a pixel maps back to its cell, a gap's pixel hits the window
//! before it, and laying out again gives the same cells.
//!
//! Must not depend on: `editor`; the frame is tested with plain ids and pixels.

use proptest::prelude::*;

use super::*;
use crate::frame::{PixelGrid, layout, layout_into};

const A: WindowId = WindowId::new(0);
const B: WindowId = WindowId::new(1);
const C: WindowId = WindowId::new(2);
const D: WindowId = WindowId::new(3);

const CARDS: Cards = Cards {
    gap: 12,
    padding: 8,
    sides: 8,
};

/// `splits` laid out as `cards` on a surface of `surface` pixels, in cells of `cell` pixels.
fn lay(splits: &Splits, surface: [u32; 2], cell: [u32; 2], cards: Cards) -> FrameLayout {
    let size = FrameSize {
        rows: 1,
        columns: 1,
    };
    let mut frame = layout(size, splits, A, |_| 0);
    frame.set_grid(PixelGrid::new(cell[0] as f32, cell[1] as f32));
    frame.set_cards(Some(cards));
    frame.set_surface(surface[0], surface[1]);
    layout_into(&mut frame, size, (splits, None, None), A, |_| 0);
    frame
}

/// [`lay`], with each window's status row a header, its name in `scaled` cells.
fn lay_headed(
    splits: &Splits,
    surface: [u32; 2],
    (cell, scaled): ([u32; 2], [u32; 2]),
    cards: Cards,
) -> FrameLayout {
    let mut frame = lay(splits, surface, cell, cards);
    frame.set_line(WindowLine::Header);
    frame.set_grid(
        PixelGrid::new(cell[0] as f32, cell[1] as f32)
            .with_scaled(scaled[0] as f32, scaled[1] as f32),
    );
    let size = frame.size();
    layout_into(&mut frame, size, (splits, None, None), A, |_| 0);
    frame
}

/// The cell under the pixel at `x` and `y`, on a grid of the frame's cells without cards.
fn at(frame: &FrameLayout, x: f64, y: f64) -> Option<(usize, usize)> {
    frame.cell_at(grid(frame), x, y)
}

/// The host's grid for `frame`'s cells, which cards place on grids of their own.
fn grid(frame: &FrameLayout) -> PixelGrid {
    PixelGrid::new(frame.cell_width as f32, frame.cell_height as f32)
}

/// The window and way a drag from `x` and `y` moves an edge of.
fn gap(frame: &FrameLayout, x: f64, y: f64) -> Option<(WindowId, Way)> {
    frame.gap_at(grid(frame), x, y)
}

/// `A` with `splits` made in turn: each splits the `n`th window so far `way`, the new window
/// next of `B`, `C` and `D`.
fn tree(made: &[(usize, Way)]) -> Splits {
    let mut splits = Splits::new(A);
    let big = FrameSize {
        rows: 400,
        columns: 800,
    };
    let mut ids = vec![A];
    for (&(at, way), new) in made.iter().zip([B, C, D]) {
        let frame = layout(big, &splits, A, |_| 0);
        let target = ids[at % ids.len()];
        if splits.split(target, way, new, &frame).is_ok() {
            ids.push(new);
        }
    }
    splits
}

/// The card around `window`'s cells.
fn card(frame: &FrameLayout, window: WindowId) -> PxBox {
    let regions = frame.regions(window).unwrap();
    frame.card_box(regions, frame.cards().unwrap())
}

#[test]
fn one_window_is_a_card_inside_the_gap_with_the_echo_area_under_it() {
    let frame = lay(&Splits::new(A), [1000, 800], [10, 20], CARDS);
    // 1000 - 2 * 12 = 976 wide; 976 - 16 = 960, 96 cells; the echo area's row 97. 800 - 24 = 776 high, less the echo
    // area's row and a gap: 744, 728 inside the padding, 36 rows.
    let regions = *frame.regions(A).unwrap();
    assert_eq!(
        regions.outer(),
        CellRect {
            row: 0,
            column: 0,
            rows: 36,
            columns: 96,
        }
    );
    assert_eq!(regions.origin(), [20, 20]);
    assert_eq!(regions.divider, None);
    assert_eq!(
        card(&frame, A),
        PxBox {
            x: 12,
            y: 12,
            w: 976,
            h: 736,
        }
    );
    assert_eq!(
        frame.echo,
        CellRect {
            row: 36,
            column: 0,
            rows: 1,
            columns: 97,
        }
    );
    // Under the tree's 744 pixels and a gap.
    assert_eq!(frame.origin_at(36, 0), [12, 12 + 744 + 12 - 36 * 20]);
    assert_eq!(
        frame.size(),
        FrameSize {
            rows: 37,
            columns: 97,
        }
    );
}

#[test]
fn two_windows_side_by_side_are_a_gap_apart_and_each_has_its_own_origin() {
    let splits = tree(&[(0, Way::Across)]);
    let frame = lay(&splits, [1000, 800], [10, 20], CARDS);
    let (a, b) = (card(&frame, A), card(&frame, B));
    assert_eq!(b.x, a.x + a.w + CARDS.gap);
    let [ra, rb] = [A, B].map(|id| *frame.regions(id).unwrap());
    assert_eq!(
        rb.outer().column,
        ra.outer().column + ra.outer().columns,
        "no cell between"
    );
    assert_eq!((ra.divider, rb.divider), (None, None));
    // B's first cell starts inside its padding.
    let first = rb.outer().column;
    assert_eq!(rb.origin()[0] + first as u32 * 10, b.x + CARDS.padding);
    // A drag from the gap moves A's right edge; one in B's padding is in B's first cell, and
    // moves no edge.
    let y = f64::from(a.y + 100);
    let between = f64::from(a.x + a.w + 6);
    assert_eq!(gap(&frame, between, y), Some((A, Way::Across)));
    let padding = f64::from(b.x + 2);
    assert_eq!(at(&frame, padding, y).unwrap().1, first);
    assert_eq!(gap(&frame, padding, y), None);
}

#[test]
fn a_drag_from_the_gap_between_stacked_windows_moves_the_upper_one_s_edge() {
    let splits = tree(&[(0, Way::Down)]);
    let frame = lay(&splits, [1000, 800], [10, 20], CARDS);
    let (a, b) = (card(&frame, A), card(&frame, B));
    assert_eq!(b.y, a.y + a.h + CARDS.gap);
    let between = gap(&frame, f64::from(a.x + 50), f64::from(a.y + a.h + 4));
    assert_eq!(between, Some((A, Way::Down)));
    assert_eq!(at(&frame, 5.0, 5.0), None, "the frame's margin is no cell");
}

/// Without cards, a drag from a divider's column moves its window's right edge, and one from
/// a window's text none.
#[test]
fn without_cards_a_divider_s_column_moves_its_window_s_edge() {
    let splits = tree(&[(0, Way::Across)]);
    let frame = layout(
        FrameSize {
            rows: 20,
            columns: 81,
        },
        &splits,
        A,
        |_| 0,
    );
    let grid = PixelGrid::new(10.0, 20.0);
    let divider = frame.regions(A).unwrap().divider.unwrap();
    let [x, y] = grid.cell(2, divider.column as i64);
    assert_eq!(
        frame.gap_at(grid, f64::from(x) + 5.0, f64::from(y) + 5.0),
        Some((A, Way::Across))
    );
    assert_eq!(frame.gap_at(grid, 25.0, 45.0), None, "A's text");
}

/// A gap too big for the echo area's row and the gap above it, on a small surface, leaves the
/// row out, as too few rows do, rather than pushing it past the bottom gap.
#[test]
fn a_gap_the_echo_row_cannot_take_with_it_leaves_the_row_out() {
    let small = Cards {
        gap: 30,
        padding: 0,
        sides: 0,
    };
    let frame = lay(&tree(&[]), [100, 100], [4, 11], small);
    assert_eq!(frame.echo.rows, 0);
    let card = card(&frame, A);
    assert!(card.y + card.h + small.gap <= 100, "{card:?}");
    // With room for both, the row comes back.
    let frame = lay(&tree(&[]), [100, 120], [4, 11], small);
    assert_eq!(frame.echo.rows, 1);
}

/// The side window at the tree's left and the browser area at its right are cards of their
/// own, a gap from the tree's (ADR 0121, ADR 0234).
#[test]
fn the_side_window_and_the_browser_area_are_cards_beside_the_tree() {
    let splits = Splits::new(A);
    let area = Splits::new(C);
    let mut frame = lay(&splits, [1600, 800], [10, 20], CARDS);
    let side = SideColumns {
        window: B,
        columns: 30,
    };
    let browser = AreaColumns {
        splits: &area,
        share: 3_000,
    };
    let size = frame.size();
    layout_into(
        &mut frame,
        size,
        (&splits, Some(side), Some(browser)),
        A,
        |_| 0,
    );
    let [b, a, c] = [B, A, C].map(|id| card(&frame, id));
    assert_eq!(b.x, CARDS.gap);
    assert_eq!(a.x, b.x + b.w + CARDS.gap);
    assert_eq!(c.x, a.x + a.w + CARDS.gap);
    assert!(c.x + c.w + CARDS.gap <= 1600);
    let columns = [B, A, C].map(|id| frame.regions(id).unwrap().outer());
    assert_eq!(columns[0].columns, 30);
    assert_eq!(columns[1].column, 30, "no cell between them");
    assert_eq!(columns[2].column, columns[1].column + columns[1].columns);
}

#[test]
fn no_cards_keeps_the_one_grid_and_its_margin() {
    let frame = layout(
        FrameSize {
            rows: 10,
            columns: 20,
        },
        &tree(&[(0, Way::Across)]),
        A,
        |_| 0,
    );
    assert_eq!(frame.cards(), None);
    assert_eq!(frame.origin_at(3, 15), MARGIN);
    assert_eq!(at(&frame, 8.0 + 2.5, 8.0 + 4.5), Some((4, 2)));
    assert!(frame.regions(A).unwrap().divider.is_some());
}

/// The room at a card's sides takes columns, and the room above and below its cells takes rows
/// (ADR 0298, as amended).
#[test]
fn a_card_s_sides_have_a_room_of_their_own() {
    let wide = Cards { sides: 16, ..CARDS };
    for splits in [Splits::new(A), tree(&[(0, Way::Across)])] {
        let (usual, wide) = (
            lay(&splits, [1000, 800], [10, 20], CARDS),
            lay(&splits, [1000, 800], [10, 20], wide),
        );
        let (one, other) = (usual.regions(A).unwrap(), wide.regions(A).unwrap());
        assert_eq!(other.origin(), [one.origin()[0] + 8, one.origin()[1]]);
        assert_eq!(other.outer().rows, one.outer().rows);
        assert!(other.outer().columns < one.outer().columns);
        let (card, cells) = (card(&wide, A), other.outer());
        assert_eq!(card.w, cells.columns as u32 * 10 + 32);
        assert_eq!(card.h, cells.rows as u32 * 20 + 16);
    }
}

#[test]
fn a_header_has_room_over_its_row_which_is_its_cell_to_the_pointer() {
    let sizes = ([10, 20], [12, 24]);
    let frame = lay_headed(&Splits::new(A), [1000, 600], sizes, CARDS);
    let regions = frame.regions(A).unwrap();
    // Three quarters of a line of 20 pixels, and the 4 a scaled row has over a cell.
    assert_eq!(frame.header_room(regions), 19);
    assert_eq!(regions.origin(), [20, 12 + 8 + 19]);
    let before = lay(&Splits::new(A), [1000, 600], [10, 20], CARDS);
    let rows = |frame: &FrameLayout| frame.regions(A).unwrap().outer().rows;
    assert_eq!(rows(&before) - rows(&frame), 1, "a row and a bit");
    // The room is the card's, and its pixels are the header's row.
    assert_eq!(card(&frame, A).y, 12);
    assert_eq!(at(&frame, 105.0, 14.0), Some((0, 8)));
    assert_eq!(at(&frame, 105.0, 43.0), Some((0, 8)));
    assert_eq!(at(&frame, 105.0, 65.0), Some((1, 8)));
    let under = frame.card_under_header(regions).unwrap();
    assert_eq!((under.x, under.y), (-8.0, -27.0));
    assert_eq!(before.card_under_header(before.regions(A).unwrap()), None);
}

#[test]
fn a_window_too_low_for_a_header_keeps_its_row_and_has_no_room_over_it() {
    // One row of 20, its padding and the gaps, and not the 19 a header would have besides.
    let sizes = ([10, 20], [12, 24]);
    let mut frame = lay_headed(&Splits::new(A), [1000, 82], sizes, CARDS);
    frame.set_echo_area(false);
    let size = frame.size();
    layout_into(&mut frame, size, (&Splits::new(A), None, None), A, |_| 0);
    let regions = frame.regions(A).unwrap();
    assert_eq!((regions.outer().rows, regions.header.rows), (1, 0));
    assert_eq!(frame.header_room(regions), 0);
    assert_eq!(regions.origin(), [20, 20]);
}

/// A tree's splits, a surface, a cell and cards' gap, padding and sides.
type Shape = (Vec<(usize, Way)>, [u32; 2], [u32; 2], Cards);

/// A tree of up to four windows, a surface, a cell and cards' gap, padding and sides.
fn shapes() -> impl Strategy<Value = Shape> {
    let way = prop_oneof![Just(Way::Across), Just(Way::Down)];
    (
        prop::collection::vec((0usize..4, way), 0..4),
        (100u32..3000, 100u32..2000),
        (4u32..24, 8u32..48),
        (0u32..32, 0u32..16, 0u32..16),
    )
        .prop_map(|(made, (w, h), (cw, ch), (gap, padding, sides))| {
            (
                made,
                [w, h],
                [cw, ch],
                Cards {
                    gap,
                    padding,
                    sides,
                },
            )
        })
}

proptest! {
    #![proptest_config(ProptestConfig {
        cases: 256,
        ..ProptestConfig::default()
    })]

    /// Cells and chrome add up to no more than the surface, no two cards meet, each is a gap
    /// from the frame's edges, and each cell's pixels map back to it through its origin.
    #[test]
    fn cards_fit_the_surface_apart_and_map_back((made, surface, cell, cards) in shapes()) {
        let splits = tree(&made);
        let scaled = [cell[0] * 6 / 5, cell[1] * 6 / 5];
        for frame in [
            lay(&splits, surface, cell, cards),
            lay_headed(&splits, surface, (cell, scaled), cards),
        ] {
            let shown: Vec<(WindowId, PxBox)> = (frame.windows().iter())
                .filter(|(_, regions)| regions.has_cells())
                .map(|(id, regions)| (*id, frame.card_box(regions, cards)))
                .collect();
            for (id, card) in &shown {
                prop_assert!(card.x >= cards.gap && card.y >= cards.gap, "{id:?} {card:?}");
                prop_assert!(card.x + card.w + cards.gap <= surface[0], "{id:?} {card:?}");
                prop_assert!(card.y + card.h + cards.gap <= surface[1], "{id:?} {card:?}");
                let regions = frame.regions(*id).unwrap();
                let outer = regions.outer();
                for (row, column) in [
                    (outer.row, outer.column),
                    (outer.row + outer.rows - 1, outer.column + outer.columns - 1),
                ] {
                    prop_assert_eq!(frame.origin_at(row, column), regions.origin());
                    let [x, y] = regions.origin();
                    let x = f64::from(x) + (column as f64 + 0.5) * f64::from(cell[0]);
                    let y = f64::from(y) + (row as f64 + 0.5) * f64::from(cell[1]);
                    prop_assert_eq!(at(&frame, x, y), Some((row, column)));
                }
            }
            for (i, (a, one)) in shown.iter().enumerate() {
                for (b, other) in &shown[i + 1..] {
                    let apart_x = one.x + one.w + cards.gap <= other.x
                        || other.x + other.w + cards.gap <= one.x;
                    let apart_y = one.y + one.h + cards.gap <= other.y
                        || other.y + other.h + cards.gap <= one.y;
                    prop_assert!(apart_x || apart_y, "{a:?} {one:?} and {b:?} {other:?}");
                }
            }
            if frame.echo.rows > 0 {
                let [_, y] = frame.origin_at(frame.echo.row, 0);
                let top = y + frame.echo.row as u32 * cell[1];
                let lowest = shown.iter().map(|(_, card)| card.y + card.h).max().unwrap_or(0);
                prop_assert!(top >= lowest + cards.gap, "the echo area under the cards");
                prop_assert!(top + cell[1] + cards.gap <= surface[1]);
            }
        }
    }

    /// A surface laid out at another size and back gives the same cells and origins.
    #[test]
    fn laying_out_again_gives_the_same_cells((made, surface, cell, cards) in shapes()) {
        let splits = tree(&made);
        let first = lay(&splits, surface, cell, cards);
        let mut frame = lay(&splits, [surface[0] / 2 + 50, surface[1] / 2 + 50], cell, cards);
        frame.set_surface(surface[0], surface[1]);
        layout_into(&mut frame, first.size(), (&splits, None, None), A, |_| 0);
        prop_assert_eq!(frame, first);
    }
}
