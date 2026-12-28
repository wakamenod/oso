//! The list of the open pages as text (ADR 0206, "The list of pages"): a row a page, with its
//! icon's letter, or blank cells for its picture, its title, its address and its marks,
//! written out for `*Pages*` at its float's size. Its keys are on the float's edge
//! (`draw::edges`, ADR 0315).
//!
//! Must not depend on: the editor, the pages or CEF; rows in, text and its looks out.
//!
//! - A title and an address are a site's text (T3): no control, bidi or invisible character,
//!   as a prompt's label takes them, and each is cut with `…` to its column by the cells oso
//!   draws.
//! - Only the lines that fit are written ([`super::screen`]), so a list of 100 pages costs what
//!   one of 17 does.
//! - The list of every page (ADR 0253, `C-u`) writes a line naming each group of rows, a
//!   side's, before its first row shown; a row names its page's other sides after its marks.
//! - What a narrowed list's words found is marked in the text as it is cut, so a word that the
//!   cut hides is not.

use std::ops::Range;

use oso_core::buffer::BufferId;
use oso_core::display_map::text_clusters;
use oso_core::review::Filter;
use oso_render::PaneImage;

use super::super::names::{host_of, one_line};
use super::super::sites::padded_address;
use super::screen::{Line, Screen};
use crate::sessions::spaces::AreaSide;

/// The cells of a page's icon, its letter or its picture.
const ICON: usize = crate::app::draw::LIST_ICON_CELLS;
/// The cells between two columns.
const GAP: usize = 2;
/// The share of the room a title takes at least, in percent, when the addresses would take it.
const TITLE_SHARE: usize = 45;

/// Where a page shows, if it does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Shown {
    /// In the window beneath the float.
    Here,
    /// In another window.
    Elsewhere,
    /// In none.
    Nowhere,
}

/// Whose a page is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Whose {
    /// The person's.
    Person,
    /// The person's, lent to an agent (B6c).
    Lent,
    /// The person's, which agents may read unlent (ADR 0293).
    Read,
    /// An agent's (B6a).
    Agent,
}

/// What a row shows of a page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) buffer: BufferId,
    pub(super) title: String,
    pub(super) address: String,
    pub(super) whose: Whose,
    pub(super) shown: Shown,
    /// The page's icon, drawn over the row's first cells, in place of its letter.
    pub(super) icon: Option<Icon>,
    /// The side whose list the row is in: none for a page no side lists.
    pub(super) side: Option<AreaSide>,
    /// In the list of every page, the group it is listed in: its side's place among them, as two
    /// spaces may have one name, and that name.
    pub(super) group: Option<(usize, String)>,
    /// In the list of every page, the names of its other sides, each of which lists it too.
    pub(super) also: Vec<String>,
    /// What the page was refused since its last load, a word each (ADR 0313).
    pub(super) refused: Vec<String>,
    /// The page has no browser, saved or discarded while hidden: its row is quiet (ADR 0253).
    pub(super) quiet: bool,
}

impl Row {
    /// What tells the row from every other: its page and the side it is under.
    pub(super) fn key(&self) -> (BufferId, Option<AreaSide>) {
        (self.buffer, self.side.clone())
    }
}

/// A page's icon: a site's pixels, told apart by the picture's id and version, never shown
/// in a debug print.
#[derive(Clone)]
pub(in crate::app::browser) struct Icon(pub(in crate::app::browser) PaneImage);

impl PartialEq for Icon {
    fn eq(&self, other: &Self) -> bool {
        (self.0.id, self.0.version) == (other.0.id, other.0.version)
    }
}

impl Eq for Icon {}

impl std::fmt::Debug for Icon {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Icon")
            .field("id", &self.0.id)
            .field("version", &self.0.version)
            .finish_non_exhaustive()
    }
}

/// How a piece of the text looks. The chosen row's bar is the float's (`draw::float::buffer`),
/// under the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Look {
    /// An address and a mark.
    Quiet,
    /// A page's icon's stand-in.
    Icon,
    /// The name of a group of rows.
    Group,
    /// What a narrowed list's words found.
    Found,
}

