//! The window tree laid out in pixels, for cards (ADR 0298, "Pixel gaps"): each run's pixels
//! less its gaps and paddings are divided into whole cells by the weights, as cells are, and each
//! window's cells start at a pixel origin of their own.
//!
//! Must not depend on: `editor`, `command`, or any GPU or window-system type; these are pure
//! functions of pixels and cells.

use super::super::cards::{Cards, PxBox};
use super::super::{CellRect, WindowRegions};
use super::cells::{distribute, window_regions};
use super::{Node, Splits, Way};
use crate::window::WindowId;

/// What a layout in pixels reads: the cards' gap and padding, a cell's width and height, and the
/// pixels a header has over its row (ADR 0300, as amended).
#[derive(Clone, Copy)]
pub(in crate::frame) struct Px {
    pub(in crate::frame) cards: Cards,
    pub(in crate::frame) cell: [u32; 2],
    pub(in crate::frame) header: u32,
}

impl Px {
    /// A cell's pixels along `way`: its width across, its height down.
    fn cell(self, way: Way) -> u32 {
        match way {
            Way::Across => self.cell[0],
            Way::Down => self.cell[1],
        }
    }

    /// The pixels a window keeps along `way` besides cells: its padding at either end, and down,
    /// what its header has over its row.
    fn window(self, way: Way) -> u32 {
        let header = match way {
            Way::Across => 0,
            Way::Down => self.header,
        };
        2 * self.cards.inside(way) + header
    }
}

impl Splits {
    /// Divides the pixels of `area` among the windows as cards, their cells from the logical
    /// cell `at` on, the regions going into `out` in the tree's order, each with its pixel
    /// origin. A window whose run cannot give it its smallest gets no cells, as
    /// [`Splits::lay_out`] has it.
    pub(in crate::frame) fn lay_out_px(
        &self,
        (area, at): (PxBox, [usize; 2]),
        (keep, px): (WindowId, Px),
        gutter: &dyn Fn(WindowId) -> usize,
        out: &mut Vec<(WindowId, WindowRegions)>,
    ) {
        let place = Place {
            area,
            at,
            cap: [usize::MAX; 2],
        };
        self.root.lay_out_px(place, (keep, px), gutter, out);
    }

    /// The pixels the tree's cards keep along `way` besides cells: their paddings, what their
    /// headers have over a row, and the gaps between them.
    pub(in crate::frame) fn chrome(&self, way: Way, px: Px) -> u32 {
        self.root.chrome(way, px)
    }
}

impl Node {
    /// The pixels it keeps along `way` besides cells: a window's own, [`Px::window`]; a
    /// run along `way`, its children's and a gap between each two; a run across it, its
    /// children's most.
    fn chrome(&self, way: Way, px: Px) -> u32 {
        match self {
            Self::Window(_) => px.window(way),
            Self::Run(run) => {
                let each = run.children.iter().map(|c| c.node.chrome(way, px));
                if run.way == way {
                    let gaps = u32::try_from(run.children.len().saturating_sub(1)).unwrap_or(0);
                    each.sum::<u32>() + gaps * px.cards.gap
                } else {
                    each.max().unwrap_or(0)
                }
            }
        }
    }

    fn lay_out_px(
        &self,
        Place { area, at, cap }: Place,
        (keep, px): (WindowId, Px),
        gutter: &dyn Fn(WindowId) -> usize,
        out: &mut Vec<(WindowId, WindowRegions)>,
    ) {
        let Self::Run(run) = self else {
            let Self::Window(id) = self else { return };
            out.push((*id, window_in((area, cap), at, px, gutter(*id))));
            return;
        };
        // Rows down, columns across.
        let axis = usize::from(run.way == Way::Across);
        let cells = run_cells(run, (area, cap[axis]), keep, px);
        let mut pixel = area.start(run.way);
        let mut cell = 0;
        for (child, cells) in run.children.iter().zip(cells) {
            let along = if cells > 0 {
                px_of(cells, px.cell(run.way)) + child.node.chrome(run.way, px)
            } else {
                0
            };
            let mut part = Place {
                area: area.part(run.way, pixel, along),
                at,
                cap,
            };
            // A child with less chrome than the most of its run's would fit more cells along
            // the run than the run gave it: it takes no more than its share.
            part.at[axis] += cell;
            part.cap[axis] = cells;
            child.node.lay_out_px(part, (keep, px), gutter, out);
            if cells > 0 {
                pixel += along + px.cards.gap;
            }
            cell += cells;
        }
    }
}

