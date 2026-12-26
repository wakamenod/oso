//! Tests of where a panel's boxes are in pixels: a key's cap holds its letters' tails at every
//! size of text, and a panel's edge is drawn whole where its pane ends at its cells.
//!
//! Must not depend on: the GPU or the app.

use oso_core::frame::CellRect;
use oso_platform::text::{self, CellMetrics, FontRequest, FontStyle, TextSystem};

use super::super::tests::{rect, theme};
use super::{EDGE, boxes};
use crate::pane::{Face, FloatFill, Panel};
use crate::shape::Rounded;

/// A panel on `cells` with the caps of `keys`.
fn panel(cells: CellRect, keys: &[(CellRect, Face)]) -> Panel<'_> {
    Panel {
        cells,
        field: None,
        field_room: cells,
        keys,
        marked: None,
        selected: None,
        fill: FloatFill::Surface,
        edge: Face::FloatEdge,
        chips: &[],
        inside: crate::pane::Inside::NONE,
    }
}

/// The boxes of `panel` in a pane over `region`.
fn drawn(panel: &Panel<'_>, region: CellRect, metrics: CellMetrics) -> Vec<Rounded> {
    boxes(panel, ((region, None), 0.0, None), metrics, &theme()).collect()
}

/// The system's font at each size the caps are checked at; none where it does not load.
fn fonts() -> impl Iterator<Item = (String, Box<dyn TextSystem>)> {
    let sizes = [
        (8.0, None),
        (13.0, None),
        (15.0, Some(1.3)),
        (20.0, None),
        (32.0, Some(2.0)),
    ];
    sizes
        .into_iter()
        .flat_map(|size| [(size, 1.0), (size, 2.0)])
        .filter_map(|((size_pt, line_height), scale)| {
            let request = FontRequest {
                families: &["Menlo"],
                size_pt,
                line_height,
                ligatures: false,
            };
            let what = format!("{size_pt} pt, line height {line_height:?}, scale {scale}");
            Some((what, text::load(&request, scale).ok()?))
        })
}

/// How far below its row's top the lowest pixel of `text` is.
fn bottom(system: &mut dyn TextSystem, text: &str) -> f32 {
    let mut shaped = Vec::new();
    system.shape(text, FontStyle::default(), &mut shaped);
    let ascent = system.metrics().ascent;
    let below = shaped.iter().filter_map(|glyph| {
        let bitmap = system.rasterize(glyph.key)?;
        // A bitmap may end in a row with nothing in it.
        let rows = bitmap.data.chunks(bitmap.width as usize);
        let inked = rows
            .enumerate()
            .filter(|(_, row)| row.iter().any(|&c| c > 0));
        let last = inked.map(|(row, _)| row + 1).next_back()?;
        Some(ascent - bitmap.top as f32 + last as f32)
    });
    below.fold(0.0, f32::max)
}

#[test]
fn a_keys_cap_holds_its_letters_tails_and_caps_in_rows_one_under_the_other_stay_apart() {
    for (what, mut system) in fonts() {
        let metrics = system.metrics();
        let tails = bottom(&mut *system, "qpyjg");
        for face in [Face::Key, Face::MenuKey] {
            let keys = [(rect(2, 2, 1, 3), face), (rect(3, 2, 1, 3), face)];
            let caps = drawn(&panel(rect(1, 1, 4, 8), &keys), rect(0, 0, 8, 12), metrics);
            let [.., upper, lower] = &caps[..] else {
                panic!("two caps");
            };
            let top = 8.0 + 2.0 * metrics.height;
            let end = upper.rect[1] + upper.rect[3];
            assert!(
                top + tails <= end,
                "{what}: the tails end at {tails}, the cap at {}",
                end - top
            );
            assert!(lower.rect[1] >= end + 1.0, "{what}: the caps touch");
        }
    }
}

