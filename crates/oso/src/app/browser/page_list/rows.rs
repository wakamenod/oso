//! The list of the open pages as text (ADR 0206, "The list of pages"): a row a page, with its
//! icon's letter, or blank cells for its picture, its title, its address and its marks, then
//! the keys, written out for `*Pages*` at its float's size.
//!
//! Must not depend on: the editor, the pages or CEF; rows in, text and its looks out.
//!
//! - A title and an address are a site's text (T3): no control, bidi or invisible character,
//!   as a prompt's label takes them, and each is cut with `…` to its column by the cells oso
//!   draws.
//! - Only the rows that fit are written, so a list of 100 pages costs what one of 17 does.

use std::ops::Range;

use oso_core::buffer::BufferId;
use oso_core::display_map::text_clusters;
use oso_render::PaneImage;

use super::super::names::{host_of, one_line};

/// The rows besides the pages'.
pub(super) const FIXED: usize = 2;
/// The cells of a page's icon, its letter or its picture.
const ICON: usize = crate::app::draw::LIST_ICON_CELLS;
/// The cells between two columns.
const GAP: usize = 2;
/// The share of the room a title takes at least, in percent, when the addresses would take it.
const TITLE_SHARE: usize = 45;
/// The keys the last line names.
const KEYS: &[(&str, &str)] = &[
    ("RET", "Go"),
    ("k", "Close"),
    ("g", "Refresh"),
    ("q", "Quit"),
];

/// The float's text area, in cells.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Size {
    pub(super) columns: usize,
    pub(super) rows: usize,
}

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
}

/// A page's icon: a site's pixels, told apart by the picture's id and version, never shown
/// in a debug print.
#[derive(Clone)]
pub(super) struct Icon(pub(super) PaneImage);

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
    /// An address, a mark, and the keys' words.
    Quiet,
    /// A page's icon's stand-in.
    Icon,
    /// A key.
    Key,
}

/// The list written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Drawn {
    pub(super) text: String,
    /// Each look and the bytes of `text` it covers, in order.
    pub(super) looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes: the start of the chosen row's line.
    pub(super) cursor: usize,
}

/// `rows`, from `top`, with `chosen` marked, in a float of `size`.
pub(super) fn draw(rows: &[Row], chosen: usize, top: usize, size: Size) -> Drawn {
    let mut out = Out::default();
    let shown = size.rows.saturating_sub(FIXED).max(1);
    let widths = Widths::of(rows, size.columns);
    for (at, row) in rows.iter().enumerate().skip(top).take(shown) {
        if at > top {
            out.text.push('\n');
        }
        let start = out.text.len();
        if at == chosen {
            out.cursor = start;
        }
        if row.icon.is_some() {
            out.piece(&" ".repeat(ICON + 1), None);
        } else {
            out.piece(
                icon_letter(&row.address).encode_utf8(&mut [0; 4]),
                Some(Look::Icon),
            );
            out.piece(&" ".repeat(ICON), None);
        }
        out.piece(&padded(&one_line(&row.title), widths.title), None);
        out.piece(&" ".repeat(GAP), None);
        out.piece(
            &padded(&one_line(&row.address), widths.address),
            Some(Look::Quiet),
        );
        if widths.mark > 0 {
            out.piece(&" ".repeat(GAP), None);
            out.piece(&padded(&mark(row), widths.mark), Some(Look::Quiet));
        }
        let kept = out.text.trim_end().len().max(start);
        out.text.truncate(kept);
        out.looks.retain(|(range, _)| range.start < kept);
        if let Some((range, _)) = out.looks.last_mut() {
            range.end = range.end.min(kept);
        }
    }
    out.text.push_str("\n\n");
    for (at, (key, does)) in KEYS.iter().enumerate() {
        if at > 0 {
            out.piece("  ", None);
        }
        out.piece(key, Some(Look::Key));
        out.piece(" ", None);
        out.piece(does, Some(Look::Quiet));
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

/// What a row says of its page after its address: whose it is, and where it shows.
fn mark(row: &Row) -> String {
    let whose = match row.whose {
        Whose::Person => None,
        Whose::Lent => Some("lent"),
        Whose::Agent => Some("agent"),
    };
    let shown = match row.shown {
        Shown::Here => Some("here"),
        Shown::Elsewhere => Some("shown"),
        Shown::Nowhere => None,
    };
    [whose, shown]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The letter that stands in for a page's icon: its host's first letter or digit, in capitals,
/// or `·` for an address with none.
fn icon_letter(address: &str) -> char {
    host_of(address)
        .and_then(|host| host.chars().find(char::is_ascii_alphanumeric))
        .map_or('·', |c| c.to_ascii_uppercase())
}

/// `text` in exactly `width` cells: cut with `…` if it is wider, padded with blanks if not.
///
/// One pass, which stops at the first cluster past `width`: a long title costs what its first
/// cells do.
fn padded(text: &str, width: usize) -> String {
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
fn cells(text: &str) -> usize {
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

    fn into_drawn(self) -> Drawn {
        Drawn {
            text: self.text,
            looks: self.looks,
            cursor: self.cursor,
        }
    }
}

/// The first row to show so that `chosen` is in view among `shown` rows, keeping `top` if it
/// is.
pub(super) fn scrolled(top: usize, chosen: usize, shown: usize) -> usize {
    if chosen < top {
        chosen
    } else if chosen >= top + shown {
        chosen + 1 - shown
    } else {
        top
    }
}
