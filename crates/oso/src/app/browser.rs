//! The browser in a pane, in the host (ADR 0206): CEF loaded off the UI thread at the first
//! page asked for, started on it when the loop is next idle, given time by the window layer's
//! pump, its pages in buffers of their own (`pages`, B2), each in a child view of oso's window
//! over the text of the window that shows it, and ended before oso goes or an `oso-restart`
//! swaps a build in.
//!
//! Must not depend on: how a frame is drawn, beyond the pixels of a window's text; CEF's own
//! types, which oso's browser crate keeps.
//!
//! - The engine's state is shared with the pump's work, which runs on the main thread between
//!   the app's own calls, never inside one; neither borrows it across the other.
//! - CEF starts once per process: once it has ended, for an `oso-restart` that then stayed, the
//!   browser is off until oso restarts.
//! - While a float covers part of a page's view, the view is hidden and oso draws the page's
//!   snapshot under the float (`shots`, B3c).
//! - A page has the keyboard while the selected window shows it and nothing of oso's reads
//!   keys; oso takes its own keys from it first (`input`, B3a).
//! - An address or words to search for are read with the history as their completion
//!   (`address`, B4a), and each address a person's page shows goes in the history
//!   (`history`), never shown to agents.
//! - Only oso's extensions load, verified and unpacked afresh at each start, and their pages
//!   open by `browser-extension` (`extensions`, B5).
//! - Link hints label a page's links in a world of oso's own in it, and follow the one typed
//!   (`hints`, B4b), a page's text is read there into a buffer of its own (`text`, B4c), and
//!   a find marks what matches a string typed in a prompt (`find`, "Find in a page"), all
//!   through `world`'s calls, which make the world and await its answers.
//! - jejeje's submit fills an AtCoder task's submit page in the page's own world, and leaves its
//!   submit button to the person (`submit`, ADR 0227).
//! - The sites `[browser] brave_sites` lists open in Brave, as does a page with `&` (`brave`,
//!   B4f).
//! - What a page is refused, a scheme, a certificate, a permission or a new tab, is said once a
//!   load (`refusals`, B4d), and its downloads go where `downloads` says.
//! - An agent opens pages of its own through the channel, in a request context of its own, and
//!   reads their text and their tree (`agent`, B6a); they are never in the history.

mod address;
mod agent;
mod ahead;
mod area_file;
mod background;
mod bookmarks;
mod brave;
mod calendar;
mod carried;
mod downloads;
mod ending;
mod extension_list;
mod extensions;
mod failures;
mod favicons;
mod file_page;
mod find;
mod hints;
mod history;
mod input;
mod leave;
pub(super) mod names;
mod other;
mod own;
mod owners;
mod page_list;
mod pages;
mod pixels;
mod popups;
mod probe;
mod profile;
mod pump;
mod questions;
mod refusals;
mod saved_pages;
mod shots;
mod sites;
mod start;
mod submit;
mod text;
mod times;
mod tld;
mod version;
mod visits;
mod world;
mod zoom;
mod zoom_file;

use std::cell::RefCell;
use std::rc::Rc;

use oso_browser::{Cef, Event, PageId, update};
use oso_core::editor::BrowserRequest;
use oso_platform::window::Pump;

use super::App;
use super::browser_update::{BrowserInstall, BrowserUpdates, InstallEvent, Looked, Mark};

pub(super) use ending::RESTART_CLOSE_LIMIT;
use pages::Page;
use pixels::{points, whole_pixels};
pub(super) use sites::Label;
pub(super) use start::Loaded;
pub(super) use version::{Bundle, read_bundle};

/// How the echo area says what a page or Brave opens: `Shown`, as the browser's own commands
/// say it, or `Withheld`, out of what the channel reads, for an address out of a buffer withheld
/// from agents, as a native session's reply (ADR 0198).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Echo {
    Shown,
    Withheld,
}

