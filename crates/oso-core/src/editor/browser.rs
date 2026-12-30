//! The browser's page buffers (ADR 0206, B2), and what commands ask of the host for the
//! browser: an address to read, with the history as its completion, and to open in a new page
//! or in a page (B4a), a page to load again, back or forward, or to stop, its address to copy,
//! the history to forget, the next key to send to it as it is (B3a), an Edit menu item to do in
//! it, a scroll as Vimium's keys do, link hints with the letters typed at them (B4b), a string to
//! find in it and the steps of the find, its updater to look for a new CEF build
//! now rather than at its next daily check, and, for installing a build (step B7b), the
//! question, its answer, and a rollback; an extension's page to choose and open (B5); and the
//! list of the open pages, with what its keys do; and a page to bookmark, the bookmarks' list,
//! and a deletion the person agreed to (ADR 0253).
//!
//! Must not depend on: `command` or `keymap`, or the host's threads, files or processes; the
//! host maps a page buffer's id to its page, fetches and verifies off the UI thread.

use super::Editor;
use crate::buffer::{Buffer, BufferId};

/// What is asked of the host about the font of the theme in use, which it can download (ADR 0377).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeFontRequest {
    /// The person picked a theme: ask about its font, if it is missing and was not asked about.
    Picked,
    /// Ask about it now (`theme-font-install`).
    Ask,
    /// The person said `y` to the question.
    Fetch,
    /// Stop its download (`theme-font-cancel`).
    Cancel,
}

