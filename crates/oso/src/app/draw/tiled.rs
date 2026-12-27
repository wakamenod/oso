//! Each tiled window's part of a frame (ADR 0112): its text, gutter, sign column, modeline and
//! divider panes, the cells its text fills and its diagnostics mark (ADR 0138), and the pane ids
//! that keep each window's shaped rows from frame to frame.
//! A terminal's grid is drawn by `grid`, the floating terminal's in its float too (ADR 0202).
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! `*Spaces*` in the side window draws its own fills instead of the current line's
//! (`pane.rs`, ADR 0140).
//!
//! The selected window draws as the one window always has. Any other has a hollow cursor, no
//! region, band, flash or match, and an inactive modeline; but while a docked window is
//! selected, its host has the active one (ADR 0170). Beneath a prompt every window's
//! cursor is hollow and its modeline inactive, but the window the prompt came from keeps its
//! region and band (ADR 0072, ADR 0097). The editor's cells and status say all this but the
//! cursor, which is the window's that keys go to ([`Editor::window`]).

use oso_core::buffer::{BufferId, Mode};
use oso_core::diagnostic::Severity;
use oso_core::editor::{
    DiagnosticCells, Editor, Gutter, JumpCells, MatchCells, ReviewCells, Status,
};
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::window::{Screen, WindowId};
use oso_render::{
    Bands, CursorStyle, Face, FlashFill, GridRow, GridView, Layer, Lift, Pane, PaneContent,
    PaneRows, Rules, Span, TextMarks, TextView,
};

use super::request::RequestFills;
use super::spaces::SpacesFills;
use super::transcript::TranscriptFills;
use crate::app::sessions::NativeSessions;
use crate::sessions::list::SpaceBands;
use crate::terminal::hosted::Terminals;

mod behind;
pub(in crate::app) mod changes;
pub(super) mod composer;
pub(super) mod copy_float;
mod copy_looks;
pub(super) mod edges;
pub(super) mod footer;
mod header;
mod ids;
pub(super) mod in_use;
mod labels;
mod looks;
pub(super) mod modeline;
mod numbers;
pub(super) mod placeholder;
mod preview;
pub(super) mod signs;

pub(in crate::app) use looks::Looks;
use looks::sprites;
pub(in crate::app) use modeline::{statuses_into, tiled_status};

pub(super) use behind::Behind;
use composer::{layers_of, panel_pane};
pub(super) use header::done::{may_show as header_may_say_done, says_done};
pub(in crate::app) use header::server::Start;
pub(super) use header::server::light as light_start;
pub(in crate::app) use header::update::UpdateShown;
use header::{HeaderKeys, PageShown, StatusRow};
pub(super) use ids::{Part, pane_id};
use labels::{label_runs, labels_of};
use modeline::{modeline_content, modeline_face, status_of};
pub(super) use preview::previews_behind;
use preview::{docked_behind, drawn_regions, excerpt, insertion};

/// What a window's text fills and draws besides its rows, kept from frame to frame so that
/// none of it is allocated again: the regions' (ADR 0071), isearch's matches' (ADR 0082), the
/// current line's band and trailing whitespace (ADR 0097), the other cursors' boxes
/// (ADR 0091), its rows in view (ADR 0104), its gutter's numbers (ADR 0097), a jump's matches and
/// labels (ADR 0116), a review's bands (ADR 0122), a server's diagnostics and the gutter's signs
/// (ADR 0138), dictation's spans (ADR 0175), and a native session's rows' bands (ADR 0165).
#[derive(Default)]
pub(super) struct WindowCells {
    region: Vec<CellRect>,
    others: Vec<CellRect>,
    matches: MatchCells,
    jump: JumpCells,
    band: Vec<CellRect>,
    /// The band behind an Org buffer's blocks (ADR 0228, step 13) and Markdown's fenced code
    /// (ADR 0351).
    code_blocks: Vec<CellRect>,
    trailing: Vec<CellRect>,
    provisional: Vec<CellRect>,
    review: ReviewCells,
    /// `*Spaces*`' fills and bar, in the side window (ADR 0140).
    pane: SpacesFills,
    transcript: TranscriptFills,
    request: RequestFills,
    /// The changed lines of a list of search results being edited (ADR 0368).
    results: Vec<CellRect>,
    pub(super) screen: Screen,
    gutter: Gutter,
    /// The band each gutter row carries in a review's two panes (ADR 0201).
    bands: Vec<Option<numbers::Band>>,
    diagnostics: DiagnosticCells,
    signs: Vec<Option<Face>>,
    /// The bytes of `*Spaces*`' marks drawn as images, in a window that shows it (ADR 0231).
    marks: Vec<usize>,
    status: changes::Shown,
    pub(super) copy: copy_looks::CopyLooks,
}

