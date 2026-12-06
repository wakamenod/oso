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

use oso_core::complete::{self, Candidates};
use oso_core::editor::{Editor, Preview};
use oso_core::frame::{CellRect, FloatRegions};
use oso_core::minibuffer::{self, Kind, PromptLayout};
use oso_core::window::Screen;
use oso_render::{
    Bands, CursorStyle, Face, Layer, Masked, Pane, PaneContent, PaneId, Panel, Rules, Span,
    TextMarks, TextView,
};

mod buffer;
mod calendar;
mod hover;
pub(super) mod popup;
mod preview;
mod row;

pub(super) use buffer::buffer_float_panes;
pub(super) use hover::hover_panes;

use calendar::Calendar;
use preview::{DIVIDER, NOT_OPEN, WITHHELD, preview_panes};
use row::{SPACES, candidate_spans};

/// What the innermost prompt shows, worked out for one frame.
pub(super) struct Parts<'a> {
    layout: &'a PromptLayout,
    label: &'a str,
    kind: Kind,
    message: Option<&'a str>,
    /// For a passphrase: one `*` per character in view, and the cursor's column among them.
    mask: Option<(String, usize)>,
    /// For a prompt that completes: its candidates, and its count, such as `3/57`.
    list: Option<(&'a Candidates, String)>,
    /// The cells of a region in the answer.
    region: Vec<CellRect>,
    /// A kill's lines in the preview (ADR 0091).
    kill: Vec<String>,
    /// Whether the rows are kills, whose line breaks show as [`row::LINE_BREAK`] (ADR 0091).
    breaks: bool,
    /// For a project's search, each row shown: how much of it is its path and line, and where
    /// it matches (ADR 0114); for a server's code actions, all of a disabled one's (ADR 0138).
    search_rows: Option<Vec<(usize, Vec<Range<usize>>)>>,
    /// A question's key chips, ` y ` and ` n `, and ` w ` for a third answer (empty without).
    chips: [(CellRect, Face); 3],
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
        // Only `M-y` previews a kill's text; other previews are worked out where they are drawn.
        let kill = match editor.kill_list_open().then(|| editor.preview()).flatten() {
            Some(Preview::Text { entry }) => {
                editor.kill_preview(entry, preview.rows, preview.columns)
            }
            _ => Vec::new(),
        };
        let search_rows = list.as_ref().and_then(|(candidates, _)| {
            let rows = layout.regions.candidates.rows;
            candidates
                .shown(rows)
                .map(|(place, candidate)| {
                    let mut out = Vec::new();
                    // A code action the server disabled is faded whole, matching nowhere, and
                    // an enabled one matches as any candidate does (ADR 0138, step 13).
                    let prefix = match editor.code_action_disabled(place) {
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
        Some(Self {
            withheld_row,
            calendar: Calendar::of_prompt(prompt),
            layout,
            label: prompt.label(),
            kind: prompt.kind(),
            message: prompt.message(),
            mask,
            list,
            region,
            kill,
            breaks: editor.kill_list_open(),
            search_rows,
            chips: layout.keys.map(|key| (key, Face::Key)),
        })
    }

    /// The spans of the candidate rows shown, their annotations in one column, and of the
    /// count.
    fn list_spans(&self) -> (Vec<Vec<Span<'_>>>, [Span<'_>; 2]) {
        let Some((candidates, count)) = &self.list else {
            return (Vec::new(), [blank(), blank()]);
        };
        let count = [
            Span {
                text: count,
                face: Face::CompletionPrompt,
            },
            blank(),
        ];
        let shown = self.layout.regions.candidates;
        let named = candidates
            .shown(shown.rows)
            .map(|(_, candidate)| (candidate.text(), candidate.binding()));
        let lead = row::lead_of(candidates.shown(shown.rows).map(|(_, candidate)| candidate));
        let column = row::annotation_column(named, shown.columns, lead);
        let mut highlights = Vec::new();
        let rows = candidates
            .shown(shown.rows)
            .enumerate()
            .map(|(row, (place, candidate))| {
                let at = (shown.columns, column, lead);
                let candidate = preview::row_shown(self.withheld_row.as_ref(), (place, candidate));
                // A search's row: its path and line, then its text, matched by the search.
                if let Some((prefix, found)) =
                    self.search_rows.as_ref().and_then(|rows| rows.get(row))
                {
                    return candidate_spans(candidate, (*prefix, found), at, self.breaks);
                }
                candidates.query().highlights(candidate, &mut highlights);
                candidate_spans(candidate, (0, &highlights), at, self.breaks)
            })
            .collect();
        (rows, count)
    }

    /// The spans of its rows.
    pub(super) fn spans(&self) -> Spans<'_> {
        // A question's label is in a colour no buffer text is drawn in (ADR 0089), a prompt's is
        // dim beside its answer, and a completion's takes its count's accent.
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
        let (candidates, count) = self.list_spans();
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
            keys: self.keys(),
            candidates,
            count,
            divider,
            withheld,
            not_open,
            region: &self.region,
            kill: self
                .kill
                .iter()
                .map(|line| {
                    [Span {
                        text: line,
                        face: Face::Float,
                    }]
                })
                .collect(),
        }
    }

    /// A question's keys and their verbs, each at the column `minibuffer::layout` gives it,
    /// from the first key's: spaces up to it, then what it shows. Empty for a prompt.
    fn keys(&self) -> [Span<'a>; 18] {
        let mut spans = std::array::from_fn(|_| Span {
            text: "",
            face: Face::Float,
        });
        let Kind::Question { verbs, third, .. } = self.kind else {
            return spans;
        };
        let [y, n, w] = self.layout.keys;
        let [yes, no, other] = self.layout.verbs;
        let mut at = y.column;
        // A key the question does not have takes no cells, and is skipped.
        let parts = [
            (y, ["", minibuffer::KEYS[0]], Face::Key),
            (yes, [" ", verbs[0]], Face::Prompt),
            (n, ["", minibuffer::KEYS[1]], Face::Key),
            (no, [" ", verbs[1]], Face::Prompt),
            (w, ["", minibuffer::KEYS[2]], Face::Key),
            (
                other,
                [" ", third.map_or("", |third| third.verb)],
                Face::Prompt,
            ),
        ];
        for (index, (cells, texts, face)) in parts.into_iter().enumerate() {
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
    keys: [Span<'a>; 18],
    candidates: Vec<Vec<Span<'a>>>,
    count: [Span<'a>; 2],
    /// The column between the candidates and a preview.
    divider: [Span<'a>; 1],
    /// What a preview says in place of a buffer that may hold secrets.
    withheld: [Span<'a>; 1],
    /// What a preview says in place of a recent file no buffer visits (ADR 0148).
    not_open: [Span<'a>; 1],
    /// The cells of a region in the answer.
    region: &'a [CellRect],
    kill: Vec<[Span<'a>; 1]>,
    /// A date prompt's calendar's rows.
    calendar: Vec<Vec<Span<'a>>>,
}

impl<'a> Spans<'a> {
    /// The rows as the panes take them.
    pub(super) fn lines(&'a self) -> Lines<'a> {
        Lines {
            label: self.label.iter().map(|row| &row[..]).collect(),
            message: [&self.message],
            keys: [&self.keys],
            candidates: self.candidates.iter().map(|row| &row[..]).collect(),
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
    keys: [&'a [Span<'a>]; 1],
    candidates: Vec<&'a [Span<'a>]>,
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
    (parts, screens): (&'a Parts<'a>, Screens<'a>),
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
    let content = |id, region: CellRect, content| Pane {
        id: PaneId(id),
        region,
        layer: Layer::FLOAT_CONTENT,
        background: None,
        panel: None,
        bands: content_bands(layout, region),
        rules: Rules::NONE,
        content,
    };
    let field = Some(layout.field).filter(|field| field.columns > 0);
    let keys: &[(CellRect, Face)] = if parts.kind.is_question() {
        &parts.chips
    } else {
        &[]
    };
    // The panel's pane is the window's gutter and text beneath, which its shadow stays in, as
    // floats centre on both (ADR 0075, ADR 0097).
    list.push(Pane {
        id: PaneId(3),
        region: editor.frame().tiled(),
        layer: Layer::FLOAT,
        background: None,
        panel: Some(Panel {
            cells: regions.outer,
            field,
            field_room: layout.field_room,
            keys,
            selected: selected_row(parts).or_else(|| calendar::selected_day(parts)),
            marked: None,
            // A completion's float sits at the center, framed by a border (ADR 0076), and so
            // does a date prompt's (ADR 0193).
            border: parts.list.is_some() || parts.calendar.is_some(),
        }),
        bands: Bands::NONE,
        rules: Rules::NONE,
        content: PaneContent::Lines(&[]),
    });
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
    if layout.input.columns > 0 {
        list.push(content(
            6,
            layout.input,
            answer(editor, (parts, screens.answer), lines),
        ));
    }
    if parts.message.is_some() && layout.message.columns > 0 {
        list.push(content(
            7,
            layout.message,
            PaneContent::Lines(&lines.message),
        ));
    }
    list_panes(parts, lines, list);
    preview_panes(editor, (parts, screens), lines, list);
    calendar::pane(parts, lines, list);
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
    let count = Pane {
        id: PaneId(8),
        region: layout.count,
        layer: Layer::FLOAT_CONTENT,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        content: PaneContent::Lines(&lines.count),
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
            background: None,
            panel: None,
            bands: Bands {
                above: false,
                below: regions.candidates_padded(),
            },
            rules: Rules::NONE,
            content: PaneContent::Lines(&lines.candidates),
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
    let place = candidates.selected()?.checked_sub(candidates.top())?;
    (place < rows.rows).then(|| bar(regions, rows.row + place, true))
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

/// What the answer's pane shows: the prompt's window, or one `*` per character of a
/// passphrase.
fn answer<'a>(
    editor: &'a Editor,
    (parts, screen): (&'a Parts<'a>, &'a Screen),
    lines: &'a Lines<'a>,
) -> PaneContent<'a> {
    if let Some((text, cursor)) = &parts.mask {
        return PaneContent::Masked(Masked {
            text,
            cursor: *cursor,
        });
    }
    let (window, buffer) = editor.current();
    let display = buffer.display();
    let cursor = window.cursor_point(&display);
    PaneContent::Text(TextView {
        display,
        buffer: window.buffer(),
        revision: buffer.revision(),
        screen,
        cursor,
        cursor_style: CursorStyle::Box,
        others: &[],
        // Where the answer's rows were laid out with it (ADR 0104).
        preedit: editor.preedit().filter(|_| screen.preedit().is_some()),
        fills: &lines.fills,
        labels: &[],
        whitespace: false,
        flash: None,
        highlights: None,
        marks: TextMarks::NONE,
        styled: false,
        sprites: Default::default(),
    })
}

#[cfg(test)]
mod tests;
