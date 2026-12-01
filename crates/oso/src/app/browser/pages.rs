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
//!   they reach a buffer, and the buffer's name takes only an address's host in ASCII.
//! - A page opens only while its buffer shows: one opened in no window waits.

use std::time::Instant;

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::display_map::cell::is_invisible;
use oso_core::syntax::{Highlight, Highlights};
use oso_core::window::WindowId;
use oso_platform::window::ChildView;

use super::super::App;
use super::{Phase, points, whole_pixels};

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
    /// What ended its browser, or its renderer, if anything did.
    ended: Option<String>,
    /// Since when it is shown in no window, while its browser is open.
    pub(super) hidden_since: Option<Instant>,
    /// Its browser was closed while hidden, past `[browser] hidden_pages`: it opens again when
    /// shown.
    discarded: bool,
    /// While it loads, how far, in percent.
    pub(super) loading: Option<u8>,
    /// The text its buffer was last given.
    written: String,
    /// What its modeline was last told.
    noted: String,
    /// Its snapshot, and whether its view is hidden for a float over it (B3c).
    pub(super) shot: super::shots::Shot,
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
            hidden_since: None,
            discarded: false,
            loading: None,
            written: String::new(),
            noted: String::new(),
            shot: super::shots::Shot::default(),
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

    /// The address its page shows, and its title, as a restart carries them (B2c).
    pub(super) fn carried(&self) -> (&str, &str) {
        (&self.address, &self.title)
    }
}

impl App {
    /// `browser-open`: a new page buffer for `address`, shown in the selected window; its page
    /// opens once CEF runs, which this loads the first time.
    pub(in crate::app) fn open_page(&mut self, address: String) {
        // Asked again here, as a command's ask is only text by the time the host takes it.
        if !crate::commands::browser_page_address(&address) {
            self.editor
                .message("The browser opens http:, https:, data: and about:blank only");
            return;
        }
        let buffer = self.editor.add_page_buffer(&buffer_name(&address));
        self.editor.show(buffer);
        let page = Page::new(buffer, address, String::new());
        self.browser.engine.borrow_mut().pages.push(page);
        self.request_redraw();
    }

