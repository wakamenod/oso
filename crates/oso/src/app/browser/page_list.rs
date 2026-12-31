//! The list of the open web pages (ADR 0206, "The list of pages", as amended by ADR 0253):
//! `browser-list-pages` (`C-c w t`, and `T` and `C-c t` on a page) shows `*Pages*` in a buffer
//! float at the completion's place, the side in front's pages, or with `C-u` every page grouped
//! by side, a row a page buffer, with a stand-in for its icon, its title and its address,
//! without its user and password; `RET` goes to the chosen page, which the side then owns, `k`
//! takes it from the list of the side its row is under, `C-v` and `M-v` turn a screen, `/`
//! narrows the list as a part of a title or an address is typed (in `narrowing`), `g` writes the
//! list again, and `q` closes the float.
//!
//! Must not depend on: CEF or the threads; the pages and the editor in, the buffer's text out.
//!
//! - In the list of every page, a page stands under each side that owns it (ADR 0253, as amended
//!   on 2026-12-28): a row is a page and a side, which is what stays chosen as the rows change.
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
//! - Only the lines shown are written (in `screen`), so a list of 100 pages costs what one of 17
//!   does; the list is built again after each event only while its float is open.

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, PageListAct};
use oso_core::frame::FloatPlace;
use oso_core::syntax::{Highlight, Highlights};
use oso_render::PaneImage;

use super::super::App;
use super::names::{one_line, without_userinfo};

mod narrowing;
pub(super) mod rows;
pub(super) mod screen;

use narrowing::Narrowing;
use rows::{Drawn, Icon, Look, Row, Shown, Whose, draw, screen_of, starts_group};

use crate::sessions::list::NO_SPACE;
use crate::sessions::spaces::AreaSide;

/// `*Pages*`'s name.
const NAME: &str = crate::app::draw::edges::PAGES;
/// The float's rows.
const ROWS: usize = 20;

/// A row's name: its page buffer and the side it is under.
type Key = (BufferId, Option<AreaSide>);