/// What a thread tells the UI thread of the browser.
#[derive(Debug)]
pub enum Told {
    /// The updater looked for a new CEF build (ADR 0206, step B7), new versions of the extensions
    /// (B5) and, in a dist, a newer dist (ADR 0212).
    Update(Box<Looked>),
    /// How far the updater is with a build it fetches, or that it fetches none now (ADR 0212).
    Progress(Option<update::Progress>),
    /// The updater's thread ended.
    UpdaterEnded,
    /// An install moved, or what the updater found asks about one (step B7b).
    Install(InstallEvent),
    /// The loading thread checked and loaded CEF's framework, or could not, and why.
    Loaded(Box<Result<Loaded, String>>),
    /// The loading thread still waits for the instance before, this process id, to go.
    WaitsForBefore(u32),
    /// CEF told something.
    Cef(Event),
    /// A page's snapshot was read and decoded (B3c).
    Shot(Box<shots::Decoded>),
    /// A thread checked a file given to a page's chooser (B4e).
    FileChecked(questions::files::Checked),
    /// A thread chose a place for a download, or could not (B4d).
    DownloadPlaced(downloads::Placed),
    /// A page's text was read and built, or why it could not be (B4c).
    PageText(Result<Box<text::Built>, &'static str>),
    /// An agent's page's text or tree was read and shaped, or why it could not be (B6a).
    AgentRead(Box<agent::Done>),
    /// A site's page opened in Brave, or did not, as the echo area says it (B4f), and how.
    Brave { said: String, echo: Echo },
    /// The person's own extensions' packages, verified, each by its name (ADR 0311, O3).
    OwnVerified(Vec<(String, Result<(), String>)>),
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
    /// The mark that turns while an update goes on.
    pub(super) update_mark: Mark,
    engine: Rc<RefCell<Engine>>,
    /// `C-q` came in a page: the next key goes to it as it is.
    quoted: bool,
    /// The addresses the person's pages showed (B4a).
    history: history::History,
    /// The person's pages, kept over a quit (ADR 0253).
    saved: saved_pages::SavedPages,
    /// The page whose address prompt is open, for `browser-go`'s answer (B4a).
    reading_for: Option<oso_core::buffer::BufferId>,
    /// Link hints that are up, or on their way (B4b).
    hinting: Option<hints::Hinting>,
    /// A find in a page under way ("Find in a page").
    finding: Option<find::Finding>,
    /// The sessions a find asked for in frames of other processes whose answers had not come
    /// when its frames went: each is ended once it comes (ADR 0313).
    late_attaches: Vec<(PageId, u32)>,
    /// jejeje's submit under way, and each extension's language picked last (ADR 0227).
    submits: submit::Submits,
    /// A page's text on its way, the pages' text buffers with their links, and how many
    /// readings began, so that only the newest's text is put in (B4c).
    text_reading: Option<text::Reading>,
    texts: Vec<text::Shown>,
    text_generation: u64,
    /// A page's field being left, as `ESC` or `C-g` asked (ADR 0313).
    leaving: Option<world::Calls<leave::Step>>,
    /// Downloads on their way, and what was refused each page since its last load (B4d).
    downloads: Vec<downloads::Download>,
    /// `*Downloads*` while its float is open (ADR 0313).
    download_list: Option<downloads::list::DownloadList>,
    refused: Vec<refusals::Refused>,
    /// What pages asked the person (B4e).
    questions: questions::PageQuestions,
    /// When a page's site last opened in Brave (B4f).
    brave_sent: Option<std::time::Instant>,
    /// The person's last key, input method event, wheel turn or mouse button, which holds
    /// CEF's start back (B5c).
    input_at: Option<std::time::Instant>,
    /// What agents' pages wait for, and what was read of them (B6a).
    agent: agent::AgentWork,
    /// The list of the open pages, while its float shows.
    page_list: Option<page_list::PageList>,
    /// Starting CEF ahead of the first page ("Starting ahead").
    ahead: ahead::Ahead,
    /// The browser area's width, remembered on disk (ADR 0234).
    area_file: area_file::AreaFile,
    /// The person's bookmarks, and `*Bookmarks*` while it shows (ADR 0253).
    bookmarks: bookmarks::Bookmarks,
    /// What `oso-version` says.
    versions: version::Versions,
    /// The person's own extensions, as `config.toml` names them and the person let in (ADR 0311).
    own: own::OwnExtensions,
    /// The zoom kept per site (ADR 0313, "Zoom").
    zooms: zoom::SiteZooms,
}

impl Browser {
    pub(super) fn new(updates: Option<BrowserUpdates>) -> Self {
        // Never a test's: it must not touch the person's state directory.
        let directory = (!cfg!(test))
            .then(oso_platform::privacy::state_dir)
            .flatten()
            .map(|state| state.join("browser"));
        Self {
            updates,
            install: BrowserInstall::default(),
            update_mark: Mark::default(),
            engine: Rc::default(),
            quoted: false,
            history: history::History::start(directory.clone()),
            saved: saved_pages::SavedPages::start(directory.clone()),
            reading_for: None,
            hinting: None,
            finding: None,
            late_attaches: Vec::new(),
            submits: submit::Submits::default(),
            text_reading: None,
            texts: Vec::new(),
            text_generation: 0,
            leaving: None,
            downloads: Vec::new(),
            download_list: None,
            refused: Vec::new(),
            questions: questions::PageQuestions::default(),
            brave_sent: None,
            input_at: None,
            agent: agent::AgentWork::new(directory.clone()),
            own: own::OwnExtensions::new(directory),
            page_list: None,
            ahead: ahead::Ahead::new(),
            // Never a test's either.
            area_file: area_file::AreaFile::start(
                (!cfg!(test))
                    .then(oso_platform::privacy::state_dir)
                    .flatten(),
            ),
            // Never a test's either.
            bookmarks: bookmarks::Bookmarks::start(
                (!cfg!(test))
                    .then(oso_platform::privacy::state_dir)
                    .flatten()
                    .map(|state| state.join("browser")),
            ),
            versions: version::Versions::default(),
            // Never a test's either.
            zooms: zoom::SiteZooms::start(
                (!cfg!(test))
                    .then(oso_platform::privacy::state_dir)
                    .flatten()
                    .map(|state| state.join("browser")),
            ),
        }
    }
}

/// CEF's state on the UI thread.
#[derive(Default)]
struct Engine {
    phase: Phase,
    /// While loading: the instance before, which the loading thread still waits for (ADR 0296).
    before_waited: Option<u32>,
    cef: Option<Cef>,
    /// The pump, while CEF runs.
    pump: Option<Pump>,
    /// The page buffers' pages, those CEF has a browser for and those it has not yet.
    pages: Vec<Page>,
    dress: pages::Dress,
    /// How long each `cef_do_message_loop_work` took (E4).
    times: times::PumpTimes,
    /// How long the pump may wait for its next call while a page is open (B2).
    fallback: pump::Fallback,
    /// The page oso gave the keyboard, if any (B3a).
    focus: Option<PageId>,
    /// The extensions this start of CEF loaded, kept from removal while it runs (B5).
    extensions: oso_browser::extensions::Prepared,
    /// CEF's context is ready, so pages may be made: one made before it, while the extensions
    /// load, never loaded its first address (B5).
    ready: bool,
    /// The hidden view set aside for a page's next new window, while CEF runs (B4e-2).
    popup_spare: Option<oso_platform::window::ChildView>,
    /// Every page was asked to close, for an exit or a restart: until the restart stays, no page
    /// gets a browser ([`Engine::makes_pages`]), and a new window that comes is closed, not shown.
    pages_stopped: bool,
    /// The sites CEF was last told go to Brave (B4f).
    brave_sites: Option<Vec<String>>,
    /// How long this start of CEF took, until its context is ready (B5c).
    starting: Option<start::Spans>,
    /// The profile CEF runs with, whose records of the pages go once it ends.
    profile: Option<std::path::PathBuf>,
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

impl Engine {
    /// CEF closed `id`: its page has no browser any more, and goes with a buffer that has. The
    /// buffer of a page that closed by itself, which oso did not ask, as a new window does with
    /// `window.close()` (B4e-2).
    fn closed(&mut self, id: PageId) -> Option<oso_core::buffer::BufferId> {
        let mut itself = None;
        if let Some(page) = self.pages.iter_mut().find(|page| page.id == Some(id)) {
            if !page.closing && !page.gone {
                itself = Some(page.buffer);
            }
            page.id = None;
            page.view = None;
            page.closing = false;
            page.hidden_since = None;
            page.loading = None;
            page.shot.forget();
        }
        self.pages.retain(|page| page.id.is_some() || !page.gone);
        itself
    }
}

impl App {
    /// What a thread told of the browser.
    pub(super) fn browser_told(&mut self, told: Told) {
        match told {
            Told::Update(looked) => self.browser_update_checked(&looked),
            Told::Progress(progress) => self.browser_update_progressed(progress),
            Told::UpdaterEnded => self.browser_updater_ended(),
            Told::Install(event) => self.browser_install_event(event),
            Told::Loaded(loaded) => self.browser_loaded(*loaded),
            Told::WaitsForBefore(pid) => self.browser.engine.borrow_mut().before_waited = Some(pid),
            Told::Cef(event) => {
                // CEF is at work: the pump's fallback is short again (B2).
                if let Ok(mut engine) = self.browser.engine.try_borrow_mut() {
                    engine.nudge();
                }
                self.cef_told(event);
            }
            Told::Shot(decoded) => self.page_shot_decoded(*decoded),
            Told::PageText(built) => self.page_text_built(built.map(|built| *built)),
            Told::AgentRead(done) => self.agent_read_done(*done),
            Told::DownloadPlaced(placed) => self.download_placed(placed),
            Told::FileChecked(checked) => self.page_file_checked(checked),
            Told::EndForSwap(reply) => self.end_browser_for_swap(reply),
            Told::OwnVerified(verified) => self.own_extensions_verified(&verified),
            Told::Brave { said, echo } => {
                self.echo_as(echo, said);
                self.request_redraw();
            }
        }
    }

