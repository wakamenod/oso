//! The page buffers (ADR 0206, B2): `browser-open` makes a buffer, `*web: HOST*`, shows it in
//! the selected window, and its page opens once CEF runs. After each event, each page's view is
//! put over the text of the window that shows its buffer and sized to it: the window that has
//! the view keeps it while it shows the buffer, and only then does the view go to another, the
//! selected one first (B2b). A page shown in no window is hidden, so that it stops drawing, and
//! past `[browser] hidden_pages` of them, the one hidden longest closes, to load again at its
//! address when shown; a buffer that was killed closes its page. The buffer's text, dim, says
//! what oso knows of the page, which shows wherever its view does not, as in a second window.
//!
//! Must not depend on: how a frame is drawn, beyond the pixels of a window's text; CEF's own
//! types.
//!
//! - A page's title and address are a site's text: control characters become spaces before
//!   they reach a buffer, and the buffer's name takes only an address's host in ASCII. Its
//!   modeline's site and path are `names`', from CEF's own short form of its site (`notes`).
//! - A page opens only while its buffer shows: one opened in no window waits.

use std::time::Instant;

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::syntax::{Highlight, Highlights};
use oso_core::window::WindowId;
use oso_platform::window::ChildView;

use super::super::App;
use super::background::{Hidden, hidden_past};
use super::names::{page_name, scheme_of, shown_plain, without_userinfo};
use super::{Phase, points, whole_pixels};

mod dress;
mod notes;

pub(super) use dress::Dress;

/// The window a page's view covers the text of, and that text's place in pixels: x, y, width
/// and height.
type Place = (WindowId, [u32; 4]);

/// A page buffer's page.
pub(super) struct Page {
    /// Its buffer.
    pub(super) buffer: BufferId,
    /// CEF's browser for it, while one is open.
    pub(super) id: Option<PageId>,
    /// The view CEF's browser draws in, while it has one.
    pub(super) view: Option<ChildView>,
    /// The window and the pixels its view covers, while shown; hidden while none.
    place: Option<Place>,
    /// CEF was asked to close it.
    pub(super) closing: bool,
    /// Its buffer was killed: it goes once its browser has closed.
    pub(super) gone: bool,
    /// What it was asked to open, then the address its main frame shows.
    address: String,
    title: String,
    /// What ended its browser, if anything did.
    pub(super) ended: Option<String>,
    /// Its renderer ended, or its main frame's load failed: its view hides until a later load
    /// commits (ADR 0313).
    pub(super) failure: Option<super::failures::Failure>,
    /// Since when it is shown in no window, while its browser is open.
    pub(super) hidden_since: Option<Instant>,
    /// Its browser was closed while hidden, past `[browser] hidden_pages`: it opens again when
    /// shown.
    pub(super) discarded: bool,
    /// While it loads, how far, in percent.
    pub(super) loading: Option<u8>,
    /// The text its buffer was last given.
    written: String,
    /// Its certificate was refused (B4d), and whether the error page's load has ended since:
    /// the modeline says so, not `https`, until the next load starts after that one.
    certificate_refused: Option<bool>,
    /// CEF's short form of its address's site (B2c), until its address changes.
    origin: Option<String>,
    /// Counts the changes of its address and title, so that its modeline's line is made again
    /// only when what it is made of changed.
    pub(super) changes: u64,
    /// What its modeline's line was last made of.
    noted: Option<notes::Noted>,
    /// Its snapshot, and whether its view is hidden for a float over it (B3c).
    pub(super) shot: super::shots::Shot,
    /// The agent connection whose page it is (B6a), in a request context of its own.
    pub(super) agent: Option<crate::channel::Connection>,
    /// The agent the person lent it to, a page of their own (B6c).
    pub(super) loan: Option<super::agent::Loan>,
    /// Opened from text withheld from agents, as a native session's reply (ADR 0198), or by a
    /// page that was: its buffer is named `*web*` whatever it shows, it is never in the
    /// history, and what the echo area says of it is withheld from the channel.
    pub(super) withheld: bool,
    /// Its icon, as the list of pages draws it, once one came (`favicons`).
    pub(super) icon: super::favicons::PageIcon,
    /// A file page's allowed address (ADR 0206, "A listed file in a page: `W`"): every browser
    /// of it is made the file page's way, and a restart carries it not.
    pub(super) file: Option<String>,
    /// The sides whose page it is (ADR 0253), first the first; none for an agent's.
    pub(super) owners: Vec<crate::sessions::spaces::AreaSide>,
    /// The calendar's page (ADR 0253): no side's, in no list, never discarded while hidden.
    pub(super) calendar: bool,
    /// Opened by a session in its space's area away, and not shown since (`background`).
    pub(super) unseen: bool,
    /// The zoom oso set it to, and for which host (ADR 0313, "Zoom").
    pub(super) zoom: super::zoom::Zoomed,
    /// What its view's overlay was last asked to show (ADR 0313).
    pub(super) dressed: Option<dress::Dressed>,
}

