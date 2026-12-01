//! The page buffers (ADR 0206, B2): `browser-open` makes a buffer, `*web: HOST*`, shows it in
//! the selected window, and its page opens once CEF runs. After each event, each page's view is
//! put over the text of the window that shows its buffer, the selected one first, and sized to
//! it; a page shown in no window is hidden, so that it stops drawing; a buffer that was killed
//! closes its page. The buffer's text says what oso knows of the page, which shows wherever its
//! view does not.
//!
//! Must not depend on: how a frame is drawn, beyond the pixels of a window's text; CEF's own
//! types.
//!
//! - A page's title and address are a site's text: control characters become spaces before
//!   they reach a buffer, and the buffer's name takes only an address's host in ASCII.
//! - A page opens only while its buffer shows: one opened in no window waits.

use oso_browser::PageId;
use oso_core::buffer::BufferId;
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
    /// The text its buffer was last given.
    written: String,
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
        self.browser.engine.borrow_mut().pages.push(Page {
            buffer,
            id: None,
            view: None,
            place: None,
            closing: false,
            gone: false,
            address,
            title: String::new(),
            ended: None,
            written: String::new(),
        });
        self.request_redraw();
    }

    /// After each event: closes the pages of buffers that were killed, loads CEF for a page
    /// that waits, opens, places, hides and shows views, and writes each buffer's text.
    pub(in crate::app) fn sync_pages(&mut self) {
        self.close_killed_pages();
        self.start_browser_for_pages();
        self.place_pages();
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
                .map(|(at, page)| (at, self.page_place(page.buffer)))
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
                }
                (None, Some(_)) => {
                    view.set_hidden(true);
                    cef.set_hidden(id, true);
                    log::debug!("the browser's page {id:?} is shown nowhere: hidden");
                    page.place = None;
                }
                (None, None) => {}
            }
        }
    }

    /// The window that shows `buffer`, the selected one first, and its text in pixels.
    fn page_place(&self, buffer: BufferId) -> Option<Place> {
        let selected = self.editor.window();
        let window = std::iter::once(selected)
            .chain(self.editor.windows())
            .find(|window| window.buffer() == buffer)?
            .id();
        Some((window, self.page_frame(window)?))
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
        engine.keep_going();
    }

    /// Writes each page buffer's text where it changed: what oso knows of its page.
    fn write_page_texts(&mut self) {
        let state = self.browser_state();
        let texts: Vec<(BufferId, String)> = {
            let mut engine = self.browser.engine.borrow_mut();
            (engine.pages.iter_mut())
                .filter(|page| !page.gone)
                .filter_map(|page| {
                    let text = page_text(page, state.as_deref());
                    (text != page.written).then(|| {
                        page.written.clone_from(&text);
                        (page.buffer, text)
                    })
                })
                .collect()
        };
        for (buffer, text) in texts {
            self.editor.set_page_text(buffer, &text);
        }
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

/// What a page's buffer says: its title, its address, and how it goes, given what `state`
/// says of the browser, if it does not run.
fn page_text(page: &Page, state: Option<&str>) -> String {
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
        .or_else(|| (page.id.is_none()).then_some("The page opens once its buffer is shown."));
    if let Some(how) = how {
        text.push('\n');
        text.push_str(how);
        text.push('\n');
    }
    text
}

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
    use super::{buffer_name, host_of, shown_text};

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
