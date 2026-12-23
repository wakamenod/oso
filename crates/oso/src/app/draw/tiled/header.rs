//! A tiled window's header (ADR 0300, ADR 0314): its status row at its top, as spans in fixed
//! places, and where its pill and its hairline go.
//!
//! Must not depend on: key presses or commands; a frame only reads the editor's state.
//!
//! - **Left:** the warnings, then the pill: the modified mark (`●`, or `%` while read-only,
//!   drawn as a lock where marks are images), the name and the mode, dimmed.
//! - **Right:** the frame's marks, then groups two blanks apart, a dot between the parts of one
//!   (ADR 0326): the state (the language server and its counts, a terminal's title or a session's
//!   usage, what waits for the person, a Flutter app); the position and the region's size while one shows; the
//!   project and the space; the encoding unless it is `UTF-8 LF`; `Def`; and a review's key for
//!   its keys.
//! - **Between:** a hairline, over the blanks the two groups leave.
//! - **A narrow row** drops the encoding or a review's key, what waits, the space, the project,
//!   the note (cut at its end first), the mode, the server's state and the app's, the region's size and the
//!   position, in that order. The warnings, the pill's name and mark, the counts and the frame's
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

use oso_core::editor::{Editor, ServerFace, Status};
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::minibuffer::{cells_of, cut_middle};
use oso_core::window::WindowId;
use oso_render::{Bands, Face, Layer, MarkedLines, Pane, PaneContent, PaneRows, Rules, Span};

use help::help_key;
use note::cut_note;

use super::Looks;
use super::ids::{Part, pane_id};
use super::modeline::{MODELINE_SPANS, flutter_face, modeline_spans};

pub(super) mod done;
mod help;
mod note;

/// The header's text, over its pill and its hairline.
const OVER_TILED: Layer = Layer(Layer::TILED.0 + 1);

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
    /// `status`' row in a window's `regions`, with `help`, the key that lists a review's keys,
    /// and whether a done word may show in it, `done`; `page` is the web page the window shows,
    /// if it shows one.
    pub(super) fn of(
        status: &'a Status,
        (help, done): (Option<&'a str>, bool),
        page: Option<PageShown<'a>>,
        regions: &WindowRegions,
    ) -> Self {
        if has_header(regions) {
            Self::Header(match page {
                Some(page) => page::header(status, page, regions.header.columns),
                None => header(status, (help, done), regions.header.columns),
            })
        } else {
            Self::Modeline(modeline_spans(status))
        }
    }

    pub(super) fn spans(&self) -> &[Span<'a>] {
        match self {
            Self::Modeline(spans) => spans,
            Self::Header(header) => &header.spans,
        }
    }
}

/// Pushes window `id`'s header in `region` onto `list`, its text `lines` as `header` lays them
/// out: the pill, then the hairline, in the edges' ink with cards and the divider's without,
/// under the text, which has no background of its own. A sessions' mark draws as an image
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
    let pane = |part, region, layer, content| Pane {
        id: pane_id(id, part),
        region,
        layer,
        origin: None,
        background: None,
        panel: None,
        bands: Bands::NONE,
        rules: Rules::NONE,
        rows: PaneRows::Grid,
        content,
        dim: 0.0,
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
        list.push(pane(Part::Pill, pill, Layer::TILED, content));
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
    } else if header.spans[AT_MARK].text.starts_with('%') {
        LOCKED_HEADER_MARKS
    } else {
        HEADER_MARKS
    };
    let content = PaneContent::MarkedLines(MarkedLines { lines, marks });
    list.push(pane(Part::Modeline, region, OVER_TILED, content));
}

/// How many spans a header is drawn in: each in its place, empty where it says nothing.
pub(super) const HEADER_SPANS: usize = AT_SEGMENTS + SEGMENTS * PER_SEGMENT;

/// The spans of [`Header::spans`] that begin with a sessions' mark, as the modeline's do: each
/// its row and its index.
const HEADER_MARKS: &[(usize, usize)] = &[(0, AT_WAITING), (0, AT_DONE)];

/// As [`HEADER_MARKS`], and the pill's mark, whose `%` draws as a lock, while the buffer is
/// read-only. A modified buffer's `●` stays text: as a mark it is a session's done.
const LOCKED_HEADER_MARKS: &[(usize, usize)] = &[(0, AT_MARK), (0, AT_WAITING), (0, AT_DONE)];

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
const AT_NAME: usize = 3;
const AT_MODE_GAP: usize = 4;
const AT_MODE: usize = 5;
const AT_TRAIL: usize = 6;
/// What a web page wrote, after its pill: its path and its title, each with its cut ([`page`]).
const AT_AFTER: usize = 7;
const AT_BETWEEN: usize = 11;
const AT_AGENT: usize = 12;
const AT_WAITING: usize = 14;
const AT_DONE: usize = 15;
/// The right group's segments from here on, each its spans and the gap after them.
const AT_SEGMENTS: usize = 16;
const PER_SEGMENT: usize = SEGMENT_SPANS + 1;

/// The spans a segment of the right group takes at most: a note's three parts and its cut.
const SEGMENT_SPANS: usize = 4;

