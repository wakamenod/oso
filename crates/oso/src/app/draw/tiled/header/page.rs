//! The header of a window that shows a web page (ADR 0328): what oso vouches for of the page in
//! the pill, whose it is, whether it is secure and its site; after it, dim, what the page wrote,
//! its path and its title; and oso's own words at the right, in any header's order.
//!
//! Must not depend on: the browser or CEF; it only reads a status.
//!
//! - What the page wrote can push away none of oso's words but the space's name.
//! - **A narrow row** drops its parts in [`ORDER`]; whether the page is secure goes never, and is
//!   cut, with `…`, only where it has no room alone.
//! - **A site** is whole, or `…` in its place says that it is missing: a part of it could be
//!   another site's name, as `…example.com` for `evilexample.com`.
//! - **A window not selected** keeps its warnings, its pill, its path and its title.

use oso_core::buffer::PageSecurity;
use oso_core::editor::{Editor, SessionMarks, Status};
use oso_core::minibuffer::{cells_of, cut_to};
use oso_core::window::WindowId;
use oso_render::{Face, Span};

use super::{
    AT_AFTER, AT_AGENT, AT_BETWEEN, AT_DONE, AT_LEAD, AT_MARK, AT_MODE, AT_MODE_GAP, AT_NAME,
    AT_TRAIL, AT_WARNINGS, BLANKS, CUT, GAP, HEADER_SPANS, Header, Larger, Name, SEGMENTS, Segment,
    UPDATE_AT, UpdateShown, blank, cells_in, frame_marks, place, right_cells, update,
};

/// The web page a window shows, beside what its status says.
#[derive(Clone, Copy)]
pub(in crate::app::draw::tiled) struct PageShown<'a> {
    security: PageSecurity,
    /// Its buffer's name.
    name: &'a str,
    /// The frame's sessions' marks, which tell the two apart while they blink off.
    sessions: SessionMarks,
}

impl<'a> PageShown<'a> {
    /// The page the window `id` draws, if it draws one: not its own while `C-x b` previews
    /// another buffer or a recent file there (ADR 0232).
    pub(in crate::app::draw::tiled) fn in_window(editor: &'a Editor, id: WindowId) -> Option<Self> {
        if editor.drawn_excerpt(id).is_some() {
            return None;
        }
        let (_, buffer, _) = editor.drawn_window(id)?;
        buffer.is_page().then(|| Self {
            security: buffer
                .page_line()
                .map_or_else(PageSecurity::default, |line| line.security),
            name: buffer.name(),
            sessions: editor.session_marks(),
        })
    }
}

/// The fewest cells a path or a title is shown in once it is cut, its gap among them.
const LEAST_CUT: usize = 6;

/// The segments of the right group a page uses, in ADR 0326's groups: the state, the position,
/// where the window belongs, and what comes after.
const LOADING: usize = 0;
const KEYS: usize = 1;
const DOWNLOADS: usize = 2;
const ZOOM: usize = 6;
const SPACE: usize = 10;
const AFTER: usize = 12;

/// What is left of an agent's question that waits as its mark gives way, lit and dark, as wide.
const ASKS: [(&str, &str); 2] = [
    ("⚠ Agent asks  ", "              "),
    ("⚠ Agent  ", "         "),
];

/// What gives way, the first to go first (ADR 0328).
#[derive(Clone, Copy, Debug)]
enum Step {
    /// An update's bar, whose percent stays.
    Bar,
    Space,
    Path,
    Title,
    Percent,
    Zoom,
    /// An update of oso's, before the site, which matters more.
    Update,
    /// The whole site, which leaves `…`.
    Site,
    Downloads,
    Loading,
    Keys,
    /// `Def`, while a keyboard macro is recorded.
    Macro,
    Done,
    /// An agent's question that waits gives way to its shorter words, [`ASKS`].
    ShorterAsks,
    Warnings,
    /// `Agent`, while the channel is on.
    Channel,
    /// `agent`, `lent` or `read`.
    Whose,
    /// The `…` a site left.
    NoSite,
    NeedsInput,
    Asks,
    Recording,
}

