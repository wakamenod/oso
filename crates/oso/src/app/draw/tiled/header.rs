//! A tiled window's header (ADR 0300, ADR 0314): its status row at its top, as spans in fixed
//! places, and where its pill and its hairline go.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - **Left:** the warnings, then the pill: the modified mark (`●`, or `%` while read-only,
//!   drawn as a lock where marks are images), the name and the mode, dimmed.
//! - **Right:** what waits for the person, as a [`chip`] while the window is selected, the frame's marks, then groups two blanks apart, a dot between the parts of one
//!   (ADR 0326): the state (the language server and its counts, a terminal's title or a session's
//!   usage, what waits for the person, a Flutter app, an update of oso's); the position and the region's size while one shows; the
//!   project and the space; the encoding unless it is `UTF-8 LF`; `Def`; and a review's key for
//!   its keys.
//! - **Strengths (ADR 0354):** the selected window's name is bold; at the right the state is quiet,
//!   and the position and where the window belongs are faint. Warnings keep their colours.
//! - **An icon** before the name says what the window shows (ADR 0355): [`icon`].
//! - **The name** is in the scaled font under cards, in the room the header has over its row, and
//!   the rest of the row on its baseline (ADR 0300, as amended): [`name`].
//! - **Between:** a hairline, over the blanks the two groups leave.
//! - **A narrow row** drops an update's bar, the encoding or a review's key, what waits, the space, the project,
//!   the note (cut at its end first), the chip's word, the mode, the server's state and the app's, the region's size, the
//!   position, the update and the chip's name, in that order. The warnings, the pill's name and mark, the counts and the frame's
//!   marks stay.
//! - **A done word** (ADR 0301, as amended) shows dim in the selected window's header under
//!   toasts, left of the right group, or in place of the project and the space where the blanks
//!   do not hold it: [`done`].
//! - **A window not selected** keeps its warnings, its pill and its error and warning counts.
//! - **`*Spaces*`** has no name of its own: its note's first part is its name, and the rest, its
//!   keys, is at the right whether it is selected or not (ADR 0140).
//! - **A web page's** header says other things in these places: [`page`].
//! - **A transcript whose text is centred** has its header over the text's columns, from its first
//!   to its wrap's mark, as the composer's float is (ADR 0327, "The text's place, as amended"):
//!   [`over_text`].

use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::minibuffer::{cells_of, cut_middle};
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Layer, Lift, MarkedLines, Pane, PaneContent, PaneRows, Rules, Span};

use chip::{CHIP_MARK, CHIP_SPANS, Chip, place_frame};
use name::{Larger, Name, cells_in, held_in, lift_name};
use note::cut_note;
use right::right_group;
use update::UpdateShown;

use super::Looks;
use super::ids::{Part, pane_id};
use super::modeline::{MODELINE_SPANS, modeline_spans};

mod chip;
pub(super) mod done;
mod help;
pub(super) mod icon;
pub(super) mod name;
mod note;
mod right;
pub(in crate::app) mod server;
pub(in crate::app) mod update;

/// The header's text, over its pill and its hairline.
const OVER_TILED: Layer = Layer(Layer::TILED.0 + 1);
/// The layer of its larger name, over the row's blanks and the card's edge.
const NAME: Layer = Layer(Layer::EDGE.0 + 1);

