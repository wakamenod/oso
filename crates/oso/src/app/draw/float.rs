//! The panes of an open prompt's float: its panel, what it says, the answer or a
//! question's keys, a message, and a list's candidates and count (ADR 0072, ADR 0075,
//! ADR 0076); the completion popup at point's (`popup`, ADR 0138); and a float that shows a
//! buffer (`buffer`, ADR 0193); and a date prompt's calendar (`calendar`, ADR 0193).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! The float's panel, with its field and key chips, is one pane in [`Layer::FLOAT`], over
//! the tiled panes, and what it shows is in [`Layer::FLOAT_CONTENT`], in panes that never
//! overlap one another. A passphrase shows one `*` per character, and nothing of it reaches a
//! pane.

use std::ops::Range;

use super::edges::EdgeFrame;
use oso_core::complete::{self, Candidates};
use oso_core::editor::Editor;
use oso_core::frame::{CellRect, FloatRegions};
use oso_core::minibuffer::{self, Kind, PromptLayout};
use oso_core::window::Screen;
use oso_render::{
    Bands, Face, FloatFill, Layer, Lift, MarkedLines, Pane, PaneContent, PaneId, PaneRows, Panel,
    Rules, Span,
};

pub(super) use inside::ask_panel;

mod answer;
mod buffer;
mod calendar;
mod hover;
pub(super) mod inside;
mod picture;
pub(super) mod popup;
mod preview;
mod row;
mod whole;

use answer::{DEFAULT_AROUND, answer_row_panes, count_cells, shown_default};
pub(super) use buffer::{CONTENT, CopyDrawn, buffer_float_panes, question_boxes};
pub(super) use hover::hover_panes;
pub(super) use picture::side_panes;
pub(in crate::app) use picture::{picture_cells, picture_side};

use calendar::Calendar;
use preview::{DIVIDER, NOT_OPEN, WITHHELD, preview_panes};
use row::SPACES;

