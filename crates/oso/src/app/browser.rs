//! The browser in a pane, in the host (ADR 0206, B1d): CEF loaded off the UI thread at the first
//! page asked for, started on it when the loop is next idle, given time by the window layer's
//! pump, its pages in child views of oso's window over a window's text, and ended before oso
//! goes or an `oso-restart` hands over. For now only the dev commands open a page; page buffers
//! are B2's.
//!
//! Must not depend on: how a frame is drawn, beyond the pixels of a window's text; CEF's own
//! types, which oso's browser crate keeps.
//!
//! - The engine's state is shared with the pump's work, which runs on the main thread between
//!   the app's own calls, never inside one; neither borrows it across the other.
//! - CEF starts once per process: once it has ended, for an `oso-restart` that then stayed, the
//!   browser is off until oso restarts.
//! - A page never has the keyboard: oso claims every key from it (`native`), as the keys a page
//!   gets are B3's.

mod ending;
mod start;
mod times;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use oso_browser::{Cef, Event, PageId};
use oso_core::editor::BrowserRequest;
use oso_core::window::WindowId;
use oso_platform::window::{ChildView, Pump};

use super::App;
use super::browser_update::{BrowserInstall, BrowserUpdates, Checked, InstallEvent};

pub(super) use ending::CLOSE_LIMIT;
pub(super) use start::Loaded;

/// The longest the pump waits between calls while a page is open, as cefclient does (ADR 0206).
/// With no page, CEF is called only when it asks (B2): a call can hold the main thread 10 ms.
const PUMP_FALLBACK: Duration = Duration::from_millis(1000 / 30);

/// What a thread tells the UI thread of the browser.
#[derive(Debug)]
pub enum Told {
    /// The updater looked for a new CEF build (ADR 0206, step B7).
    Update(Checked),
    /// An install moved, or what the updater found asks about one (step B7b).
    Install(InstallEvent),
    /// The loading thread checked and loaded CEF's framework, or could not, and why.
    Loaded(Box<Result<Loaded, String>>),
    /// CEF told something.
    Cef(Event),
    /// The restart's thread is about to swap a CEF build into `oso.app`: CEF is to end first,
    /// and the answer says whether it did (B2).
    EndForSwap(std::sync::mpsc::Sender<Result<(), String>>),
}

/// The browser, as the app holds it.
pub(super) struct Browser {
    /// The updater's thread, if it started.
    pub(super) updates: Option<BrowserUpdates>,
    /// Installing a build, and asking the person first (step B7b).
    pub(super) install: BrowserInstall,
    engine: Rc<RefCell<Engine>>,
}

impl Browser {
    pub(super) fn new(updates: Option<BrowserUpdates>) -> Self {
        Self {
            updates,
            install: BrowserInstall::default(),
            engine: Rc::default(),
        }
    }
}

/// CEF's state on the UI thread.
#[derive(Default)]
struct Engine {
    phase: Phase,
    cef: Option<Cef>,
    /// The pump, while CEF runs.
    pump: Option<Pump>,
    /// The pages open, each with its view.
    pages: Vec<Shown>,
    /// The address to open once CEF runs.
    wanted: Option<String>,
    /// How long each `cef_do_message_loop_work` took (E4).
    times: times::PumpTimes,
}

/// Where CEF is in its life.
#[derive(Default)]
enum Phase {
    /// Not loaded: nothing of CEF's has been touched.
    #[default]
    Off,
    /// The loading thread checks and loads the framework.
    Loading,
    /// Loaded, to start when the loop is next idle.
    Loaded(Box<Loaded>),
    /// Started.
    Running,
    /// It could not load or start, and why. It stays off.
    Failed(String),
    /// It ended for a restart that then stayed: it cannot start again in this process.
    Ended,
}

/// A page and the view it is shown in.
struct Shown {
    id: PageId,
    /// The window whose text it covers.
    window: WindowId,
    view: ChildView,
    /// The view's place, in pixels: x, y, width, height.
    frame: [u32; 4],
    /// CEF was asked to close it.
    closing: bool,
}

