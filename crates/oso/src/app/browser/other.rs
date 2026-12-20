//! Where a new page of the person's goes: the browser area (ADR 0234), and the other window,
//! for a page's text and a judge's pages (ADR 0206, B4b, B4c, ADR 0191).
//!
//! Must not depend on: CEF or how a frame is drawn; this only picks windows and opens a page
//! buffer.
//!
//! - **The browser area:** a link `F` or a page's text follows, an address in a native
//!   session's reply (ADR 0198), a page an agent shows (`browser_show`), a page's new window,
//!   an extension's page, `W`'s file page and an address the person types, each in a new page
//!   buffer, go to the area at the frame's right ([`App::place_in_area`]): below its pages, or
//!   in place of the one used least recently when it has no room for one more, which the echo
//!   area says, as it says when the frame has no room for the area. No other window changes,
//!   and the selection stays, but for a page's new window (B4e-2) and a typed address.
//! - **The other window:** a page's text itself, from the area the tree's window selected
//!   last; and a judge's page that `jejeje-browse-problem` opens beside the solution
//!   (ADR 0191). A frame with one window gets one below; for a judge's page, at the right if
//!   the window is at least [`PROBLEM_ACROSS`] columns wide, as `C-x 3` splits, else below; and
//!   so a task's submit page that `jejeje-submit` fills (ADR 0227). A docked window (ADR 0170)
//!   is never the other window, and one selected stands for its host, so a page never goes
//!   over a transcript under its composer.
//! - **The judge's window:** a judge's page goes first to a window that already shows a page
//!   on a judge's site, as Emacs's `display-buffer-reuse-window` does, the first in `C-x o`'s
//!   order, the selected one never: no window is split, and the others keep what they show
//!   (ADR 0191). Docked windows, the browser area's and an agent's own page (B6a) do not
//!   count: a judge's pages stay in the tree.

use oso_core::buffer::BufferId;
use oso_core::editor::{Editor, Placed};
use oso_core::frame::{TooSmall, Way};
use oso_core::window::{Window, WindowId};

use super::super::App;
use super::Echo;
use super::sites::Label;

/// The fewest columns of the only window split at the right for a judge's problem page beside
/// the solution, not below: two halves of 40.
const PROBLEM_ACROSS: usize = 80;

impl App {
    /// Shows `buffer`, a new page buffer of the person's, in the browser area (ADR 0234), the
    /// selection staying, and gives its window and what the echo area adds to what it says of
    /// the page: the page it took the place of, with no room for another, or that the frame has
    /// no room for the area. `echo` becomes withheld when the page it took the place of was.
    /// None for a buffer that is not a page's.
    pub(super) fn place_in_area(
        &mut self,
        buffer: BufferId,
        echo: &mut Echo,
    ) -> Option<(WindowId, Label)> {
        // The width remembered applies before the area first shows.
        self.take_area_share();
        let placed = self.editor.place_page(buffer)?;
        let note = match placed {
            Placed::Reused { replaced, .. } => {
                let engine = self.browser.engine.borrow();
                if (engine.pages.iter()).any(|page| page.buffer == replaced && page.withheld) {
                    *echo = Echo::Withheld;
                }
                drop(engine);
                in_place_of(&self.editor, replaced)
            }
            Placed::New(_) if !self.editor.area_has_cells() => {
                Label::default().say("; the frame is too narrow for the browser area")
            }
            Placed::New(_) => Label::default(),
        };
        Some((placed.window(), note))
    }

    /// The window after the selected one, or a new one below it when the frame has one; the
    /// selection stays.
    pub(super) fn other_window(&mut self) -> Option<WindowId> {
        let other = other_or_split(&mut self.editor, None);
        self.room_said(other)
    }

    /// The window picked, or none when the frame had no room to split one off, which the
    /// echo area says.
    fn room_said(&mut self, picked: Result<WindowId, TooSmall>) -> Option<WindowId> {
        match picked {
            Ok(other) => Some(other),
            Err(error) => {
                self.editor.error(error.to_string());
                None
            }
        }
    }