impl Page {
    /// The page of `buffer`, at `address`, called `title`, with no browser yet.
    pub(super) fn new(buffer: BufferId, address: String, title: String) -> Self {
        Self {
            buffer,
            id: None,
            view: None,
            place: None,
            closing: false,
            gone: false,
            address,
            title,
            ended: None,
            failure: None,
            hidden_since: None,
            discarded: false,
            loading: None,
            written: String::new(),
            certificate_refused: None,
            origin: None,
            changes: 0,
            noted: None,
            shot: super::shots::Shot::default(),
            agent: None,
            loan: None,
            withheld: false,
            icon: super::favicons::PageIcon::default(),
            file: None,
            owners: Vec::new(),
            calendar: false,
            unseen: false,
            zoom: super::zoom::Zoomed::default(),
            dressed: None,
        }
    }

    /// The window whose text its view covers, while shown.
    pub(super) fn window(&self) -> Option<WindowId> {
        self.place.map(|(window, _)| window)
    }

    /// The pixels its view covers, while shown: x, y, width and height.
    pub(super) fn frame(&self) -> Option<[u32; 4]> {
        self.place.map(|(_, frame)| frame)
    }

    /// Whether its view covers `window`'s text.
    pub(super) fn covers(&self, window: WindowId) -> bool {
        self.place.is_some_and(|(placed, _)| placed == window)
    }

    /// The address its page shows, or was asked to open.
    pub(super) fn address(&self) -> &str {
        &self.address
    }

    /// Aims its page at `address`, which it opens once it has a browser (B4a).
    pub(super) fn aim(&mut self, address: String) {
        self.address = address;
        self.origin = None;
        self.changes += 1;
    }

    /// The address its page shows, and its title, as a restart carries them (B2c).
    pub(super) fn carried(&self) -> (&str, &str) {
        (&self.address, &self.title)
    }
}

impl App {
    /// The name of a page buffer for `address`: `*web: <extension>*` for a loaded extension's
    /// page (B5), else after its host; `*web*` alone if the page is `withheld`.
    fn page_buffer_name(&self, address: &str, withheld: bool) -> String {
        page_name(address, withheld, self.extension_title(address).as_deref())
    }

    /// A new page buffer for a page CEF made already, `id` in `view`, at `address`, as a new
    /// window of a page's (B4e-2), shown in no window yet; `withheld` if its opener was, and
    /// `owners`' (ADR 0253).
    pub(super) fn adopt_page_buffer(
        &mut self,
        address: String,
        (id, view): (PageId, ChildView),
        withheld: bool,
        owners: Vec<crate::sessions::spaces::AreaSide>,
    ) -> BufferId {
        let buffer = self
            .editor
            .add_page_buffer(&self.page_buffer_name(&address, withheld));
        let mut page = Page::new(buffer, address, String::new());
        page.id = Some(id);
        page.view = Some(view);
        page.withheld = withheld;
        page.owners = owners;
        self.browser.engine.borrow_mut().pages.push(page);
        buffer
    }

    /// A new page buffer for `address`, which the caller checked, shown in no window yet,
    /// `withheld` if it was read in text withheld from agents; the side in front's (ADR 0253).
    pub(super) fn open_page_buffer(&mut self, address: String, withheld: bool) -> BufferId {
        let buffer = self
            .editor
            .add_page_buffer(&self.page_buffer_name(&address, withheld));
        let mut page = Page::new(buffer, address, String::new());
        page.withheld = withheld;
        page.owners = vec![self.front_side()];
        self.browser.engine.borrow_mut().pages.push(page);
        buffer
    }