/// A window's status row: its modeline's spans, or its header's when the row is at its top
/// (ADR 0300).
#[expect(
    clippy::large_enum_variant,
    reason = "a frame keeps its rows in room it reuses; a box would allocate a header a frame"
)]
pub(in crate::app::draw) enum StatusRow<'a> {
    Modeline([Span<'a>; MODELINE_SPANS]),
    Header(Header<'a>),
}

impl<'a> StatusRow<'a> {
    /// `status`' row in its window's `place`, with what a header has besides, `keys`; `page` is the
    /// web page the window shows, if it shows one.
    pub(super) fn of(
        status: &'a Status,
        keys: HeaderKeys<'a>,
        page: Option<PageShown<'a>>,
        place: &icon::Place,
    ) -> Self {
        if has_header(&place.regions) {
            let (columns, larger) = (place.regions.header.columns, place.larger);
            Self::Header(match page {
                Some(page) => page::header(status, (page, keys.2), (columns, larger, place.icon)),
                None => header(status, keys, (columns, larger, place.icon)),
            })
        } else {
            Self::Modeline(modeline_spans(status, keys.2))
        }
    }

    pub(super) fn spans(&self) -> &[Span<'a>] {
        match self {
            Self::Modeline(spans) => spans,
            Self::Header(header) => &header.spans,
        }
    }

    /// The name's spans, where it is in the scaled font over the row.
    pub(super) fn name(&self) -> &[Span<'a>] {
        match self {
            Self::Header(Header {
                name: Some((_, name)),
                ..
            }) => &name.spans,
            _ => &[],
        }
    }
}

/// Pushes window `id`'s header in `region` onto `list`, its text `lines` as `header` lays them
/// out, the row's and its name's: the pill, then the hairline, in the edges' ink with cards and the
/// divider's without, under the text, which has no background of its own. A sessions' mark draws as an image
/// unless `[ui] marks = "text"` (ADR 0231).
pub(super) fn panes<'a>(
    (id, region): (WindowId, CellRect),
    (header, lines): (&Header<'_>, &'a [&'a [Span<'a>]]),
    looks: Looks,
    list: &mut Vec<Pane<'a>>,
) {
    let ink = if looks.pane_cards {
        Face::PaneEdge
    } else {
        Face::Divider
    };
    if region.rows == 0 || region.columns == 0 {
        return;
    }
    let larger = header.name.as_ref();
    let on_row = larger.map_or(PaneRows::Grid, |(larger, _)| larger.row());
    let pane = |part, region, layer, content| Pane {
        id: pane_id(id, part),
        region,
        layer,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: on_row,
        content,
        dim: 0.0,
        lift: Lift::NONE,
    };
    let cells = |(column, columns): (usize, usize)| CellRect {
        column: region.column + column,
        columns: columns.min(region.columns.saturating_sub(column)),
        rows: 1,
        ..region
    };
    let pill = cells(header.pill);
    if pill.columns > 0 {
        let content = PaneContent::Pill(header.pill_face);
        list.push(Pane {
            rows: larger.map_or(PaneRows::Grid, |(larger, name)| {
                larger.pill(region, header.pill, name)
            }),
            ..pane(Part::Pill, pill, Layer::TILED, content)
        });
    }
    if let Some(chip) = header.chip {
        let ground = cells(chip);
        let content = PaneContent::Pill(Face::Request);
        list.push(Pane {
            rows: larger.map_or(PaneRows::Grid, |(larger, _)| larger.chip(region, chip)),
            ..pane(Part::Chip, ground, Layer::TILED, content)
        });
    }
    if let Some(hairline) = header.hairline.map(cells) {
        let content = PaneContent::Rule {
            ink,
            above: Face::Text,
            below: Face::Text,
        };
        list.push(pane(Part::Hairline, hairline, Layer::TILED, content));
    }
    let marks = if looks.marks_as_text {
        &[][..]
    } else {
        let locked = header.spans[AT_MARK].text.starts_with('%');
        let has_icon = !header.spans[AT_ICON].text.is_empty();
        icon::marks((locked, has_icon), update::turns(&header.spans))
    };
    let (row, name_line) = lines.split_at(lines.len().min(1));
    let content = PaneContent::MarkedLines(MarkedLines { lines: row, marks });
    list.push(pane(Part::Modeline, region, OVER_TILED, content));
    if let Some((larger, name)) = larger {
        let taken = cells((name.column, cells_in(Some(*larger), name.cells)));
        let marks = name.marks();
        let content = PaneContent::MarkedLines(MarkedLines {
            lines: name_line,
            marks,
        });
        list.push(Pane {
            rows: larger.name(region, name),
            ..pane(Part::Name, taken, NAME, content)
        });
    }
}

/// How many spans a header is drawn in: each in its place, empty where it says nothing.
pub(super) const HEADER_SPANS: usize = AT_SEGMENTS + SEGMENTS * PER_SEGMENT;