impl WindowCells {
    /// Fills in what the window `id` draws now; `bands` are `*Spaces*`' (ADR 0140).
    fn fill(&mut self, editor: &Editor, (bands, terms): (&SpaceBands, &Terminals), id: WindowId) {
        // `C-x b` previews behind its float in this window (ADR 0232): its stand-in's rows and
        // gutter alone, with none of the window's own region, matches, bands or diagnostics; a
        // list's place adds its line's band and matches (ADR 0233).
        if previews_behind(editor, id) {
            let mut screen = std::mem::take(&mut self.screen);
            let mut gutter = std::mem::take(&mut self.gutter);
            editor.drawn_screen_of(id, &mut screen);
            editor.drawn_gutter_into(id, &screen, &mut gutter);
            // A list's place: its line's band and `M-s l`'s matches (ADR 0233).
            let (mut band, mut matches) = (Vec::new(), std::mem::take(&mut self.matches));
            editor.place_cells(id, &screen, &mut band, &mut matches);
            // `M-y`'s entry put in, in the region's face, as consult-preview-insertion (PR F).
            let mut region = std::mem::take(&mut self.region);
            editor.insertion_cells(id, &screen, &mut region);
            *self = Self {
                screen,
                gutter,
                band,
                matches,
                region,
                ..Self::default()
            };
            return;
        }
        editor.screen_of(id, &mut self.screen);
        let screen = &self.screen;
        editor.region_cells(id, screen, &mut self.region);
        editor.other_cursor_cells(id, screen, &mut self.others);
        editor.isearch_cells(id, screen, &mut self.matches);
        // A query-replace's matches in place of isearch's while one is under way (ADR 0113).
        editor.replace_cells(id, screen, &mut self.matches);
        editor.jump_cells(id, screen, &mut self.jump);
        editor.trailing_cells(id, screen, &mut self.trailing);
        editor.block_band_cells(id, screen, &mut self.code_blocks);
        editor.dictation_span_cells(id, screen, &mut self.provisional);
        editor.review_cells(id, screen, &mut self.review);
        editor.gutter_into(id, screen, &mut self.gutter);
        numbers::bands_into(editor, (id, &self.review), &mut self.bands);
        editor.diagnostic_cells(id, screen, &mut self.diagnostics);
        // A conflict's markers are faded, as unnecessary code is (ADR 0335).
        (self.diagnostics.unnecessary).extend_from_slice(&self.review.markers);
        self.copy.fill((editor, terms), (id, screen));
        self.signs.clear();
        let signs = self.gutter.signs().iter();
        self.signs
            .extend(signs.map(|sign| sign.and_then(severity_face)));
        self.band.clear();
        self.band.extend(editor.current_line_cells(id, screen));
        self.pane
            .fill((editor, bands), (id, screen), &mut self.band);
        self.transcript.fill(editor, (id, screen));
        self.request.fill(editor, (id, screen), &mut self.band);
        editor.results_changed_cells(id, screen, &mut self.results);
        self.marks.clear();
        let list = (editor.window_by_id(id)).and_then(|window| editor.buffer(window.buffer()));
        if list.is_some_and(|buffer| buffer.mode() == Mode::Sessions) {
            self.marks.extend_from_slice(&bands.marks);
        }
    }
}

