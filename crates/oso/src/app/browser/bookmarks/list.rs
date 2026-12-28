//! `*Bookmarks*` (ADR 0253, "Bookmarks"): `browser-list-bookmarks` (`C-c w b`) shows the
//! bookmarks in a buffer float at the completion's place, as `*Pages*`, a row a bookmark, with a
//! stand-in for its icon, its title and its address, the newest first. It shares `*Pages*`'s
//! mode and keys: `RET` opens the chosen bookmark in the side in front's area, or goes to a page
//! of that side that shows its address already; `k` asks, then deletes it; `g` writes the list
//! again, `n` and `p` choose, `C-v` and `M-v` turn a screen, and `q` closes the float, whose edge
//! names the keys (`draw::edges`).
//!
//! Must not depend on: CEF or the threads; the bookmarks and the editor in, the buffer's text
//! out.
//!
//! - A title and an address are kept as a site's text (T3), and each row goes through
//!   `one_line`, as `*Pages*`'s, cut with `…` to its column by the cells oso draws.
//! - `*Bookmarks*` is withheld from agents, and so are the question `k` asks and what the echo
//!   area says of a bookmark, as they name its title.
//! - Only the lines shown are written (`page_list::screen`), so a list of 2,000 bookmarks costs what one of 17 does
//!   to write; the list is built again after each event only while its float is open.

use std::ops::Range;

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{Editor, PageListAct};
use oso_core::frame::FloatPlace;
use oso_core::minibuffer::{PromptId, VERBS};
use oso_core::syntax::{Highlight, Highlights};
use oso_render::PaneImage;

use super::super::super::App;
use super::super::names::one_line;
use super::super::page_list::float_size;
use super::super::page_list::rows::{Icon, cells, icon_letter, padded};
use super::super::page_list::screen::{Line, Screen};
use super::super::pages::Page;
use super::super::sites::{padded_address, shorter_addresses};
use super::{Bookmark, NOT_KEPT};
use crate::commands::browser::bookmarks::DELETE_YES;

/// `*Bookmarks*`'s name.
const NAME: &str = crate::app::draw::edges::BOOKMARKS;
/// The float's rows.
const ROWS: usize = 20;
/// The cells of a row's icon.
const ICON: usize = crate::app::draw::LIST_ICON_CELLS;
/// The cells between two columns.
const GAP: usize = 2;
/// The share of the room a title takes at least, in percent, when the addresses would take it.
const TITLE_SHARE: usize = 45;

/// The list while its float is open.
#[derive(Debug)]
pub(super) struct BookmarkList {
    /// `*Bookmarks*`.
    buffer: BufferId,
    /// The chosen row's address, which stays chosen as the rows change.
    chosen: Option<String>,
    /// The first row shown.
    top: usize,
    /// What was written last, to write nothing when it is the same.
    drawn: Option<Drawn>,
    /// The bookmarks' changes, the icons' stamp and the float's size it was last written at.
    written_at: Option<(u64, u64, (usize, usize))>,
    /// The icons of the lines written, from the first (ADR 0253, "Icons").
    icons: Vec<Option<Icon>>,
}

/// The bookmark `k` asked to delete.
#[derive(Debug)]
pub(super) struct Asked {
    prompt: PromptId,
    address: String,
    title: String,
}

/// How a piece of the text looks: in the faces of `*Pages*`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Look {
    /// An address, and how many rows are hidden.
    Quiet,
    /// A row's icon's stand-in, and a key.
    Strong,
}

/// The list written out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Drawn {
    text: String,
    /// Each look and the bytes of `text` it covers, in order.
    looks: Vec<(Range<usize>, Look)>,
    /// Where the cursor goes: the start of the chosen row's line.
    cursor: usize,
}

impl App {
    /// `browser-list-bookmarks`: shows `*Bookmarks*` in its float, the newest first chosen.
    pub(in crate::app::browser) fn list_bookmarks(&mut self) {
        if !self.browser.bookmarks.ready() {
            return self.editor.message("The bookmarks are still being read");
        }
        let rows = self.browser.bookmarks.bookmarks();
        if rows.is_empty() {
            return self
                .editor
                .message("No bookmarks: D on a web page adds one");
        }
        self.close_bookmark_list();
        let buffer = self.editor.add_internal_buffer(NAME, Mode::PageList);
        if let Some(shown) = self.editor.buffer_mut(buffer) {
            shown.withhold_from_agents();
        }
        let place = FloatPlace::CompletionPlace { rows: ROWS };
        if let Err(why) = self.editor.open_buffer_float(buffer, place) {
            let _ = self.editor.remove_internal_buffer(buffer);
            return self.editor.error(format!("Cannot show {NAME}: {why}"));
        }
        self.browser.bookmarks.list = Some(BookmarkList {
            buffer,
            chosen: rows.first().map(|row| row.address.clone()),
            top: 0,
            drawn: None,
            written_at: None,
            icons: Vec::new(),
        });
        self.draw_bookmark_list(&rows);
    }

