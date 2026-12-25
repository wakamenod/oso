//! A float's panel as rounded boxes: the panel, its field, its selected candidate and its
//! keys, in pixels around their cells, colored by their faces and sized by the theme's
//! [`FloatStyle`] (ADR 0075, ADR 0089, ADR 0299). Each box's quad is cut to the pane's region here, on
//! the CPU, as everything else a frame draws is (ADR 0061), so the GPU draws nothing outside
//! it.
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::{CellRect, PixelGrid, PixelRect};
use oso_platform::text::CellMetrics;

use crate::pane::{ABOVE, BESIDE, Edge, EdgeChip, Face, FloatFill, InFloat, Inside, Panel};
use crate::shape::Rounded;
use crate::theme::{FloatStyle, Theme};

mod change;
mod tile;

pub(super) use change::change;
pub(super) use tile::{tile, tile_mark};

/// A card's corner's radius, in points (ADR 0298).
const CARD_RADIUS: f32 = 6.0;

/// How wide the edge is that says where the keys go, a card's or a float's, in points (ADR 0326).
const FOCUSED_EDGE: f32 = 1.5;

/// How wide an edge in `face` is, in pixels, for a point of `pt` of them: one device pixel, but
/// [`FOCUSED_EDGE`] for the one that says where the keys go.
pub(super) fn edge_width(face: Face, pt: f32) -> f32 {
    match face {
        Face::PaneEdgeFocused => whole(FOCUSED_EDGE, pt),
        _ => EDGE,
    }
}