/// The list written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Drawn {
    pub(super) text: String,
    /// Each look and the bytes of `text` it covers; a later one is over an earlier.
    pub(super) looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes: the start of the chosen row's line.
    pub(super) cursor: usize,
}

/// Whether row `at` of `rows`, not the first, is of another group than the row before it.
pub(super) fn starts_group(rows: &[Row], at: usize) -> bool {
    let group = |at: usize| rows[at].group.as_ref().map(|(side, _)| *side);
    group(at) != group(at - 1)
}

/// The lines of `rows` in a float of `height`, before they are written: `starts` is
/// [`starts_group`] of them.
pub(super) fn screen_of<'a>(
    rows: &[Row],
    height: usize,
    starts: &'a dyn Fn(usize) -> bool,
) -> Screen<'a> {
    let screen = Screen::new(rows.len(), height);
    match rows.first().is_some_and(|row| row.group.is_some()) {
        true => screen.grouped(starts),
        false => screen,
    }
}

/// `lines` of `rows`, `chosen` marked, in `columns`, with what `filter` found in them.
pub(super) fn draw(
    rows: &[Row],
    chosen: usize,
    (lines, columns): (&[Line], usize),
    filter: Option<&Filter>,
) -> Drawn {
    let mut out = Out::default();
    let widths = Widths::of(rows, columns);
    for (index, line) in lines.iter().enumerate() {
        if index > 0 {
            out.text.push('\n');
        }
        let start = out.text.len();
        match *line {
            Line::Above(_) | Line::Below(_) => {
                let more = line.more().unwrap_or_default();
                out.piece(&padded(&more, columns), Some(Look::Quiet));
            }
            Line::Heading(at) => {
                let name = rows[at].group.as_ref().map_or("", |(_, name)| name);
                out.piece(&padded(&one_line(name), columns), Some(Look::Group));
            }
            Line::Row(at) => {
                if at == chosen {
                    out.cursor = start;
                }
                out.row(&rows[at], &widths, filter);
            }
        }
        out.end_line(start);
    }
    if rows.is_empty() && filter.is_some() {
        out.piece("No page matches", Some(Look::Quiet));
    }
    out.into_drawn()
}

/// The columns' widths in cells: the title's, the address's and the marks', in `columns`.
struct Widths {
    title: usize,
    address: usize,
    mark: usize,
}

impl Widths {
    fn of(rows: &[Row], columns: usize) -> Self {
        let mark = rows.iter().map(|row| cells(&mark(row))).max().unwrap_or(0);
        let fixed = ICON + 1 + GAP + if mark > 0 { GAP + mark } else { 0 };
        let room = columns.saturating_sub(fixed);
        let longest = |of: fn(&Row) -> &str| {
            (rows.iter())
                .map(|row| cells(&one_line(of(row))))
                .max()
                .unwrap_or(0)
        };
        let titles = longest(|row| &row.title);
        let addresses = longest(|row| &row.address);
        let least = room * TITLE_SHARE / 100;
        let title = titles.min(room.saturating_sub(addresses).max(least));
        Self {
            title,
            address: room - title,
            mark,
        }
    }
}

/// The most cells a row's note of what its page was refused takes, and that of its other sides,
/// `…` among them (ADR 0313).
const MOST_NOTE: usize = 24;

/// What a row says of its page after its address: whose it is, where it shows, its other sides
/// and what it was refused, each of the two cut to [`MOST_NOTE`].
fn mark(row: &Row) -> String {
    let whose = match row.whose {
        Whose::Person => None,
        Whose::Lent => Some("lent"),
        Whose::Read => Some("read"),
        Whose::Agent => Some("agent"),
    };
    let shown = match row.shown {
        Shown::Here => Some("here"),
        Shown::Elsewhere => Some("shown"),
        Shown::Nowhere => None,
    };
    let also = (!row.also.is_empty()).then(|| {
        let names: Vec<String> = row.also.iter().map(|name| one_line(name)).collect();
        note(&format!("also {}", names.join(", ")))
    });
    let refused =
        (!row.refused.is_empty()).then(|| note(&format!("refused: {}", row.refused.join(", "))));
    [
        whose.map(str::to_owned),
        shown.map(str::to_owned),
        also,
        refused,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" ")
}