/// Fills in what every tiled window draws, in the tree's order, into `cells`, which keeps a
/// window's room for the next frame; `bands` are `*Spaces*`' (ADR 0140).
pub(super) fn fill(
    editor: &Editor,
    hosted: (&SpaceBands, &Terminals),
    cells: &mut Vec<WindowCells>,
) {
    let windows = editor.frame().windows();
    cells.resize_with(windows.len(), WindowCells::default);
    for (cells, (id, _)) in cells.iter_mut().zip(windows) {
        cells.fill(editor, hosted, *id);
    }
}

/// The rows the selected tiled window shows this frame, as `fill` laid them out.
pub(super) fn selected_screen<'a>(editor: &Editor, cells: &'a [WindowCells]) -> Option<&'a Screen> {
    let selected = editor.window().id();
    let windows = editor.frame().windows();
    let index = windows.iter().position(|(id, _)| *id == selected)?;
    cells.get(index).map(|cells| &cells.screen)
}

/// The face a diagnostic of `severity` is drawn in, its line, its sign and its count: none for
/// a hint (ADR 0138, Q16).
pub(super) fn severity_face(severity: Severity) -> Option<Face> {
    match severity {
        Severity::Error => Some(Face::DiagnosticError),
        Severity::Warning => Some(Face::DiagnosticWarning),
        Severity::Information => Some(Face::DiagnosticInfo),
        Severity::Hint => None,
    }
}

/// Room for what a frame lists of the tiled windows, empty between frames, which each frame
/// takes at its own lifetime ([`super::reuse`]), so that a frame allocates nothing once warm.
#[derive(Default)]
pub(super) struct Room {
    modelines: Vec<StatusRow<'static>>,
    modeline_rows: Vec<[&'static [Span<'static>]; 1]>,
    numbers: Vec<[Span<'static>; 2]>,
    gutters: Vec<&'static [Span<'static>]>,
    behind: Vec<Behind<'static>>,
    labels: Vec<(CellRect, Span<'static>)>,
    /// For the empty composers' placeholders.
    pub(super) hints: placeholder::Room,
    /// For the sessions' footers.
    pub(super) feet: footer::Room,
}

/// The spans of every window's modeline and gutter, and the fills behind its text, in
/// `room`'s allocations. A window with no status has `empty`'s modeline; a header has what
/// `keys` gives it besides its status, and an icon where it has `icons`.
pub(super) fn spans_of<'a>(
    editor: &'a Editor,
    windows: &[(WindowId, WindowRegions)],
    (statuses, keys, icons): (&'a [(WindowId, Status)], HeaderKeys<'a>, bool),
    cells: &'a [WindowCells],
    empty: &'a Status,
    room: &mut Room,
) -> Spans<'a> {
    let mut modelines: Vec<StatusRow<'a>> = super::reuse(std::mem::take(&mut room.modelines));
    modelines.extend(windows.iter().enumerate().map(|(index, window)| {
        let status = status_of(statuses, (index, window.0), empty);
        let place = header::icon::Place::of(editor, window, icons);
        StatusRow::of(status, keys, PageShown::in_window(editor, window.0), &place)
    }));
    let mut numbers: Vec<[Span<'a>; 2]> = super::reuse(std::mem::take(&mut room.numbers));
    for window in cells {
        numbers::rows_into(window.gutter.rows(), &window.bands, &mut numbers);
    }
    let mut behind: Vec<Behind<'a>> = super::reuse(std::mem::take(&mut room.behind));
    behind.extend(cells.iter().map(Behind::of));
    let mut labels: Vec<(CellRect, Span<'a>)> = super::reuse(std::mem::take(&mut room.labels));
    for window in cells {
        labels_of(window, &mut labels);
    }
    (modelines, numbers, behind, labels)
}

/// Every window's modeline spans, gutter numbers and fills, as [`spans_of`] makes them.
pub(super) type Spans<'a> = (
    Vec<StatusRow<'a>>,
    Vec<[Span<'a>; 2]>,
    Vec<Behind<'a>>,
    Vec<(CellRect, Span<'a>)>,
);

/// The rows of every window's modeline and gutter, over the spans [`spans_of`] made.
pub(super) fn rows_of<'a>(
    modelines: &'a [StatusRow<'a>],
    numbers: &'a [[Span<'a>; 2]],
    room: &mut Room,
) -> (Vec<[&'a [Span<'a>]; 2]>, Vec<&'a [Span<'a>]>) {
    let mut modeline_rows: Vec<[&'a [Span<'a>]; 2]> =
        super::reuse(std::mem::take(&mut room.modeline_rows));
    modeline_rows.extend(modelines.iter().map(|row| [row.spans(), row.name()]));
    let mut gutters: Vec<&'a [Span<'a>]> = super::reuse(std::mem::take(&mut room.gutters));
    gutters.extend(numbers.iter().map(|row| numbers::spans(row)));
    (modeline_rows, gutters)
}