const ORDER: [Step; 21] = [
    Step::Bar,
    Step::Space,
    Step::Path,
    Step::Title,
    Step::Percent,
    Step::Zoom,
    Step::Update,
    Step::Site,
    Step::Downloads,
    Step::Loading,
    Step::Keys,
    Step::Macro,
    Step::Done,
    Step::ShorterAsks,
    Step::Warnings,
    Step::Channel,
    Step::Whose,
    Step::NoSite,
    Step::NeedsInput,
    Step::Asks,
    Step::Recording,
];

/// What a page's row holds while it is fitted. A text that may be cut has its cut beside it.
struct Row<'a> {
    warnings: &'a str,
    /// `lent  ` and the like, with the gap after it, or nothing.
    whose: &'static str,
    security: (&'a str, &'static str),
    /// The site, or `…` in its place, or nothing.
    site: &'a str,
    path: (&'a str, &'static str),
    /// The title with the gap before it, so that a mark it starts with, which joins that blank,
    /// is counted as it is drawn; or nothing.
    title: (&'a str, &'static str),
    /// The frame's marks: an agent's, a dictation's, and the sessions' that wait and are done.
    marks: [Span<'a>; 4],
    segments: [Segment<'a>; SEGMENTS],
    /// How large the site is, the pill's name.
    larger: Option<Larger>,
}

impl Row<'_> {
    /// The cells before the pill.
    fn lead(&self) -> usize {
        match cells_of(self.warnings) {
            0 => 1,
            cells => cells + 2,
        }
    }

    /// What is between the security and the site.
    fn joint(&self) -> &'static str {
        if self.security.0.is_empty() || self.site.is_empty() {
            ""
        } else {
            GAP
        }
    }

    /// The cells of the pill before the site.
    fn before_site(&self) -> usize {
        let (security, cut) = self.security;
        [self.whose, security, cut, self.joint()]
            .map(cells_of)
            .iter()
            .sum()
    }

    /// The row's cells the site takes.
    fn site_cells(&self) -> usize {
        cells_in(self.larger, cells_of(self.site))
    }

    fn pill(&self) -> usize {
        self.before_site() + self.site_cells()
    }

    /// The cells of what the page wrote.
    fn wrote(&self) -> usize {
        let wrote = [self.path.0, self.path.1, self.title.0, self.title.1];
        wrote.map(cells_of).iter().sum()
    }

    /// What is after the pill: a blank, and one more before a path where the site is larger, as
    /// the pill then reaches over most of the first.
    fn trail(&self) -> &'static str {
        if self.larger.is_some() && !self.path.0.is_empty() {
            "  "
        } else {
            " "
        }
    }

    /// The cells of what is before the blanks between the two groups: the pill with what is
    /// after it, and what the page wrote.
    fn left(&self) -> usize {
        self.lead() + self.pill() + self.trail().len() + self.wrote()
    }

    fn right(&self) -> usize {
        let marks: usize = self.marks.iter().map(|span| cells_of(span.text)).sum();
        marks + right_cells(&self.segments)
    }

    /// The row's cells, with two blanks at least between its groups, so that what the page wrote
    /// does not read on into oso's words.
    fn cells(&self) -> usize {
        let wrote = usize::from(self.wrote() > 0);
        self.left()
            + match self.right() {
                0 => wrote,
                // The blank after the pill is one of the two where the page wrote nothing.
                right => 1 + wrote + right,
            }
    }

    fn drop_segment(&mut self, at: usize) {
        self.segments[at].spans = blank(Face::Text);
    }

    fn drop_mark(&mut self, at: usize) {
        self.marks[at].text = "";
    }

    /// Whether the first of the marks is an agent's question that waits, lit or not.
    fn asks(&self) -> bool {
        self.marks[0].face == Face::SessionAlert
    }

    /// What is left of `text`, which the row has whole, so that the row is `columns` wide, or
    /// nothing where that is too little to read.
    fn cut_by<'b>(&self, text: &'b str, columns: usize) -> (&'b str, &'static str) {
        let over = self.cells().saturating_sub(columns);
        match cells_of(text).checked_sub(over) {
            Some(room) if room >= LEAST_CUT => cut_to(text, room),
            _ => ("", ""),
        }
    }

    /// Takes `step`, in a row of `columns` cells.
    fn give_way(&mut self, step: Step, columns: usize) {
        match step {
            Step::Space => self.drop_segment(SPACE),
            Step::Path => {
                let path = self.cut_by(self.path.0, columns);
                if !self.path.0.is_empty() && path.0.is_empty() {
                    self.close_up();
                }
                self.path = path;
            }
            Step::Title => self.title = self.cut_by(self.title.0, columns),
            Step::Percent => self.segments[DOWNLOADS].spans[1].text = "",
            Step::Zoom => self.drop_segment(ZOOM),
            Step::Bar => update::drop_bar(&mut self.segments[UPDATE_AT]),
            Step::Update => self.drop_segment(UPDATE_AT),
            Step::Site if self.site.is_empty() => {}
            Step::Site => self.site = CUT,
            Step::Downloads => self.drop_segment(DOWNLOADS),
            Step::Loading => self.drop_segment(LOADING),
            Step::Keys => self.drop_segment(KEYS),
            Step::Macro => self.drop_segment(AFTER),
            Step::Done => self.drop_mark(3),
            Step::ShorterAsks if self.asks() => {
                let dark = self.marks[0].text.trim().is_empty();
                for (lit, blanks) in ASKS {
                    if self.cells() > columns {
                        self.marks[0].text = if dark { blanks } else { lit };
                    }
                }
            }
            Step::Channel if !self.asks() => self.drop_mark(0),
            Step::ShorterAsks | Step::Channel => {}
            Step::Warnings => self.warnings = "",
            Step::Whose => self.whose = "",
            Step::NoSite => self.site = "",
            Step::NeedsInput => self.drop_mark(2),
            Step::Asks => self.drop_mark(0),
            Step::Recording => self.drop_mark(1),
        }
    }

    /// Takes a blank off the title's gap where no path is before it: the one after the pill is
    /// there already.
    fn close_up(&mut self) {
        self.title.0 = self.title.0.strip_prefix(' ').unwrap_or(self.title.0);
    }
}