/// The right group's segments.
const SEGMENTS: usize = 13;
/// Where the note is among them.
const NOTE_AT: usize = 2;
/// Where the error and warning counts are among them, which a window not selected keeps.
const COUNTS_AT: usize = 1;
/// The group each is in (ADR 0326): the state, the position, where the window belongs, the
/// encoding, what comes after, and a review's key.
const GROUPS: [u8; SEGMENTS] = [0, 0, 0, 0, 0, 1, 1, 2, 2, 2, 3, 4, 5];

/// The ranks of the segments in the order a narrow row drops them, from the first (ADR 0300);
/// 0 never drops.
const ENCODING: u8 = 1;
/// A review has no encoding: its key for its keys goes in the encoding's turn.
const HELP: u8 = ENCODING;
const WAITS: u8 = 2;
const SPACE: u8 = 3;
const PROJECT: u8 = 4;
const NOTE: u8 = 5;
const MODE: u8 = 6;
const SERVER: u8 = 7;
const REGION: u8 = 8;
const POSITION: u8 = 9;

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
    /// The pill's cells from the row's left edge: its first column and how many it takes.
    pub(super) pill: (usize, usize),
    /// The pill's face, whose background fills it.
    pub(super) pill_face: Face,
    /// The hairline's cells from the row's left edge, if there is room for one.
    pub(super) hairline: Option<(usize, usize)>,
    /// It shows the echo line's done word.
    pub(super) says_done: bool,
}

/// What a header has besides its status: the key that lists a review's keys, and whether a
/// done word may show in it.
pub(super) type HeaderKeys<'a> = (Option<&'a str>, bool);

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