/// Gives back the rows a frame took of `room`, before the spans they are over.
pub(super) fn give_back_rows(
    room: &mut Room,
    (modeline_rows, gutters): (Vec<[&[Span<'_>]; 2]>, Vec<&[Span<'_>]>),
) {
    room.modeline_rows = super::reuse(modeline_rows);
    room.gutters = super::reuse(gutters);
}

/// Gives back the spans and fills a frame took of `room`.
pub(super) fn give_back_spans(room: &mut Room, (modelines, numbers, behind, labels): Spans<'_>) {
    room.modelines = super::reuse(modelines);
    room.numbers = super::reuse(numbers);
    room.behind = super::reuse(behind);
    room.labels = super::reuse(labels);
}

/// The terminals a frame shows (ADR 0120): their rows, each terminal's once, and which of
/// them each terminal's buffer has.
pub(super) struct Grids<'a> {
    pub(super) terminals: &'a Terminals,
    pub(super) rows: &'a [GridRow<'a>],
    pub(super) shown: &'a [(BufferId, std::ops::Range<usize>)],
}

impl<'a> Grids<'a> {
    pub(super) fn new(
        terminals: &'a Terminals,
        rows: &'a [GridRow<'a>],
        shown: &'a [(BufferId, std::ops::Range<usize>)],
    ) -> Grids<'a> {
        Grids {
            terminals,
            rows,
            shown,
        }
    }
}

/// What [`panes`] reads, per window in the tree's order.
pub(super) struct Drawn<'a> {
    pub(super) terminals: Grids<'a>,
    pub(super) cells: &'a [WindowCells],
    /// What each window draws behind its glyphs.
    pub(super) behind: &'a [Behind<'a>],
    /// Every window's jump labels, one window's after another's in the tree's order.
    pub(super) labels: &'a [(CellRect, Span<'a>)],
    pub(super) modelines: &'a [[&'a [Span<'a>]; 2]],
    /// Every window's status row, which says where a header's pill and hairline go.
    pub(super) status_rows: &'a [StatusRow<'a>],
    pub(super) gutters: &'a [&'a [Span<'a>]],
    pub(super) statuses: &'a [(WindowId, Status)],
    /// The empty composers' placeholders, and the line of each (ADR 0170).
    pub(super) placeholders: (&'a [placeholder::Row<'a>], &'a [placeholder::Line<'a>]),
    /// The sessions' footers, and the lines of each (ADR 0170).
    pub(super) footers: (&'a [footer::Row<'a>], &'a [footer::Lines<'a>]),
    /// The rows under the floating composers' text, and the lines of each (ADR 0305, ADR 0308).
    pub(super) said: (
        &'a [composer::said::Row<'a>],
        &'a [composer::said::Line<'a>],
    ),
    /// The native sessions, whose requests' blocks mark white space (ADR 0182).
    pub(super) natives: Option<&'a NativeSessions>,
    /// What every pane of this frame draws alike.
    pub(super) looks: Looks,
}

