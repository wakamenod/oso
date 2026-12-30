//! The pill of a hidden composer that holds a draft (ADR 0308, Q6): a one-row float over its
//! transcript's last row in view, at the right, in the frame every float has with a surface's
//! fill, saying that a draft waits, its first words, its length and the key that brings it back.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - It shows while the composer holds text and does not float, hidden by the person or by a
//!   host too short for its float, as long as the host has a text row; never for a buffer in
//!   the composer's place.
//! - It is at the right of the host's text, at its limit's end if it has one (ADR 0327), and at
//!   most half as wide. Its first words are cut at 20 cells, with control characters as spaces;
//!   a secret composer's are never shown. Narrow, the first words drop first, then the length.
//! - It is a float, so the agent's picture paints it over as it paints every float.

use std::fmt::Write as _;
use std::ops::Range;

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::Editor;
use oso_core::frame::CellRect;
use oso_core::minibuffer::{cells_of, cut_to};
use oso_core::window::DockSlot;
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, Pane, PaneContent, PaneId, PaneRows, Panel, Rules, Span,
};

use super::is_composer;
use crate::app::sessions::NativeSessions;

/// The cells a draft's first words are cut to, their `…` among them.
const FIRST: usize = 20;
/// The bytes of the draft read for its first words: more than [`FIRST`] cells take.
const READ: usize = 160;
/// What stands between two parts.
const BETWEEN: &str = " · ";
/// The most runs a pill has: four parts and what is between them.
const MOST: usize = 7;
/// The first id of the pills' panes, two each: as many pills as sessions, so not a window's.
pub(in crate::app::draw) const PILL_PANES: u32 = 1 << 29;

/// A hidden composer's pill: the transcript it is about, its cells, the transcript's text it is
/// over, its text and the face of each run of it.
#[derive(Debug)]
pub(in crate::app::draw) struct Pill {
    /// The transcript it is over.
    pub(in crate::app::draw) host: BufferId,
    pub(in crate::app::draw) cells: CellRect,
    room: CellRect,
    /// Where its grid's cell `(0, 0)` is under cards: the carrying window's, which it is about,
    /// whether or not that window is selected (ADR 0298, ADR 0315).
    origin: [u32; 2],
    pub(in crate::app::draw) text: String,
    runs: [(Range<usize>, Face); MOST],
    count: usize,
}

/// The pills of the frame's hidden composers, as `natives` names their key.
pub(in crate::app::draw) fn pills(editor: &Editor, natives: Option<&NativeSessions>) -> Vec<Pill> {
    let compose = natives.and_then(|natives| natives.placeholder()?.compose.as_deref());
    let Some(natives) = natives else {
        return Vec::new();
    };
    (natives.transcripts())
        .filter_map(|host| pill(editor, host, compose))
        .collect()
}

/// The draft in `host`'s composer while that does not float: what its pill, on the last row of
/// `host`'s text, is about.
pub(in crate::app) fn hidden_draft(editor: &Editor, host: BufferId) -> Option<&Buffer> {
    let composer = editor.dock_window(host, DockSlot::Composer)?;
    if !is_composer(editor, composer) || editor.frame().floated(composer).is_some() {
        return None;
    }
    let draft = editor.buffer(editor.window_by_id(composer)?.buffer())?;
    (!draft.text().is_empty()).then_some(draft)
}

/// The pill of `host`'s composer, if it shows one, naming `compose`, the key back to it.
fn pill(editor: &Editor, host: BufferId, compose: Option<&str>) -> Option<Pill> {
    let draft = hidden_draft(editor, host)?;
    let text = draft.text();
    let carrier = editor.dock_carrier(host)?;
    let area = Some(editor.regions(carrier)?.text).filter(|area| area.rows > 0)?;
    // At the right of the text, where the float would end, not of the window (ADR 0327, as
    // amended).
    let wraps = editor.buffer(host).is_some_and(|buffer| buffer.wraps());
    let most = editor.session_text_width().filter(|_| wraps);
    let area = CellRect {
        columns: most.map_or(area.columns, |most| area.columns.min(most + 1)),
        ..area
    };
    let first = (!draft.is_secret()).then(|| first_words(text.chunks()));
    let length = format!("{} chars", text.char_count());
    let wide = area.columns / 2;
    // The first words drop first, then the length; a secret draft's word `secret` goes with its
    // length, and what is left says nothing of its text either.
    let tries = [
        [first.as_deref(), Some(length.as_str())],
        [None, Some(length.as_str())],
        [None, None],
    ];
    let (pill_text, runs, count) = (tries.into_iter())
        .map(|[first, length]| {
            let secret = draft.is_secret() && length.is_some();
            texts(secret, first, length, compose)
        })
        .find(|(text, _, _)| cells_of(text) + 2 <= wide)?;
    let columns = cells_of(&pill_text) + 2;
    let cells = CellRect {
        row: area.row + area.rows - 1,
        column: area.column + area.columns - 1 - columns,
        rows: 1,
        columns,
    };
    Some(Pill {
        host,
        cells,
        room: area,
        origin: editor.frame().origin_at(area.row, area.column),
        text: pill_text,
        runs,
        count,
    })
}