    /// `browser-open`: a new page buffer for `address`, shown in the browser area and selected
    /// (ADR 0234); its page opens once CEF runs, which this loads the first time. A site for
    /// Brave opens there.
    pub(in crate::app) fn open_page(&mut self, address: String) {
        // Asked again here, as a command's ask is only text by the time the host takes it.
        if !super::address::page_address(&address) {
            self.editor
                .message("The browser opens http:, https:, data: and about:blank only");
            return;
        }
        if self.sent_to_brave(&address) {
            return;
        }
        let buffer = self.open_page_buffer(address, false);
        // In the browser area, and selected, as the person asked for it (ADR 0234).
        let mut echo = Echo::Shown;
        if let Some((window, note)) = self.place_in_area(buffer, &mut echo) {
            self.editor.select_window(window);
            if !note.text.is_empty() {
                let said = Label::default().say("Opened the page").then(&note);
                self.echo_as(echo, self.noticed(&said));
            }
        }
        self.request_redraw();
    }

    /// Opens `address`, a link's, in a new page buffer shown in the browser area, the selection
    /// staying, if it is an `http:` or `https:` address of at most 2 KiB that a page may open;
    /// the echo area names its host. A site for Brave opens there. Whether a page buffer opened.
    pub(in crate::app) fn open_page_in_other_window(&mut self, address: String) -> bool {
        if !self.left_for_a_page(&address, Echo::Shown) {
            return false;
        }
        self.show_new_page(None, address, Echo::Shown, None);
        true
    }

    /// Opens `address`, a judge's problem page, as [`App::open_judge_page`] says (ADR 0191).
    pub(in crate::app) fn open_problem_page(&mut self, address: String) -> bool {
        self.open_judge_page(address, None).is_some()
    }

    /// Opens `address`, a judge's submit page, as [`App::open_judge_page`] says, for
    /// `jejeje-submit` to fill (ADR 0227): its page buffer, unless it opened nothing, which
    /// the echo area says, or opened in Brave.
    pub(super) fn open_submit_page(&mut self, address: String) -> Option<BufferId> {
        let said = Label::default().say("Opening the task's submit page…");
        self.open_judge_page(address, Some(said))
    }

    /// Opens `address`, a judge's page, as [`App::open_page_in_other_window`] does, but in the
    /// window [`judge_or_other`] picks (ADR 0191). The echo area says `said`, else the host. Its
    /// page buffer, unless it opened nothing or in Brave.
    fn open_judge_page(&mut self, address: String, said: Option<Label>) -> Option<BufferId> {
        if !self.left_for_a_page(&address, Echo::Shown) {
            return None;
        }
        let judged = self.judge_pages();
        let picked = judge_or_other(&mut self.editor, &judged);
        let window = self.room_said(picked)?;
        Some(self.show_new_page(Some(window), address, Echo::Shown, said))
    }

    /// The page buffers whose page shows a judge's site now, an agent's own pages (B6a) and
    /// those whose buffer was killed apart.
    fn judge_pages(&self) -> Vec<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .filter(|page| !page.gone && page.agent.is_none())
            .filter(|page| super::super::jejeje::judge_site(page.address()))
            .map(|page| page.buffer)
            .collect()
    }

    /// Opens `address` in a new page buffer shown in the browser area, the selection staying,
    /// if it is an `http:` or `https:` address of at most 2 KiB that a page may open, as an
    /// agent's shown page and an address in a native session's reply do. A site for Brave
    /// opens there. The echo area says `said`, else the host, as `echo` says. Whether a page
    /// buffer opened.
    pub(in crate::app) fn open_page_in_area(
        &mut self,
        address: String,
        echo: Echo,
        said: Option<Label>,
    ) -> bool {
        if !self.left_for_a_page(&address, echo) {
            return false;
        }
        self.show_new_page(None, address, echo, said);
        true
    }

    /// Whether a page here is still to open `address`: not if it is not one a link's page
    /// opens, which the echo area says, nor if its site is for Brave, which this starts.
    pub(super) fn left_for_a_page(&mut self, address: &str, echo: Echo) -> bool {
        let fits = address.len() <= super::history::MAX_ADDRESS;
        let web = address.starts_with("http://") || address.starts_with("https://");
        if !fits || !web || !super::address::page_address(address) {
            self.echo_as(echo, "The link is not one a page opens".into());
            return false;
        }
        !self.sent_to_brave_saying(address, echo)
    }

    /// Shows a new page buffer for `address` in `window`, or in the browser area without one,
    /// and gives it; the echo area says `said`, else the host, as `echo` says, and where in the
    /// area it went ([`App::place_in_area`]).
    fn show_new_page(
        &mut self,
        window: Option<WindowId>,
        address: String,
        mut echo: Echo,
        said: Option<Label>,
    ) -> BufferId {
        let said = said.or_else(|| {
            let host = super::names::host_of(&address)?;
            Some(Label::default().say("Opening ").site(&host))
        });
        let buffer = self.open_page_buffer(address, echo == Echo::Withheld);
        let note = match window {
            Some(window) => {
                self.editor.show_in(window, buffer);
                Label::default()
            }
            None => (self.place_in_area(buffer, &mut echo))
                .map_or_else(Label::default, |(_, note)| note),
        };
        if let Some(said) = said {
            self.echo_as(echo, self.noticed(&said.then(&note)));
        }
        self.request_redraw();
        buffer
    }
}