    /// After each event: closes the pages of buffers that were killed, loads CEF for a page
    /// that waits, opens, places, hides and shows views, and writes each buffer's text.
    pub(in crate::app) fn sync_pages(&mut self) {
        self.close_killed_pages();
        self.own_extensions_due();
        self.start_browser_for_pages();
        self.sync_brave_sites();
        self.place_pages();
        self.open_unseen_pages();
        self.open_agent_browsers();
        self.keep_popup_spare();
        self.sync_page_focus();
        self.discard_hidden_pages();
        self.write_page_placeholders();
    }

    /// Closes the browsers of pages whose buffer was killed; one with no browser goes at once.
    fn close_killed_pages(&self) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        for page in &mut engine.pages {
            if page.gone || self.editor.buffer(page.buffer).is_some() {
                continue;
            }
            page.gone = true;
            if let (Some(id), Some(cef), false) = (page.id, &engine.cef, page.closing) {
                page.closing = true;
                cef.close(id);
            }
        }
        engine.pages.retain(|page| page.id.is_some() || !page.gone);
    }

    /// Puts each page's view over the text of the window that shows its buffer, opening its
    /// browser there first if CEF runs and it has none, or hides it if no window shows it.
    fn place_pages(&mut self) {
        let wanted: Vec<(usize, Option<Place>)> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter().enumerate())
                .filter(|(_, page)| !page.gone && !page.closing)
                .map(|(at, page)| {
                    let keeps = page.place.map(|(window, _)| window);
                    (at, self.page_place(page.buffer, keeps))
                })
                .collect()
        };
        for (at, place) in wanted {
            let opens = {
                let engine = self.browser.engine.borrow();
                let page = &engine.pages[at];
                engine.makes_pages()
                    && page.id.is_none()
                    && page.ended.is_none()
                    && page.agent.is_none()
                    && place.is_some()
            };
            if opens && let Some((window, frame)) = place {
                self.open_browser(at, window, frame);
                continue;
            }
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let page = &mut engine.pages[at];
            let (Some(id), Some(view), Some(cef)) = (page.id, &page.view, &engine.cef) else {
                continue;
            };
            match (place, page.place) {
                // The same window at the same pixels; another window at the same pixels, as
                // another side's area window has, takes the view (ADR 0253).
                (Some(now), Some(before)) if now == before => {}
                (Some((window, frame)), before) => {
                    let [x, y, width, height] = frame;
                    view.set_frame(x, y, width, height);
                    log::debug!("the browser's page {id:?} shows in {window:?} at {frame:?}");
                    if before.is_none() {
                        // A page that cannot show stays hidden (ADR 0313).
                        view.set_hidden(page.failure.is_some());
                        cef.set_hidden(id, false);
                    }
                    page.place = Some((window, frame));
                    page.hidden_since = None;
                }
                (None, Some(_)) => {
                    page.shot.forget();
                    view.set_hidden(true);
                    log::debug!("the browser's page {id:?} is shown nowhere: hidden");
                    page.place = None;
                    // An agent's page goes on for its agent, and is never discarded (B6a),
                    // nor is a page lent to one (B6c).
                    if page.agent.is_none() && page.loan.is_none() {
                        cef.set_hidden(id, true);
                        page.hidden_since = Some(Instant::now());
                    }
                }
                (None, None) => {}
            }
        }
    }

    /// The window whose text `buffer`'s view covers, and that text in pixels: the buffer float
    /// if it shows the buffer; else `keeps`, the window that has the view, while it shows the
    /// buffer; otherwise the selected window if it shows it, else the first that does.
    fn page_place(&self, buffer: BufferId, keeps: Option<WindowId>) -> Option<Place> {
        let shows = |window: &&oso_core::window::Window| window.buffer() == buffer;
        let kept = keeps
            .and_then(|id| self.editor.window_by_id(id))
            .filter(shows);
        // The buffer float in front takes it first (ADR 0253).
        let window = (self.page_float_window(buffer).into_iter())
            .chain(kept)
            .chain(std::iter::once(self.editor.window()))
            .chain(self.editor.windows())
            .find(shows)?
            .id();
        Some((window, self.page_frame(window)?))
    }

    /// Closes the pages hidden longest while more than `[browser] hidden_pages` are hidden with
    /// their browser open; each keeps its address, to load again when shown.
    fn discard_hidden_pages(&self) {
        let most = self.configuration.hidden_pages();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let Some(cef) = &engine.cef else {
            return;
        };
        let kept = super::background::kept_unseen(&engine.pages);
        let pages = engine.pages.iter().zip(kept).map(|(page, kept)| Hidden {
            // The calendar's page stays open, to show at once, and one a session opened away
            // until first seen (ADR 0253).
            open: page.id.is_some() && !page.closing && !page.gone && !page.calendar && !kept,
            shown: page.place.is_some(),
            since: page.hidden_since,
        });
        for at in hidden_past(pages, most) {
            let page = &mut engine.pages[at];
            if let Some(id) = page.id {
                log::debug!("the browser's page {id:?} closes, hidden past [browser] hidden_pages");
                page.closing = true;
                page.discarded = true;
                cef.close(id);
            }
        }
    }

    /// `window`'s text in pixels, from the window's top left, if it shows: a tiled window's,
    /// or the buffer float's (ADR 0253).
    pub(super) fn page_frame(&self, window: WindowId) -> Option<[u32; 4]> {
        let text = match self.editor.frame().regions(window) {
            Some(regions) => regions.text,
            None => self.page_float_text(window)?,
        };
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        // On the window's own grid under cards, or the floats' (ADR 0298).
        let grid = crate::app::cards::text_grid(&self.editor, grid, (window, text));
        let rect = grid.rect(text);
        Some([rect.x, rect.y, rect.width, rect.height].map(whole_pixels))
    }

    /// Opens the page at `at` in a new view over `window`'s text, at `frame`.
    fn open_browser(&mut self, at: usize, window: WindowId, frame: [u32; 4]) {
        let Some(view) = &self.view else {
            return;
        };
        let scale = view.window.scale_factor();
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        let (Some(cef), true) = (&engine.cef, engine.ready) else {
            return;
        };
        let page = &mut engine.pages[at];
        let child = view.window.add_child_view();
        let [x, y, width, height] = frame;
        child.set_frame(x, y, width, height);
        let points = |pixels: u32| points(pixels, scale);
        let started = std::time::Instant::now();
        let size = (points(width), points(height));
        let opened = super::file_page::make_browser(cef, page, child.view_ptr(), size);
        log::info!("CEF made the page in {:?}", started.elapsed());
        let Some(id) = opened else {
            page.ended = Some("The browser made no page".into());
            return;
        };
        // CEF's view is in the child view now, and is sized with it (B1c).
        child.set_frame(x, y, width, height);
        page.id = Some(id);
        page.view = Some(child);
        // A new view has no overlay yet.
        page.dressed = None;
        page.place = Some((window, frame));
        page.hidden_since = None;
        page.discarded = false;
        engine.nudge();
    }

    /// Writes each page buffer's text and modeline where they changed: what oso knows of its
    /// page.
    pub(super) fn write_page_placeholders(&mut self) {
        self.write_page_notes();
        let state = self.browser_state();
        let texts: Vec<(BufferId, String)> = {
            let mut engine = self.browser.engine.borrow_mut();
            (engine.pages.iter_mut())
                .filter(|page| !page.gone)
                .filter_map(|page| {
                    let windows = (self.editor.windows())
                        .filter(|window| window.buffer() == page.buffer)
                        .count();
                    let text = placeholder(page, state.as_deref(), windows > 1);
                    (text != page.written).then(|| {
                        page.written.clone_from(&text);
                        (page.buffer, text)
                    })
                })
                .collect()
        };
        for (buffer, text) in texts {
            self.editor.set_page_text(buffer, &text);
            // Dim, as it shows only where the page does not.
            let mut dim = Highlights::new(text.len());
            dim.replace(0..text.len(), [(text.len(), Some(Highlight::Comment))]);
            let _ = self.editor.set_internal_highlights(buffer, dim);
        }
    }

    /// `id`'s certificate was refused (B4d): its modeline says so until it shows another address.
    pub(super) fn page_certificate_refused(&mut self, id: PageId) {
        self.with_page(id, |page| page.certificate_refused = Some(false));
    }

    /// CEF said `id` started or stopped loading.
    pub(super) fn page_loading(&mut self, id: PageId, loading: bool) {
        self.with_page(id, |page| {
            // The error page of a refused certificate ends its load; the next load ends it.
            page.certificate_refused = match (page.certificate_refused, loading) {
                (Some(_), false) => Some(true),
                (Some(true), true) => None,
                (refused, _) => refused,
            };
            page.loading = loading.then_some(0);
            page.failure_loading(loading);
            if !loading {
                page.shot.loaded();
            }
        });
    }

    /// CEF said how far `id`'s load has got.
    pub(super) fn page_progress(&mut self, id: PageId, percent: u8) {
        self.with_page(id, |page| {
            if page.loading.is_some() {
                page.loading = Some(percent);
            }
        });
    }

    /// Changes the page `id` with `change`, then its buffer's text and modeline.
    fn with_page(&mut self, id: PageId, change: impl FnOnce(&mut Page)) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) {
                change(page);
            }
        }
        self.write_page_placeholders();
    }

    /// What every page's buffer says of the browser itself, if it does not run.
    fn browser_state(&self) -> Option<String> {
        let engine = self.browser.engine.borrow();
        // The instance before still ends its browser (ADR 0296).
        let before = match engine.phase {
            Phase::Off if self.restart_holds() => self.restart_lingering(),
            Phase::Loading => engine.before_waited,
            _ => None,
        };
        if let Some(pid) = before {
            return Some(format!(
                "The browser starts once the oso before (pid {pid}) has ended."
            ));
        }
        match &engine.phase {
            Phase::Off if self.restart_holds() => {
                Some("The browser starts once the restart is over.".into())
            }
            Phase::Off | Phase::Loading | Phase::Loaded(_) => {
                Some("Starting the browser…".into())
            }
            Phase::Running => None,
            Phase::Failed(why) => Some(format!("The browser is off: {why}")),
            Phase::Ended => Some(
                "The browser ended for a restart that stayed here: it comes back once oso restarts."
                    .into(),
            ),
        }
    }

    /// CEF said `id`'s main frame shows `address`: its buffer is named after its host when that
    /// changed, and its modeline's site is CEF's own short form of it (B2c).
    pub(super) fn page_address(&mut self, id: PageId, address: String) {
        let found = {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            // Chromium's own short form of the site, its host in Unicode only where its spoof
            // checks let it (B2c); only for the schemes whose host the modeline shows.
            let web = scheme_of(&address).is_some_and(|scheme| {
                scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")
            });
            let origin = (engine.cef.as_ref())
                .filter(|_| web)
                .and_then(|cef| cef.origin_for_display(&address));
            (engine.pages.iter_mut())
                .find(|page| page.id == Some(id))
                .map(|page| {
                    page.address.clone_from(&address);
                    page.origin = origin;
                    page.changes += 1;
                    page.failure_committed();
                    (page.buffer, page.withheld)
                })
        };
        let Some((buffer, withheld)) = found else {
            return;
        };
        let name = self.page_buffer_name(&address, withheld);
        // `NAME<2>` and on are already named after it.
        let named =
            (self.editor.buffer(buffer)).is_some_and(|shown| shown.name().starts_with(&name));
        if !named {
            self.editor.rename_page_buffer(buffer, &name);
        }
        self.write_page_placeholders();
    }

    /// CEF said `id`'s title is `title`.
    pub(super) fn page_title(&mut self, id: PageId, title: String) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) {
                page.title = title;
                page.changes += 1;
            }
        }
        self.write_page_placeholders();
    }
}