/// A card's edge around `rect` (ADR 0298): `line` pixels of `colour`, just outside it, rounded at
/// [`CARD_RADIUS`], with no fill and no shadow, for a point of `pt` pixels.
pub(super) fn edge(rect: PixelRect, (colour, line): ([f32; 4], f32), pt: f32) -> Option<Rounded> {
    let radius = whole(CARD_RADIUS, pt);
    // Its outline and a pixel past it, that the edge's antialiasing has room.
    let reach = line + 1.0;
    let clip = PixelRect {
        x: rect.x - reach,
        y: rect.y - reach,
        width: rect.width + 2.0 * reach,
        height: rect.height + 2.0 * reach,
    };
    Rounded {
        rect: corners(rect),
        radii: [radius; 4],
        fill: [0.0; 4],
        outline: colour,
        shadow: [0.0; 4],
        params: [line, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(reach, 0.0, clip)
}

/// How far a header's pill reaches past its cells across, and its corners' radius, in points
/// (ADR 0300).
const PILL_REACH: f32 = 6.0;
const PILL_RADIUS: f32 = 5.0;

/// A header's pill over `rect` (ADR 0300): `fill`, the row high, reaching [`PILL_REACH`] past
/// it across, rounded at [`PILL_RADIUS`], with no outline and no shadow, for a point of `pt`
/// pixels.
pub(super) fn pill(rect: PixelRect, fill: [f32; 4], pt: f32) -> Option<Rounded> {
    let reach = whole(PILL_REACH, pt);
    let wide = PixelRect {
        x: rect.x - reach,
        width: rect.width + 2.0 * reach,
        ..rect
    };
    Rounded {
        rect: corners(wide),
        radii: [whole(PILL_RADIUS, pt).min(rect.height / 2.0); 4],
        fill,
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(1.0, 0.0, wide)
}

/// A device's box `rect` (ADR 0357), its corners of `radius`, filled with `fill`, with a line of
/// `line` pixels of `outline` just outside it, cut to `clip`.
pub(super) fn framed(
    rect: PixelRect,
    (radius, fill): (f32, [f32; 4]),
    (outline, line): ([f32; 4], f32),
    clip: PixelRect,
) -> Option<Rounded> {
    Rounded {
        rect: corners(rect),
        radii: [radius; 4],
        fill,
        outline,
        shadow: [0.0; 4],
        params: [line, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(line + 1.0, 0.0, clip)
}

/// `size` points in whole pixels, at least one.
pub(super) fn whole(size: f32, pt: f32) -> f32 {
    (size * pt).round().max(1.0)
}

/// The rounded boxes of `panel`, in a pane over `region` with cells of `metrics`, on the grid
/// at `origin` under cards (ADR 0298). On the frame's top row the panel and the region reach up
/// to the surface's edge, over the margin. Every float has the same frame (ADR 0299): corners
/// rounded, the shadow, the fill of its role, and an edge of one pixel, or as wide as a card's
/// while it says where the keys go (ADR 0326).
pub(super) fn boxes(
    panel: &Panel<'_>,
    ((region, boxed), down, origin): ((CellRect, Option<PixelRect>), f32, Option<[u32; 2]>),
    metrics: CellMetrics,
    theme: &Theme,
) -> impl Iterator<Item = Rounded> {
    let style = theme.panel();
    // A float at point off the grid is `down` pixels below its cells (ADR 0246).
    let grid = PixelGrid::new(metrics.width, metrics.height);
    let grid = origin
        .map_or(grid, |origin| grid.with_origin(origin))
        .moved(down);
    let pt = metrics.point();
    let clip = to_edge(grid.rect(region), region.row == 0);
    let attached = panel.cells.row == 0 && boxed.is_none();
    let all = to_edge(grid.rect(panel.cells), attached);
    let cells = inset(all, panel.fill, metrics.height);
    let cells = boxed.unwrap_or_else(|| roomy(cells, &panel.inside, (&grid, pt)));
    let line = edge_width(panel.edge, pt);
    let fill = edge_room(cells, clip, (attached, line));
    // A composer's box is inside its cells: what they lie over would show cut in half around it.
    let under = (panel.fill == FloatFill::Composer)
        .then(|| plain(all, theme.float_fill(panel.fill), clip))
        .flatten();
    let radius = style.radius * pt;
    let top = if attached { 0.0 } else { radius };
    let (shadow, down, sigma) = fit_shadow(style, pt, cells, clip);
    let body = Rounded {
        rect: corners(fill),
        radii: [top, top, radius, radius],
        fill: theme.float_fill(panel.fill),
        outline: theme.foreground(panel.edge),
        shadow,
        params: [line, down, sigma, 0.0],
        bounds: [0.0; 4],
    }
    .cut(3.0 * sigma + line + 1.0, down, clip);
    let bar = (panel.inside.bar).and_then(|face| {
        let colour = theme.foreground(face);
        left_bar(colour, (fill, [top, top, radius, radius]), pt, clip)
    });
    let field = panel
        .field
        .and_then(|field| field_box(field, panel.field_room, &grid, pt, theme, clip));
    // A chip on the keys' row is as far below its cells as that row's words are.
    let by = move |row| {
        let on = panel.inside.keys.filter(|(keys, _)| *keys == row);
        on.map_or(0.0, |(_, part)| (part.points() * pt).round())
    };
    let keys = panel.keys.iter().filter_map(move |&(key, face)| {
        key_chip(key, face, (&grid.moved(by(key.row)), metrics), theme, clip)
    });
    let selected = panel.selected.and_then(|row| {
        // Below a list's input row the rows are lower than their cells.
        let lower = panel.inside.line.is_some_and(|line| row.row > line);
        let by = if lower {
            (InFloat::List.points() * pt).round()
        } else {
            0.0
        };
        selected_box(row, Band::Inside, &grid.moved(by), pt, theme, fill, clip)
    });
    let line_under = panel
        .inside
        .line
        .and_then(|row| input_line(row, (&grid, pt), theme, (fill, clip)));
    // A menu's default head is marked in its own column only (ADR 0117).
    let marked = panel
        .marked
        .and_then(|row| selected_box(row, Band::Past, &grid, pt, theme, fill, clip));
    let tab = (
        theme.float_fill(panel.fill),
        theme.foreground(panel.edge),
        line,
    );
    let chips = panel
        .chips
        .iter()
        .filter_map(move |chip| edge_chip(chip, (&grid, pt, fill), (theme, tab), clip));
    (under.into_iter())
        .chain(body)
        .chain(bar)
        .chain(chips)
        .chain(line_under)
        .chain(field)
        .chain(selected)
        .chain(marked)
        .chain(keys)
}

/// The bar down the left of a panel's box `rect`, whose corners have `radii`, in `colour` (ADR 0353):
/// the box itself, so that its corners are the panel's, cut to its left and to `clip`.
fn left_bar(
    colour: [f32; 4],
    (rect, radii): (PixelRect, [f32; 4]),
    pt: f32,
    clip: PixelRect,
) -> Option<Rounded> {
    let left = PixelRect {
        width: whole(super::bars::WIDTH, pt).min(rect.width),
        ..rect
    };
    Rounded {
        rect: corners(rect),
        radii,
        fill: colour,
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(0.0, 0.0, cut(left, clip)?)
}

/// `rect`, a panel's cells, with the room `inside` it says: its sides out to the room beside text,
/// its top a little above its first row, and its bottom a little below its keys'.
fn roomy(rect: PixelRect, inside: &Inside, (grid, pt): (&PixelGrid, f32)) -> PixelRect {
    let points = |size: f32| (size * pt).round();
    let row = |row: usize| {
        grid.rect(CellRect {
            row,
            column: 0,
            rows: 1,
            columns: 1,
        })
    };
    let beside = match inside.sides {
        0 => 0.0,
        sides => (points(BESIDE) - sides as f32 * row(0).width).max(0.0),
    };
    let top = inside
        .first
        .map_or(rect.y, |first| row(first).y - points(ABOVE));
    let bottom = inside.keys.map_or(rect.y + rect.height, |(keys, part)| {
        let keys = row(keys);
        keys.y + keys.height + points(part.points()) + points(part.below())
    });
    PixelRect {
        x: rect.x - beside,
        y: top,
        width: rect.width + 2.0 * beside,
        height: (bottom - top).max(0.0),
    }
}

/// The line under a list's input `row`, one device pixel across the panel's `fill`.
fn input_line(
    row: usize,
    (grid, pt): (&PixelGrid, f32),
    theme: &Theme,
    (fill, clip): (PixelRect, PixelRect),
) -> Option<Rounded> {
    let cells = grid.rect(CellRect {
        row,
        column: 0,
        rows: 1,
        columns: 1,
    });
    let line = PixelRect {
        y: cells.y + cells.height + (ABOVE * pt).round(),
        height: EDGE,
        ..fill
    };
    plain(line, theme.foreground(Face::FloatEdge), cut(fill, clip)?)
}

/// `rect` in `fill`, square and with no edge, cut to `clip`.
fn plain(rect: PixelRect, fill: [f32; 4], clip: PixelRect) -> Option<Rounded> {
    Rounded {
        rect: corners(rect),
        radii: [0.0; 4],
        fill,
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(0.0, 0.0, clip)
}

/// The box of a panel filled with `fill` over `rect`, for rows `row` pixels high: a composer's is a
/// third of a row in at its top and bottom (ADR 0308, as amended), any other's is `rect`.
fn inset(rect: PixelRect, fill: FloatFill, row: f32) -> PixelRect {
    if fill != FloatFill::Composer {
        return rect;
    }
    let by = (row / 3.0).round();
    PixelRect {
        y: rect.y + by,
        height: (rect.height - 2.0 * by).max(0.0),
        ..rect
    }
}

/// An edge that does not say where the keys go, a float's or a card's, in device pixels (ADR 0298,
/// ADR 0299).
const EDGE: f32 = 1.0;

/// `cells` with room for an edge of `line` pixels around them inside `clip`: where the pane ends at
/// the panel's cells, as at a toast's top or around the search card, the edge goes on them, as what
/// is past them is another pane's (ADR 0075). An `attached` panel has no edge at its top.
fn edge_room(cells: PixelRect, clip: PixelRect, (attached, line): (bool, f32)) -> PixelRect {
    let top = if attached { cells.y } else { clip.y + line };
    let (x, y) = (cells.x.max(clip.x + line), cells.y.max(top));
    let right = (cells.x + cells.width).min(clip.x + clip.width - line);
    let bottom = (cells.y + cells.height).min(clip.y + clip.height - line);
    PixelRect {
        x,
        y,
        width: (right - x).max(0.0),
        height: (bottom - y).max(0.0),
    }
}

/// What goes behind `chip`'s words on a float's edge (ADR 0315), centred on the edge of the
/// panel's `frame` as the words are, cut to `clip`: a pill as a header's is, in its face's
/// background; or, with none, a tab in the panel's `fill` whose `edge`, `line` pixels wide, goes
/// around the words, so that the panel's does too.
fn edge_chip(
    chip: &EdgeChip,
    (grid, pt, frame): (&PixelGrid, f32, PixelRect),
    (theme, (fill, edge, line)): (&Theme, ([f32; 4], [f32; 4], f32)),
    clip: PixelRect,
) -> Option<Rounded> {
    if chip.cells.rows == 0 || chip.cells.columns == 0 {
        return None;
    }
    let cells = grid.rect(chip.cells);
    let half = (cells.height / 2.0).round();
    let y = match chip.edge {
        Edge::Top if chip.cells.row > 0 => cells.y - half,
        Edge::Top => cells.y,
        Edge::Bottom => cells.y + half,
    };
    let Some(face) = chip.pill else {
        let tab = pill(PixelRect { y, ..cells }, fill, pt)?;
        // Only its half outside the panel, and the panel's edge under the words.
        let outside = match chip.edge {
            Edge::Top => PixelRect {
                height: (frame.y + EDGE - clip.y).max(0.0),
                ..clip
            },
            Edge::Bottom => {
                let top = frame.y + frame.height - EDGE;
                PixelRect {
                    y: top,
                    height: (clip.y + clip.height - top).max(0.0),
                    ..clip
                }
            }
        };
        let tab = Rounded {
            outline: edge,
            params: [line, 0.0, 0.0, 0.0],
            ..tab
        };
        return tab.cut(line, 0.0, cut(clip, outside)?);
    };
    let rounded = pill(PixelRect { y, ..cells }, theme.background(face), pt)?;
    rounded.cut(1.0, 0.0, clip)
}

/// The answer's `field`, reaching past its cells only into `room`, cut to `clip` (ADR 0075).
fn field_box(
    field: CellRect,
    room: CellRect,
    grid: &PixelGrid,
    pt: f32,
    theme: &Theme,
    clip: PixelRect,
) -> Option<Rounded> {
    let style = theme.panel();
    if field.rows == 0 || field.columns == 0 {
        return None;
    }
    let outline = whole(style.field_outline, pt);
    let [across, up] = style.field_reach.map(|reach| (reach * pt).round());
    let cells = grid.rect(field);
    let outer = cut(
        PixelRect {
            x: cells.x - across,
            y: cells.y - up,
            width: cells.width + 2.0 * across,
            height: cells.height + 2.0 * up,
        },
        grid.rect(room),
    )?;
    let inside = PixelRect {
        x: outer.x + outline,
        y: outer.y + outline,
        width: (outer.width - 2.0 * outline).max(0.0),
        height: (outer.height - 2.0 * outline).max(0.0),
    };
    Rounded {
        rect: corners(inside),
        radii: [style.field_radius * pt; 4],
        fill: theme.background(Face::Field),
        outline: theme.foreground(Face::Field),
        shadow: [0.0; 4],
        params: [outline, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(outline + 1.0, 0.0, clip)
}

/// A key's chip in `face`'s background, cut to `clip`: a little past its `cells` across for a
/// menu's or a question's, which they only hold (ADR 0117, ADR 0326), and inside them for another
/// face's, which they pad (ADR 0075). It goes down to where the font's own line ends, so that a
/// letter's tail stays on it; its inset at the top keeps it apart from the one in the row above.
fn key_chip(
    cells: CellRect,
    face: Face,
    (grid, metrics): (&PixelGrid, CellMetrics),
    theme: &Theme,
    clip: PixelRect,
) -> Option<Rounded> {
    let style = theme.panel();
    if cells.rows == 0 || cells.columns == 0 {
        return None;
    }
    let cells = grid.rect(cells);
    let pt = metrics.point();
    let across = (style.key_inset[0] * pt).round();
    let top = whole(style.key_inset[1], pt);
    let across = match face {
        Face::MenuKey | Face::MenuKeyStay | Face::MenuKeySwitch => -(style.key_reach * pt).round(),
        _ => across,
    };
    Rounded {
        rect: [
            cells.x + across,
            cells.y + top,
            (cells.width - 2.0 * across).max(0.0),
            (cells.height - top - metrics.below).max(0.0),
        ],
        radii: [style.key_radius * pt; 4],
        fill: theme.background(face),
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(1.0, 0.0, clip)
}

/// How a selected row's band sits across its cells.
#[derive(Clone, Copy)]
enum Band {
    /// On its cells, which its caller makes as wide as it goes, kept a little inside the fill
    /// (ADR 0299).
    Inside,
    /// A little past its cells, which hold only a menu's head (ADR 0117).
    Past,
}

/// The selected candidate's `row` as a rounded band, placed across as `band` says, kept inside
/// the panel's `fill` and cut to `clip`.
fn selected_box(
    row: CellRect,
    band: Band,
    grid: &PixelGrid,
    pt: f32,
    theme: &Theme,
    fill: PixelRect,
    clip: PixelRect,
) -> Option<Rounded> {
    let style = theme.panel();
    if row.rows == 0 || row.columns == 0 {
        return None;
    }
    let reach = (style.selected_reach * pt).round();
    let cells = grid.rect(row);
    let (across, within) = match band {
        Band::Inside => (
            0.0,
            PixelRect {
                x: fill.x + reach,
                width: (fill.width - 2.0 * reach).max(0.0),
                ..fill
            },
        ),
        Band::Past => (reach, fill),
    };
    let wide = cut(
        PixelRect {
            x: cells.x - across,
            width: cells.width + 2.0 * across,
            ..cells
        },
        within,
    )?;
    Rounded {
        rect: corners(wide),
        radii: [style.selected_radius * pt; 4],
        fill: theme.background(Face::CompletionSelected),
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(1.0, 0.0, clip)
}

/// The shadow's color, offset down and sigma below `fill`. With less room above `clip`'s
/// bottom than it reaches, it shrinks and fades to fit, so it ends before the pane does rather
/// than in a hard line along its edge.
fn fit_shadow(
    style: &FloatStyle,
    pt: f32,
    fill: PixelRect,
    clip: PixelRect,
) -> ([f32; 4], f32, f32) {
    let (sigma, down) = (style.shadow_sigma * pt, style.shadow_down * pt);
    let room = (clip.y + clip.height - (fill.y + fill.height)).max(0.0);
    let fit = (room / (3.0 * sigma + down)).min(1.0);
    let mut shadow = style.shadow;
    shadow[3] *= fit;
    (shadow, down * fit, sigma * fit)
}

/// `rect` up to the surface's top edge if `attached`.
fn to_edge(rect: PixelRect, attached: bool) -> PixelRect {
    if attached {
        PixelRect {
            y: 0.0,
            height: rect.height + rect.y,
            ..rect
        }
    } else {
        rect
    }
}

fn corners(rect: PixelRect) -> [f32; 4] {
    [rect.x, rect.y, rect.width, rect.height]
}

/// What stays of `rect` inside `within`, if anything.
fn cut(rect: PixelRect, within: PixelRect) -> Option<PixelRect> {
    let x = rect.x.max(within.x);
    let y = rect.y.max(within.y);
    let right = (rect.x + rect.width).min(within.x + within.width);
    let bottom = (rect.y + rect.height).min(within.y + within.height);
    (right > x && bottom > y).then_some(PixelRect {
        x,
        y,
        width: right - x,
        height: bottom - y,
    })
}

impl Rounded {
    /// The same with its quad: the box and `margin` pixels around it, `down` more below,
    /// cut to `clip`. `None` if nothing of it is left.
    fn cut(self, margin: f32, down: f32, clip: PixelRect) -> Option<Self> {
        let [x, y, width, height] = self.rect;
        let quad = PixelRect {
            x: x - margin,
            y: y - margin,
            width: width + 2.0 * margin,
            height: height + 2.0 * margin + down,
        };
        let bounds = cut(quad, clip)?;
        Some(Self {
            bounds: [
                bounds.x,
                bounds.y,
                bounds.x + bounds.width,
                bounds.y + bounds.height,
            ],
            ..self
        })
    }
}

#[cfg(test)]
mod tests;
