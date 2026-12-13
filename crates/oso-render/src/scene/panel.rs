//! A float's panel as rounded boxes: the panel, its field, its selected candidate and its
//! keys, in pixels around their cells, colored by their faces and sized by the theme's
//! [`PanelStyle`] (ADR 0075, ADR 0089). Each box's quad is cut to the pane's region here, on
//! the CPU, as everything else a frame draws is (ADR 0061), so the GPU draws nothing outside
//! it.
//!
//! Must not depend on: `paint`, `capture` or a font backend.

use oso_core::frame::{CellRect, PixelGrid, PixelRect};

use crate::pane::{Face, Panel};
use crate::shape::Rounded;
use crate::theme::{PanelStyle, Theme};

/// One point in pixels: the cell's height over 16, so that what is sized in points follows
/// the font's size as well as the display's scale.
pub(super) fn point(cell_height: f32) -> f32 {
    cell_height / 16.0
}

/// A card's corner's radius, in points (ADR 0298).
const CARD_RADIUS: f32 = 6.0;

/// A card's edge around `rect` (ADR 0298): one device pixel of `colour`, just outside it,
/// rounded at [`CARD_RADIUS`], with no fill and no shadow, for cells `cell_height` pixels high.
pub(super) fn edge(rect: PixelRect, colour: [f32; 4], cell_height: f32) -> Option<Rounded> {
    let radius = whole(CARD_RADIUS, point(cell_height));
    // Its outline and a pixel past it, that the edge's antialiasing has room.
    let reach = 2.0;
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
        params: [1.0, 0.0, 0.0, 0.0],
        bounds: [0.0; 4],
    }
    .cut(reach, 0.0, clip)
}

/// How far a header's pill reaches past its cells across, and its corners' radius, in points
/// (ADR 0300).
const PILL_REACH: f32 = 6.0;
const PILL_RADIUS: f32 = 5.0;