/// What the innermost prompt shows, worked out for one frame.
pub(super) struct Parts<'a> {
    layout: &'a PromptLayout,
    label: &'a str,
    kind: Kind,
    message: Option<&'a str>,
    /// Its default, dim at the answer's right while nothing is typed, and where (ADR 0315).
    default: Option<(&'a str, CellRect)>,
    /// For a passphrase: one `*` per character in view, and the cursor's column among them.
    mask: Option<(String, usize)>,
    /// For a prompt that completes: its candidates, and its count, such as `3/57`.
    list: Option<(&'a Candidates, String)>,
    /// The cells of a region in the answer.
    region: Vec<CellRect>,
    /// The lines of a kill, or of what a name stands for, in the preview (ADR 0091, ADR 0373), in
    /// pieces of one face.
    kill: Vec<Vec<(String, Face)>>,
    /// Whether the rows are kills, whose line breaks show as [`row::LINE_BREAK`] (ADR 0091).
    breaks: bool,
    /// Whether the rows are text and no names, none of them bold (ADR 0354).
    texts: bool,
    /// For a project's search, each row shown: how much of it is its path and line, and where
    /// it matches (ADR 0114); for a server's code actions, all of a disabled one's (ADR 0138).
    search_rows: Option<Vec<(usize, Vec<Range<usize>>)>>,
    /// A question's key chips, ` y ` and ` n `, and ` w ` for a third answer (empty without).
    chips: [(CellRect, Face); minibuffer::MOST_KEYS],
    /// A date prompt's calendar (ADR 0193).
    calendar: Option<Calendar>,
    /// With no preview beside the list, as `C-x b`'s, which previews behind the float
    /// (ADR 0232): the selected row, where it is, saying in its annotation that it may hold
    /// secrets, as the preview did.
    withheld_row: Option<(usize, complete::Candidate)>,
}

impl<'a> Parts<'a> {
    /// The innermost prompt's parts, if one is open.
    pub(super) fn of(editor: &'a Editor, answer: &Screen) -> Option<Self> {
        let prompt = editor.prompt()?;
        let layout = editor.prompt_layout()?;
        let mask = (prompt.kind() == Kind::Passphrase).then(|| {
            let (window, buffer) = editor.current();
            let cursor = window.selections.primary().cursor;
            let (stars, column) = minibuffer::mask(buffer.text(), cursor, layout.input.columns);
            ("*".repeat(stars), column)
        });
        let list = prompt.candidates().map(|candidates| {
            let place = candidates.selected().map_or(0, |place| place + 1);
            // While a listing or a worker's result is on its way, the rows shown stay and the
            // count says so (ADR 0076, ADR 0087, ADR 0096).
            let count = if editor.files_pending() || candidates.pending() {
                "…/…".to_owned()
            } else {
                {
                    // Past a limit, `+` says some were left out (ADR 0087).
                    let more = if editor.files_cut() { "+" } else { "" };
                    format!("{place}/{}{more}", candidates.len())
                }
            };
            (candidates, count)
        });
        let mut region = Vec::new();
        editor.prompt_region_cells(answer, &mut region);
        let preview = layout.regions.preview;
        let kill = preview::text_lines(editor, preview);
        let search_rows = list.as_ref().and_then(|(candidates, _)| {
            let rows = layout.regions.candidates.rows;
            candidates
                .shown(rows)
                .map(|(place, candidate)| {
                    let mut out = Vec::new();
                    // A code action the server disabled is faded whole, matching nowhere, and
                    // an enabled one matches as any candidate does (ADR 0138, step 13). So does a
                    // name that stands for nothing now (ADR 0373).
                    let refused = || editor.reference_refused(place);
                    let prefix = match editor.code_action_disabled(place).or_else(refused) {
                        Some(true) => candidate.text().len(),
                        Some(false) => {
                            candidates.query().highlights(candidate, &mut out);
                            0
                        }
                        None => editor.search_highlights(place, candidate.text(), &mut out)?,
                    };
                    Some((prefix, out))
                })
                .collect()
        });
        let withheld_row = preview::withheld_row(editor, layout, list.as_ref().map(|list| list.0));
        let default = shown_default(editor, layout);
        Some(Self {
            default,
            withheld_row,
            calendar: Calendar::of_prompt(prompt),
            layout,
            label: editor.shown_label(prompt),
            kind: prompt.kind(),
            message: prompt.message(),
            mask,
            list,
            region,
            kill,
            breaks: editor.kill_list_open(),
            texts: editor.lists_text(),
            search_rows,
            chips: layout.keys.map(|key| (letter(key), Face::MenuKey)),
        })
    }

    /// The spans of its rows, and the marks among them drawn as images, none if
    /// `marks_as_text` (ADR 0231).
    pub(super) fn spans(&self, marks_as_text: bool) -> Spans<'_> {
        // A question's label is in a colour no buffer text is drawn in (ADR 0089), and a
        // prompt's is dim beside its answer, on a list's ground too (ADR 0354).
        let face = if self.kind.is_question() {
            Face::Question
        } else if self.list.is_some() || self.calendar.is_some() {
            Face::CompletionPrompt
        } else {
            Face::Prompt
        };
        let rows = &self.layout.label;
        let label = rows
            .iter()
            .enumerate()
            .map(|(index, range)| {
                let cut = if index + 1 == rows.len() && self.layout.label_cut {
                    minibuffer::CUT
                } else {
                    ""
                };
                [&self.label[range.clone()], cut].map(|text| Span { text, face })
            })
            .collect();
        let (said, cut) =
            minibuffer::fit_message(self.message.unwrap_or(""), self.layout.message.columns);
        let message = [" [", said, cut, "]"].map(|text| Span {
            text,
            face: Face::Float,
        });
        let (shown, cut) = self.default.map_or(("", ""), |(text, at)| {
            minibuffer::cut_to(text, at.columns.saturating_sub(DEFAULT_AROUND))
        });
        let default = [" ", shown, cut, " ↵"].map(|text| Span {
            text,
            face: Face::CompletionAnnotation,
        });
        let (candidates, marks, count) = self.list_spans(marks_as_text);
        let divider = [Span {
            text: DIVIDER,
            face: Face::CompletionAnnotation,
        }];
        let withheld = [Span {
            text: WITHHELD,
            face: Face::CompletionAnnotation,
        }];
        let not_open = [Span {
            text: NOT_OPEN,
            face: Face::CompletionAnnotation,
        }];
        Spans {
            calendar: self
                .calendar
                .as_ref()
                .map(Calendar::spans)
                .unwrap_or_default(),
            label,
            message,
            default,
            keys: self.keys(),
            candidates,
            marks,
            count,
            divider,
            withheld,
            not_open,
            region: &self.region,
            kill: self
                .kill
                .iter()
                .map(|line| {
                    (line.iter())
                        .map(|(text, face)| Span { text, face: *face })
                        .collect()
                })
                .collect(),
        }
    }

    /// A question's keys and their verbs, each at the column `minibuffer::layout` gives it,
    /// from the first key's: spaces up to it, then what it shows. Empty for a prompt.
    fn keys(&self) -> [Span<'a>; KEY_SPANS] {
        let mut spans = std::array::from_fn(|_| Span {
            text: "",
            face: Face::Float,
        });
        // A key the question does not have takes no cells, and is skipped.
        let mut at = self.layout.keys[0].column;
        let placed = self.layout.keys.iter().zip(&self.layout.verbs);
        let parts = placed
            .zip(self.kind.keys())
            .flat_map(|((key, verb), (chip, does))| {
                [
                    (*key, ["", chip], Face::MenuKey),
                    (*verb, [" ", does], Face::Prompt),
                ]
            });
        for (index, (cells, texts, face)) in parts.enumerate() {
            if cells.columns == 0 {
                continue;
            }
            let gap = cells.column.saturating_sub(at).min(SPACES.len());
            spans[index * 3] = Span {
                text: &SPACES[..gap],
                face: Face::Float,
            };
            spans[index * 3 + 1] = Span {
                text: texts[0],
                face,
            };
            spans[index * 3 + 2] = Span {
                text: texts[1],
                face,
            };
            at = cells.column + cells.columns;
        }
        spans
    }
}