/// Pushes every tiled window's panes onto `list`: all their texts, the selected one's last
/// among them, then their sign columns and gutters, modelines and dividers, as later panes come
/// first if a frame runs out of room, so no amount of text can take their place, nor another
/// window's text the selected one's (ADR 0061).
pub(super) fn panes<'a>(editor: &'a Editor, drawn: &Drawn<'a>, list: &mut Vec<Pane<'a>>) {
    let windows = editor.frame().windows();
    let empty = Status::default();
    // Where keys go, docked or not: none of these beneath a prompt. Not the window whose
    // modeline is active, which is a selected dock's host (ADR 0170).
    let selected = editor.window().id();
    // A docked window's text is drawn over the float's face, as a prompt's answer is, so that
    // a request's line or the strip reads apart from the transcript; the composer's over its panel.
    let layered = |(id, layer), region, background, content| Pane {
        id,
        region,
        layer,
        origin: None,
        background,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content,
        dim: 0.0,
        lift: Lift::NONE,
    };
    let pane =
        |id, region, background, content| layered((id, Layer::TILED), region, background, content);
    let shown = || windows.iter().zip(drawn.cells).enumerate();
    // The docked windows of this frame, found once (ADR 0170).
    let docked: Vec<WindowId> = (editor.windows())
        .filter(|window| window.docked().is_some())
        .map(oso_core::window::Window::id)
        .collect();
    // A floating composer's text is on its panel, with no background of its own.
    let floats = |id: WindowId| composer::float_of(editor, id).is_some();
    let docked_face = |id: WindowId| super::request::dock_face(editor, id).filter(|_| !floats(id));
    // The selected window's text last, or the text of the one beneath the prompts.
    let tiled = editor.tiled().0.id();
    for last in [false, true] {
        let mut runs = 0;
        for (index, ((id, regions), cells)) in shown() {
            let labels = (runs..runs + label_runs(cells), index);
            runs = labels.0.end;
            // A dock of the window `C-x b` previews behind draws nothing (ADR 0232).
            if (*id == tiled) == last && !docked_behind(editor, *id) {
                let regions = &drawn_regions(editor, *id, regions);
                let content = text(editor, (*id, *id == selected), cells, drawn, labels);
                let background = docked_face(*id);
                let its = (pane_id(*id, Part::Text), layers_of(editor, *id)[0]);
                list.push(layered(its, regions.text, background, content));
            }
        }
    }
    let (rows, lines) = drawn.placeholders;
    // An empty composer is one row, its placeholder's.
    let hints = rows.iter().zip(lines);
    let hints = hints.filter(|(row, _)| !docked_behind(editor, row.0));
    list.extend(hints.map(|(row, line)| placeholder::pane(row, line, layers_of(editor, row.0)[1])));
    gutter_panes(editor, drawn, &docked, list);
    // The composer's float (ADR 0308), but that of the window `C-x b` previews behind.
    (docked.iter())
        .filter(|id| !docked_behind(editor, **id))
        .for_each(|id| panel_pane(editor, drawn, *id, list));
    let (rows, lines) = drawn.footers;
    footer::panes(rows, lines, list);
    // A docked window has no modeline: its host's is under it (ADR 0170).
    for (index, ((id, regions), _)) in shown().filter(|(_, ((id, _), _))| !docked.contains(id)) {
        let regions = &drawn_regions(editor, *id, regions);
        let modeline = drawn.modelines.get(index).map_or(&[][..], |row| &row[..]);
        if let Some(StatusRow::Header(header)) = drawn.status_rows.get(index) {
            let region = header::over_text(editor, *id, regions).header;
            header::panes((*id, region), (header, modeline), drawn.looks, list);
            continue;
        }
        let face = modeline_face(status_of(drawn.statuses, (index, *id), &empty));
        let modeline = modeline.get(..1).unwrap_or_default();
        let content = modeline_content(modeline, drawn.looks.marks_as_text);
        list.push(pane(
            pane_id(*id, Part::Modeline),
            regions.header,
            Some(face),
            content,
        ));
    }
    // With cards, side by side windows are parted by their edges instead (ADR 0298).
    for (id, regions) in windows.iter().filter(|_| !drawn.looks.pane_cards) {
        edges::divider(*id, regions, list);
    }
}