/// What a browser command asks of the host, which has CEF.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BrowserRequest {
    /// Read an address or words to search for, completing over the browser's history, to open
    /// in a new page buffer with `None` (`browser-open`, B4a), or in the page buffer's page
    /// (`browser-go`).
    AddressPrompt { page: Option<BufferId> },
    /// Open what was typed, an address or words to search for, in a new page buffer, in the
    /// selected window (B2a, B4a). The host decides what it is, and which addresses open.
    Open(String),
    /// Open what was typed in the page buffer's page, as [`BrowserRequest::Open`] reads it.
    Go { page: BufferId, typed: String },
    /// Stop the page buffer's page's load (`browser-stop`, B4a).
    Stop(BufferId),
    /// Forget the browser's history (`browser-history-clear`, B4a).
    ClearHistory,
    /// Label the page buffer's links and fields in view, to follow one by typing its label, or
    /// with `new_page` its links, to open one in a new page (`browser-link-hints`, B4b).
    Hints { page: BufferId, new_page: bool },
    /// A letter typed at the labels.
    HintKey(char),
    /// Take the last letter typed at the labels back (`DEL`).
    HintBack,
    /// Take the labels away, following nothing (`C-g`, or a key the labels do not take).
    HintCancel,
    /// The person answered what a page asked (B4e): a dialog, an authentication or a file
    /// chooser, `ok` for yes or a given answer, with `text`, the answer typed, if any.
    PageAnswer { ok: bool, text: Option<String> },
    /// Read the page buffer's page as text, into its text buffer (`browser-page-text`, B4c).
    PageText(BufferId),
    /// Open the link whose mark, `[n]` in the text or its line in the list of links, holds the
    /// byte `at` of the page text buffer `buffer`, in a new page (`browser-page-text-follow`).
    FollowPageLink { buffer: BufferId, at: usize },
    /// Load the page buffer's page again (`browser-reload`, B3a).
    Reload(BufferId),
    /// Go back in the page buffer's page's history (`browser-back`).
    Back(BufferId),
    /// Go forward in it (`browser-forward`).
    Forward(BufferId),
    /// Scroll the page buffer's page `by` a step, half its view or to an end, as Vimium's keys
    /// do (`browser-scroll-down` and its kin).
    Scroll { page: BufferId, by: PageScroll },
    /// Zoom the page buffer's page a step in or out, or back to 100% (`browser-zoom-in` and its
    /// kin, ADR 0313).
    Zoom { page: BufferId, by: PageZoom },
    /// Copy the address the page buffer's page shows (`browser-copy-address`).
    CopyAddress(BufferId),
    /// Open the address the page buffer's page shows in Brave (`browser-open-in-brave`, B4f).
    OpenInBrave(BufferId),
    /// Send the next key to the selected page as it is, though oso keeps it (`browser-quote-key`).
    QuoteNext,
    /// Take the focus from the field of the page buffer's page, as `C-g` with nothing else to
    /// cancel does there (ADR 0313).
    LeaveField(BufferId),
    /// Copy, cut, paste, select all, undo or redo in the page buffer's page, where its focus is
    /// (`browser-copy` and its kin).
    Edit { page: BufferId, edit: PageEdit },
    /// Look for a new CEF build now (`browser-update-check`, step B7).
    UpdateCheck,
    /// Ask the person now whether to install the build that waits (`browser-update-install`,
    /// step B7b), or ask again after an answer that was neither `yes` nor `no`.
    InstallQuestion,
    /// The person answered the host's question: `true` for `yes`.
    InstallAnswer(bool),
    /// Something about the font of the theme in use (ADR 0377).
    ThemeFont(ThemeFontRequest),
    /// Ask the person whether to roll back from what oso installed last, a CEF build or a dist,
    /// which only the host knows to name (`browser-rollback`, ADR 0212).
    RollBackQuestion,
    /// The person agreed to roll back from the build oso installed last (`browser-rollback`).
    RollBack,
    /// Read which page of a loaded extension to open, its popup or its settings
    /// (`browser-extension`, B5).
    ExtensionPrompt,
    /// Open the extension's page the prompt's row names, as `uBlock Origin Lite: settings`, in
    /// a new page buffer.
    ExtensionPage(String),
    /// Show the loaded extensions, or before the browser starts those that would load, in a
    /// read-only `*Browser extensions*` (`browser-extensions`, ADR 0311).
    ExtensionList,
    /// Verify the person's own extensions' packages now, and restart oso if every one does
    /// (`browser-extensions-reload`, ADR 0311).
    ExtensionsReload,
    /// Lend the page buffer's page to an agent the channel let in, or end its loan if it is
    /// lent (`browser-lend-page`, ADR 0206, B6c). The host asks the person first.
    Lend(BufferId),
    /// End the loan of the page buffer's page (`browser-end-loan`).
    EndLoan(BufferId),
    /// Lend the page to the agent the host's prompt row names, as `session NAME`.
    LendTo(String),
    /// The person said yes to the host's question whether to lend the page.
    LendConfirmed,
    /// Read which of the hosts the person let agents open to forget
    /// (`browser-agent-site-forget`, ADR 0206, "The agent").
    AgentSitesPrompt,
    /// Forget the host the prompt's row names: agents are asked again before they open it.
    ForgetAgentSite(String),
    /// Read which of the hosts the person let agents show them to forget
    /// (`browser-show-site-forget`, ADR 0206, "An agent shows the person a page").
    ShowSitesPrompt,
    /// Forget the host the prompt's row names: agents' `browser_show` of it asks again.
    ForgetShowSite(String),
    /// Read a string to find in the page buffer's page, finding it as it is typed, forward or
    /// `backward` from the top of its view (`browser-find`, `browser-find-backward`).
    Find { page: BufferId, backward: bool },
    /// Go to the next match of the find under way, or with `backward` to the one before
    /// (`C-s` and `C-r` in its prompt).
    FindStep { backward: bool },
    /// End the find under way where it is, its match selected: the prompt gave `typed`
    /// (`RET`).
    FindDone(String),
    /// Show the list of the open pages, `*Pages*`, in a buffer float (`browser-list-pages`):
    /// the side in front's (ADR 0253), or with `all` every page, grouped by its sides.
    ListPages { all: bool },
    /// Do `act` in that list, while its float shows.
    PageList(PageListAct),
    /// Add the page buffer's page to the bookmarks, or move it first with its title
    /// (`browser-bookmark-page`, ADR 0253).
    Bookmark(BufferId),
    /// The page buffer, which another space has, was chosen in `C-x b` in the browser area: the
    /// side in front has it too (ADR 0253).
    OwnPage(BufferId),
    /// The person killed the page buffer, which is gone: the other sides' areas show another
    /// page where they showed it ([`Editor::refill_area`], ADR 0234).
    PageKilled(BufferId),
    /// Show the bookmarks, `*Bookmarks*`, in a buffer float (`browser-list-bookmarks`), with the
    /// list of pages' keys.
    ListBookmarks,
    /// The person said yes to the host's question whether to delete the bookmark it named.
    BookmarkDeleteConfirmed,
    /// Show this run's downloads, `*Downloads*`, in a buffer float (`browser-downloads`, ADR
    /// 0313), with the list of pages' keys.
    ListDownloads,
    /// Cancel the download chosen in that list while it shows, else the newest under way
    /// (`browser-download-cancel`, ADR 0313).
    CancelDownload,
    /// Show the calendar's page in the buffer float, or hide it while it shows there
    /// (`browser-calendar`, ADR 0253).
    Calendar,
    /// Say oso's version, its dist number if it is a dist, and the versions of CEF and
    /// Chromium it loaded or holds, in the echo area and `*Messages*`, or with `insert` put
    /// them in at the selected window's cursors (`oso-version`).
    Version { insert: bool },
}