/// The spans of a question's keys: the gap before each key and each verb, and its two parts.
const KEY_SPANS: usize = 6 * minibuffer::MOST_KEYS;

fn blank<'a>() -> Span<'a> {
    Span {
        text: "",
        face: Face::Float,
    }
}

/// The spans of a float's rows, which its lines borrow.
pub(super) struct Spans<'a> {
    label: Vec<[Span<'a>; 2]>,
    message: [Span<'a>; 4],
    default: [Span<'a>; 4],
    keys: [Span<'a>; KEY_SPANS],
    candidates: Vec<Vec<Span<'a>>>,
    /// The candidates' marks drawn as images: each its row and span (ADR 0231).
    marks: Vec<(usize, usize)>,
    count: [Span<'a>; 2],
    /// The column between the candidates and a preview.
    divider: [Span<'a>; 1],
    /// What a preview says in place of a buffer that may hold secrets.
    withheld: [Span<'a>; 1],
    /// What a preview says in place of a recent file no buffer visits (ADR 0148).
    not_open: [Span<'a>; 1],
    /// The cells of a region in the answer.
    region: &'a [CellRect],
    kill: Vec<Vec<Span<'a>>>,
    /// A date prompt's calendar's rows.
    calendar: Vec<Vec<Span<'a>>>,
}

impl<'a> Spans<'a> {
    /// The rows as the panes take them.
    pub(super) fn lines(&'a self) -> Lines<'a> {
        Lines {
            label: self.label.iter().map(|row| &row[..]).collect(),
            message: [&self.message],
            default: [&self.default],
            keys: [&self.keys],
            candidates: self.candidates.iter().map(|row| &row[..]).collect(),
            marks: &self.marks,
            count: [&self.count],
            divider: vec![&self.divider[..]; complete::ROWS],
            withheld: [&self.withheld],
            not_open: [&self.not_open],
            fills: [(Face::Region, self.region)],
            kill: self.kill.iter().map(|row| &row[..]).collect(),
            calendar: self.calendar.iter().map(|row| &row[..]).collect(),
        }
    }
}

/// A float's rows, as [`PaneContent::Lines`] takes them.
pub(super) struct Lines<'a> {
    label: Vec<&'a [Span<'a>]>,
    message: [&'a [Span<'a>]; 1],
    default: [&'a [Span<'a>]; 1],
    keys: [&'a [Span<'a>]; 1],
    candidates: Vec<&'a [Span<'a>]>,
    marks: &'a [(usize, usize)],
    count: [&'a [Span<'a>]; 1],
    /// The divider's rows, one for each candidate row there can be.
    divider: Vec<&'a [Span<'a>]>,
    withheld: [&'a [Span<'a>]; 1],
    not_open: [&'a [Span<'a>]; 1],
    /// What the answer's pane fills behind its text: its region (ADR 0076).
    fills: [(Face, &'a [CellRect]); 1],
    kill: Vec<&'a [Span<'a>]>,
    calendar: Vec<&'a [Span<'a>]>,
}