/// A list's panel starts and ends a few points from what it shows, reaches out to the room beside
/// its text, has a line of one pixel under its input row, and its selected row where its rows are
/// (ADR 0299, as amended); and it stays in the cells kept for it, at every size.
#[test]
fn a_list_s_panel_keeps_its_room_inside_the_rows_kept_for_it() {
    use crate::pane::{ABOVE, InFloat, Inside};
    let mut metrics: Vec<_> = (fonts().map(|(what, system)| (what, system.metrics()))).collect();
    metrics.push(("a fake".to_owned(), FAKE));
    for (what, metrics) in metrics {
        // Rows 1 to 7: a row of room, the input, three candidates, the keys and a row of room.
        let cells = rect(1, 2, 7, 20);
        let list = Panel {
            selected: Some(rect(3, 3, 1, 18)),
            inside: Inside {
                sides: 1,
                first: Some(2),
                line: Some(2),
                keys: Some((6, InFloat::Keys)),
                ..Inside::NONE
            },
            ..panel(cells, &[])
        };
        let pt = metrics.point();
        let room = |points: f32| (points * pt).round();
        let row = |row: usize| 8.0 + row as f32 * metrics.height;
        let boxes = drawn(&list, rect(0, 0, 12, 30), metrics);
        let [x, y, width, height] = boxes[0].rect;
        assert_eq!(y, row(2) - room(ABOVE), "{what}");
        assert_eq!(y + height, row(7) + room(12.0) + room(4.0), "{what}");
        assert!(y >= row(1) && y + height <= row(8) + 1.0, "{what}");
        let text = 8.0 + 3.0 * metrics.width;
        assert!(text - x >= room(10.0) - 0.5, "{what}: {x}");
        assert!((x + width / 2.0 - (8.0 + 12.0 * metrics.width)).abs() < 0.01);
        let line = (boxes.iter().find(|one| one.rect[3] == EDGE)).expect("a line");
        assert_eq!(line.rect, [x, row(3) + room(ABOVE), width, EDGE], "{what}");
        assert_eq!(line.fill, theme().foreground(Face::FloatEdge));
        let selected = theme().background(Face::CompletionSelected);
        let band = (boxes.iter().find(|one| one.fill == selected)).expect("a band");
        assert!(band.rect[1] >= line.rect[1] + EDGE, "{what}: over the line");
        assert!(band.rect[1] >= row(3) + room(10.0), "{what}");
    }
}

/// A question's panel has as much room below its answers as above its label.
#[test]
fn a_question_s_panel_has_the_same_room_above_and_below() {
    use crate::pane::{InFloat, Inside};
    let question = Panel {
        inside: Inside {
            sides: 2,
            first: Some(2),
            keys: Some((4, InFloat::Answers)),
            ..Inside::NONE
        },
        ..panel(rect(1, 2, 5, 20), &[])
    };
    let [_, y, _, height] = drawn(&question, rect(0, 0, 12, 30), FAKE)[0].rect;
    let (label, end) = (8.0 + 2.0 * 20.0, 8.0 + 5.0 * 20.0);
    assert_eq!(label - y, y + height - end);
    assert!(label > y);
}

/// A float of what waits has a bar down its left, 3 points wide and inside its edge, in the panel's
/// own round corners; the rows of its band are not under it, and another float has none (ADR 0353).
#[test]
fn a_bar_is_down_the_left_of_a_panel_that_has_one() {
    use crate::pane::Inside;
    let barred = |bar| Panel {
        selected: Some(rect(3, 2, 2, 20)),
        inside: Inside {
            sides: 2,
            bar,
            ..Inside::NONE
        },
        ..panel(rect(1, 2, 6, 20), &[])
    };
    let region = rect(0, 0, 12, 30);
    let bar = Some(Face::RequestTitle);
    let [body, bar, band] = drawn(&barred(bar), region, FAKE)[..] else {
        panic!("a panel, its bar and a band");
    };
    assert_eq!(bar.fill, theme().foreground(Face::RequestTitle));
    assert_eq!((bar.rect, bar.radii), (body.rect, body.radii));
    let [x, y, _, height] = body.rect;
    // 3 points of 20 / 16 px.
    assert_eq!(bar.bounds, [x, y, x + 4.0, y + height]);
    assert!(band.rect[0] >= bar.bounds[2], "{band:?}");
    assert_eq!(band.rect[3], 2.0 * FAKE.height, "both rows of the option");
    assert_eq!(drawn(&barred(None), region, FAKE).len(), 2);
}

