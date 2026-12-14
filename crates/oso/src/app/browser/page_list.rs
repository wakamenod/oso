//! The list of the open web pages (ADR 0206, "The list of pages", as amended by ADR 0253):
//! `browser-list-pages` (`C-c w t`, and `T` and `C-c t` on a page) shows `*Pages*` in a buffer
//! float at the completion's place, the side in front's pages, or with `C-u` every page grouped
//! by side, a row a page buffer, with a stand-in for its icon, its title and its address,
//! without its user and password; `RET` goes to the chosen page, which the side then owns, `k`
//! takes it from the side's list or in every page's closes it, `g` writes the list again, and
//! `q` closes the float.
//!
//! Must not depend on: CEF or the threads; the pages and the editor in, the buffer's text out.
//!
//! - The person's pages first, as `C-x b` orders buffers, the most recently used first, then
//!   the agents' pages, marked `agent`. A page lent to an agent is marked `lent`; a page shown in
//!   the window beneath the float `here`, in another window `shown`.
//! - A page refused something since its last load says what after its marks, `refused:
//!   notifications, location` (ADR 0313).
//! - A page withheld from agents (ADR 0198) shows its title and address too: `*Pages*` is
//!   withheld from agents whether its float shows or not, and the channel's state names only the
//!   float's buffer.
//! - A title and an address are a site's text (T3): no control, bidi or invisible character, as
//!   a prompt's label takes them, and each is cut with `…` to its column by the cells oso draws.
//! - Only the rows shown are written, so a list of 100 pages costs what one of 17 does; the
//!   list is built again after each event only while its float is open.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, PageListAct};
use oso_core::frame::FloatPlace;
use oso_core::selection::SelectionSet;
use oso_core::syntax::{Highlight, Highlights};
use oso_render::PaneImage;

use super::super::App;
use super::names::without_userinfo;

pub(super) mod rows;

use rows::{Drawn, Icon, Look, Row, Shown, Size, Whose, draw, lines_of, rows_shown, scrolled};

use crate::sessions::spaces::AreaSide;

/// `*Pages*`'s name.
const NAME: &str = "*Pages*";
/// The float's rows: the pages' rows, a blank line and the keys.
const ROWS: usize = 20;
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
    /// The icons of the lines written, from the first.
    icons: Vec<Option<Icon>>,
    /// Every page's, grouped by side (ADR 0253, `C-u`), not the side in front's alone.
    all: bool,
}