/// Pushes every tiled window's sign column and gutter onto `list`, but those of the docks of the
/// window `C-x b` previews behind (ADR 0232).
fn gutter_panes<'a>(
    editor: &'a Editor,
    drawn: &Drawn<'a>,
    docked: &[WindowId],
    list: &mut Vec<Pane<'a>>,
) {
    // Each row where the window's screen places its text's row (ADR 0246).
    let pane = |(id, layer), (region, screen), background, content| Pane {
        id,
        region,
        layer,
        origin: None,
        background,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Screen(screen),
        content,
        dim: 0.0,
        lift: Lift::NONE,
    };
    let mut at = 0;
    for ((id, regions), cells) in editor.frame().windows().iter().zip(drawn.cells) {
        let rows = cells.gutter.rows().count();
        let gutter = drawn.gutters.get(at..at + rows).unwrap_or_default();
        at += rows;
        if docked_behind(editor, *id) {
            continue;
        }
        let regions = &drawn_regions(editor, *id, regions);
        // The sign column at the gutter's left, while a server follows the buffer (ADR 0138).
        let (signs, numbers) = numbers::split_gutter(regions.gutter, !cells.signs.is_empty());
        if let Some(signs) = signs {
            let content = PaneContent::Signs(&cells.signs);
            let its = (pane_id(*id, Part::Signs), layers_of(editor, *id)[0]);
            list.push(pane(its, (signs, &cells.screen), None, content));
        }
        // `*Spaces*`' bar, over the text, as the pane has no gutter, and so no sign column.
        if let Some((edge, bars)) = cells.pane.bar(regions.text) {
            let its = (pane_id(*id, Part::Signs), layers_of(editor, *id)[1]);
            let content = PaneContent::Signs(bars);
            list.push(pane(its, (edge, &cells.screen), None, content));
        }
        // No band: the current line's number marks the line there. A composer's is on its float's
        // panel, or on its text's background while it is carved.
        let content = PaneContent::Lines(gutter);
        let its = (pane_id(*id, Part::Gutter), layers_of(editor, *id)[0]);
        let composer = docked.contains(id) && composer::is_composer(editor, *id);
        let floats = composer::float_of(editor, *id).is_some();
        let background = super::request::dock_face(editor, *id).filter(|_| composer && !floats);
        list.push(pane(its, (numbers, &cells.screen), background, content));
    }
}