/// The rows a float's text panes show, built once a frame (ADR 0104).
#[derive(Clone, Copy)]
pub(super) struct Screens<'a> {
    /// The prompt's answer.
    pub(super) answer: &'a Screen,
    /// The buffer it previews, wrapped at the preview's width while that buffer wraps.
    pub(super) preview: &'a Screen,
    /// What the preview fills behind its text: a project search's matches (ADR 0114).
    pub(super) preview_fills: &'a [(Face, &'a [CellRect])],
}

/// Adds the float's panes to `list`, after the tiled ones.
pub(super) fn panes<'a>(
    editor: &'a Editor,
    (parts, screens, (chips, edge, _)): (&'a Parts<'a>, Screens<'a>, EdgeFrame<'a>),
    lines: &'a Lines<'a>,
    list: &mut Vec<Pane<'a>>,
) {
    let layout = &parts.layout;
    let regions = layout.regions;
    let inner = regions.inner;
    // A frame of no rows has no room for a float.
    if inner.rows == 0 {
        return;
    }
    let content = |id, region, content| content_pane(layout, id, region, content);
    let field = Some(layout.field).filter(|field| field.columns > 0);
    let keys: &[(CellRect, Face)] = if parts.kind.is_question() {
        &parts.chips
    } else {
        &[]
    };
    let inside = inside::of_parts(editor, parts, !chips.is_empty());
    // The panel's pane is its anchor, which its shadow stays in, so it never reaches a page
    // in the browser area (ADR 0315). A prompt on the echo row has none (ADR 0315, Q7), and one
    // on a page's ask line a card's, with no shadow past it (ADR 0323).
    let (cells, anchor, fill) = if editor.prompt_on_ask_line() {
        let card = FloatFill::Surface;
        (ask_panel(regions.outer), ask_panel(layout.anchor), card)
    } else {
        (regions.outer, layout.anchor, fill(parts))
    };
    // One on the buffer float's first row is in that float's panel.
    let panel = !editor.prompt_on_echo_row() && !editor.prompt_in_float();
    list.extend(panel.then_some(Pane {
        id: PaneId(3),
        region: anchor,
        layer: Layer::FLOAT,
        origin: None,
        background: None,
        panel: Some(Panel {
            cells,
            field,
            field_room: layout.field_room,
            keys,
            selected: selected_row(parts).or_else(|| calendar::selected_day(parts)),
            marked: None,
            fill,
            edge,
            chips,
            inside,
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content: PaneContent::Lines(&[]),
        dim: 0.0,
        lift: Lift::NONE,
    }));
    if layout.label_cells.rows > 0 && layout.label_cells.columns > 0 {
        list.push(content(
            4,
            layout.label_cells,
            PaneContent::Lines(&lines.label),
        ));
    }
    let [y, ..] = layout.keys;
    if parts.kind.is_question() && y.columns > 0 {
        let end = inner.column + inner.columns;
        let region = CellRect {
            columns: end - y.column,
            ..y
        };
        list.push(content(5, region, PaneContent::Lines(&lines.keys)));
    }
    answer_row_panes(editor, (parts, screens.answer), lines, list);
    let from = list.len();
    list_panes(parts, lines, list);
    preview_panes(editor, (parts, screens), lines, list);
    calendar::pane(parts, lines, list);
    inside::lower_list(&mut list[from..], inner.row, &inside);
}

/// A pane of what the float shows, numbered `id`, at `region`.
fn content_pane<'a>(
    layout: &PromptLayout,
    id: u32,
    region: CellRect,
    content: PaneContent<'a>,
) -> Pane<'a> {
    Pane {
        id: PaneId(id),
        region,
        layer: Layer::FLOAT_CONTENT,
        origin: None,
        background: None,
        panel: None,
        bands: content_bands(layout, region),
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content,
        dim: 0.0,
        lift: Lift::NONE,
    }
}

