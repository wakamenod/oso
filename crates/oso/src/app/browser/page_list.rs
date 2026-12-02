//! The list of the open web pages (ADR 0206, "The list of pages"): `browser-list-pages`
//! (`C-c b`, and `T` on a page) shows `*Pages*` in a buffer float at the completion's place, a
//! row a page buffer, with a stand-in for its icon, its title and its address; `RET` goes to the
//! chosen page, `k` closes it, `g` writes the list again, and `q` closes the float.
//!
//! Must not depend on: CEF or the threads; the pages and the editor in, the buffer's text out.
//!
//! - The person's pages first, as `C-x b` orders buffers, the most recently used first, then
//!   the agents' pages, marked `agent`. A page lent to an agent is marked `lent`; a page shown in
//!   the window beneath the float `here`, in another window `shown`.
//! - A page withheld from agents (ADR 0198) shows its title and address too: `*Pages*` is
//!   withheld from agents whether its float shows or not, and the channel's state names only the
//!   float's buffer.
//! - A title and an address are a site's text (T3): no control, bidi or invisible character, as
//!   a prompt's label takes them, and each is cut with `…` to its column by the cells oso draws.
//! - Only the rows shown are written, so a list of 100 pages costs what one of 17 does; the
//!   list is built again after each event only while its float is open.

use std::ops::Range;

use oso_core::buffer::{BufferId, Mode};
use oso_core::display_map::text_clusters;
use oso_core::editor::{Editor, PageListAct};
use oso_core::frame::FloatPlace;
use oso_core::selection::SelectionSet;
use oso_core::syntax::{Highlight, Highlights};

use super::super::App;
use super::names::{host_of, one_line};

/// `*Pages*`'s name.
const NAME: &str = "*Pages*";
/// The float's rows: the pages' rows, a blank line and the keys.
const ROWS: usize = 20;
/// The rows besides the pages'.
const FIXED: usize = 2;
/// The cells of a page's icon, and the gap after it.
const ICON: usize = 2;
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

/// The list while its float is open.
#[derive(Debug)]
pub(super) struct PageList {
    /// `*Pages*`.
    buffer: BufferId,
    /// The chosen row's page buffer, which stays chosen as the rows change.
    chosen: Option<BufferId>,
    /// The first page row shown.
    top: usize,
    /// What was written last, to write nothing when it is the same.
    drawn: Option<Drawn>,
}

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
        out.piece(
            icon_letter(&row.address).encode_utf8(&mut [0; 4]),
            Some(Look::Icon),
        );
        out.piece(&" ".repeat(ICON), None);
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

impl App {
    /// `browser-list-pages`: shows `*Pages*` in its float, the page before the one beneath
    /// chosen, as `C-x b` offers the buffer before.
    pub(super) fn list_pages(&mut self) {
        let rows = self.page_rows();
        if rows.is_empty() {
            return self.editor.message("No web pages are open");
        }
        if let Some(list) = self.browser.page_list.take() {
            self.editor.close_buffer_float();
            let _ = self.editor.remove_internal_buffer(list.buffer);
        }
        let buffer = self.editor.add_internal_buffer(NAME, Mode::PageList);
        if let Some(shown) = self.editor.buffer_mut(buffer) {
            shown.withhold_from_agents();
        }
        let place = FloatPlace::CompletionPlace { rows: ROWS };
        if let Err(why) = self.editor.open_buffer_float(buffer, place) {
            let _ = self.editor.remove_internal_buffer(buffer);
            return self.editor.message(format!("Cannot show {NAME}: {why}"));
        }
        let chosen = (rows.iter())
            .find(|row| row.shown != Shown::Here)
            .or(rows.first())
            .map(|row| row.buffer);
        self.browser.page_list = Some(PageList {
            buffer,
            chosen,
            top: 0,
            drawn: None,
        });
        self.draw_page_list(&rows);
    }