/// A segment of `text` alone, in `face`, with no blank at either end.
fn word<'a>(text: &'a str, face: Face) -> Segment<'a> {
    let mut spans = blank(face);
    spans[0].text = text.trim();
    Segment { spans, rank: 0 }
}

/// The right group of a selected page: `tail`, what ends its page line, oso's words all, so that
/// how each is written tells what it is, then `shown`, an update of oso's, the space and
/// `Def`.
fn right_group<'a>(
    status: &'a Status,
    tail: &'a str,
    shown: Option<&'a UpdateShown>,
) -> [Segment<'a>; SEGMENTS] {
    let mut segments = std::array::from_fn(|_| word("", Face::Text));
    if !status.selected {
        return segments;
    }
    for piece in tail.split(GAP).map(str::trim).filter(|p| !p.is_empty()) {
        let at = if piece.starts_with('↓') {
            DOWNLOADS
        } else if piece.starts_with("loading ") {
            LOADING
        } else if piece.ends_with('%') {
            ZOOM
        } else {
            KEYS
        };
        segments[at] = word(piece, Face::Prompt);
        // The count and the percent apart, as the percent goes first.
        if let (DOWNLOADS, Some(blank)) = (at, piece.find(' ')) {
            segments[at].spans[0].text = &piece[..blank];
            segments[at].spans[1].text = &piece[blank..];
        }
    }
    segments[UPDATE_AT] = update::segment(shown, Face::Prompt);
    segments[SPACE] = word(&status.space, Face::HeaderFaint);
    // A page has no encoding for `Def` to come after, nor a note: it is where a note would be.
    segments[AFTER] = word(status.state_split().note[0].0, Face::Prompt);
    segments
}

/// The frame's marks of `status`, as any header's, but that `sessions` part the two of sessions
/// where both blink off, so that one gives way in the same room as when it is lit.
fn marks(status: &Status, sessions: SessionMarks) -> [Span<'_>; 4] {
    let mut marks = frame_marks(status);
    if sessions.dark && sessions.needs_input > 0 {
        // Blanks, so that its bytes are its cells: the mark, a blank, the count and the gap.
        let cells = 4 + sessions.needs_input.ilog10() as usize + 1;
        if let Some((waiting, done)) = status.sessions.split_at_checked(cells) {
            (marks[2].text, marks[3].text) = (waiting, done);
        }
    }
    marks
}