    /// After each event: closes the pages of buffers that were killed, loads CEF for a page
    /// that waits, opens, places, hides and shows views, and writes each buffer's text.
    pub(in crate::app) fn sync_pages(&mut self) {
        self.close_killed_pages();
        self.start_browser_for_pages();
        self.place_pages();
        self.sync_page_focus();
        self.discard_hidden_pages();
        self.write_page_texts();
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
                matches!(engine.phase, Phase::Running)
                    && page.id.is_none()
                    && page.ended.is_none()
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
                (Some((_, frame)), Some((_, before))) if frame == before => {}
                (Some((window, frame)), before) => {
                    let [x, y, width, height] = frame;
                    view.set_frame(x, y, width, height);
                    log::debug!("the browser's page {id:?} shows in {window:?} at {frame:?}");
                    if before.is_none() {
                        view.set_hidden(false);
                        cef.set_hidden(id, false);
                    }
                    page.place = Some((window, frame));
                    page.hidden_since = None;
                }
                (None, Some(_)) => {
                    page.shot.forget();
                    view.set_hidden(true);
                    cef.set_hidden(id, true);
                    log::debug!("the browser's page {id:?} is shown nowhere: hidden");
                    page.place = None;
                    page.hidden_since = Some(Instant::now());
                }
                (None, None) => {}
            }
        }
    }

    /// The window whose text `buffer`'s view covers, and that text in pixels: `keeps`, the
    /// window that has the view, while it shows the buffer; otherwise the selected window if it
    /// shows it, else the first that does.
    fn page_place(&self, buffer: BufferId, keeps: Option<WindowId>) -> Option<Place> {
        let shows = |window: &&oso_core::window::Window| window.buffer() == buffer;
        let kept = keeps
            .and_then(|id| self.editor.window_by_id(id))
            .filter(shows);
        let window = (kept.into_iter())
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
        let pages = engine.pages.iter().map(|page| Hidden {
            open: page.id.is_some() && !page.closing && !page.gone,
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

    /// `window`'s text in pixels, from the window's top left, if it shows.
    fn page_frame(&self, window: WindowId) -> Option<[u32; 4]> {
        let regions = self.editor.frame().regions(window)?;
        let grid = self.view.as_ref()?.render_state.pixel_grid();
        let rect = grid.rect(regions.text);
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
        let Some(cef) = &engine.cef else {
            return;
        };
        let page = &mut engine.pages[at];
        let child = view.window.add_child_view();
        let [x, y, width, height] = frame;
        child.set_frame(x, y, width, height);
        let points = |pixels: u32| points(pixels, scale);
        let started = std::time::Instant::now();
        let opened = cef.open(
            child.view_ptr(),
            points(width),
            points(height),
            &page.address,
        );
        log::info!("CEF made the page in {:?}", started.elapsed());
        let Some(id) = opened else {
            page.ended = Some("The browser made no page".into());
            return;
        };
        // CEF's view is in the child view now, and is sized with it (B1c).
        child.set_frame(x, y, width, height);
        page.id = Some(id);
        page.view = Some(child);
        page.place = Some((window, frame));
        page.hidden_since = None;
        page.discarded = false;
        engine.keep_going();
    }

    /// Writes each page buffer's text and modeline where they changed: what oso knows of its
    /// page.
    pub(super) fn write_page_texts(&mut self) {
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
                    let text = page_text(page, state.as_deref(), windows > 1);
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

    /// Tells each page buffer's modeline its page's title, whether its address is secure and
    /// how far it has loaded, where that changed.
    fn write_page_notes(&mut self) {
        let notes: Vec<(BufferId, String)> = {
            let mut engine = self.browser.engine.borrow_mut();
            (engine.pages.iter_mut())
                .filter(|page| !page.gone)
                .filter_map(|page| {
                    let note = page_note(&page.title, &page.address, page.loading);
                    (note != page.noted).then(|| {
                        page.noted.clone_from(&note);
                        (page.buffer, note)
                    })
                })
                .collect()
        };
        for (buffer, note) in notes {
            self.editor.set_mode_note(buffer, note);
        }
    }

    /// CEF said `id` started or stopped loading.
    pub(super) fn page_loading(&mut self, id: PageId, loading: bool) {
        self.with_page(id, |page| {
            page.loading = loading.then_some(0);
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
        self.write_page_texts();
    }

    /// What every page's buffer says of the browser itself, if it does not run.
    fn browser_state(&self) -> Option<String> {
        let engine = self.browser.engine.borrow();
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
    /// changed.
    pub(super) fn page_address(&mut self, id: PageId, address: String) {
        let (buffer, name) = {
            let mut engine = self.browser.engine.borrow_mut();
            let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) else {
                return;
            };
            let name = buffer_name(&address);
            page.address = address;
            (page.buffer, name)
        };
        // `NAME<2>` and on are already named after it.
        let named =
            (self.editor.buffer(buffer)).is_some_and(|shown| shown.name().starts_with(&name));
        if !named {
            self.editor.rename_page_buffer(buffer, &name);
        }
        self.write_page_texts();
    }

    /// CEF said `id`'s title is `title`.
    pub(super) fn page_title(&mut self, id: PageId, title: String) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) {
                page.title = title;
            }
        }
        self.write_page_texts();
    }

    /// `id`'s renderer ended, and why: the page stays, blank, and its buffer says so.
    pub(super) fn page_renderer_gone(&mut self, id: PageId, why: &str) {
        {
            let mut engine = self.browser.engine.borrow_mut();
            if let Some(page) = engine.pages.iter_mut().find(|page| page.id == Some(id)) {
                page.ended = Some(format!("The page's renderer ended: {why}"));
            }
        }
        self.editor
            .message(format!("A page's renderer ended: {why}"));
        self.write_page_texts();
    }
}

/// What [`hidden_past`] reads of a page.
#[derive(Clone, Copy)]
struct Hidden {
    /// Its browser is open, and neither closing nor its buffer killed.
    open: bool,
    /// A window shows its buffer.
    shown: bool,
    /// Since when it is shown in no window.
    since: Option<Instant>,
}

/// The indexes of the pages to close so that no more than `most` stay open in no window: those
/// hidden longest. A page a window shows is never one, whatever its `since` says, so a page
/// that opens again when shown is not closed again.
fn hidden_past(pages: impl Iterator<Item = Hidden>, most: usize) -> Vec<usize> {
    let mut hidden: Vec<(Instant, usize)> = (pages.enumerate())
        .filter(|(_, page)| page.open && !page.shown)
        .filter_map(|(at, page)| Some((page.since?, at)))
        .collect();
    hidden.sort_unstable();
    let past = hidden.len().saturating_sub(most);
    hidden[..past].iter().map(|(_, at)| *at).collect()
}

/// What a page's buffer says: its title, its address, how it goes, given what `state` says of
/// the browser, if it does not run, and, when it shows in more windows than one, that the
/// page shows in another.
fn page_text(page: &Page, state: Option<&str>, elsewhere: bool) -> String {
    let title = shown_text(&page.title);
    let address = shown_text(&page.address);
    let mut text = String::new();
    if !title.is_empty() {
        text.push_str(&title);
        text.push('\n');
    }
    text.push_str(&address);
    text.push('\n');
    let how = page
        .ended
        .as_deref()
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

/// What a page buffer's modeline says after `Page`: its `title`, cleaned as a terminal's is,
/// whether its `address` is `https` or `not secure`, and, while it loads, how far.
fn page_note(title: &str, address: &str, loading: Option<u8>) -> String {
    let mut parts = Vec::new();
    let title = note_title(title);
    if !title.is_empty() {
        parts.push(title);
    }
    let scheme = address
        .split_once(':')
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    match scheme.as_deref() {
        Some("https") => parts.push("https".into()),
        Some("http" | "data") => parts.push("not secure".into()),
        _ => {}
    }
    if let Some(percent) = loading {
        parts.push(format!("loading {percent}%"));
    }
    parts.join("  ")
}

/// A site's title as a modeline takes it: no control, bidi or invisible characters, at most
/// [`NOTE_BYTES`], as `Editor::set_mode_note` asks.
fn note_title(title: &str) -> String {
    let mut out = String::new();
    let kept = title
        .chars()
        .filter(|&c| !c.is_control() && !is_invisible(c));
    for c in kept {
        if out.len() + c.len_utf8() > NOTE_BYTES {
            break;
        }
        out.push(c);
    }
    out.trim().to_owned()
}

/// The most bytes of a title a modeline is given, as of a terminal's (ADR 0120).
const NOTE_BYTES: usize = 256;

/// A site's text as a buffer shows it on one line: control characters become spaces.
fn shown_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .trim()
        .to_owned()
}

/// The name of a page buffer for `address`: `*web: HOST*` after its host in ASCII, as CEF gives
/// it, `*web: data*` and `*web: about:blank*` for those, and `*web*` when it has no such host.
fn buffer_name(address: &str) -> String {
    host_of(address).map_or_else(|| "*web*".to_owned(), |host| format!("*web: {host}*"))
}

/// The host of `address`, lowercased, without its user, its password or its port; only one of
/// ASCII letters, digits, `.`, `-` and `_`, or an IPv6 literal in brackets.
fn host_of(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once(':')?;
    match scheme.to_ascii_lowercase().as_str() {
        "data" => return Some("data".into()),
        "about" => return Some(address.to_ascii_lowercase()),
        "http" | "https" => {}
        _ => return None,
    }
    let rest = rest.strip_prefix("//")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    let host_port = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    let host = if host_port.starts_with('[') {
        &host_port[..=host_port.find(']')?]
    } else {
        host_port
            .split_once(':')
            .map_or(host_port, |(host, _)| host)
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let ipv6 = |c: char| c.is_ascii_hexdigit() || matches!(c, '[' | ']' | ':' | '.');
    let fits = host.chars().all(plain) || (host.starts_with('[') && host.chars().all(ipv6));
    (!host.is_empty() && fits).then(|| host.to_ascii_lowercase())
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use std::time::{Duration, Instant};

    use super::{
        Hidden, Page, buffer_name, hidden_past, host_of, page_note, page_text, shown_text,
    };

    #[test]
    fn a_page_s_modeline_says_its_title_whether_it_is_secure_and_how_far_it_loaded() {
        assert_eq!(
            page_note("Example", "https://example.com/", Some(40)),
            "Example  https  loading 40%"
        );
        assert_eq!(page_note("", "http://example.com/", None), "not secure");
        assert_eq!(page_note("T", "data:text/html,x", None), "T  not secure");
        assert_eq!(page_note("", "about:blank", None), "");
        // A site's bidi, invisible and control characters never reach the modeline.
        assert_eq!(
            page_note("a\u{202e}b\u{200b}c\nd", "HTTPS://x/", None),
            "abcd  https"
        );
        let long = "é".repeat(300);
        assert!(page_note(&long, "about:blank", None).len() <= 256);
    }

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
            hidden_since: None,
            discarded,
            loading: None,
            written: String::new(),
            noted: String::new(),
            shot: super::super::shots::Shot::default(),
        }
    }

    #[test]
    fn a_page_s_text_says_where_it_is_and_how_it_goes() {
        assert_eq!(
            page_text(&page(false), None, false),
            "Example\nhttps://example.com/\n\nThe page opens once its buffer is shown.\n"
        );
        assert_eq!(
            page_text(&page(true), None, true),
            "Example\nhttps://example.com/\n\nClosed while hidden: it loads again when shown.\n\nShown in another window.\n"
        );
        // What the browser itself says comes first.
        let text = page_text(&page(true), Some("Starting the browser…"), false);
        assert!(text.ends_with("\nStarting the browser…\n"), "{text}");
    }

    #[test]
    fn a_page_buffer_is_named_after_its_host_in_ascii() {
        assert_eq!(
            buffer_name("https://Example.COM/a?b#c"),
            "*web: example.com*"
        );
        assert_eq!(
            buffer_name("http://user:pw@example.com:8080/"),
            "*web: example.com*"
        );
        assert_eq!(
            buffer_name("https://xn--r8jz45g.jp/"),
            "*web: xn--r8jz45g.jp*"
        );
        assert_eq!(buffer_name("https://[::1]:8443/"), "*web: [::1]*");
        assert_eq!(buffer_name("data:text/html,<p>hi</p>"), "*web: data*");
        assert_eq!(buffer_name("about:blank"), "*web: about:blank*");
        // A host that is not ASCII waits for the one CEF gives.
        assert_eq!(buffer_name("https://例え.jp/"), "*web*");
        assert_eq!(host_of("https:///path"), None);
        assert_eq!(host_of("https://a b/"), None);
        assert_eq!(
            host_of("https://evil.com\\@good.com/"),
            Some("evil.com".into())
        );
        assert_eq!(host_of("file:///etc"), None);
    }

    #[test]
    fn a_site_s_text_stays_on_its_line() {
        assert_eq!(shown_text("  A\ntitle\u{7}\r "), "A title");
        assert_eq!(shown_text("plain"), "plain");
    }
}