    /// What a key of the list of pages asked, if `*Bookmarks*` is the float in front: whether
    /// it was the bookmarks', and so done.
    pub(in crate::app::browser) fn bookmark_list_act(&mut self, act: PageListAct) -> bool {
        let Some(list) = &self.browser.bookmarks.list else {
            return false;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return false;
        }
        let rows = self.browser.bookmarks.bookmarks();
        let at = chosen_index(&rows, list.chosen.as_deref());
        let chosen = at.and_then(|at| rows.get(at)).cloned();
        match act {
            PageListAct::Next | PageListAct::Previous => {
                if let Some(at) = at {
                    let to = match act {
                        PageListAct::Next => (at + 1).min(rows.len() - 1),
                        _ => at.saturating_sub(1),
                    };
                    self.choose_bookmark(rows[to].address.clone());
                    self.draw_bookmark_list(&rows);
                }
            }
            PageListAct::Visit => {
                if let Some(chosen) = chosen {
                    self.close_bookmark_list();
                    self.visit_bookmark(chosen.address);
                }
            }
            PageListAct::Close => {
                if let Some(chosen) = chosen {
                    self.ask_to_delete(chosen);
                }
            }
            PageListAct::Refresh => {
                if let Some(list) = &mut self.browser.bookmarks.list {
                    list.drawn = None;
                }
                self.draw_bookmark_list(&rows);
            }
            PageListAct::NextScreen | PageListAct::PreviousScreen => {
                let forward = act == PageListAct::NextScreen;
                self.turn_bookmark_list(&rows, forward);
            }
            PageListAct::Narrow => self
                .editor
                .message("Only the list of web pages is narrowed"),
        }
        self.request_redraw();
        true
    }

    /// `C-v` and `M-v`: the rows after those shown if `forward`, else those before.
    fn turn_bookmark_list(&mut self, rows: &[Bookmark], forward: bool) {
        let (Some((_, height)), Some(list)) =
            (float_size(&self.editor), &mut self.browser.bookmarks.list)
        else {
            return;
        };
        let (top, to) = Screen::new(rows.len(), height).turned(list.top, forward);
        list.top = top;
        list.chosen = rows.get(to).map(|row| row.address.clone());
        self.draw_bookmark_list(rows);
    }

    /// `y` to the question `k` asked: the bookmark goes, if it is still there.
    pub(in crate::app::browser) fn bookmark_delete_confirmed(&mut self) {
        let Some(asked) = self.browser.bookmarks.asked.take() else {
            return self
                .editor
                .message("Nothing was asked: k in the list of bookmarks asks");
        };
        let rows = self.browser.bookmarks.bookmarks();
        let Some(at) = rows.iter().position(|row| row.address == asked.address) else {
            return self.editor.message("That bookmark is gone already");
        };
        let kept = self.browser.bookmarks.delete(&asked.address);
        let said = format!("Deleted bookmark {}", one_line(&asked.title));
        self.editor
            .echo_withheld_text(if kept { said } else { said + NOT_KEPT });
        let rows = self.browser.bookmarks.bookmarks();
        if rows.is_empty() {
            self.close_bookmark_list();
        } else if let Some(row) = rows.get(at.min(rows.len() - 1)) {
            self.choose_bookmark(row.address.clone());
            self.draw_bookmark_list(&rows);
        }
        self.request_redraw();
    }

    /// After each event: a question no longer open is dropped, so that no later `y` deletes;
    /// while the list is open, its rows are written again, or its buffer taken away once its
    /// float closed.
    pub(in crate::app::browser) fn settle_bookmark_list(&mut self) {
        let open = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        if (self.browser.bookmarks.asked.as_ref()).is_some_and(|asked| Some(asked.prompt) != open) {
            self.browser.bookmarks.asked = None;
        }
        let Some(list) = &self.browser.bookmarks.list else {
            return;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return self.close_bookmark_list();
        }
        // Up to 2,000 rows are measured for their columns: only after a change.
        let stamp = self.browser.saved.icons.stamp();
        let now =
            float_size(&self.editor).map(|size| (self.browser.bookmarks.changes, stamp, size));
        if now.is_some() && list.written_at == now {
            // The cursor stays on the chosen row, as in `*Pages*`.
            let (buffer, at) = (list.buffer, list.drawn.as_ref().map(|drawn| drawn.cursor));
            if let Some(at) = at {
                self.editor.set_buffer_float_cursor(buffer, at);
            }
            return;
        }
        let rows = self.browser.bookmarks.bookmarks();
        self.draw_bookmark_list(&rows);
    }