impl Engine {
    /// The pump's work: lets CEF work, then takes out the views of pages that close.
    fn work(&mut self) {
        let Some(cef) = &self.cef else {
            return;
        };
        let call = self.times.starting();
        let started = std::time::Instant::now();
        cef.do_work();
        self.times.record(&call, started.elapsed());
        self.take_out_closing();
        self.keep_going();
    }

    /// While a page is open, the pump runs again within [`PUMP_FALLBACK`] even if CEF asks
    /// nothing; with none, only when CEF asks.
    fn keep_going(&self) {
        if let Some(pump) = self.pump.as_ref().filter(|_| !self.pages.is_empty()) {
            pump.schedule(PUMP_FALLBACK);
        }
    }

    /// Drops the views of the pages CEF closes, which takes them out of the window: their
    /// `OnBeforeClose` follows (E1).
    fn take_out_closing(&mut self) {
        let Some(cef) = &self.cef else {
            return;
        };
        let closing = cef.closing();
        if !closing.is_empty() {
            self.pages.retain(|shown| !closing.contains(&shown.id));
        }
    }

    /// Asks every page to close, once.
    fn close_all(&mut self) {
        if let Some(cef) = &self.cef {
            for shown in self.pages.iter_mut().filter(|shown| !shown.closing) {
                shown.closing = true;
                cef.close(shown.id);
            }
        }
    }
}

impl App {
    /// What a thread told of the browser.
    pub(super) fn browser_told(&mut self, told: Told) {
        match told {
            Told::Update(checked) => self.browser_update_checked(&checked),
            Told::Install(event) => self.browser_install_event(event),
            Told::Loaded(loaded) => self.browser_loaded(*loaded),
            Told::Cef(event) => self.cef_told(event),
            Told::EndForSwap(reply) => self.end_browser_for_swap(reply),
        }
    }

    /// After each event: what browser commands asked, of the updater, an install and CEF,
    /// and the pages' places.
    pub(super) fn sync_browser(&mut self) {
        let requests = self.editor.take_browser_requests();
        self.sync_browser_update(requests.contains(&BrowserRequest::UpdateCheck));
        self.sync_browser_install(&requests);
        for request in requests {
            match request {
                BrowserRequest::DevOpen(address) => self.open_page(address),
                BrowserRequest::DevClose => self.close_pages(),
                BrowserRequest::UpdateCheck
                | BrowserRequest::InstallQuestion
                | BrowserRequest::InstallAnswer(_)
                | BrowserRequest::RollBack => {}
            }
        }
        self.place_pages();
    }

    /// Opens `address` over the selected window, loading and starting CEF first if it has not.
    fn open_page(&mut self, address: String) {
        // Asked again here, as a command's ask is only text by the time the host takes it.
        if !crate::commands::browser_dev_address(&address) {
            self.editor
                .message("The browser opens http:, https:, data: and about:blank only");
            return;
        }
        // The instance before may still hold the profile, until it has handed over.
        if self.restart_holds() {
            self.editor
                .echo("The browser waits until the restart is over");
            return;
        }
        let mut engine = self.browser.engine.borrow_mut();
        match &engine.phase {
            Phase::Off => {
                engine.wanted = Some(address);
                engine.phase = Phase::Loading;
                drop(engine);
                start::load(
                    &self.waker,
                    self.browser.install.own(),
                    self.instance_before(),
                );
                self.editor.echo("Starting the browser…");
            }
            Phase::Loading | Phase::Loaded(_) => engine.wanted = Some(address),
            Phase::Running => {
                drop(engine);
                self.show_page(&address);
            }
            Phase::Failed(why) => {
                let said = format!("The browser is off: {why}");
                drop(engine);
                self.editor.message(said);
            }
            Phase::Ended => {
                drop(engine);
                self.editor.message(
                    "The browser ended for a restart that stayed here: it comes back once oso restarts",
                );
            }
        }
        self.request_redraw();
    }