/// The cells each child of `run` takes along it in `area`: the run's pixels less the chrome of
/// the children shown, in whole cells, divided by the weights as [`distribute`] divides them.
/// A child the first division hides keeps no chrome in the second.
fn run_cells(run: &super::Run, (area, cap): (PxBox, usize), keep: WindowId, px: Px) -> Vec<usize> {
    let way = run.way;
    let weights: Vec<usize> = run.children.iter().map(|c| c.weight).collect();
    let needs: Vec<usize> = run
        .children
        .iter()
        .map(|c| c.node.needs(way, false))
        .collect();
    let kept = run
        .children
        .iter()
        .position(|c| c.node.contains(keep))
        .unwrap_or(0);
    let chrome: Vec<u32> = run
        .children
        .iter()
        .map(|c| c.node.chrome(way, px))
        .collect();
    let share = |shown: &[bool]| {
        let count = u32::try_from(shown.iter().filter(|&&s| s).count()).unwrap_or(0);
        let kept_chrome: u32 = (chrome.iter().zip(shown))
            .filter(|(_, s)| **s)
            .map(|(c, _)| c)
            .sum();
        let chrome = kept_chrome + count.saturating_sub(1) * px.cards.gap;
        let total = (area.len(way).saturating_sub(chrome) / px.cell(way).max(1)) as usize;
        let total = total.min(cap);
        let pick = |all: &[usize]| -> Vec<usize> {
            (all.iter().zip(shown))
                .filter(|(_, s)| **s)
                .map(|(v, _)| *v)
                .collect()
        };
        let kept_at = shown[..kept].iter().filter(|&&s| s).count();
        let given = distribute(total, &pick(&weights), &pick(&needs), kept_at);
        let mut given = given.into_iter();
        (shown.iter())
            .map(|&s| if s { given.next().unwrap_or(0) } else { 0 })
            .collect::<Vec<_>>()
    };
    let all = vec![true; run.children.len()];
    let first = share(&all);
    let shown: Vec<bool> = first.iter().map(|&cells| cells > 0).collect();
    if shown == all || !shown.contains(&true) {
        first
    } else {
        share(&shown)
    }
}

/// `cells` of `cell` pixels.
pub(in crate::frame) fn px_of(cells: usize, cell: u32) -> u32 {
    u32::try_from(cells)
        .unwrap_or(u32::MAX)
        .saturating_mul(cell)
}

/// Where a node of the tree is laid out: its pixels, its first logical cell, and the most cells
/// its run gave it down and across, which it takes no more of.
#[derive(Clone, Copy)]
struct Place {
    area: PxBox,
    at: [usize; 2],
    cap: [usize; 2],
}

/// A window's regions as a card in `area`: its padding inside, the whole cells that fit there
/// from the logical cell `at`, no more than `cap` down and across, and its origin, where the
/// frame's cell `(0, 0)` would be on its grid. Its header has `px.header` over its row; a window of
/// one row has no header, and starts at its padding. No divider: a gap parts it from the next.
pub(in crate::frame) fn window_in(
    (area, cap): (PxBox, [usize; 2]),
    at: [usize; 2],
    px: Px,
    gutter: usize,
) -> WindowRegions {
    let Cards { padding, sides, .. } = px.cards;
    let cells =
        |len: u32, pad: u32, cell: u32| (len.saturating_sub(2 * pad) / cell.max(1)) as usize;
    let under = area.h.saturating_sub(px.header);
    let (rows, header) = match cells(under, padding, px.cell[1]).min(cap[0]) {
        0 | 1 if px.header > 0 => (cells(area.h, padding, px.cell[1]).min(cap[0]).min(1), 0),
        rows => (rows, px.header),
    };
    let rect = CellRect {
        row: at[0],
        column: at[1],
        rows,
        columns: cells(area.w, sides, px.cell[0]).min(cap[1]),
    };
    let regions = window_regions(rect, false, gutter);
    WindowRegions {
        origin: [
            (area.x + sides).saturating_sub(px_of(at[1], px.cell[0])),
            (area.y + padding + header).saturating_sub(px_of(at[0], px.cell[1])),
        ],
        ..regions
    }
}