    /// Asks whether to delete `chosen`, `y` running [`DELETE_YES`]; the question names its
    /// title, so is withheld from agents.
    fn ask_to_delete(&mut self, chosen: Bookmark) {
        let question = delete_question(&self.editor, &chosen);
        let title = if chosen.title.is_empty() {
            chosen.address.clone()
        } else {
            chosen.title
        };
        match self.editor.ask(question, DELETE_YES) {
            Ok(prompt) => {
                self.editor.withhold_prompt_label_from_agents(prompt);
                self.browser.bookmarks.asked = Some(Asked {
                    prompt,
                    address: chosen.address,
                    title,
                });
            }
            Err(why) => self.editor.error(why.to_string()),
        }
    }

    /// Goes to a page of the side in front that shows `address`, the person's, else opens it in
    /// a new page in the side's area, as `browser-open` does.
    fn visit_bookmark(&mut self, address: String) {
        let side = self.front_side();
        let open = {
            let engine = self.browser.engine.borrow();
            showing(&engine.pages, &address, |page| {
                self.editor.buffer(page.buffer).is_some() && self.side_lists(page, &side)
            })
        };
        match open {
            Some(buffer) => self.go_to_page(buffer),
            None => self.open_page(address),
        }
    }

    /// Makes `address` the chosen row.
    fn choose_bookmark(&mut self, address: String) {
        if let Some(list) = &mut self.browser.bookmarks.list {
            list.chosen = Some(address);
        }
    }

    /// The icons of `*Bookmarks*`' lines, from its first, into `icons`, if it is the float:
    /// whether it is.
    pub(in crate::app::browser) fn bookmark_list_icons(
        &self,
        icons: &mut Vec<Option<PaneImage>>,
    ) -> bool {
        let Some(list) = &self.browser.bookmarks.list else {
            return false;
        };
        if self.editor.buffer_float() != Some(list.buffer) {
            return false;
        }
        icons.extend(
            list.icons
                .iter()
                .map(|icon| icon.as_ref().map(|icon| icon.0.clone())),
        );
        true
    }

    /// Closes the list's float, if it shows, and takes its buffer away.
    fn close_bookmark_list(&mut self) {
        let Some(list) = self.browser.bookmarks.list.take() else {
            return;
        };
        if self.editor.buffer_float() == Some(list.buffer) {
            self.editor.close_buffer_float();
        }
        let _ = self.editor.remove_internal_buffer(list.buffer);
    }

    /// Writes `rows` into `*Bookmarks*` at its float's size, unless that is what was written
    /// last; the cursor goes to the chosen row.
    fn draw_bookmark_list(&mut self, rows: &[Bookmark]) {
        let Some((columns, height)) = float_size(&self.editor) else {
            return;
        };
        let Some(list) = &mut self.browser.bookmarks.list else {
            return;
        };
        let at = chosen_index(rows, list.chosen.as_deref()).unwrap_or(0);
        list.chosen = rows.get(at).map(|row| row.address.clone());
        let screen = Screen::new(rows.len(), height);
        list.top = screen.settled(list.top, at);
        let lines = screen.lines(list.top);
        let icons: Vec<Option<Icon>> = (lines.iter())
            .map(|line| self.address_icon(&rows[line.row()?].address).map(Icon))
            .collect();
        let drawn = draw(rows, at, (&lines, columns), &icons);
        let stamp = self.browser.saved.icons.stamp();
        let Some(list) = &mut self.browser.bookmarks.list else {
            return;
        };
        let buffer = list.buffer;
        list.icons = icons;
        list.written_at = Some((self.browser.bookmarks.changes, stamp, (columns, height)));
        if list.drawn.as_ref() != Some(&drawn) {
            write(&mut self.editor, buffer, &drawn);
        }
        self.editor.set_buffer_float_cursor(buffer, drawn.cursor);
        if let Some(list) = &mut self.browser.bookmarks.list {
            list.drawn = Some(drawn);
        }
    }
}

/// The person's page among `pages` that shows `address`, a bookmark's, but for its fragment,
/// and that `listed` says the side in front lists, if there is one.
fn showing(pages: &[Page], address: &str, listed: impl Fn(&Page) -> bool) -> Option<BufferId> {
    (pages.iter())
        .filter(|page| !page.gone && page.agent.is_none())
        .find(|page| without_fragment(page.carried().0) == address && listed(page))
        .map(|page| page.buffer)
}