/// Blanks to fill the row between the groups with, cut to the cells they take: more than a row
/// can have, as the widest surface a GPU draws is 32,768 pixels and a cell is wider than one.
const BLANKS: &str = match std::str::from_utf8(&[b' '; 32_768]) {
    Ok(blanks) => blanks,
    Err(_) => "",
};

/// The gap between two groups of the right group's segments, and the pill's name and mode.
const GAP: &str = "  ";

/// What parts two segments of one group (ADR 0326).
const JOIN: &str = " \u{b7} ";

/// What a cut note ends with, and what stands for a cut name's middle.
const CUT: &str = "…";

/// The cells a name keeps at least when it is cut: a cell of each end and the cut.
const MIN_NAME_CELLS: usize = 3;

/// The encoding that goes without saying (ADR 0300, Q3).
const DEFAULT_ENCODING: &str = "UTF-8 LF";

/// The places of the spans: the left group, the blanks between, then the right group. A web page's
/// header puts its own parts in them.
const AT_WARNINGS: usize = 0;
const AT_LEAD: usize = 1;
const AT_MARK: usize = 2;
/// The icon and the blanks after it ([`icon`]).
const AT_ICON: usize = 3;
const AT_ICON_GAP: usize = 4;
const AT_NAME: usize = 5;
const AT_MODE_GAP: usize = 6;
const AT_MODE: usize = 7;
const AT_TRAIL: usize = 8;
/// What a web page wrote, after its pill: its path and its title, each with its cut ([`page`]).
const AT_AFTER: usize = 9;
const AT_BETWEEN: usize = 13;
/// The chip of what waits, and the gap after it.
const AT_CHIP: usize = 14;
const AT_WAITING: usize = AT_CHIP + CHIP_MARK;
const AT_CHIP_GAP: usize = AT_CHIP + CHIP_SPANS;
const AT_AGENT: usize = AT_CHIP_GAP + 1;
const AT_DONE: usize = AT_AGENT + 2;
/// The right group's segments from here on, each its spans and the gap after them.
const AT_SEGMENTS: usize = AT_DONE + 1;
const PER_SEGMENT: usize = SEGMENT_SPANS + 1;

/// The spans a segment of the right group takes at most: a note's three parts and its cut.
const SEGMENT_SPANS: usize = 4;

/// The right group's segments.
const SEGMENTS: usize = 15;
/// Where the note is among them.
const NOTE_AT: usize = 2;
/// Where the error and warning counts are among them, which a window not selected keeps.
const COUNTS_AT: usize = 1;
/// Where what waits is among them, and `still` for a device's window that is not selected.
const WAITS_AT: usize = 3;
/// Where an update of oso's is among them (ADR 0212).
const UPDATE_AT: usize = 6;
/// The group each is in (ADR 0326): the state, the position, where the window belongs, the
/// encoding, what comes after, and a review's key.
const GROUPS: [u8; SEGMENTS] = [0, 0, 0, 0, 0, 0, 0, 1, 1, 2, 2, 2, 3, 4, 5];

/// The groups that are looked up, not read: the position, and where the window belongs (ADR 0354).
const FAINT: [u8; 2] = [1, 2];

/// The ranks of the segments in the order a narrow row drops them, from the first (ADR 0300);
/// 0 never drops.
const BAR: u8 = 1;
const ENCODING: u8 = 2;
/// A review has no encoding: its key for its keys goes in the encoding's turn.
const HELP: u8 = ENCODING;
const WAITS: u8 = 3;
const SPACE: u8 = 4;
const PROJECT: u8 = 5;
const NOTE: u8 = 6;
/// What the chip's session waits for.
const WORD: u8 = 7;
const MODE: u8 = 8;
const SERVER: u8 = 9;
const REGION: u8 = 10;
const POSITION: u8 = 11;
const UPDATE: u8 = 12;
/// Who the chip says waits.
const WHO: u8 = 13;

/// `span` again: a [`Span`] is not `Copy`.
fn again<'a>(span: &Span<'a>) -> Span<'a> {
    Span {
        text: span.text,
        face: span.face,
    }
}

/// `N` empty spans in `face`.
fn blank<'a, const N: usize>(face: Face) -> [Span<'a>; N] {
    std::array::from_fn(|_| Span { text: "", face })
}