/// A pill's text and the faces of its runs: the mark, the first words, the length and the key,
/// as many as are given; for a `secret` draft the word `secret` in place of its first words and
/// its length.
fn texts(
    secret: bool,
    first: Option<&str>,
    length: Option<&str>,
    key: Option<&str>,
) -> (String, [(Range<usize>, Face); MOST], usize) {
    let mut text = String::new();
    let mut runs: [(Range<usize>, Face); MOST] = std::array::from_fn(|_| (0..0, Face::Text));
    let mut count = 0;
    let mut push = |part: &str, face: Face, text: &mut String| {
        if count > 0 {
            let start = text.len();
            text.push_str(BETWEEN);
            runs[count] = (start..text.len(), Face::Prompt);
            count += 1;
        }
        let start = text.len();
        text.push_str(part);
        runs[count] = (start..text.len(), face);
        count += 1;
    };
    push("✎ draft", Face::Float, &mut text);
    let secret = secret.then_some("secret");
    if let Some(first) = secret.or(first) {
        push(first, Face::Float, &mut text);
    }
    // A secret draft's length is not said either (ADR 0308, Q6).
    if let Some(length) = length.filter(|_| secret.is_none()) {
        push(length, Face::Prompt, &mut text);
    }
    if let Some(key) = key {
        push(key, Face::Key, &mut text);
    }
    (text, runs, count)
}

/// The first words of a draft whose text is `chunks`, quoted, cut at [`FIRST`] cells with `…`,
/// control characters and runs of white space as one space.
fn first_words<'a>(chunks: impl Iterator<Item = &'a str>) -> String {
    let mut read = String::new();
    for chunk in chunks {
        let mut room = READ.saturating_sub(read.len());
        for c in chunk.chars() {
            if room < c.len_utf8() {
                break;
            }
            room -= c.len_utf8();
            let c = if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            };
            if !(c == ' ' && read.ends_with(' ')) {
                read.push(c);
            }
        }
        if read.len() >= READ.saturating_sub(4) {
            break;
        }
    }
    let read = read.trim();
    let (kept, cut) = cut_to(read, FIRST - 2);
    let mut quoted = String::new();
    let _ = write!(quoted, "\"{kept}{cut}\"");
    quoted
}

/// The spans of each of `pills`.
pub(in crate::app::draw) fn spans(pills: &[Pill]) -> Vec<[Span<'_>; MOST]> {
    (pills.iter())
        .map(|pill| {
            std::array::from_fn(|index| {
                let (range, face) = &pill.runs[index];
                Span {
                    text: if index < pill.count {
                        &pill.text[range.clone()]
                    } else {
                        ""
                    },
                    face: *face,
                }
            })
        })
        .collect()
}

/// The line of each of `pills`, as `spans` has them.
pub(in crate::app::draw) fn lines<'a>(
    pills: &[Pill],
    spans: &'a [[Span<'a>; MOST]],
) -> Vec<[&'a [Span<'a>]; 1]> {
    (pills.iter().zip(spans))
        .map(|(pill, spans)| [&spans[..pill.count]])
        .collect()
}

/// Pushes each of `pills`' panel and text, `lines` their lines, onto `list`: floats, over every
/// tiled pane and under the floats that are about the person's keys.
pub(in crate::app::draw) fn panes<'a>(
    pills: &[Pill],
    lines: &'a [[&'a [Span<'a>]; 1]],
    list: &mut Vec<Pane<'a>>,
) {
    for (index, (pill, line)) in pills.iter().zip(lines).enumerate() {
        let id = PILL_PANES + 2 * u32::try_from(index).unwrap_or(0);
        // Its shadow reaches a cell around it, inside its transcript's text.
        let around = CellRect {
            row: pill.cells.row.saturating_sub(1).max(pill.room.row),
            column: pill.cells.column.saturating_sub(1).max(pill.room.column),
            rows: pill.cells.rows + 1,
            columns: pill.cells.columns + 2,
        };
        list.push(Pane {
            id: PaneId(id),
            region: around,
            layer: Layer::FLOAT,
            origin: Some(pill.origin),
            background: None,
            panel: Some(Panel {
                cells: pill.cells,
                field: None,
                field_room: pill.cells,
                keys: &[],
                selected: None,
                marked: None,
                fill: FloatFill::Surface,
                edge: Face::FloatEdge,
                chips: &[],
                inside: oso_render::Inside::NONE,
            }),
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(&[]),
            dim: 0.0,
            lift: Lift::NONE,
        });
        let inner = CellRect {
            column: pill.cells.column + 1,
            columns: pill.cells.columns - 2,
            ..pill.cells
        };
        list.push(Pane {
            id: PaneId(id + 1),
            region: inner,
            layer: Layer::FLOAT_CONTENT,
            origin: Some(pill.origin),
            background: None,
            panel: None,
            bands: Bands::NONE,
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::Lines(line),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

/// The transcript whose hidden composer's pill is at `row` and `column`, if one is there: a
/// click on it brings the composer back, as its key does.
pub(in crate::app) fn pill_at(
    editor: &Editor,
    natives: Option<&NativeSessions>,
    row: usize,
    column: usize,
) -> Option<BufferId> {
    (pills(editor, natives).into_iter())
        .find(|pill| {
            let cells = pill.cells;
            (cells.row..cells.row + cells.rows).contains(&row)
                && (cells.column..cells.column + cells.columns).contains(&column)
        })
        .map(|pill| pill.host)
}

#[cfg(test)]
mod tests;