/// The list while its float is open.
#[derive(Debug)]
pub(super) struct PageList {
    /// `*Pages*`.
    buffer: BufferId,
    /// The chosen row, which stays chosen as the rows change, and its place when last drawn.
    chosen: Option<Key>,
    at: usize,
    /// The first page row shown.
    top: usize,
    /// What was written last, to write nothing when it is the same.
    drawn: Option<Drawn>,
    /// The icons of the lines written, from the first.
    icons: Vec<Option<Icon>>,
    /// Every page's, grouped by side (ADR 0253, `C-u`), not the side in front's alone.
    all: bool,
    /// What is typed to narrow it, while its prompt is open.
    narrowing: Option<Narrowing>,
    /// How many of its rows are listed while a word narrows it, as its edge says; else empty.
    count: String,
    /// Whether that word leaves none.
    none: bool,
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
            return self.editor.error(format!("Cannot show {NAME}: {why}"));
        }
        let chosen = (rows.iter())
            .find(|row| row.shown != Shown::Here)
            .or(rows.first())
            .map(Row::key);
        self.browser.page_list = Some(PageList {
            buffer,
            chosen,
            at: 0,
            top: 0,
            drawn: None,
            icons: Vec::new(),
            all,
            narrowing: None,
            count: String::new(),
            none: false,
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
        let rows = self.listed_rows();
        let Some(list) = &self.browser.page_list else {
            return;
        };
        let at = chosen_index(&rows, list);
        match act {
            PageListAct::Next | PageListAct::Previous => {
                let to = at.map(|at| match act {
                    PageListAct::Next => (at + 1).min(rows.len() - 1),
                    _ => at.saturating_sub(1),
                });
                self.choose_page_row(&rows, to);
            }
            PageListAct::NextScreen | PageListAct::PreviousScreen => {
                let forward = act == PageListAct::NextScreen;
                self.turn_page_list(&rows, forward);
            }
            PageListAct::Visit => match at {
                Some(at) => {
                    let buffer = rows[at].buffer;
                    // The prompt that narrows it closes with its float.
                    self.close_page_list();
                    // Another side's page becomes this one's too (ADR 0253, Q16).
                    self.own_page(buffer, self.front_side());
                    self.go_to_page(buffer);
                }
                None => self.editor.prompt_says("No match"),
            },
            PageListAct::Close => {
                if let Some(at) = at {
                    self.close_page_row(&rows[at]);
                    let rows = self.listed_rows();
                    let to = at.min(rows.len().saturating_sub(1));
                    self.choose_page_row(&rows, Some(to));
                    if self.page_rows_all().is_empty() {
                        self.close_page_list();
                        return self.editor.message("No web pages are open");
                    }
                }
            }
            PageListAct::Refresh => {
                if let Some(list) = &mut self.browser.page_list {
                    list.drawn = None;
                }
                self.draw_page_list(&rows);
            }
            PageListAct::Narrow => self.narrow_page_list(),
        }
        self.request_redraw();
    }

    /// Chooses row `to` of `rows`, if there is one, and draws the list.
    fn choose_page_row(&mut self, rows: &[Row], to: Option<usize>) {
        if let (Some(list), Some(row)) =
            (&mut self.browser.page_list, to.and_then(|to| rows.get(to)))
        {
            list.chosen = Some(row.key());
        }
        self.draw_page_list(rows);
    }

    /// `C-v` and `M-v`: the rows after those shown if `forward`, else those before.
    fn turn_page_list(&mut self, rows: &[Row], forward: bool) {
        let (Some((_, height)), Some(list)) =
            (float_size(&self.editor), &mut self.browser.page_list)
        else {
            return;
        };
        let starts = |at: usize| starts_group(rows, at);
        let (top, to) = screen_of(rows, height, &starts).turned(list.top, forward);
        list.top = top;
        self.choose_page_row(rows, Some(to));
    }

    /// `k` on `row`: the list of the side it is under loses the page, and once no side has it, it
    /// closes, as an agent's page and one under no side do (ADR 0253, as amended on 2026-12-28).
    /// Says which sides still have it.
    fn close_page_row(&mut self, row: &Row) {
        let Some(side) = &row.side else {
            self.editor.kill_buffer(row.buffer);
            return;
        };
        self.disown_page(row.buffer, side);
        let left: Vec<String> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| page.buffer == row.buffer && page.agent.is_none() && !page.gone)
                .flat_map(|page| &page.owners)
                .map(|owner| one_line(&self.side_name(owner)))
                .collect()
        };
        if !left.is_empty() {
            let from = one_line(&self.side_name(side));
            let said = format!("Taken off {from}. Still in {}", left.join(", "));
            self.editor.echo_withheld_text(said);
        }
    }

    /// After each event, while the list is open: its rows written again where a page changed or
    /// a word narrows it, or its buffer taken away once its float closed.
    pub(super) fn settle_page_list(&mut self) {
        let Some(list) = &self.browser.page_list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return self.close_page_list();
        }
        let rows = self.listed_rows();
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

    /// How many rows a word that narrows the list leaves, `8 of 36 rows`, for its float's edge;
    /// empty with none typed; and whether it leaves none.
    pub(in crate::app) fn page_list_count(&self) -> (&str, bool) {
        (self.browser.page_list.as_ref()).map_or(("", false), |list| (&list.count, list.none))
    }

    /// Closes the list's float, if it shows, with the prompt that narrows it, and takes its
    /// buffer away.
    fn close_page_list(&mut self) {
        let Some(list) = self.browser.page_list.take() else {
            return;
        };
        self.dispatcher.set_page_narrowing(None);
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

    /// The rows of the list open, before a word narrows it; none with no list.
    fn page_rows_all(&self) -> Vec<Row> {
        (self.browser.page_list.as_ref()).map_or_else(Vec::new, |list| self.page_rows(list.all))
    }

    /// The rows of the open pages the side in front lists, or with `all` of every page, grouped
    /// by side, a page under each side that lists it (ADR 0253, as amended on 2026-12-28): the
    /// person's, the most recently used first, then the agents'.
    fn page_rows(&self, all: bool) -> Vec<Row> {
        let engine = self.browser.engine.borrow();
        let beneath = self.editor.tiled().0.id();
        let order = self.editor.buffers_by_recency();
        let mut sides = self.sides_in_order();
        if !all {
            sides.truncate(1);
        }
        let names: Vec<String> = sides.iter().map(|side| self.side_name(side)).collect();
        let mut listed: Vec<((usize, bool, usize), &super::pages::Page)> = Vec::new();
        // The calendar's page is in no list (ADR 0253).
        for page in (engine.pages.iter())
            .filter(|page| !page.gone && !page.calendar)
            .filter(|page| self.editor.buffer(page.buffer).is_some())
        {
            let rank = (order.iter())
                .position(|id| *id == page.buffer)
                .unwrap_or(usize::MAX);
            let agent = page.agent.is_some();
            let before = listed.len();
            let groups = self.sides_listing(page, &sides);
            listed.extend(groups.map(|group| ((group, agent, rank), page)));
            if all && listed.len() == before {
                listed.push(((sides.len(), agent, rank), page));
            }
        }
        listed.sort_by_key(|(place, _)| *place);
        (listed.into_iter())
            .map(|((group, ..), page)| {
                let (address, title) = page.carried();
                let side = sides.get(group);
                let also = (page.owners.iter())
                    .filter(|owner| all && side != Some(*owner))
                    .map(|owner| self.side_name(owner))
                    .collect();
                Row {
                    buffer: page.buffer,
                    title: title.to_owned(),
                    address: without_userinfo(address),
                    whose: self.whose_page(page),
                    shown: self.page_shown(page.buffer, beneath),
                    icon: self.row_icon(page).map(Icon),
                    side: side.cloned(),
                    group: all.then(|| {
                        let name = names.get(group).map_or("other", String::as_str);
                        (group, name.to_owned())
                    }),
                    also,
                    refused: page.id.map(|id| self.refused_words(id)).unwrap_or_default(),
                    quiet: page.id.is_none(),
                }
            })
            .collect()
    }

    /// Whose `page` is, as its row marks it.
    fn whose_page(&self, page: &super::pages::Page) -> Whose {
        match (&page.agent, &page.loan) {
            (Some(_), _) => Whose::Agent,
            (None, Some(_)) => Whose::Lent,
            (None, None) if self.read_unlent(page) => Whose::Read,
            (None, None) => Whose::Person,
        }
    }

    /// Where page `buffer` shows, `beneath` being the window the float is over.
    fn page_shown(&self, buffer: BufferId, beneath: oso_core::window::WindowId) -> Shown {
        let mut shown = Shown::Nowhere;
        for window in self.editor.windows() {
            if window.buffer() == buffer {
                if window.id() == beneath {
                    return Shown::Here;
                }
                shown = Shown::Elsewhere;
            }
        }
        shown
    }

    /// The sides a list groups pages by, the side in front first, then each open space, spaces
    /// off and no space.
    pub(super) fn sides_in_order(&self) -> Vec<AreaSide> {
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

    /// The name the person sees of `side`: a space's, or `no space` for the windows of spaces
    /// off, whose sessions are in no space (ADR 0194), or `no space in front` for a page opened
    /// with spaces on and none to be in.
    pub(super) fn side_name(&self, side: &AreaSide) -> String {
        match side {
            AreaSide::Plain => NO_SPACE.to_owned(),
            AreaSide::NoSpace => "no space in front".to_owned(),
            AreaSide::Space(id) => (self.watch.spaces().find(id))
                .map_or_else(|| "a closed space".to_owned(), |at| self.space_label(at)),
        }
    }

    /// Writes `rows` into `*Pages*` at its float's size, unless that is what was written last;
    /// the cursor goes to the chosen row.
    fn draw_page_list(&mut self, rows: &[Row]) {
        let Some((columns, height)) = float_size(&self.editor) else {
            return;
        };
        let Some(list) = &mut self.browser.page_list else {
            return;
        };
        let at = chosen_index(rows, list);
        if let Some(at) = at {
            (list.chosen, list.at) = (Some(rows[at].key()), at);
        }
        let at = at.unwrap_or(0);
        let starts = |at: usize| starts_group(rows, at);
        let screen = screen_of(rows, height, &starts);
        list.top = screen.settled(list.top, at);
        let lines = screen.lines(list.top);
        list.icons.clear();
        (list.icons).extend((lines.iter()).map(|line| rows[line.row()?].icon.clone()));
        let filter = list.narrowing.as_ref().and_then(Narrowing::filter);
        let drawn = draw(rows, at, (&lines, columns), filter);
        let buffer = list.buffer;
        if list.drawn.as_ref() != Some(&drawn) {
            write(&mut self.editor, buffer, &drawn);
        }
        self.editor.set_buffer_float_cursor(buffer, drawn.cursor);
        if let Some(list) = &mut self.browser.page_list {
            list.drawn = Some(drawn);
        }
    }
}

/// The index of the row `list` has chosen, or once it is gone, of the page's first row under
/// another side, else of the row in its place, or while a word narrows the list, of the first.
fn chosen_index(rows: &[Row], list: &PageList) -> Option<usize> {
    let last = rows.len().checked_sub(1)?;
    let of = |same: &dyn Fn(&Row, &Key) -> bool| {
        let chosen = list.chosen.as_ref()?;
        rows.iter().position(|row| same(row, chosen))
    };
    of(&|row, (buffer, side)| row.buffer == *buffer && row.side == *side)
        .or_else(|| of(&|row, (buffer, _)| row.buffer == *buffer))
        .or_else(|| {
            let narrowed = list.narrowing.as_ref().and_then(Narrowing::filter);
            Some(if narrowed.is_some() {
                0
            } else {
                list.at.min(last)
            })
        })
}

/// The columns and the rows of the list float's text, while it is on the screen, also below the
/// prompt that narrows it.
pub(super) fn float_size(editor: &Editor) -> Option<(usize, usize)> {
    let (_, _, regions) = editor.buffer_float_shown()?;
    Some((regions.inner.columns, regions.inner.rows))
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
        Look::Icon | Look::Group => Highlight::SessionStrong,
        Look::Found => Highlight::Match,
    }
}

#[cfg(test)]
#[path = "page_list_tests.rs"]
mod tests;
