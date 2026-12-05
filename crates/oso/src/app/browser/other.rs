//! The other window, for what a page opens beside itself (ADR 0206, B4b, B4c), and a window
//! split off the selected one, for a page opened beside what the person reads (ADR 0198).
//!
//! Must not depend on: CEF or how a frame is drawn; this only picks windows and opens a page
//! buffer.
//!
//! - **The other window:** a link `F` or a page's text follows, in a new page, and a page's
//!   text itself; and a judge's page that `jejeje-browse-problem` opens beside the solution
//!   (ADR 0191). A frame with one window gets one below; for a judge's page, at the right if
//!   the window is at least [`PROBLEM_ACROSS`] columns wide, as `C-x 3` splits, else below; and
//!   so a task's submit page that `jejeje-submit` fills (ADR 0227). A docked window (ADR 0170)
//!   is never the other window, and one selected stands for its host, so a page never goes
//!   over a transcript under its composer.
//! - **A split:** an address in a native session's reply opens in a window split off the
//!   transcript's: at the right if that window is at least [`PAGE_ACROSS`] columns wide, else
//!   below; the selection stays where it was, in the side window or a docked one too (ADR
//!   0121, ADR 0170). A window too small to split opens nothing.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::frame::{TooSmall, Way};
use oso_core::window::WindowId;

use super::super::App;
use super::Echo;

/// The fewest columns of a window split at the right for a page, not below: two halves of 80.
const PAGE_ACROSS: usize = 160;

/// The fewest columns of the only window split at the right for a judge's problem page beside
/// the solution, not below: two halves of 40.
const PROBLEM_ACROSS: usize = 80;

impl App {
    /// The window after the selected one, or a new one below it when the frame has one; the
    /// selection stays.
    pub(super) fn other_window(&mut self) -> Option<WindowId> {
        self.other_window_split(None)
    }

    /// The window after the selected one, or a new one [`other_or_split`] splits off it, `across`
    /// as there; the selection stays. A frame with no room says so.
    fn other_window_split(&mut self, across: Option<usize>) -> Option<WindowId> {
        match other_or_split(&mut self.editor, across) {
            Ok(other) => Some(other),
            Err(error) => {
                self.editor.message(error.to_string());
                None
            }
        }
    }

    /// Opens `address`, a link's, in a new page buffer shown in the other window, the selection
    /// staying, if it is an `http:` or `https:` address of at most 2 KiB that a page may open;
    /// the echo area names its host. A site for Brave opens there. Whether a page buffer opened.
    pub(in crate::app) fn open_page_in_other_window(&mut self, address: String) -> bool {
        self.open_page_beside(address, None)
    }

    /// Opens `address`, a judge's problem page, as [`App::open_page_in_other_window`] does, but
    /// in a frame with one window, at the right of it if it is at least [`PROBLEM_ACROSS`]
    /// columns wide, as `C-x 3` splits, else below (ADR 0191).
    pub(in crate::app) fn open_problem_page(&mut self, address: String) -> bool {
        self.open_page_beside(address, Some(PROBLEM_ACROSS))
    }

    /// Opens `address`, a judge's submit page, as [`App::open_problem_page`] does, for
    /// `jejeje-submit` to fill (ADR 0227): its page buffer, unless it opened nothing, which
    /// the echo area says, or opened in Brave.
    pub(super) fn open_submit_page(&mut self, address: String) -> Option<BufferId> {
        if !self.left_for_a_page(&address, Echo::Shown) {
            return None;
        }
        let other = self.other_window_split(Some(PROBLEM_ACROSS))?;
        let said = "Opening the task's submit page…".to_owned();
        Some(self.show_new_page(other, address, Echo::Shown, Some(said)))
    }

    /// Opens `address` in a new page buffer in the other window, split off `across` as
    /// [`other_or_split`] says when there is none.
    fn open_page_beside(&mut self, address: String, across: Option<usize>) -> bool {
        if !self.left_for_a_page(&address, Echo::Shown) {
            return false;
        }
        let Some(other) = self.other_window_split(across) else {
            return false;
        };
        self.show_new_page(other, address, Echo::Shown, None);
        true
    }

    /// Opens `address` in a new page buffer shown in a new window split off the selected one,
    /// at the right or below ([`split_for_page`]), the selection staying, if it is an `http:` or
    /// `https:` address of at most 2 KiB that a page may open. A site for Brave opens there,
    /// and no window is split. The echo area says `said`, else the host, as `echo` says; a
    /// window too small to split opens nothing. Whether a page buffer opened.
    pub(in crate::app) fn open_page_in_split(
        &mut self,
        address: String,
        echo: Echo,
        said: Option<String>,
    ) -> bool {
        if !self.left_for_a_page(&address, echo) {
            return false;
        }
        let Some(split) = split_for_page(&mut self.editor) else {
            self.echo_as(echo, "No room to split the window for the page".into());
            return false;
        };
        self.show_new_page(split, address, echo, said);
        true
    }

    /// Whether a page here is still to open `address`: not if it is not one a link's page
    /// opens, which the echo area says, nor if its site is for Brave, which this starts.
    fn left_for_a_page(&mut self, address: &str, echo: Echo) -> bool {
        let fits = address.len() <= super::history::MAX_ADDRESS;
        let web = address.starts_with("http://") || address.starts_with("https://");
        if !fits || !web || !super::address::page_address(address) {
            self.echo_as(echo, "The link is not one a page opens".into());
            return false;
        }
        !self.sent_to_brave_saying(address, echo)
    }

    /// Shows a new page buffer for `address` in `window`, and gives it; the echo area says
    /// `said`, else the host, as `echo` says.
    fn show_new_page(
        &mut self,
        window: WindowId,
        address: String,
        echo: Echo,
        said: Option<String>,
    ) -> BufferId {
        let said =
            said.or_else(|| super::names::host_of(&address).map(|host| format!("Opening {host}")));
        let buffer = self.open_page_buffer(address, echo == Echo::Withheld);
        self.editor.show_in(window, buffer);
        if let Some(said) = said {
            self.echo_as(echo, said);
        }
        self.request_redraw();
        buffer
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
    // A docked window has no modeline, and one the frame has no room for no cells.
    let others = (editor.frame().windows().iter())
        .any(|(id, regions)| *id != tree && Some(*id) != side && regions.modeline.rows > 0);
    let columns = editor
        .frame()
        .regions(tree)
        .map(|regions| regions.area().columns);
    columns.filter(|_| !others)
}

/// Splits the window the selected one stands for, the tree's (ADR 0121, ADR 0170), at the
/// right if it is at least [`PAGE_ACROSS`] columns wide, else below, and selects again the
/// window selected before, as a split from the side window or a docked one selects the tree's.
/// The new window, or none when there is no room, which the log says.
fn split_for_page(editor: &mut Editor) -> Option<WindowId> {
    let here = editor.window().id();
    let columns =
        (editor.frame().regions(editor.tree_window())).map_or(0, |regions| regions.area().columns);
    let way = if columns >= PAGE_ACROSS {
        Way::Across
    } else {
        Way::Down
    };
    let split = match editor.split_window(way, false) {
        Ok(split) => split,
        Err(error) => {
            log::debug!("no window split for a page: {error}");
            return None;
        }
    };
    if editor.window().id() != here {
        editor.select_window(here);
    }
    Some(split)
}

#[cfg(test)]
#[path = "other_tests.rs"]
mod tests;