/// `status`'s header in a row of `columns` cells, with `help`, the key that lists a review's
/// keys, while it is selected, and the echo line's done word if `done` lets it show and the row
/// has room for it.
pub(super) fn header<'a>(status: &'a Status, keys: HeaderKeys<'a>, columns: usize) -> Header<'a> {
    let (help, done) = keys;
    // A window not selected has its name as quiet as the rest of its header (ADR 0326).
    let (pill_face, name_face, plain) = if status.selected {
        (Face::Modeline, Face::Modeline, Face::Text)
    } else {
        (Face::Float, Face::Prompt, Face::Prompt)
    };
    let warnings = status.warnings.trim_end();
    let (marker, name) = status.name_parts();
    let mark = mark_of(marker);
    let frame = frame_marks(status);
    let frame_cells: usize = frame.iter().map(|span| cells_of(span.text)).sum();
    let mut segments = right_group(status, help, plain);
    let name = match name {
        "" => name_in_note(status, &mut segments[NOTE_AT], plain),
        name => name,
    };
    let mut mode = status.state_split().mode;
    let mut name_cells = cells_of(name);
    let left = |mode: &str, name_cells: usize| {
        let warnings = cells_of(warnings) + usize::from(!warnings.is_empty());
        let mode = if mode.is_empty() {
            0
        } else {
            GAP.len() + cells_of(mode)
        };
        (warnings, cells_of(mark) + name_cells + mode)
    };
    // Two blanks at least between the groups: the pill's after it, and one more.
    let width = |segments: &[Segment<'_>], mode: &str, name_cells: usize| {
        let (warnings, pill) = left(mode, name_cells);
        warnings + 1 + pill + 2 + frame_cells + right_cells(segments)
    };
    // Drop what does not fit, the lowest rank first.
    for rank in ENCODING..=POSITION {
        if width(&segments, mode, name_cells) <= columns {
            break;
        }
        match rank {
            MODE => mode = "",
            NOTE => cut_note(&mut segments, plain, |segments| {
                columns.saturating_sub(width(segments, mode, name_cells))
            }),
            _ => (segments.iter_mut())
                .filter(|segment| segment.rank == rank)
                .for_each(|segment| segment.spans = blank(plain)),
        }
    }
    // Then the name is cut in its middle, its extension kept (ADR 0300), but to a cell or
    // two; the mode has gone by then, so its spans take the cut and the name's end.
    let over = width(&segments, mode, name_cells).saturating_sub(columns);
    let cut_name = cut_middle(name, name_cells.saturating_sub(over).max(MIN_NAME_CELLS));
    let (name, end) = cut_name.unwrap_or((name, ""));
    if cut_name.is_some() {
        name_cells = cells_of(name) + 1 + cells_of(end);
    }
    let mut spans: [Span<'_>; HEADER_SPANS] = blank(plain);
    let (warnings_cells, pill_cells) = left(mode, name_cells);
    let left_cells = warnings_cells + 1 + pill_cells + 1;
    let blanks = columns.saturating_sub(left_cells + frame_cells);
    let room = done::make_room(&mut segments, done::word(status, done), blanks, plain);
    let pill = (
        mark,
        name,
        if cut_name.is_some() {
            (CUT, end)
        } else {
            ("", mode)
        },
    );
    place_left(&mut spans, (warnings, pill), (name_face, plain));
    for (at, mark) in (AT_AGENT..=AT_DONE).zip(frame) {
        spans[at] = mark;
    }
    place(&mut spans, &segments, plain);
    let between = blanks.saturating_sub(right_cells(&segments));
    let between = done::fill_between(&mut spans, between, room, plain);
    Header {
        spans,
        pill: (warnings_cells + 1, pill_cells),
        pill_face,
        // The hairline keeps a blank from each group.
        hairline: (between >= 3).then(|| (left_cells + 1, between - 2)),
        says_done: room.is_some(),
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
    spans[AT_MARK] = span(mark, name_face);
    spans[AT_NAME] = span(name, name_face);
    if !cut.is_empty() {
        spans[AT_MODE_GAP] = span(cut, name_face);
        spans[AT_MODE] = span(rest, name_face);
    } else if !rest.is_empty() {
        spans[AT_MODE_GAP] = span(GAP, name_face);
        spans[AT_MODE] = span(rest, Face::Prompt);
    }
    spans[AT_TRAIL] = span(" ", plain);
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
        let face = if text == JOIN { Face::Prompt } else { plain };
        spans[start + SEGMENT_SPANS] = Span { text, face };
    }
}

/// The frame's marks: `Agent`, a dictation's, and the sessions' that need the person or are
/// done, each with its gap, as the modeline draws them (ADR 0085, ADR 0121, ADR 0175).
fn frame_marks(status: &Status) -> [Span<'_>; 4] {
    let agent = super::modeline::agent_face(status);
    let dictation = if status.dictation.starts_with('●') {
        Face::Dictation
    } else {
        Face::Prompt
    };
    let sessions = &status.sessions[..];
    let (waiting, done) = sessions.split_at(sessions.find('●').unwrap_or(sessions.len()));
    [
        Span {
            text: status.agent_drawn(),
            face: agent,
        },
        Span {
            text: status.dictation,
            face: dictation,
        },
        Span {
            text: waiting,
            face: Face::SessionAlert,
        },
        Span {
            text: done,
            face: Face::SessionDone,
        },
    ]
}

/// The right group's segments, in their order (ADR 0326), each in its faces and with no blank at
/// either end: the state, the position, then where the window belongs, quiet, its project and space
/// said once when they have one name. A window not selected keeps only its error and warning counts
/// (ADR 0314).
fn right_group<'a>(
    status: &'a Status,
    help: Option<&'a str>,
    plain: Face,
) -> [Segment<'a>; SEGMENTS] {
    let none = || Span {
        text: "",
        face: plain,
    };
    let one = |text: &'a str, face, rank| Segment {
        spans: [
            Span {
                text: text.trim(),
                face,
            },
            none(),
            none(),
            none(),
        ],
        rank,
    };
    let [errors, warnings, information] = status.count_parts().map(|(text, severity)| Span {
        text,
        face: super::severity_face(severity).unwrap_or(plain),
    });
    if !status.selected {
        return std::array::from_fn(|at| match at {
            COUNTS_AT => trimmed([again(&errors), again(&warnings), none(), none()], 0),
            _ => Segment {
                spans: blank(plain),
                rank: 0,
            },
        });
    }
    let split = status.state_split();
    let server = match status.lsp_face {
        ServerFace::Dim => Face::Prompt,
        ServerFace::Plain => plain,
        ServerFace::Warning => Face::Warning,
    };
    let [a, toned, c] = split.note.map(|(text, severity)| Span {
        text,
        face: severity.and_then(super::severity_face).unwrap_or(plain),
    });
    let encoding = split.encoding.trim();
    let encoding = if encoding == DEFAULT_ENCODING {
        ""
    } else {
        encoding
    };
    let space = if status.space.trim() == status.project.trim() {
        ""
    } else {
        &status.space
    };
    [
        one(&status.lsp, server, SERVER),
        trimmed([errors, warnings, information, none()], 0),
        trimmed([a, toned, c, none()], NOTE),
        one(&status.waits, Face::Prompt, WAITS),
        one(&status.flutter, flutter_face(status), SERVER),
        one(split.before, plain, POSITION),
        one(&status.region, plain, REGION),
        one(&status.project, Face::Prompt, PROJECT),
        one(status.restricted, Face::Prompt, PROJECT),
        one(space, Face::Prompt, SPACE),
        one(encoding, plain, ENCODING),
        one(split.after, plain, 0),
        help_key(help, plain),
    ]
}

/// A segment of `spans`, with no blank before its first text nor after its last.
fn trimmed<'a>(mut spans: [Span<'a>; SEGMENT_SPANS], rank: u8) -> Segment<'a> {
    if let Some(first) = spans.iter_mut().find(|span| !span.text.trim().is_empty()) {
        first.text = first.text.trim_start();
    }
    if let Some(last) = spans
        .iter_mut()
        .rev()
        .find(|span| !span.text.trim().is_empty())
    {
        last.text = last.text.trim_end();
    }
    for span in spans.iter_mut().filter(|span| span.text.trim().is_empty()) {
        span.text = "";
    }
    Segment { spans, rank }
}

mod page;
pub(super) use page::PageShown;

#[cfg(test)]
mod tests;