/// A segment of the right group: its spans, and its rank in the order a narrow row drops them.
struct Segment<'a> {
    spans: [Span<'a>; SEGMENT_SPANS],
    rank: u8,
}

impl Segment<'_> {
    /// The cells its spans take.
    fn cells(&self) -> usize {
        self.spans.iter().map(|span| cells_of(span.text)).sum()
    }

    fn is_empty(&self) -> bool {
        self.spans.iter().all(|span| span.text.is_empty())
    }
}

/// A header laid out in a row of its cells.
pub(in crate::app::draw) struct Header<'a> {
    pub(super) spans: [Span<'a>; HEADER_SPANS],
    /// Its name, in the scaled font over the blanks the row has for it.
    pub(super) name: Option<(Larger, Name<'a>)>,
    /// The pill's cells from the row's left edge: its first column and how many it takes.
    pub(super) pill: (usize, usize),
    /// The pill's face, whose background fills it.
    pub(super) pill_face: Face,
    /// The hairline's cells from the row's left edge, if there is room for one.
    pub(super) hairline: Option<(usize, usize)>,
    /// The ground of the chip of what waits, its cells from the row's left edge.
    pub(super) chip: Option<(usize, usize)>,
    /// It shows the echo line's done word.
    pub(super) says_done: bool,
}

/// What a header has besides its status: the key that lists a review's keys, whether a done word
/// may show in it, and how far an update of oso's is.
pub(super) type HeaderKeys<'a> = (Option<&'a str>, bool, Option<&'a UpdateShown>);

/// The regions of the window `id` with its header where it is drawn: over its text's columns for
/// a transcript whose text is centred and wraps, else as they are.
pub(super) fn over_text(editor: &Editor, id: WindowId, regions: &WindowRegions) -> WindowRegions {
    let shown = (editor.window_by_id(id)).and_then(|window| editor.buffer(window.buffer()));
    let centred = editor.session_text_centred()
        && shown.is_some_and(|buffer| buffer.is_native_session() && buffer.wraps());
    let (Some(most), true) = (editor.session_text_width(), centred) else {
        return *regions;
    };
    let mut regions = *regions;
    regions.header.column = regions.text.column;
    regions.header.columns = regions.text.columns.min(most + 1);
    regions
}

/// Whether a window's `regions` have a header, its status row at its top (ADR 0300).
fn has_header(regions: &WindowRegions) -> bool {
    regions.header.rows > 0 && regions.header.row < regions.text.row
}

/// `status`'s header in a row of `columns` cells, its name as `larger` says and after its `icon`,
/// with `help`, the key that lists a review's keys, while it is selected, and the echo line's done
/// word if `done` lets it show and the row has room for it.
pub(super) fn header<'a>(
    status: &'a Status,
    keys: HeaderKeys<'a>,
    (columns, larger, icon): (usize, Option<Larger>, Option<icon::Shown>),
) -> Header<'a> {
    let (help, done, update) = keys;
    let (pill_face, name_face, plain) = faces(status.selected);
    let warnings = status.warnings.trim_end();
    let (marker, name) = status.name_parts();
    let mark = mark_of(marker);
    let frame = frame_marks(status);
    let frame_cells: usize = frame.iter().map(|span| cells_of(span.text)).sum();
    let mut chip = Chip::of(&status.sign);
    let mut segments = right_group(status, (help, update), plain);
    let name = match name {
        "" => name_in_note(status, &mut segments[NOTE_AT], plain),
        name => name,
    };
    let mut mode = status.state_split().mode;
    let icon_cells = icon.map_or(0, |_| icon::CELLS);
    let mut name_cells = cells_in(larger, icon_cells + cells_of(name));
    let left = |mode: &str, name_cells: usize| {
        let warnings = cells_of(warnings) + usize::from(!warnings.is_empty());
        let gap = if mode.is_empty() { 0 } else { GAP.len() };
        (warnings, cells_of(mark) + name_cells + gap + cells_of(mode))
    };
    // Two blanks at least between the groups: the pill's after it, and one more.
    let width = |segments: &[Segment<'_>], chip: &Chip<'_>, mode: &str| {
        let (warnings, pill) = left(mode, name_cells);
        warnings + 1 + pill + 2 + chip.taken() + frame_cells + right_cells(segments)
    };
    // Drop what does not fit, the lowest rank first.
    for rank in BAR..=WHO {
        if width(&segments, &chip, mode) <= columns {
            break;
        }
        match rank {
            BAR => update::drop_bar(&mut segments[UPDATE_AT]),
            MODE => mode = "",
            WORD => chip.drop_word(),
            WHO => chip.cut_name(width(&segments, &chip, mode) - columns),
            NOTE => cut_note(&mut segments, Face::Prompt, |segments| {
                columns.saturating_sub(width(segments, &chip, mode))
            }),
            _ => (segments.iter_mut())
                .filter(|segment| segment.rank == rank)
                .for_each(|segment| segment.spans = blank(plain)),
        }
    }
    let over = width(&segments, &chip, mode).saturating_sub(columns);
    chip.make_room(name_cells - cells_in(larger, icon_cells), over);
    // Then the name is cut in its middle, its icon and extension kept (ADR 0300, ADR 0355), but to
    // a cell or two; the mode has gone by then, so its spans take the cut and the name's end.
    let over = width(&segments, &chip, mode).saturating_sub(columns);
    let held = held_in(larger, name_cells.saturating_sub(over)).saturating_sub(icon_cells);
    let cut_name = cut_middle(name, held.max(MIN_NAME_CELLS));
    let (name, end) = cut_name.unwrap_or((name, ""));
    if cut_name.is_some() {
        name_cells = cells_in(larger, icon_cells + cells_of(name) + 1 + cells_of(end));
    }
    let mut spans: [Span<'_>; HEADER_SPANS] = blank(plain);
    let (warnings_cells, pill_cells) = left(mode, name_cells);
    let left_cells = warnings_cells + 1 + pill_cells + 1;
    let blanks = columns.saturating_sub(left_cells + chip.taken() + frame_cells);
    let room = done::make_room(&mut segments, done::word(status, done), blanks, plain);
    let after = cut_name.map_or(("", mode), |(_, end)| (CUT, end));
    let pill = (mark, name, after);
    place_left(&mut spans, (warnings, pill), (name_face, plain));
    icon::put(&mut spans, icon, (status.selected, regular(name_face)));
    let name = larger.map(|larger| {
        let column = warnings_cells + 1 + cells_of(mark);
        let cut = cut_name.is_some();
        (larger, lift_name(&mut spans, column, name_cells, cut))
    });
    place_frame(&mut spans, (&chip, &frame), plain);
    place(&mut spans, &segments, plain);
    let between = blanks.saturating_sub(right_cells(&segments));
    let ground = chip.ground(left_cells + between);
    let between = done::fill_between(&mut spans, between, room, plain);
    Header {
        spans,
        name,
        pill: (warnings_cells + 1, pill_cells),
        pill_face,
        // The hairline keeps a blank from each group.
        hairline: (between >= 3).then(|| (left_cells + 1, between - 2)),
        chip: ground,
        says_done: room.is_some(),
    }
}

/// The faces of a header's pill, its name and the rest. A window not selected has its name as quiet as the rest
/// (ADR 0326).
fn faces(selected: bool) -> (Face, Face, Face) {
    if selected {
        (Face::Modeline, Face::HeaderName, Face::Text)
    } else {
        (Face::Float, Face::Prompt, Face::Prompt)
    }
}

/// The name of a window whose status has none, `*Spaces*`': what its note says before its first
/// ` · `. The rest of the note, the keys, goes in `segment`, whether the window is selected or
/// not, as it says how to enter the pane too (ADR 0140, "A calm pane, as amended").
fn name_in_note<'a>(status: &'a Status, segment: &mut Segment<'a>, plain: Face) -> &'a str {
    let note = status.state_split().note[0].0.trim();
    let (name, keys) = note.split_once(" · ").unwrap_or((note, ""));
    segment.spans = blank(plain);
    segment.spans[0] = Span {
        text: keys,
        face: Face::Prompt,
    };
    segment.rank = NOTE;
    name
}

/// The pill's mark for a status's `marker`, as Emacs's: `●` once modified, and `%` while
/// read-only, which draws as a lock where marks draw as images (ADR 0300, ADR 0231).
fn mark_of(marker: &str) -> &'static str {
    match marker {
        "**" => "● ",
        "%%" => "% ",
        "%*" => "%● ",
        _ => "",
    }
}