impl App {
    /// `browser-list-pages`: shows `*Pages*` in its float, the side in front's pages or with
    /// `all` every page (ADR 0253), the page before the one beneath chosen, as `C-x b` offers
    /// the buffer before.
    pub(super) fn list_pages(&mut self, all: bool) {
        let rows = self.page_rows(all);
        if rows.is_empty() {
            return self.editor.message(if all {
                "No web pages are open"
            } else {
                "No web pages here: C-u C-c w t lists every one"
            });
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
            icons: Vec::new(),
            all,
        });
        self.draw_page_list(&rows);
    }

    /// What a key of `*Pages*` asked.
    pub(super) fn page_list_act(&mut self, act: PageListAct) {
        if self.bookmark_list_act(act) || self.download_list_act(act) {
            return;
        }
        let Some(list) = &self.browser.page_list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return;
        }
        let all = list.all;
        let rows = self.page_rows(all);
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
                    // Another side's page becomes this one's too (ADR 0253, Q16).
                    self.own_page(buffer, self.front_side());
                    self.go_to_page(buffer);
                }
            }
            PageListAct::Close => {
                let (Some(at), Some(buffer)) = (at, chosen) else {
                    return;
                };
                // The side's list loses it; the list of every page closes it (ADR 0253).
                if all {
                    self.editor.kill_buffer(buffer);
                } else {
                    self.disown_page(buffer, &self.front_side());
                }
                let rows = self.page_rows(all);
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
                let rows = self.page_rows(all);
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
        let rows = self.page_rows(list.all);
        self.draw_page_list(&rows);
    }

    /// The icons of the list's lines, from its first, into `icons`, while its float shows; else
    /// none.
    pub(in crate::app) fn page_list_icons(&self, icons: &mut Vec<Option<PaneImage>>) {
        icons.clear();
        if self.bookmark_list_icons(icons) {
            return;
        }
        if let Some(list) = &self.browser.page_list
            && self.editor.buffer_float() == Some(list.buffer)
        {
            icons.extend(
                list.icons
                    .iter()
                    .map(|icon| icon.as_ref().map(|icon| icon.0.clone())),
            );
        }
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
    /// browser area (ADR 0253, Q9), selected, or in the selected window if it cannot.
    pub(super) fn go_to_page(&mut self, buffer: BufferId) {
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
        if let Some(id) = showing {
            return self.editor.select_window(id);
        }
        let mut echo = super::Echo::Shown;
        match self.place_in_area(buffer, &mut echo) {
            Some((window, _)) => self.editor.select_window(window),
            None => self.editor.show(buffer),
        }
    }

    /// The person's open pages the side in front lists, the most recently used first, as
    /// `*Pages*` has them, but those withheld from agents (ADR 0198): their buffer, address and
    /// title, for the address prompt (ADR 0313).
    pub(super) fn open_pages_by_recency(&self) -> Vec<(BufferId, String, String)> {
        let withheld = |buffer: BufferId| {
            (self.browser.engine.borrow().pages.iter())
                .any(|page| page.buffer == buffer && page.withheld)
        };
        (self.page_rows(false).into_iter())
            .filter(|row| !matches!(row.whose, Whose::Agent) && !withheld(row.buffer))
            .map(|row| (row.buffer, row.address, row.title))
            .collect()
    }

    /// The rows of the open pages the side in front lists, or with `all` of every page, grouped
    /// by side (ADR 0253): the person's, the most recently used first, then the agents'.
    fn page_rows(&self, all: bool) -> Vec<Row> {
        let engine = self.browser.engine.borrow();
        let beneath = self.editor.tiled().0.id();
        let order = self.editor.buffers_by_recency();
        let sides = self.sides_in_order();
        let front = &sides[0];
        let mut pages: Vec<(usize, &super::pages::Page)> = (engine.pages.iter())
            .filter(|page| !page.gone && self.editor.buffer(page.buffer).is_some())
            // The calendar's page is in no list (ADR 0253).
            .filter(|page| !page.calendar)
            .filter_map(|page| {
                let group = (sides.iter()).position(|side| self.side_lists(page, side));
                match (all, group) {
                    (false, Some(0)) => Some((0, page)),
                    (false, _) => None,
                    (true, group) => Some((group.unwrap_or(sides.len()), page)),
                }
            })
            .collect();
        let rank = |page: &super::pages::Page| {
            order
                .iter()
                .position(|id| *id == page.buffer)
                .unwrap_or(usize::MAX)
        };
        pages.sort_by_key(|(group, page)| (*group, page.agent.is_some(), rank(page)));
        (pages.into_iter())
            .map(|(group, page)| {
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
                    (None, None) if self.read_unlent(page) => Whose::Read,
                    (None, None) => Whose::Person,
                };
                let also = (page.owners.iter())
                    .filter(|owner| all && sides.get(group) != Some(*owner))
                    .filter(|owner| *owner != front || group != 0)
                    .map(|owner| self.side_name(owner))
                    .collect();
                Row {
                    buffer: page.buffer,
                    title: title.to_owned(),
                    address: without_userinfo(address),
                    whose,
                    shown,
                    icon: self.row_icon(page).map(Icon),
                    group: all.then(|| {
                        sides
                            .get(group)
                            .map_or_else(|| "other".to_owned(), |side| self.side_name(side))
                    }),
                    also,
                    refused: page.id.map(|id| self.refused_words(id)).unwrap_or_default(),
                    quiet: page.id.is_none(),
                }
            })
            .collect()
    }

    /// The sides a list groups pages by, the side in front first, then each open space, spaces
    /// off and no space.
    fn sides_in_order(&self) -> Vec<AreaSide> {
        let spaces = self.watch.spaces();
        let front = spaces.area_side();
        let mut sides = vec![front.clone()];
        let open = (spaces.iter())
            .filter(|space| space.is_open())
            .map(|space| AreaSide::Space(space.id().clone()));
        sides.extend(open.chain([AreaSide::Plain, AreaSide::NoSpace]));
        let mut seen = Vec::new();
        sides.retain(|side| {
            let first = !seen.contains(side);
            seen.push(side.clone());
            first
        });
        sides
    }

    /// The name the person sees of `side`: a space's, or `spaces off` or `no space`.
    fn side_name(&self, side: &AreaSide) -> String {
        match side {
            AreaSide::Plain => "spaces off".to_owned(),
            AreaSide::NoSpace => "no space".to_owned(),
            AreaSide::Space(id) => (self.watch.spaces().find(id))
                .map_or_else(|| "a closed space".to_owned(), |at| self.space_label(at)),
        }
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
        let shown = rows_shown(rows, size);
        list.top = scrolled(list.top.min(rows.len().saturating_sub(1)), at, shown);
        let drawn = draw(rows, at, list.top, size);
        list.icons.clear();
        let lines = lines_of(rows, list.top, shown);
        list.icons.extend(
            lines
                .into_iter()
                .map(|row| row.and_then(|at| rows[at].icon.clone())),
        );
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