/// The bands of a pane of what the float shows, at `region`. A pane's glyphs keep a band only
/// into the float's padding, where its region borders on it, and each row of padding goes to
/// the panes of one row at most, so that no glyph draws over another pane of the float or
/// outside it (ADR 0072, ADR 0075). The gap goes to the answer's first row and the padding
/// below to its last, which a draft's answer of several rows tells apart (ADR 0122); the label
/// keeps to its own rows.
fn content_bands(layout: &PromptLayout, region: CellRect) -> Bands {
    let regions = layout.regions;
    let inner = regions.inner;
    // The answer's last row, or the keys'.
    let last = (inner.row + inner.rows).saturating_sub(1);
    let first = if layout.input.rows > 1 {
        layout.input.row
    } else {
        last
    };
    Bands {
        above: regions.gap && region.row == first,
        below: regions.padded_below()
            && region.row >= first
            && region.row + region.rows.max(1) - 1 == last,
    }
}

/// Adds a list's panes to `list`: its count, and its candidates' rows, which keep the padding
/// after them and none of the answer's above (ADR 0076).
fn list_panes<'a>(parts: &'a Parts<'a>, lines: &'a Lines<'a>, list: &mut Vec<Pane<'a>>) {
    let layout = &parts.layout;
    let regions = layout.regions;
    let content = PaneContent::Lines(&lines.count);
    let count = Pane {
        bands: Bands::NONE,
        ..content_pane(layout, 8, count_cells(parts), content)
    };
    if parts.list.is_some() && layout.count.columns > 0 {
        list.push(count);
    }
    let candidates = regions.candidates;
    if parts.list.is_some() && candidates.rows > 0 && candidates.columns > 0 {
        list.push(Pane {
            id: PaneId(9),
            region: candidates,
            layer: Layer::FLOAT_CONTENT,
            origin: None,
            background: None,
            panel: None,
            bands: Bands {
                above: false,
                below: regions.candidates_padded(),
            },
            rules: Rules::NONE,
            rows: PaneRows::Grid,
            content: PaneContent::MarkedLines(MarkedLines {
                lines: &lines.candidates,
                marks: lines.marks,
            }),
            dim: 0.0,
            lift: Lift::NONE,
        });
    }
}

/// The cells of the bar on the selected candidate's row, while it shows, or on the answer's row
/// while what is typed is selected (ADR 0076, ADR 0087, ADR 0088).
fn selected_row(parts: &Parts<'_>) -> Option<CellRect> {
    let (candidates, _) = parts.list.as_ref()?;
    let regions = &parts.layout.regions;
    if candidates.on_input() {
        // Across the whole answer's row, also above a preview.
        let inner = regions.inner;
        return Some(bar(
            regions,
            (inner.row + inner.rows).checked_sub(1)?,
            false,
        ));
    }
    let rows = regions.candidates;
    // A group's title takes a row of its own (ADR 0313).
    let row = candidates.selected_row(rows.rows)?;
    // One that shows whole takes the rows below it too (ADR 0361).
    let more = candidates.unfolded().unwrap_or(0);
    let first = bar(regions, rows.row + row, true);
    Some(CellRect {
        rows: 1 + more,
        ..first
    })
}

/// What the float's panel is filled with: a completion's and a date prompt's are lists
/// (ADR 0076, ADR 0193), on a surface's fill; a prompt's is lit (ADR 0241, ADR 0299).
fn fill(parts: &Parts<'_>) -> FloatFill {
    if parts.list.is_some() || parts.calendar.is_some() {
        FloatFill::Surface
    } else {
        FloatFill::Prompt
    }
}

/// The cell of the letter in a question's `key`, a blank at each side of it, which its chip is on
/// as a menu's is (ADR 0326). A key the question does not have takes none.
fn letter(key: CellRect) -> CellRect {
    CellRect {
        column: key.column + usize::from(key.columns > 2),
        columns: key.columns.saturating_sub(2),
        ..key
    }
}

/// The cells of a bar on `row` of the float: across the whole panel, padding and all, but on a
/// candidate's row beside a preview only as far as the column that divides them, so that it
/// marks no row of the preview, whose own cursor marks its place.
fn bar(regions: &FloatRegions, row: usize, candidate: bool) -> CellRect {
    let outer = regions.outer;
    let preview = regions.preview;
    let end = if candidate && preview.rows > 0 && preview.columns > 0 {
        preview.column.saturating_sub(1).max(outer.column)
    } else {
        outer.column + outer.columns
    };
    CellRect {
        row,
        rows: 1,
        column: outer.column,
        columns: end - outer.column,
    }
}

#[cfg(all(test, unix))]
pub(in crate::app) use whole::drawn::is_drawn_whole;

#[cfg(test)]
mod tests;