/// `address` without its fragment, as a bookmark keeps it.
fn without_fragment(address: &str) -> &str {
    address.split_once('#').map_or(address, |(kept, _)| kept)
}

/// The index of the row of `chosen`, else the first row's, if there is one.
fn chosen_index(rows: &[Bookmark], chosen: Option<&str>) -> Option<usize> {
    if rows.is_empty() {
        return None;
    }
    Some(
        chosen
            .and_then(|address| rows.iter().position(|row| row.address == address))
            .unwrap_or(0),
    )
}

/// `lines` of `rows`, with `chosen` marked, in `columns`; a row whose line has a picture in `icons` leaves its icon's cells blank for it.
fn draw(
    rows: &[Bookmark],
    chosen: usize,
    (lines, columns): (&[Line], usize),
    icons: &[Option<Icon>],
) -> Drawn {
    let mut out = Drawn::default();
    let (title_width, address_width) = widths(rows, columns);
    for (line, shown) in lines.iter().enumerate() {
        if line > 0 {
            out.text.push('\n');
        }
        let Some(at) = shown.row() else {
            let more = shown.more().unwrap_or_default();
            piece(
                &mut out,
                padded(&more, columns).trim_end(),
                Some(Look::Quiet),
            );
            continue;
        };
        let row = &rows[at];
        let start = out.text.len();
        if at == chosen {
            out.cursor = start;
        }
        if icons.get(line).is_some_and(Option::is_some) {
            piece(&mut out, &" ".repeat(ICON + 1), None);
        } else {
            piece(
                &mut out,
                icon_letter(&row.address).encode_utf8(&mut [0; 4]),
                Some(Look::Strong),
            );
            piece(&mut out, &" ".repeat(ICON), None);
        }
        piece(&mut out, &padded(&one_line(&row.title), title_width), None);
        piece(&mut out, &" ".repeat(GAP), None);
        piece(
            &mut out,
            &padded_address(&one_line(&row.address), address_width),
            Some(Look::Quiet),
        );
        let kept = out.text.trim_end().len().max(start);
        out.text.truncate(kept);
        out.looks.retain(|(range, _)| range.start < kept);
        if let Some((range, _)) = out.looks.last_mut() {
            range.end = range.end.min(kept);
        }
    }
    out
}

/// Writes `text` at the end of `out`, looking as `look` says.
fn piece(out: &mut Drawn, text: &str, look: Option<Look>) {
    let start = out.text.len();
    out.text.push_str(text);
    if let Some(look) = look
        && !text.is_empty()
    {
        out.looks.push((start..out.text.len(), look));
    }
}

/// The title's and the address's widths in cells, in `columns`: the title as wide as the
/// longest, but leaving the addresses their room, and at least [`TITLE_SHARE`] percent.
fn widths(rows: &[Bookmark], columns: usize) -> (usize, usize) {
    let room = columns.saturating_sub(ICON + 1 + GAP);
    let longest = |of: fn(&Bookmark) -> &str| {
        (rows.iter())
            .map(|row| cells(&one_line(of(row))))
            .max()
            .unwrap_or(0)
    };
    let titles = longest(|row| &row.title);
    let addresses = longest(|row| &row.address);
    let least = room * TITLE_SHARE / 100;
    let title = titles.min(room.saturating_sub(addresses).max(least));
    (title, room - title)
}

/// Writes `drawn` into `buffer`, with its looks, in the faces of `*Spaces*`, as `*Pages*`.
fn write(editor: &mut Editor, buffer: BufferId, drawn: &Drawn) {
    editor.set_internal_text(buffer, &drawn.text);
    let mut highlights = Highlights::new(drawn.text.len());
    for (range, look) in &drawn.looks {
        let face = match look {
            Look::Quiet => Highlight::SessionQuiet,
            Look::Strong => Highlight::SessionStrong,
        };
        highlights.replace(range.clone(), [(range.len(), Some(face))]);
    }
    let _ = editor.set_internal_highlights(buffer, highlights);
}

/// The question whether to delete `chosen`, by its title. One with none goes by its address,
/// without its path where that has no room, and then without its site.
fn delete_question(editor: &Editor, chosen: &Bookmark) -> String {
    let ask = |named: &str| format!("Delete bookmark {named}?");
    if !chosen.title.is_empty() {
        return ask(&one_line(&chosen.title));
    }
    let address = one_line(&chosen.address);
    let [site, none] = shorter_addresses(&address);
    [ask(&address), ask(&site)]
        .into_iter()
        .find(|question| editor.question_fits(question, VERBS))
        .unwrap_or_else(|| ask(&none))
}

#[cfg(test)]
#[path = "list_tests.rs"]
mod tests;