/// The text pane's content of window `id`, which draws as the one keys go to if `selected`.
/// Beneath a prompt every window's cursor is hollow and none shows a preedit, as none is
/// selected (ADR 0072).
fn text<'a>(
    editor: &'a Editor,
    (id, selected): (WindowId, bool),
    cells: &'a WindowCells,
    drawn: &Drawn<'a>,
    (labels, index): (std::ops::Range<usize>, usize),
) -> PaneContent<'a> {
    // The band and matches of a row's place (ADR 0233, PR E), from the window's cells.
    let fills = (drawn.behind.get(index)).map_or(&[][..], |behind| &behind.fills[..]);
    if let Some(view) = excerpt(editor, id, cells, fills) {
        return view;
    }
    if let Some(view) = insertion(editor, id, cells, fills) {
        return view;
    }
    // While `C-x b` previews behind it, the stand-in that shows the selected buffer, its
    // cursor hollow as every window's beneath a prompt (ADR 0232).
    let Some((window, buffer, _)) = editor.drawn_window(id) else {
        return PaneContent::Lines(&[]);
    };
    if buffer.is_terminal() {
        return grid(editor, (window, selected), &drawn.terminals);
    }
    let display = buffer.drawn();
    let cursor = window.cursor_point(&display);
    let screen = &cells.screen;
    // The flash is the window's own, not the stand-in's (ADR 0232).
    let flash = (drawn.looks.flash.filter(|_| !previews_behind(editor, id))).and_then(|strength| {
        let cells = editor.flash_cells(id, screen)?;
        Some(FlashFill { cells, strength })
    });
    PaneContent::Text(TextView {
        display,
        buffer: window.buffer(),
        revision: buffer.revision(),
        screen,
        cursor,
        // `*Spaces*` in the side window marks point's row with the band (ADR 0131).
        cursor_style: if editor.side_window() == Some(id) && buffer.mode() == Mode::Sessions {
            CursorStyle::None
        } else if selected {
            CursorStyle::Box
        } else if composer::is_line_above(editor, id) {
            // The row above the composer is no second place to type in.
            CursorStyle::None
        } else {
            CursorStyle::Hollow
        },
        others: &cells.others,
        // Where the screen was laid out with it: the selected window, not beneath a prompt
        // (ADR 0104); or the completion popup's preview (ADR 0238).
        preedit: (editor.preedit())
            .or_else(|| editor.completion_preview())
            .filter(|_| screen.preedit().is_some()),
        fills,
        labels: drawn.labels.get(labels).unwrap_or_default(),
        whitespace: (editor.visual_aids().whitespace && buffer.mode() != Mode::TerminalCopy)
            || (drawn.natives.filter(|_| buffer.is_native_session()))
                .is_some_and(|natives| natives.shows_block(window.buffer())),
        flash,
        // None while font-lock is off, and in a buffer that may hold secrets (ADR 0111).
        highlights: cells.pane.faces(buffer),
        styled: super::transcript::styled(buffer),
        bold: false,
        marks: TextMarks {
            underlines: drawn
                .behind
                .get(index)
                .map_or(&[][..], |behind| &behind.underlines[..]),
            faded: &cells.diagnostics.unnecessary,
            struck: &cells.diagnostics.deprecated,
        },
        sprites: sprites(drawn.looks.marks_as_text, cells),
        pictures: &[],
        secret: buffer.is_secret(),
        looks: &cells.copy.cells,
    })
}

/// The text pane's content of a window that shows a terminal: its grid, as its thread last
/// sent it, with the cursor as the program set it, hollow in a window not selected, and the
/// preedit at the cursor in the selected one (ADR 0120). Nothing of the buffer's own text,
/// fills or flash.
pub(super) fn grid<'a>(
    editor: &'a Editor,
    (window, selected): (&oso_core::window::Window, bool),
    grids: &Grids<'a>,
) -> PaneContent<'a> {
    let buffer = window.buffer();
    let rows = grids
        .shown
        .iter()
        .find(|(shown, _)| *shown == buffer)
        .and_then(|(_, range)| grids.rows.get(range.clone()))
        .unwrap_or_default();
    let hosted = grids.terminals.get(buffer);
    let cursor = hosted.and_then(|hosted| hosted.grid.cursor(selected));
    let preedit = editor
        .preedit()
        .filter(|_| selected && editor.prompt().is_none() && editor.isearch().is_none());
    // At the program's cursor cell, also while it hides the cursor, as `claude`'s input does.
    let preedit_at = hosted.map_or((0, 0), |hosted| hosted.grid.cursor_cell());
    PaneContent::Grid(GridView {
        id: buffer.get(),
        rows,
        cursor,
        preedit,
        preedit_at,
    })
}