/// What [`BrowserRequest::PageList`] does in the list of the open pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageListAct {
    /// Choose the next row.
    Next,
    /// Choose the row before.
    Previous,
    /// Go to the chosen row's page: select the window that shows it, else show it in the
    /// window beneath the float. The float closes.
    Visit,
    /// Close the chosen row's page, as a kill of its buffer does.
    Close,
    /// Write the list again.
    Refresh,
    /// Show the rows after those shown, the first of them chosen.
    NextScreen,
    /// Show the rows before those shown, the first of them chosen.
    PreviousScreen,
    /// Read a part of a title or an address on the list's first row, and list only the rows
    /// that have it as it is typed.
    Narrow,
}

/// What [`BrowserRequest::Edit`] does in a page, as the Edit menu's items do in a browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEdit {
    Copy,
    Cut,
    Paste,
    SelectAll,
    Undo,
    Redo,
}

/// How far [`BrowserRequest::Scroll`] scrolls a page, as Vimium's `j`, `k`, `d`, `u`, `gg` and
/// `G` do: the host scrolls what is under the middle of the page's view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageScroll {
    /// A step down, about three lines.
    Down,
    /// A step up.
    Up,
    /// Half the view's height down.
    HalfDown,
    /// Half the view's height up.
    HalfUp,
    /// To the top.
    Top,
    /// To the bottom.
    Bottom,
}

/// Which way [`BrowserRequest::Zoom`] zooms a page, along Chromium's steps (ADR 0313).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageZoom {
    /// A step in.
    In,
    /// A step out.
    Out,
    /// Back to 100%.
    Reset,
}

impl Editor {
    /// Adds a web page's buffer, shown in no window yet, named `base`, or `base<2>`, `base<3>`
    /// and on when that is taken. It visits no file, is read-only, never saved and withheld
    /// from agents.
    pub fn add_page_buffer(&mut self, base: &str) -> BufferId {
        let name = self.free_terminal_name(base, None);
        self.add_buffer(Buffer::page(name))
    }

    /// Sets what the modeline of the page buffer `id` says after `Page` (ADR 0206, B2c), which
    /// it fits to its cells. The host cleans each part first. Nothing happens to a buffer that is
    /// not a page's.
    pub fn set_page_line(&mut self, id: BufferId, line: crate::buffer::PageLine) {
        if let Some(buffer) = self.buffer_mut(id).filter(|buffer| buffer.is_page()) {
            buffer.set_page_line(line);
        }
    }

    /// Names the page buffer `id` `base`, or `base<2>` and on, as [`Editor::add_page_buffer`]
    /// names a new one, when its page moves to another host. Gives the name it took, or `None`
    /// for another buffer, which keeps its name.
    pub fn rename_page_buffer(&mut self, id: BufferId, base: &str) -> Option<String> {
        self.buffer(id).filter(|buffer| buffer.is_page())?;
        let name = self.free_terminal_name(base, Some(id));
        self.buffer_mut(id)?.set_name(name.clone());
        Some(name)
    }

    /// Adds a buffer for a web page's text (B4c), shown in no window yet, named `base`, or
    /// `base<2>` and on when that is taken: internal, so never saved, copied in an emergency or
    /// carried over a restart, but listed and killed as the person's; read-only, in
    /// `Mode::PageText`, and withheld from agents, as it is a site's text from the person's page.
    /// The host fills it with [`Editor::set_internal_text`].
    pub fn add_page_text_buffer(&mut self, base: &str) -> BufferId {
        let name = self.free_terminal_name(base, None);
        let id = self.add_internal_buffer(name, crate::buffer::Mode::PageText);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.withhold_from_agents();
        }
        id
    }

    /// Replaces the whole text of the page buffer `id` with `text`, what the host says of its
    /// page (not a page's text buffer, B4c, which [`Editor::set_internal_reloaded`] fills), with no undo record, the cursors of its windows at its start. Nothing happens to
    /// another buffer.
    pub fn set_page_text(&mut self, id: BufferId, text: &str) {
        if self.buffer(id).is_some_and(Buffer::is_page) {
            self.replace_whole_text(id, text);
        }
    }

    /// Asks the host for `request`.
    pub fn request_browser(&mut self, request: BrowserRequest) {
        self.browser_requests.push(request);
    }

    /// What browser commands asked since the host last looked, in order.
    pub fn take_browser_requests(&mut self) -> Vec<BrowserRequest> {
        std::mem::take(&mut self.browser_requests)
    }
}