    /// After each event: the browser area's width to remember (ADR 0234), what browser
    /// commands asked, of the updater, an install and CEF, and the pages' places.
    pub(super) fn sync_browser(&mut self) {
        self.remember_area_share();
        let requests = self.editor.take_browser_requests();
        self.sync_browser_update(requests.contains(&BrowserRequest::UpdateCheck));
        self.sync_browser_install(&requests);
        for request in requests {
            match request {
                BrowserRequest::AddressPrompt { .. }
                | BrowserRequest::Open(_)
                | BrowserRequest::Go { .. }
                | BrowserRequest::ClearHistory => self.address_request(request),
                BrowserRequest::ExtensionPrompt | BrowserRequest::ExtensionPage(_) => {
                    self.extension_request(request);
                }
                BrowserRequest::ExtensionList => self.list_extensions(),
                BrowserRequest::ExtensionsReload => self.reload_own_extensions(),
                BrowserRequest::Hints { .. }
                | BrowserRequest::HintKey(_)
                | BrowserRequest::HintBack
                | BrowserRequest::HintCancel => self.hint_request(request),
                BrowserRequest::Find { .. }
                | BrowserRequest::FindStep { .. }
                | BrowserRequest::FindDone(_) => self.find_request(request),
                BrowserRequest::PageAnswer { .. } => self.question_answered(request),
                BrowserRequest::PageText(_) | BrowserRequest::FollowPageLink { .. } => {
                    self.text_request(request);
                }
                BrowserRequest::Reload(_)
                | BrowserRequest::Stop(_)
                | BrowserRequest::Back(_)
                | BrowserRequest::Forward(_)
                | BrowserRequest::Scroll { .. }
                | BrowserRequest::CopyAddress(_)
                | BrowserRequest::Edit { .. }
                | BrowserRequest::QuoteNext => self.page_request(&request),
                BrowserRequest::Zoom { page, by } => self.zoom_page(page, by),
                BrowserRequest::LeaveField(buffer) => self.leave_field_of(buffer),
                BrowserRequest::OpenInBrave(buffer) => self.page_in_brave(buffer),
                BrowserRequest::Lend(_)
                | BrowserRequest::EndLoan(_)
                | BrowserRequest::LendTo(_)
                | BrowserRequest::LendConfirmed => self.lend_request(request),
                BrowserRequest::AgentSitesPrompt
                | BrowserRequest::ForgetAgentSite(_)
                | BrowserRequest::ShowSitesPrompt
                | BrowserRequest::ForgetShowSite(_) => self.agent_sites_request(request),
                BrowserRequest::ListPages { all } => self.list_pages(all),
                BrowserRequest::OwnPage(buffer) => self.own_page(buffer, self.front_side()),
                BrowserRequest::PageKilled(buffer) => self.refill_away_areas(buffer),
                BrowserRequest::Bookmark(buffer) => self.bookmark_page(buffer),
                BrowserRequest::ListBookmarks => self.list_bookmarks(),
                BrowserRequest::BookmarkDeleteConfirmed => self.bookmark_delete_confirmed(),
                BrowserRequest::ListDownloads => self.list_downloads(),
                BrowserRequest::CancelDownload => self.cancel_download_asked(),
                BrowserRequest::Calendar => self.toggle_calendar(),
                BrowserRequest::Version { insert } => self.version_request(insert),
                BrowserRequest::PageList(act) => self.page_list_act(act),
                BrowserRequest::UpdateCheck
                | BrowserRequest::InstallQuestion
                | BrowserRequest::InstallAnswer(_)
                | BrowserRequest::RollBack
                | BrowserRequest::RollBackQuestion => {}
            }
        }
        self.sync_pages();
        self.sync_hints();
        self.sync_find();
        self.sync_page_texts();
        self.sync_submission();
        self.sync_questions();
        self.settle_page_list();
        self.sync_saved_pages();
        self.settle_bookmark_list();
        self.settle_download_list();
    }