/// `text` cut, so that a long note leaves the title and the address their share (the author,
/// 2026-12-14).
fn note(text: &str) -> String {
    padded(text, MOST_NOTE).trim_end().to_owned()
}

/// The letter that stands in for a page's icon: its host's first letter or digit, in capitals,
/// or `·` for an address with none.
pub(in crate::app::browser) fn icon_letter(address: &str) -> char {
    host_of(address)
        .and_then(|host| host.chars().find(char::is_ascii_alphanumeric))
        .map_or('·', |c| c.to_ascii_uppercase())
}

/// `text` in exactly `width` cells: cut with `…` if it is wider, padded with blanks if not.
///
/// One pass, which stops at the first cluster past `width`: a long title costs what its first
/// cells do.
pub(in crate::app::browser) fn padded(text: &str, width: usize) -> String {
    let mut out = String::new();
    let mut used = 0;
    // Where the text would be cut for the `…`, and the cells before it.
    let mut cut = None;
    for cluster in text_clusters(text, 0) {
        if cut.is_none() && used + cluster.cells + 1 > width {
            cut = Some((out.len(), used));
        }
        if used + cluster.cells > width {
            let (at, kept) = cut.unwrap_or((out.len(), used));
            out.truncate(at);
            used = kept;
            if width > 0 {
                out.push('…');
                used += 1;
            }
            break;
        }
        out.push_str(cluster.text);
        used += cluster.cells;
    }
    out.extend(std::iter::repeat_n(' ', width.saturating_sub(used)));
    out
}

/// The cells `text` takes as oso draws it.
pub(in crate::app::browser) fn cells(text: &str) -> usize {
    text_clusters(text, 0).map(|cluster| cluster.cells).sum()
}

/// The text being written.
#[derive(Default)]
struct Out {
    text: String,
    looks: Vec<(Range<usize>, Look)>,
    cursor: usize,
}

impl Out {
    /// Writes `text`, looking as `look` says.
    fn piece(&mut self, text: &str, look: Option<Look>) {
        let start = self.text.len();
        self.text.push_str(text);
        if let Some(look) = look
            && !text.is_empty()
        {
            self.looks.push((start..self.text.len(), look));
        }
    }

    /// Writes `row`'s icon's letter, or blanks for its picture, its title, its address and its
    /// marks, with what `filter` found in the title and the address.
    fn row(&mut self, row: &Row, widths: &Widths, filter: Option<&Filter>) {
        if row.icon.is_some() {
            self.piece(&" ".repeat(ICON + 1), None);
        } else {
            let letter = icon_letter(&row.address);
            self.piece(letter.encode_utf8(&mut [0; 4]), Some(Look::Icon));
            self.piece(&" ".repeat(ICON), None);
        }
        let title = padded(&one_line(&row.title), widths.title);
        self.found_in(&title, row.quiet.then_some(Look::Quiet), filter);
        self.piece(&" ".repeat(GAP), None);
        let address = padded_address(&one_line(&row.address), widths.address);
        self.found_in(&address, Some(Look::Quiet), filter);
        if widths.mark > 0 {
            self.piece(&" ".repeat(GAP), None);
            self.piece(&padded(&mark(row), widths.mark), Some(Look::Quiet));
        }
    }

    /// Writes `text`, looking as `look` says, and what `filter` found in it over that.
    fn found_in(&mut self, text: &str, look: Option<Look>, filter: Option<&Filter>) {
        let start = self.text.len();
        self.piece(text, look);
        let found = filter.into_iter().flat_map(|filter| filter.found(text));
        self.looks
            .extend(found.map(|at| (start + at.start..start + at.end, Look::Found)));
    }

    /// Ends the line that began at `start`: its last blanks go, with the looks on them.
    fn end_line(&mut self, start: usize) {
        let kept = self.text.trim_end().len().max(start);
        self.text.truncate(kept);
        self.looks.retain_mut(|(range, _)| {
            range.end = range.end.min(kept);
            range.start < range.end
        });
    }

    fn into_drawn(self) -> Drawn {
        Drawn {
            text: self.text,
            looks: self.looks,
            cursor: self.cursor,
        }
    }
}