/// A header's pill over `rect` (ADR 0300): `fill`, the row high, reaching [`PILL_REACH`] past
/// it across, rounded at [`PILL_RADIUS`], with no outline and no shadow, for cells `cell_height`
/// pixels high.
pub(super) fn pill(rect: PixelRect, fill: [f32; 4], cell_height: f32) -> Option<Rounded> {
    let pt = point(cell_height);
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

/// `size` points in whole pixels, at least one.
fn whole(size: f32, pt: f32) -> f32 {
    (size * pt).round().max(1.0)
}

/// The rounded boxes of `panel`, in a pane over `region` with cells of `cell` pixels, on the grid
/// at `origin` under cards (ADR 0298). On the frame's top row the panel and the region reach up
/// to the surface's edge, over the margin.
pub(super) fn boxes(
    panel: &Panel<'_>,
    (region, down, origin): (CellRect, f32, Option<[u32; 2]>),
    cell: [f32; 2],
    theme: &Theme,
) -> impl Iterator<Item = Rounded> {
    let style = theme.panel();
    // A float at point off the grid is `down` pixels below its cells (ADR 0246).
    let grid = PixelGrid::new(cell[0], cell[1]);
    let grid = origin
        .map_or(grid, |origin| grid.with_origin(origin))
        .moved(down);
    let pt = point(cell[1]);
    let clip = to_edge(grid.rect(region), region.row == 0);
    let attached = panel.cells.row == 0;
    let fill = to_edge(grid.rect(panel.cells), attached);
    // A completion's float is square, on the text's background, with a border and no shadow
    // (ADR 0076).
    let radius = if panel.border { 0.0 } else { style.radius * pt };
    let top = if attached { 0.0 } else { radius };
    let (outline, hairline, background) = if panel.border {
        let width = whole(style.border_width, pt);
        (style.border, width, theme.background(Face::Text))
    } else {
        let width = whole(style.hairline, pt);
        // A prompt's panel, in a fill of its own (ADR 0241).
        (theme.background(Face::FloatBorder), width, style.fill)
    };
    let (shadow, down, sigma) = if panel.border {
        ([0.0; 4], 0.0, 0.0)
    } else {
        fit_shadow(style, pt, fill, clip)
    };
    let frame = panel
        .border
        .then(|| border_box(fill, hairline, outline, clip))
        .flatten();
    let outline_width = if panel.border { 0.0 } else { hairline };
    let body = Rounded {
        rect: corners(fill),
        radii: [top, top, radius, radius],
        fill: background,
        outline,
        shadow,
        params: [outline_width, down, sigma, 0.0],
        bounds: [0.0; 4],
    }
    .cut(3.0 * sigma + hairline + 1.0, down, clip);
    let field = panel
        .field
        .and_then(|field| field_box(field, panel.field_room, &grid, pt, theme, clip));
    let keys = panel
        .keys
        .iter()
        .filter_map(move |&(key, face)| key_chip(key, face, &grid, pt, theme, clip));
    let selected = panel
        .selected
        .and_then(|row| selected_box(row, panel.border, &grid, pt, theme, fill, clip));
    // A menu's default head is marked in its own column only (ADR 0117).
    let marked = panel
        .marked
        .and_then(|row| selected_box(row, false, &grid, pt, theme, fill, clip));
    frame
        .into_iter()
        .chain(body)
        .chain(field)
        .chain(selected)
        .chain(marked)
        .chain(keys)
}

/// A border of `width` pixels in `color` around `fill`: a square box behind it, as an outline
/// drawn outside the fill rounds its outer corners (ADR 0076).
fn border_box(fill: PixelRect, width: f32, color: [f32; 4], clip: PixelRect) -> Option<Rounded> {
    Rounded {
        rect: [
            fill.x - width,
            fill.y - width,
            fill.width + 2.0 * width,
            fill.height + 2.0 * width,
        ],
        radii: [0.0; 4],
        fill: color,
        outline: [0.0; 4],
        shadow: [0.0; 4],
        params: [0.0; 4],
        bounds: [0.0; 4],
    }
    .cut(1.0, 0.0, clip)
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

/// A key's chip in `face`'s background, cut to `clip`: inside its `cells` for a question's key,
/// which they pad (ADR 0075), and a little past them across for a menu's, which they only hold
/// (ADR 0117).
fn key_chip(
    cells: CellRect,
    face: Face,
    grid: &PixelGrid,
    pt: f32,
    theme: &Theme,
    clip: PixelRect,
) -> Option<Rounded> {
    let style = theme.panel();
    if cells.rows == 0 || cells.columns == 0 {
        return None;
    }
    let cells = grid.rect(cells);
    let [inset, up] = style.key_inset.map(|inset| (inset * pt).round());
    let across = match face {
        Face::MenuKey | Face::MenuKeyStay | Face::MenuKeySwitch => -(style.key_reach * pt).round(),
        _ => inset,
    };
    Rounded {
        rect: [
            cells.x + across,
            cells.y + up,
            (cells.width - 2.0 * across).max(0.0),
            (cells.height - 2.0 * up).max(0.0),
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

/// The selected candidate's `row`, a little wider than its cells, kept inside the panel's
/// `fill` and cut to `clip`, or, as a `bar`, square on its cells, which the caller makes as
/// wide as the bar goes (ADR 0076).
fn selected_box(
    row: CellRect,
    bar: bool,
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
    let across = if bar {
        0.0
    } else {
        (style.selected_reach * pt).round()
    };
    let cells = grid.rect(row);
    let wide = cut(
        PixelRect {
            x: cells.x - across,
            width: cells.width + 2.0 * across,
            ..cells
        },
        fill,
    )?;
    let radius = if bar { 0.0 } else { style.selected_radius * pt };
    Rounded {
        rect: corners(wide),
        radii: [radius; 4],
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
    style: &PanelStyle,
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