    /// Loads CEF if a page waits for it and nothing holds it back. Says nothing: each page's
    /// buffer says how the browser goes.
    fn start_browser_for_pages(&mut self) {
        let waiting = {
            let engine = self.browser.engine.borrow();
            matches!(engine.phase, Phase::Off) && engine.pages.iter().any(|page| !page.gone)
        };
        // The instance before may still hold the profile, until it has handed over.
        if !waiting || self.restart_holds() {
            return;
        }
        // Nor before the person said whether their own extensions may load (ADR 0311).
        let Some(own) = self.own_extensions_ready(true) else {
            return;
        };
        // Pages carried over a restart and shown nowhere load it as if ahead: it says nothing.
        let wanted = self.browser_wanted_now();
        self.browser.ahead.silent = !wanted;
        self.browser.engine.borrow_mut().phase = Phase::Loading;
        start::load(
            &self.waker,
            std::time::Instant::now(),
            self.browser.install.own(),
            self.instance_before(),
            start::Extensions {
                names: self.configuration.browser_extensions().to_vec(),
                own,
            },
        );
        if wanted {
            self.editor.echo("Starting the browser…");
        }
    }

    /// A load of `page` started or ended: what waits on the page goes with its document.
    fn page_load_told(&mut self, page: PageId, loading: bool) {
        self.page_loading(page, loading);
        self.agent_page_loading(page, loading);
        self.submit_page_loads(page, loading);
        self.remember_visit(page);
        if loading {
            self.hints_page_loads(page);
            self.find_page_loads(page);
            self.text_page_loads(page);
            self.leave_page_loads(page);
            self.browser.refused.retain(|refused| refused.page != page);
        }
    }