/// The first window after the selected one in `C-x o`'s order that shows one of `judged`, the
/// page buffers on a judge's site, the selected one never, nor a docked one (ADR 0170), nor the
/// host of a docked one selected: where a judge's next page goes (ADR 0191).
fn judge_window(editor: &Editor, judged: &[BufferId]) -> Option<WindowId> {
    if judged.is_empty() {
        return None;
    }
    let shows = |editor: &Editor, window: &Window| {
        window.docked().is_none()
            && !editor.in_area(window.id())
            && judged.contains(&window.buffer())
    };
    editor.window_beside(shows)
}

/// Where a judge's page goes: the window [`judge_window`] finds, else the other window, else a
/// new one [`other_or_split`] splits off at the right of a lone window at least
/// [`PROBLEM_ACROSS`] columns wide, else below; the selection stays.
///
/// # Errors
///
/// No window shows a judge's page, no other window, and none to split off below.
fn judge_or_other(editor: &mut Editor, judged: &[BufferId]) -> Result<WindowId, TooSmall> {
    match judge_window(editor, judged) {
        Some(window) => {
            // A reuse, for `q` to show the page before again (ADR 0245).
            editor.note_display(window, false);
            Ok(window)
        }
        None => other_or_split(editor, Some(PROBLEM_ACROSS)),
    }
}

/// The window after the selected one, docked ones (ADR 0170) apart, or, when there is none, a
/// new one split off the tree's, the selection staying: at the right if `across` is given and
/// that window is at least that many columns wide, else below, as also when the window is too
/// small to split at the right. A docked window selected stands for its host, so a page never
/// goes over the transcript its composer is docked under.
///
/// # Errors
///
/// No other window, and none to split off below.
fn other_or_split(editor: &mut Editor, across: Option<usize>) -> Result<WindowId, TooSmall> {
    let here = editor.tiled().0.id();
    if let Some(across) = across
        && lone_columns(editor).is_some_and(|columns| columns >= across)
        && let Ok(other) = editor.split_window(Way::Across, false)
    {
        // A split from a docked window selects its host.
        editor.select_window(here);
        // Made for the page, for `q` to delete (ADR 0245).
        editor.note_display(other, true);
        return Ok(other);
    }
    editor.other_or_split_below(|_, window| window.docked().is_none(), false)
}

/// The columns of the tree's window when [`Editor::other_or_split_below`] would split it: the
/// side window not selected and no other window of the tree with room, docked ones apart.
fn lone_columns(editor: &Editor) -> Option<usize> {
    let side = editor.side_window();
    if side == Some(editor.tiled().0.id()) {
        return None;
    }
    let tree = editor.tree_window();
    // Not a docked window, nor one the frame has no room for, nor the browser area's (ADR 0234).
    let others = (editor.frame().windows().iter()).any(|(id, regions)| {
        let docked = (editor.window_by_id(*id)).is_some_and(|window| window.docked().is_some());
        let cells = regions.outer().rows > 0 && regions.outer().columns > 0;
        *id != tree && Some(*id) != side && !editor.in_area(*id) && !docked && cells
    });
    let columns = editor
        .frame()
        .regions(tree)
        .map(|regions| regions.area().columns);
    columns.filter(|_| !others)
}

/// What the echo area adds of a page that took the place of `replaced`'s.
pub(super) fn in_place_of(editor: &Editor, replaced: BufferId) -> Label {
    let name = (editor.buffer(replaced)).map_or("", |buffer| buffer.name());
    (Label::default().say(" in place of ").site(name)).say(": no room for another page")
}

#[cfg(test)]
#[path = "other_tests.rs"]
mod tests;