/// A list's selected row has a bar 3 points wide at its left, in the band's round corners and
/// outside the row's cells, where its text starts; a row with none keeps its band (ADR 0076).
#[test]
fn a_bar_is_at_the_left_of_a_list_s_selected_row() {
    use crate::pane::Inside;
    let list = |selected_bar| Panel {
        selected: Some(rect(3, 3, 1, 18)),
        inside: Inside {
            sides: 1,
            selected_bar,
            ..Inside::NONE
        },
        ..panel(rect(1, 2, 6, 20), &[])
    };
    let region = rect(0, 0, 12, 30);
    let [_, plain] = drawn(&list(false), region, FAKE)[..] else {
        panic!("a panel and a band");
    };
    let [body, band, bar] = drawn(&list(true), region, FAKE)[..] else {
        panic!("a panel, a band and its bar");
    };
    assert_eq!(band.fill, theme().background(Face::CompletionSelected));
    assert_eq!(bar.fill, theme().foreground(Face::SessionPointBar));
    assert_eq!((bar.rect, bar.radii), (band.rect, band.radii));
    // 3 points of 20 / 16 px, all of them left of the plain band, whose right end stays.
    let [x, y, width, height] = band.rect;
    assert_eq!(bar.bounds, [x, y, x + 4.0, y + height]);
    assert_eq!(x + 4.0, plain.rect[0]);
    assert_eq!(x + width, plain.rect[0] + plain.rect[2]);
    assert!(x > body.rect[0], "inside the panel's edge");
}

const FAKE: CellMetrics = CellMetrics {
    width: 10.0,
    height: 20.0,
    ascent: 16.0,
    descent: 4.0,
    above: 0.0,
    below: 0.0,
};

/// Whether `panel`'s edge, `line` pixels just outside its box, is inside what is drawn of it at the
/// left, the top, the right and the bottom.
fn edges(panel: &Rounded, line: f32) -> [bool; 4] {
    let ([x, y, width, height], [left, top, right, bottom]) = (panel.rect, panel.bounds);
    [
        left <= x - line,
        top <= y - line,
        right >= x + width + line,
        bottom >= y + height + line,
    ]
}

#[test]
fn a_panels_edge_is_whole_where_its_pane_ends_at_its_cells() {
    let metrics = CellMetrics {
        width: 10.0,
        height: 20.0,
        ascent: 16.0,
        descent: 4.0,
        above: 0.0,
        below: 0.0,
    };
    let region = rect(1, 0, 10, 30);
    // A toast at its window's top, of one row and of two, and at its bottom; the search card,
    // whose pane is its own cells; and a float away from every side.
    let flush = [
        (rect(1, 10, 1, 12), region),
        (rect(1, 10, 2, 12), region),
        (rect(10, 1, 1, 12), region),
        (rect(1, 2, 1, 20), rect(1, 2, 1, 20)),
        (rect(4, 5, 3, 12), region),
    ];
    for (cells, region) in flush {
        let body = drawn(&panel(cells, &[]), region, metrics)[0];
        assert_eq!(
            edges(&body, EDGE),
            [true; 4],
            "{cells:?} in {region:?}: {body:?}"
        );
        let [x, y, width, height] = body.rect;
        // Inside its own cells, so that nothing beside them is drawn on.
        let (left, top) = (
            8.0 + 10.0 * cells.column as f32,
            8.0 + 20.0 * cells.row as f32,
        );
        assert!(x >= left && y >= top);
        assert!(x + width <= left + 10.0 * cells.columns as f32);
        assert!(y + height <= top + 20.0 * cells.rows as f32);
    }
    // The wider edge of one the keys go to is whole too, its outside where the thin one's is.
    let keyed = Panel {
        edge: Face::PaneEdgeFocused,
        ..panel(rect(1, 2, 1, 20), &[])
    };
    let wide = drawn(&keyed, rect(1, 2, 1, 20), metrics)[0];
    assert_eq!(wide.params[0], 2.0, "1.5 points of 20 / 16 px");
    assert_eq!(edges(&wide, 2.0), [true; 4], "{wide:?}");
    assert_eq!(wide.rect, [30.0, 30.0, 196.0, 16.0]);
    // One with room around it keeps its edge outside its cells, as before.
    let body = drawn(&panel(rect(4, 5, 3, 12), &[]), region, metrics)[0];
    assert_eq!(body.rect, [58.0, 88.0, 120.0, 60.0]);
    // On the frame's top row it hangs from the window's edge, which has no line.
    let hung = drawn(&panel(rect(0, 5, 3, 12), &[]), rect(0, 0, 10, 30), metrics)[0];
    assert_eq!(hung.rect, [58.0, 0.0, 120.0, 68.0]);
}