    /// What CEF told.
    fn cef_told(&mut self, event: Event) {
        match event {
            Event::Closed(page) => {
                log::debug!("the browser's page {page:?} closed");
                let itself = self.browser.engine.borrow_mut().closed(page);
                self.questions_page_closed(page);
                if let Some(buffer) = itself {
                    self.page_closed_itself(buffer);
                }
                self.browser_closed_for_restart();
            }
            Event::RendererGone { page, why, code } => {
                log::warn!("the browser's page {page:?} lost its renderer: {why} ({code})");
                self.page_renderer_gone(page, &format!("{why} (code {code})"));
            }
            Event::Address { page, address } => self.page_moved_to(page, address),
            Event::Opened { address } => self.extension_opened(address),
            Event::Title { page, title } => {
                self.page_title(page, title);
                self.retitle_visit(page);
            }
            Event::Loading { page, loading } => self.page_load_told(page, loading),
            event @ Event::LoadFailed { .. } => self.page_load_failed(event),
            Event::Progress { page, percent } => self.page_progress(page, percent),
            Event::Answered { page, id, answer } => {
                // A hint's answer, else a find's, else a page text's, else a leaving's, else a
                // submit's, else an agent's, else a snapshot's.
                let answer = self
                    .hint_answered(page, id, answer)
                    .or_else(|answer| self.find_answered(page, id, answer))
                    .or_else(|answer| self.text_answered(page, id, answer))
                    .or_else(|answer| self.leave_answered(page, id, answer))
                    .or_else(|answer| self.submit_answered(page, id, answer))
                    .or_else(|answer| self.agent_answered(page, id, answer));
                if let Err(answer) = answer {
                    self.page_captured(page, id, answer);
                }
            }
            // CEF starts its helpers itself (ADR 0206, "Changes to accepted ADRs"); this is
            // their line in the spawn log.
            Event::Spawned { kind, program } => {
                log::info!("oso-process-spawn: CEF starts its {kind:?} helper {program:?}");
            }
            Event::Refused { page, refusal } => self.refused_told(page, &refusal),
            Event::Escaped(page) => self.page_escaped(page),
            event @ Event::AgentRefused { .. } => self.agent_page_refused(event),
            Event::AgentReady => self.sync_pages(),
            event @ (Event::FaviconAddresses { .. } | Event::Favicon { .. }) => {
                self.favicon_told(event);
            }
            event @ Event::Dialog { .. } => self.page_question_told(event),
            event @ (Event::DialogsReset(_) | Event::ChooserReset(_)) => {
                self.page_question_told(event);
            }
            event @ Event::Auth { .. } => self.page_question_told(event),
            event @ Event::FileChooser { .. } => self.page_question_told(event),
            Event::Download { page, id, state } => self.page_download(page, id, state),
            Event::Popup {
                opener,
                page,
                address,
                foreground,
            } => self.page_popup(opener, page, address, foreground),
            Event::BraveSite {
                page,
                address,
                gesture,
            } => self.page_brave_site(page, &address, gesture),
            Event::SwitchDropped(name) => {
                log::info!("the browser dropped CEF's switch {name:?}, which is not oso's");
            }
            Event::ContextReady => {
                let mut engine = self.browser.engine.borrow_mut();
                engine.ready = true;
                match engine.starting.take() {
                    Some(spans) => log::info!("CEF's context is ready: {}", spans.ready()),
                    None => log::info!("CEF's context is ready"),
                }
                drop(engine);
                self.sync_pages();
            }
        }
        self.request_redraw();
    }
}

impl App {
    /// The main frame of `id` shows `address`: its questions go, and so does its loan to an
    /// agent if it is at another site (B6c).
    fn page_moved_to(&mut self, id: PageId, address: String) {
        self.questions_page_moved(id);
        self.loan_moved(id, &address);
        self.zoom_page_moved(id, &address);
        self.page_address(id, address);
    }
}