#[cfg(test)]
mod tests {
    use crate::editor::{BrowserRequest, Editor};

    #[test]
    fn requests_are_taken_once_in_order() {
        let mut editor = Editor::default();
        editor.request_browser(BrowserRequest::Open("about:blank".into()));
        editor.request_browser(BrowserRequest::UpdateCheck);
        editor.request_browser(BrowserRequest::InstallAnswer(true));
        assert_eq!(
            editor.take_browser_requests(),
            [
                BrowserRequest::Open("about:blank".into()),
                BrowserRequest::UpdateCheck,
                BrowserRequest::InstallAnswer(true)
            ]
        );
        assert!(editor.take_browser_requests().is_empty());
    }

    #[test]
    fn a_page_s_text_buffer_is_named_apart_read_only_and_withheld() {
        use crate::buffer::Mode;
        let mut editor = Editor::default();
        let first = editor.add_page_text_buffer("*Page: Example*");
        let second = editor.add_page_text_buffer("*Page: Example*");
        assert_eq!(editor.buffer(second).unwrap().name(), "*Page: Example*<2>");
        let buffer = editor.buffer(first).unwrap();
        assert_eq!(buffer.mode(), Mode::PageText);
        assert!(buffer.is_internal() && buffer.read_only().is_some());
        assert!(buffer.withheld_from_agents());
        assert!(editor.listed(first, editor.buffer(first).unwrap()));
        editor.set_internal_text(first, "Example\nhttps://example.com/\n");
        // The host draws its link marks.
        let len = editor.buffer(first).unwrap().text().len();
        let mut links = crate::syntax::Highlights::new(len);
        links.replace(0..len, [(3, Some(crate::syntax::Highlight::Link))]);
        assert!(editor.set_internal_highlights(first, links).is_none());
        assert_eq!(
            editor.buffer(first).unwrap().text().to_string(),
            "Example\nhttps://example.com/\n"
        );
    }

    #[test]
    fn a_page_buffer_is_named_apart_renamed_and_its_text_set() {
        use crate::buffer::ReadOnly;
        let mut editor = Editor::default();
        let first = editor.add_page_buffer("*web: example.com*");
        let second = editor.add_page_buffer("*web: example.com*");
        assert_eq!(editor.buffer(first).unwrap().name(), "*web: example.com*");
        assert_eq!(
            editor.buffer(second).unwrap().name(),
            "*web: example.com*<2>"
        );
        assert_eq!(
            editor.buffer(first).unwrap().read_only(),
            Some(ReadOnly::Page)
        );
        editor.set_page_text(first, "Example\nhttps://example.com/\n");
        assert_eq!(
            editor.buffer(first).unwrap().text().to_string(),
            "Example\nhttps://example.com/\n"
        );
        assert_eq!(
            editor
                .rename_page_buffer(second, "*web: example.org*")
                .as_deref(),
            Some("*web: example.org*")
        );
        // The host dims it: a page's buffer takes highlights that cover its text.
        let len = editor.buffer(first).unwrap().text().len();
        let mut dim = crate::syntax::Highlights::new(len);
        dim.replace(0..len, [(len, Some(crate::syntax::Highlight::Comment))]);
        assert!(editor.set_internal_highlights(first, dim).is_none());
        // Its own name is not a clash.
        assert_eq!(
            editor
                .rename_page_buffer(first, "*web: example.com*")
                .as_deref(),
            Some("*web: example.com*")
        );
        // Not a page: neither renamed nor written.
        let scratch = editor.current().0.buffer();
        assert_eq!(editor.rename_page_buffer(scratch, "*web: x*"), None);
        editor.set_page_text(scratch, "no");
        assert_eq!(editor.buffer(scratch).unwrap().text().to_string(), "");
    }
}