    /// What a key of `*Pages*` asked.
    pub(super) fn page_list_act(&mut self, act: PageListAct) {
        let Some(list) = &self.browser.page_list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return;
        }
        let rows = self.page_rows();
        let at = chosen_index(&rows, list.chosen);
        let chosen = at.and_then(|at| rows.get(at)).map(|row| row.buffer);
        match act {
            PageListAct::Next | PageListAct::Previous => {
                let Some(at) = at else { return };
                let to = match act {
                    PageListAct::Next => (at + 1).min(rows.len() - 1),
                    _ => at.saturating_sub(1),
                };
                if let Some(list) = &mut self.browser.page_list {
                    list.chosen = Some(rows[to].buffer);
                }
                self.draw_page_list(&rows);
            }
            PageListAct::Visit => {
                if let Some(buffer) = chosen {
                    self.close_page_list();
                    self.go_to_page(buffer);
                }
            }
            PageListAct::Close => {
                let (Some(at), Some(buffer)) = (at, chosen) else {
                    return;
                };
                self.editor.kill_buffer(buffer);
                let rows = self.page_rows();
                if rows.is_empty() {
                    self.close_page_list();
                    return self.editor.message("No web pages are open");
                }
                if let Some(list) = &mut self.browser.page_list {
                    list.chosen = rows.get(at.min(rows.len() - 1)).map(|row| row.buffer);
                }
                self.draw_page_list(&rows);
            }
            PageListAct::Refresh => {
                if let Some(list) = &mut self.browser.page_list {
                    list.drawn = None;
                }
                let rows = self.page_rows();
                self.draw_page_list(&rows);
            }
        }
        self.request_redraw();
    }

    /// After each event, while the list is open: its rows written again where a page changed,
    /// or its buffer taken away once its float closed.
    pub(super) fn settle_page_list(&mut self) {
        let Some(list) = &self.browser.page_list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return self.close_page_list();
        }
        let rows = self.page_rows();
        self.draw_page_list(&rows);
    }

    /// Closes the list's float, if it shows, and takes its buffer away.
    fn close_page_list(&mut self) {
        let Some(list) = self.browser.page_list.take() else {
            return;
        };
        if self.editor.buffer_float() == Some(list.buffer) {
            self.editor.close_buffer_float();
        }
        let _ = self.editor.remove_internal_buffer(list.buffer);
    }

    /// Goes to the page buffer `buffer`: nothing if the window beneath shows it, else the
    /// window whose text its view covers, else another that shows it, else it shows in the
    /// selected window.
    fn go_to_page(&mut self, buffer: BufferId) {
        if self.editor.tiled().0.buffer() == buffer {
            return;
        }
        let covering = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.buffer == buffer && !page.gone)
                .and_then(super::pages::Page::window)
        };
        let showing = covering
            .filter(|id| {
                (self.editor.window_by_id(*id)).is_some_and(|window| window.buffer() == buffer)
            })
            .or_else(|| {
                (self.editor.windows())
                    .find(|window| window.buffer() == buffer)
                    .map(oso_core::window::Window::id)
            });
        match showing {
            Some(id) => self.editor.select_window(id),
            None => self.editor.show(buffer),
        }
    }

    /// The rows of the open pages: the person's, the most recently used first, then the
    /// agents'.
    fn page_rows(&self) -> Vec<Row> {
        let engine = self.browser.engine.borrow();
        let beneath = self.editor.tiled().0.id();
        let order = self.editor.buffers_by_recency();
        let mut pages: Vec<&super::pages::Page> = (engine.pages.iter())
            .filter(|page| !page.gone && self.editor.buffer(page.buffer).is_some())
            .collect();
        let rank = |page: &super::pages::Page| {
            order
                .iter()
                .position(|id| *id == page.buffer)
                .unwrap_or(usize::MAX)
        };
        pages.sort_by_key(|page| (page.agent.is_some(), rank(page)));
        (pages.into_iter())
            .map(|page| {
                let (address, title) = page.carried();
                let windows: Vec<_> = (self.editor.windows())
                    .filter(|window| window.buffer() == page.buffer)
                    .map(oso_core::window::Window::id)
                    .collect();
                let shown = if windows.contains(&beneath) {
                    Shown::Here
                } else if windows.is_empty() {
                    Shown::Nowhere
                } else {
                    Shown::Elsewhere
                };
                let whose = match (&page.agent, &page.loan) {
                    (Some(_), _) => Whose::Agent,
                    (None, Some(_)) => Whose::Lent,
                    (None, None) => Whose::Person,
                };
                Row {
                    buffer: page.buffer,
                    title: title.to_owned(),
                    address: address.to_owned(),
                    whose,
                    shown,
                }
            })
            .collect()
    }

    /// Writes `rows` into `*Pages*` at its float's size, unless that is what was written last;
    /// the cursor goes to the chosen row.
    fn draw_page_list(&mut self, rows: &[Row]) {
        let Some(size) = float_size(&self.editor) else {
            return;
        };
        let Some(list) = &mut self.browser.page_list else {
            return;
        };
        let at = chosen_index(rows, list.chosen).unwrap_or(0);
        list.chosen = rows.get(at).map(|row| row.buffer);
        let shown = size.rows.saturating_sub(FIXED).max(1);
        list.top = scrolled(list.top.min(rows.len().saturating_sub(1)), at, shown);
        let drawn = draw(rows, at, list.top, size);
        let buffer = list.buffer;
        if list.drawn.as_ref() != Some(&drawn) {
            write(&mut self.editor, buffer, &drawn);
        }
        place_cursor(&mut self.editor, buffer, drawn.cursor);
        if let Some(list) = &mut self.browser.page_list {
            list.drawn = Some(drawn);
        }
    }
}

/// The index of the row of `chosen`, else the first row's, if there is one.
fn chosen_index(rows: &[Row], chosen: Option<BufferId>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    Some(
        chosen
            .and_then(|buffer| rows.iter().position(|row| row.buffer == buffer))
            .unwrap_or(0),
    )
}

/// The float's text area while it shows.
fn float_size(editor: &Editor) -> Option<Size> {
    let regions = editor.buffer_float_layout()?;
    Some(Size {
        columns: regions.inner.columns,
        rows: regions.inner.rows,
    })
}

/// Puts the cursor at `at` while the float shows `buffer` and is selected.
fn place_cursor(editor: &mut Editor, buffer: BufferId, at: usize) {
    if editor.buffer_float_layout().is_none() || editor.window().buffer() != buffer {
        return;
    }
    if editor.window().selections.primary().cursor == at {
        return;
    }
    editor.current_mut().0.selections = SelectionSet::new(at);
    editor.follow_cursor();
}

/// Writes `drawn` into `buffer`, with its looks.
fn write(editor: &mut Editor, buffer: BufferId, drawn: &Drawn) {
    editor.set_internal_text(buffer, &drawn.text);
    let mut highlights = Highlights::new(drawn.text.len());
    for (range, look) in &drawn.looks {
        highlights.replace(range.clone(), [(range.len(), Some(highlight(*look)))]);
    }
    let _ = editor.set_internal_highlights(buffer, highlights);
}

/// What `look` is drawn as: in the faces of `*Spaces*`.
fn highlight(look: Look) -> Highlight {
    match look {
        Look::Quiet => Highlight::SessionQuiet,
        Look::Icon | Look::Key => Highlight::SessionStrong,
    }
}

#[cfg(test)]
#[path = "page_list_tests.rs"]
mod tests;