/// Puts the left group into its places in `spans`: `warnings`, then the pill's mark, name and
/// mode, the name in `name_face` and the mode dimmed; or, for a name cut in its middle, the cut
/// and the name's end where the mode goes.
fn place_left<'a>(
    spans: &mut [Span<'a>; HEADER_SPANS],
    (warnings, (mark, name, (cut, rest))): (&'a str, (&'a str, &'a str, (&'a str, &'a str))),
    (name_face, plain): (Face, Face),
) {
    let span = |text, face| Span { text, face };
    spans[AT_WARNINGS] = span(warnings, Face::Warning);
    spans[AT_LEAD] = span(if warnings.is_empty() { " " } else { "  " }, plain);
    // The mark is no part of the name: only that is bold (ADR 0354).
    let on_pill = regular(name_face);
    spans[AT_MARK] = span(mark, on_pill);
    spans[AT_NAME] = span(name, name_face);
    if !cut.is_empty() {
        spans[AT_MODE_GAP] = span(cut, name_face);
        spans[AT_MODE] = span(rest, name_face);
    } else if !rest.is_empty() {
        spans[AT_MODE_GAP] = span(GAP, on_pill);
        spans[AT_MODE] = span(rest, Face::Prompt);
    }
    spans[AT_TRAIL] = span(" ", plain);
}

/// The face of a pill's own marks and blanks, whose name is in `name_face`.
fn regular(name_face: Face) -> Face {
    match name_face {
        Face::HeaderName => Face::Modeline,
        other => other,
    }
}

/// What is after the segment `at`: nothing after one that shows nothing, [`JOIN`] before another
/// of its group, [`GAP`] before another group's, and a blank after the last.
fn gap_after(segments: &[Segment<'_>], at: usize) -> &'static str {
    if segments[at].is_empty() {
        return "";
    }
    let next = (at + 1..segments.len()).find(|&next| !segments[next].is_empty());
    match next {
        Some(next) if GROUPS[next] == GROUPS[at] => JOIN,
        Some(_) => GAP,
        None => " ",
    }
}

/// The cells the right group's segments take, with what is after each.
fn right_cells(segments: &[Segment<'_>]) -> usize {
    (segments.iter().enumerate())
        .map(|(at, segment)| segment.cells() + cells_of(gap_after(segments, at)))
        .sum()
}

/// Puts `segments` into their places in `spans`, each with what is after it.
fn place<'a>(spans: &mut [Span<'a>; HEADER_SPANS], segments: &[Segment<'a>], plain: Face) {
    for (at, segment) in segments.iter().enumerate() {
        let start = AT_SEGMENTS + at * PER_SEGMENT;
        for (place, span) in spans[start..].iter_mut().zip(&segment.spans) {
            *place = again(span);
        }
        let text = gap_after(segments, at);
        // A dot is as strong as what it parts.
        let face = match (text == JOIN, FAINT.contains(&GROUPS[at])) {
            (false, _) => plain,
            (true, false) => Face::Prompt,
            (true, true) => Face::HeaderFaint,
        };
        spans[start + SEGMENT_SPANS] = Span { text, face };
    }
}

/// The frame's marks: `Agent`, a dictation's, and that of the sessions that are done, each with its
/// gap, as the modeline draws them (ADR 0085, ADR 0121, ADR 0175).
fn frame_marks(status: &Status) -> [Span<'_>; 3] {
    let agent = super::modeline::agent_face(status);
    let dictation = if status.dictation.starts_with('●') {
        Face::Dictation
    } else {
        Face::Prompt
    };
    [
        Span {
            text: status.agent,
            face: agent,
        },
        Span {
            text: status.dictation,
            face: dictation,
        },
        Span {
            text: &status.sessions,
            face: Face::SessionDone,
        },
    ]
}

mod page;
pub(super) use page::PageShown;

#[cfg(test)]
mod tests;