    /// Shows `address` in a new page over the selected window, closing those before.
    fn show_page(&mut self, address: &str) {
        let window = self.editor.window().id();
        let Some(frame) = self.page_frame(window) else {
            return;
        };
        let Some(view) = &self.view else {
            return;
        };
        let scale = view.window.scale_factor();
        let mut engine = self.browser.engine.borrow_mut();
        engine.close_all();
        let child = view.window.add_child_view();
        let [x, y, width, height] = frame;
        child.set_frame(x, y, width, height);
        let points = |pixels: u32| points(pixels, scale);
        let started = std::time::Instant::now();
        let opened = engine
            .cef
            .as_ref()
            .and_then(|cef| cef.open(child.view_ptr(), points(width), points(height), address));
        log::info!("CEF made the page in {:?}", started.elapsed());
        let Some(id) = opened else {
            drop(engine);
            self.editor.message("CEF made no page");
            return;
        };
        // CEF's view is in the child view now, and is sized with it (B1c).
        child.set_frame(x, y, width, height);
        engine.pages.push(Shown {
            id,
            window,
            view: child,
            frame,
            closing: false,
        });
        engine.keep_going();
    }

    /// Closes every page: CEF says each closing, and its view goes then.
    fn close_pages(&mut self) {
        let mut engine = self.browser.engine.borrow_mut();
        engine.close_all();
        if let Some(summary) = engine.times.summary() {
            log::info!("{summary}");
        }
    }

    /// Keeps each page over its window's text, and closes one whose window has gone.
    fn place_pages(&self) {
        let mut engine = self.browser.engine.borrow_mut();
        let engine = &mut *engine;
        for shown in &mut engine.pages {
            match self.page_frame(shown.window) {
                Some(frame) if frame != shown.frame => {
                    let [x, y, width, height] = frame;
                    shown.view.set_frame(x, y, width, height);
                    shown.frame = frame;
                }
                Some(_) => {}
                None if !shown.closing => {
                    shown.closing = true;
                    if let Some(cef) = &engine.cef {
                        cef.close(shown.id);
                    }
                }
                None => {}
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

    /// What CEF told.
    fn cef_told(&mut self, event: Event) {
        match event {
            Event::Closed(page) => {
                log::debug!("the browser's page {page:?} closed");
                self.browser_closed_for_restart();
            }
            Event::RendererGone { page, why, code } => {
                log::warn!("the browser's page {page:?} lost its renderer: {why} ({code})");
                self.editor
                    .message(format!("A page's renderer ended: {why} (code {code})"));
                self.request_redraw();
            }
            // CEF starts its helpers itself (ADR 0206, "Changes to accepted ADRs"); this is
            // their line in the spawn log.
            Event::Spawned { kind, program } => {
                log::info!("oso-process-spawn: CEF starts its {kind:?} helper {program:?}");
            }
            Event::SwitchDropped(name) => {
                log::info!("the browser dropped CEF's switch {name:?}, which is not oso's");
            }
        }
    }
}

/// A length in pixels as whole pixels, none if below zero.
fn whole_pixels(length: f32) -> u32 {
    // Lengths of a window's text fit in `u32` with room to spare.
    let whole = length.max(0.0).round();
    if whole >= 4_294_967_295.0 {
        u32::MAX
    } else {
        // Checked above: whole, not negative and below `u32::MAX`.
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "checked above"
        )]
        let whole = whole as u32;
        whole
    }
}

/// `pixels` in points at `scale`.
fn points(pixels: u32, scale: f64) -> u32 {
    let points = (f64::from(pixels) / scale.max(1.0)).round();
    // Fewer points than pixels, so it fits.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "not more than `pixels`, not negative"
    )]
    let points = points as u32;
    points
}

#[cfg(test)]
mod tests {
    use super::{points, whole_pixels};

    #[test]
    fn pixels_are_whole_and_points_are_scaled() {
        assert_eq!(whole_pixels(-3.0), 0);
        assert_eq!(whole_pixels(12.6), 13);
        assert_eq!(whole_pixels(f32::MAX), u32::MAX);
        assert_eq!(points(1600, 2.0), 800);
        assert_eq!(points(801, 1.0), 801);
    }
}