/// What a page's buffer says: its title, its address without its user, how it goes, given what `state` says of
/// the browser, if it does not run, and, when it shows in more windows than one, that the
/// page shows in another.
fn placeholder(page: &Page, state: Option<&str>, elsewhere: bool) -> String {
    let title = shown_plain(&page.title);
    let address = shown_plain(&without_userinfo(&page.address));
    let mut text = String::new();
    if !title.is_empty() {
        text.push_str(&title);
        text.push('\n');
    }
    text.push_str(&address);
    text.push('\n');
    let failed = page.failure.as_ref().map(super::failures::Failure::text);
    let how = (failed.as_deref())
        .or(page.ended.as_deref())
        .or(state)
        .or_else(|| {
            (page.id.is_none() && page.discarded)
                .then_some("Closed while hidden: it loads again when shown.")
        })
        .or_else(|| (page.id.is_none()).then_some("The page opens once its buffer is shown."));
    if let Some(how) = how {
        text.push('\n');
        text.push_str(how);
        text.push('\n');
    }
    if elsewhere {
        text.push_str("\nShown in another window.\n");
    }
    text
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use std::time::{Duration, Instant};

    use super::super::background::{Hidden, hidden_past};
    use super::{Page, placeholder};
    use crate::app::browser::names::shown_text;

    #[test]
    fn the_pages_hidden_longest_close_past_the_count_and_a_shown_one_never() {
        let start = Instant::now();
        let at = |seconds| Some(start + Duration::from_secs(seconds));
        let hidden = |since| Hidden {
            open: true,
            shown: false,
            since,
        };
        // A page closed while hidden that opened again when shown, its old time still kept: it
        // is shown, so it is neither counted nor closed again.
        let reopened = Hidden {
            open: true,
            shown: true,
            since: at(0),
        };
        let pages = || [reopened, hidden(at(3)), hidden(at(1)), hidden(at(2))];
        assert_eq!(hidden_past(pages().into_iter(), 1), [2, 3]);
        assert_eq!(hidden_past(pages().into_iter(), 3), Vec::<usize>::new());
        assert_eq!(hidden_past(pages().into_iter(), 0), [2, 3, 1]);
        // Only the reopened one, with a limit of none: nothing closes.
        assert_eq!(hidden_past([reopened].into_iter(), 0), Vec::<usize>::new());
        // A page with no browser, or closing, is not counted.
        let closed = Hidden {
            open: false,
            shown: false,
            since: at(0),
        };
        assert_eq!(hidden_past([closed].into_iter(), 0), Vec::<usize>::new());
    }

    fn page(discarded: bool) -> Page {
        Page {
            buffer: Editor::default().window().buffer(),
            id: None,
            view: None,
            place: None,
            closing: false,
            gone: false,
            address: "https://example.com/".into(),
            title: "Example".into(),
            ended: None,
            failure: None,
            hidden_since: None,
            discarded,
            loading: None,
            written: String::new(),
            certificate_refused: None,
            origin: None,
            changes: 0,
            noted: None,
            shot: super::super::shots::Shot::default(),
            agent: None,
            loan: None,
            withheld: false,
            icon: super::super::favicons::PageIcon::default(),
            file: None,
            owners: Vec::new(),
            calendar: false,
            unseen: false,
            zoom: super::super::zoom::Zoomed::default(),
            dressed: None,
        }
    }

    #[test]
    fn a_page_s_text_says_where_it_is_and_how_it_goes() {
        assert_eq!(
            placeholder(&page(false), None, false),
            "Example\nhttps://example.com/\n\nThe page opens once its buffer is shown.\n"
        );
        assert_eq!(
            placeholder(&page(true), None, true),
            "Example\nhttps://example.com/\n\nClosed while hidden: it loads again when shown.\n\nShown in another window.\n"
        );
        // An address's user and password never show.
        let mut user = page(false);
        user.address = "http://user:pw@127.0.0.1:8765/a?q=1".into();
        assert_eq!(
            placeholder(&user, None, false),
            "Example\nhttp://127.0.0.1:8765/a?q=1\n\nThe page opens once its buffer is shown.\n"
        );
        // Nor does a character that hides or turns round what is read.
        let mut turned = page(false);
        turned.title = "Exam\u{200b}ple\u{202e}".into();
        turned.address = "https://example.com/\u{202e}a".into();
        assert_eq!(
            placeholder(&turned, None, false),
            "Example\nhttps://example.com/a\n\nThe page opens once its buffer is shown.\n"
        );
        // What the browser itself says comes first.
        let text = placeholder(&page(true), Some("Starting the browser…"), false);
        assert!(text.ends_with("\nStarting the browser…\n"), "{text}");
    }

    #[test]
    fn a_site_s_text_stays_on_its_line() {
        assert_eq!(shown_text("  A\ntitle\u{7}\r "), "A title");
        assert_eq!(shown_text("plain"), "plain");
    }
}