/// The header of the window of `status`, which shows `page`, with an `update` of oso's, in a row
/// of `columns` cells, its site as `larger` says.
pub(super) fn header<'a>(
    status: &'a Status,
    (page, update): (PageShown<'a>, Option<&'a UpdateShown>),
    (columns, larger): (usize, Option<Larger>),
) -> Header<'a> {
    let [words, site, path, title, tail] = status.page_parts().map(|(text, _)| text);
    let mut whose = "";
    let mut secure = "";
    for word in words.split(GAP).map(str::trim) {
        match word {
            "agent" => whose = "agent  ",
            "lent" => whose = "lent  ",
            "read" => whose = "read  ",
            "" => {}
            _ => secure = word,
        }
    }
    let mut row = Row {
        warnings: status.warnings.trim_end(),
        whose,
        security: (secure, ""),
        // A page with no site to say, as one withheld from agents, has its buffer's name.
        site: if site.is_empty() { page.name } else { site },
        path: (path, ""),
        title: (title, ""),
        marks: marks(status, page.sessions),
        segments: right_group(status, tail, update),
        larger,
    };
    if path.is_empty() {
        row.close_up();
    }
    for step in ORDER {
        if row.cells() <= columns {
            break;
        }
        row.give_way(step, columns);
    }
    if row.cells() > columns {
        let others = row.cells() - cells_of(secure);
        row.security = cut_to(secure, columns.saturating_sub(others));
    }
    laid(&row, (status.selected, page.security), columns)
}

/// `row` in its places in a header of `columns` cells.
fn laid<'a>(
    row: &Row<'a>,
    (selected, security): (bool, PageSecurity),
    columns: usize,
) -> Header<'a> {
    let span = |text, face| Span { text, face };
    // A window not selected has its name as quiet as the rest of its header (ADR 0326).
    let (pill_face, name_face, plain) = if selected {
        (Face::Modeline, Face::HeaderName, Face::Text)
    } else {
        (Face::Float, Face::Prompt, Face::Prompt)
    };
    let words_face = match security {
        PageSecurity::Https | PageSecurity::Unsaid => Face::Prompt,
        PageSecurity::NotSecure
        | PageSecurity::CertificateRefused
        | PageSecurity::Failed
        | PageSecurity::Ended => Face::Warning,
    };
    let mut spans: [Span<'a>; HEADER_SPANS] = blank(plain);
    spans[AT_WARNINGS] = span(row.warnings, Face::Warning);
    spans[AT_LEAD] = span(if row.warnings.is_empty() { " " } else { "  " }, plain);
    spans[AT_MARK] = span(row.whose, Face::Prompt);
    spans[AT_NAME] = span(row.security.0, words_face);
    // A security is cut only once the site is gone.
    let joint = match row.security.1 {
        "" => row.joint(),
        cut => cut,
    };
    spans[AT_MODE_GAP] = span(joint, super::regular(name_face));
    spans[AT_MODE] = span(row.site, name_face);
    let name = row.larger.map(|larger| {
        let blanks = &BLANKS[..row.site_cells().min(BLANKS.len())];
        spans[AT_MODE] = span(blanks, super::regular(name_face));
        let mut name = blank(name_face);
        name[0].text = row.site;
        let (column, cells) = (row.lead() + row.before_site(), cells_of(row.site));
        let spans = name;
        (
            larger,
            Name {
                spans,
                column,
                cells,
            },
        )
    });
    spans[AT_TRAIL] = span(row.trail(), plain);
    let wrote = [row.path.0, row.path.1, row.title.0, row.title.1];
    for (place, text) in spans[AT_AFTER..AT_BETWEEN].iter_mut().zip(wrote) {
        *place = span(text, Face::Prompt);
    }
    for (at, mark) in (AT_AGENT..=AT_DONE).zip(&row.marks) {
        spans[at] = super::again(mark);
    }
    place(&mut spans, &row.segments, plain);
    let left = row.left();
    let between = columns.saturating_sub(left + row.right());
    spans[AT_BETWEEN] = span(&BLANKS[..between.min(BLANKS.len())], plain);
    Header {
        spans,
        name,
        pill: (row.lead(), row.pill()),
        pill_face,
        // The hairline keeps a blank from each group, as any header's.
        hairline: (between >= 3).then(|| (left + 1, between - 2)),
        // A done word over a page shows as a toast (ADR 0301, as amended).
        says_done: false,
    }
}

#[cfg(test)]
mod tests;
