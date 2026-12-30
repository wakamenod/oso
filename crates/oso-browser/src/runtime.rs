//! Starting CEF, giving it time, its pages, and ending it (ADR 0206, B1d), on the main
//! thread: `Framework::initialize` once the framework is loaded, `Cef::do_work` when the window
//! layer's pump says, pages opened in a child view of oso's window and closed, and
//! `Cef::shutdown` once every page has closed.
//!
//! Must not depend on: `crate`, the root, which only wires.
//!
//! What oso fixes is fixed here, and the caller gives only paths: the sandbox on, an external
//! message pump, no remote debugging port, no command line of oso's (the handlers' switch list
//! stands for it), the log at warning level, popups refused, and every helper from oso's
//! bundle. The browser process loads no code but the framework `Framework::load` checked: the
//! helpers' paths are only given to CEF, which starts them, and they load their own.

use std::cell::Cell;
use std::ffi::{CString, c_char, c_int, c_void};
use std::marker::PhantomData;
use std::os::unix::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Mutex;
use std::time::Duration;

mod agent;
mod downloads;
pub(crate) mod edit;
mod favicons;
mod files;
mod navigate;
mod questions;
mod scroll;
mod zoom;

use crate::capi::{
    CEF_RUNTIME_STYLE_ALLOY, LOGSEVERITY_WARNING, STATE_DISABLED, cef_browser_host_t,
    cef_browser_settings_t, cef_browser_t, cef_client_t, cef_dev_tools_message_observer_t,
    cef_download_image_callback_t, cef_main_args_t, cef_request_context_t, cef_settings_t,
    cef_window_info_t,
};
use crate::devtools::{self, Request};
use crate::handlers::{self, Browser, Event, Hooks, PageId, Pages, Registration, give_back, id_of};
use crate::loader::{FRAMEWORK, Framework};
use crate::strings::CefText;
use crate::table::Table;

/// The helper app for the GPU process and utilities, in `Contents/Frameworks` (B1b).
const HELPER: &str = "oso Helper.app/Contents/MacOS/oso Helper";
/// The helper app for renderers, which need `allow-jit` (E1).
const RENDERER_HELPER: &str = "oso Helper (Renderer).app/Contents/MacOS/oso Helper (Renderer)";

/// CEF's exit code when another process runs it on the same profile, which it told instead
/// (E7).
const ALREADY_RUNNING: i32 = 24;

/// The most UTF-16 units of a site's short form read from CEF: a host is at most 253 bytes in
/// ASCII, and its Unicode form no longer.
const ORIGIN_UNITS: usize = 512;

/// The keychain item that holds the key of the profile's cookies (ADR 0206, Q2): oso's own,
/// never Chromium's, which a Chromium installed beside would share.
const KEYCHAIN_SERVICE: &str = "oso Browser Safe Storage";
/// Its account.
const KEYCHAIN_ACCOUNT: &str = "oso";

/// Where CEF finds and keeps things, and which key it keeps cookies with. Everything else is
/// oso's to fix.
#[derive(Clone, Debug)]
pub struct Settings {
    /// `oso.app`, whose `Contents/Frameworks` holds the framework and the helper apps.
    pub app: PathBuf,
    /// The profile: CEF's root cache path and cache path (`browser/profile/` with the
    /// keychain's key, `browser/profile-mock/` with the mock's).
    pub profile: PathBuf,
    /// CEF's log (`browser/log/cef.log`), at warning level.
    pub log_file: PathBuf,
    /// The key the profile's cookies are encrypted with.
    pub keychain: Keychain,
    /// The extensions to load (step B5), each its ID and the directory it was unpacked in for
    /// this start; no other extension loads.
    pub extensions: Vec<(String, PathBuf)>,
}

/// The key CEF encrypts a profile's cookies with (ADR 0206, Q2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keychain {
    /// CEF's mock keychain: a fixed key, and nothing read from or written to the person's
    /// keychain. Dev builds, checks and scratch state directories use it.
    Mock,
    /// A key in the person's keychain, in oso's own item, which CEF makes on first use. Only
    /// the person's installed, signed oso uses it.
    Own,
}

/// Why CEF did not start.
#[derive(Debug)]
pub enum InitError {
    /// A path is not UTF-8, as CEF needs, or holds a NUL byte, or the framework checked is not
    /// the one in `Settings::app`.
    Path(PathBuf),
    /// The framework lacks a function oso calls.
    Functions,
    /// `cef_initialize` refused, with CEF's exit code.
    Refused(i32),
}

impl std::fmt::Display for InitError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Path(path) => write!(f, "CEF cannot take the path {}", path.display()),
            Self::Functions => f.write_str("CEF's framework lacks a function oso calls"),
            Self::Refused(code) if *code == ALREADY_RUNNING => f.write_str(
                "another oso runs the browser on this state directory's profile, which is one process's",
            ),
            Self::Refused(code) => write!(f, "CEF did not start (exit code {code})"),
        }
    }
}

impl std::error::Error for InitError {}

/// CEF, started, on the main thread only.
pub struct Cef {
    hooks: &'static Hooks,
    client: *mut cef_client_t,
    /// The observer of pages' DevTools answers, registered with a page at its first message.
    observer: *mut cef_dev_tools_message_observer_t,
    /// The callback every icon's download ends in.
    favicon: *mut cef_download_image_callback_t,
    /// The id of oso's next DevTools message.
    next_id: Cell<c_int>,
    /// The agent's client and its context's handler (B6a).
    agent: handlers::agent::AgentObjects,
    /// Neither `Send` nor `Sync`: CEF's browser process runs on the main thread.
    _main_thread: PhantomData<*const ()>,
}

impl Framework {
    /// Starts CEF over this framework. It takes 40 to 70 ms (E9). `schedule` is asked, from any
    /// thread, to call [`Cef::do_work`] after a delay: by CEF, and with none whenever oso gives
    /// CEF work through [`Cef`], which CEF may not ask for (ADR 0206, B2); `events` is told what
    /// CEF did, from any thread.
    ///
    /// # Safety
    ///
    /// CEF's browser process is the main thread's, and starts once per process: this is called
    /// on the main thread, once the app's `NSApp` is oso's (`oso_platform::window`'s
    /// `OsoApplication`), and never again in the process, even after CEF has ended or this
    /// failed.
    ///
    /// # Errors
    ///
    /// Why CEF did not start.
    pub unsafe fn initialize(
        self,
        settings: &Settings,
        schedule: impl Fn(Duration) + Send + Sync + 'static,
        events: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Cef, InitError> {
        let table = Table::find(&self.library).ok_or(InitError::Functions)?;
        let frameworks = settings.app.join("Contents/Frameworks");
        // CEF is told to use the framework that was checked, and no other.
        if self.bundle != frameworks.join(FRAMEWORK) {
            return Err(InitError::Path(self.bundle));
        }
        let renderer = text(&frameworks.join(RENDERER_HELPER))?;
        let paths = Paths {
            keychain_service: CefText::new(KEYCHAIN_SERVICE),
            keychain_account: CefText::new(KEYCHAIN_ACCOUNT),
            helper: text(&frameworks.join(HELPER))?,
            framework: text(&frameworks.join(FRAMEWORK))?,
            app: text(&settings.app)?,
            profile: text(&settings.profile)?,
            log_file: text(&settings.log_file)?,
        };
        let args = main_args(&settings.app)?;
        let extensions = extension_list(&settings.extensions)?;
        let hooks: &'static Hooks = Box::leak(Box::new(Hooks {
            table,
            schedule: Box::new(schedule),
            events: Box::new(events),
            renderer,
            mock_keychain: settings.keychain == Keychain::Mock,
            extensions,
            extension_ids: settings
                .extensions
                .iter()
                .map(|(id, _)| id.clone())
                .collect(),
            pages: Mutex::new(Pages::default()),
            files: handlers::files::FilePages::default(),
            prediction_off: std::sync::atomic::AtomicBool::new(false),
        }));
        let handlers = handlers::make(hooks);
        let cef_settings = paths.settings();
        // SAFETY: the arguments, the settings' strings (borrowed from `paths`) and the app live
        // over the call; CEF copies what it keeps, and the app lives for good. The Windows
        // sandbox information is null on macOS.
        let started =
            unsafe { (table.initialize)(&args, &cef_settings, handlers.app, std::ptr::null_mut()) };
        if started == 0 {
            // SAFETY: a plain call, after `cef_initialize` returned.
            return Err(InitError::Refused(unsafe { (table.get_exit_code)() }));
        }
        // SAFETY: CEF has started, and the task is the one `make` made over this table. If
        // CEF refused it, calls with no task waiting take 10 ms, as before (B2).
        let _ = unsafe { handlers::far::post(&hooks.table, handlers.far) };
        Ok(Cef {
            hooks,
            client: handlers.client,
            observer: handlers.observer,
            favicon: handlers.favicon,
            next_id: Cell::new(1),
            agent: handlers.agent,
            _main_thread: PhantomData,
        })
    }
}

impl Cef {
    /// Lets CEF do the work it has, as the pump asks. Pages' life events come during it.
    pub fn do_work(&self) {
        // SAFETY: CEF started on this thread, the main one, which `Cef` never leaves.
        unsafe { (self.hooks.table.do_message_loop_work)() };
        self.icons_due();
    }

    /// `address`'s site as Chromium shows it for a person to judge it by (ADR 0206, B2c):
    /// `scheme://host[:port]`, with no user, no password, no default port and, for a standard
    /// scheme, no path; its host in Unicode only where Chromium's spoof checks find it safe, else
    /// in punycode. `None` if CEF said nothing, or more than a site takes. The text is CEF's, to
    /// be checked as a site's.
    pub fn origin_for_display(&self, address: &str) -> Option<String> {
        let ours = CefText::new(address);
        let string = ours.as_cef();
        // SAFETY: CEF started on this thread, the main one; `string` borrows `ours`, which
        // outlives the call, and CEF only reads it.
        let shown = unsafe { (self.hooks.table.format_url_for_security_display)(&string) };
        // SAFETY: CEF gave it to be freed by its taker, which this is, once. One unit more than
        // is kept tells one that was cut, whose host would have lost its end.
        let shown = unsafe { crate::strings::take_cut(&self.hooks.table, shown, ORIGIN_UNITS + 1) };
        let units = shown.encode_utf16().count();
        (units > 0 && units <= ORIGIN_UNITS).then_some(shown)
    }

    /// Opens `address` in a new page, a view CEF puts in `parent` (an `NSView *` of oso's
    /// window, which must outlive the page's close) at its top left, `width` x `height` points.
    /// `None` if CEF made no page.
    pub fn open(
        &self,
        parent: NonNull<c_void>,
        width: u32,
        height: u32,
        address: &str,
    ) -> Option<PageId> {
        // No extra information and the global request context.
        self.make_page(parent, (width, height), address, self.client, None, true)
    }

    /// Opens `address` in a new page of `client`'s, in `context` or the global request context,
    /// a view CEF puts in `parent` at its top left, `width` x `height` points; with no script
    /// at all unless `scripts`, for its whole life.
    fn make_page(
        &self,
        parent: NonNull<c_void>,
        (width, height): (u32, u32),
        address: &str,
        client: *mut cef_client_t,
        context: Option<NonNull<cef_request_context_t>>,
        scripts: bool,
    ) -> Option<PageId> {
        self.gave_work();
        // SAFETY: CEF's structures hold integers, pointers and optional functions, for which
        // all zeros are valid.
        let mut window: cef_window_info_t = unsafe { std::mem::zeroed() };
        window.size = size_of::<cef_window_info_t>();
        window.bounds.width = c_int::try_from(width).unwrap_or(c_int::MAX);
        window.bounds.height = c_int::try_from(height).unwrap_or(c_int::MAX);
        window.parent_view = parent.as_ptr();
        window.runtime_style = CEF_RUNTIME_STYLE_ALLOY;
        // SAFETY: as above.
        let mut browser_settings: cef_browser_settings_t = unsafe { std::mem::zeroed() };
        browser_settings.size = size_of::<cef_browser_settings_t>();
        // No copying or pasting through `document.execCommand` (B4d); writing the clipboard
        // through `navigator.clipboard` after a gesture stays Chromium's.
        browser_settings.javascript_access_clipboard = STATE_DISABLED;
        browser_settings.javascript_dom_paste = STATE_DISABLED;
        if !scripts {
            browser_settings.javascript = STATE_DISABLED;
        }
        let address = CefText::new(address);
        let context = context.map_or(std::ptr::null_mut(), NonNull::as_ptr);
        // CEF gives back the reference a structure of its own passed to it comes with: one is
        // added for the call, as oso keeps its own.
        // SAFETY: null or a valid context oso holds a reference to, on the main thread.
        unsafe { handlers::add_reference(context) };
        // SAFETY: the structures and the address live over the call, which copies them; the
        // client lives for good, and the context while oso holds its reference; no extra
        // information.
        let browser = unsafe {
            (self.hooks.table.create_browser_sync)(
                &window,
                client,
                &address.as_cef(),
                &browser_settings,
                std::ptr::null_mut(),
                context,
            )
        };
        let browser = NonNull::new(browser)?;
        // SAFETY: a valid browser, whose reference is kept with the page.
        let Some(page) = (unsafe { id_of(browser.as_ptr()) }) else {
            // SAFETY: the reference `create_browser_sync` gave, used no more.
            unsafe { give_back(browser.as_ptr()) };
            return None;
        };
        self.hooks.pages().open.push((page, Browser(browser)));
        Some(page)
    }

    /// Asks `page` to close, without asking its scripts: its `DoClose` follows, and its view
    /// is then the caller's to take out of the window ([`Cef::closing`]), after which
    /// [`Event::Closed`] comes.
    pub fn close(&self, page: PageId) {
        self.with_host(page, |host| {
            // SAFETY: a valid host, on the main thread.
            if let Some(close) = unsafe { (*host).close_browser } {
                // SAFETY: as above; 1 closes without running the page's `beforeunload`.
                unsafe { close(host, 1) };
            }
        });
    }

    /// Sets aside `parent`, a hidden view of oso's window (an `NSView *` that must outlive the
    /// page made in it) `width` x `height` points, for a page's next new window, or none: CEF
    /// makes the new page in it, and [`Event::Popup`] says so, after which the view is that
    /// page's and oso sets aside another (B4e-2). Until one is, a new window is refused.
    pub fn set_popup_parent(&self, parent: Option<(NonNull<c_void>, u32, u32)>) {
        self.hooks.pages().popups.parent =
            parent.map(|(view, width, height)| handlers::popups::Parent {
                view,
                width,
                height,
            });
    }

    /// Sets the sites that go to Brave (B4f): hosts in ASCII, which this lowercases, each taking
    /// its subdomains. From now on a page's main frame and its new windows go to none of them;
    /// [`Event::BraveSite`] says what was stopped.
    pub fn set_brave_sites(&self, sites: &[String]) {
        self.hooks.pages().brave_sites =
            sites.iter().map(|site| site.to_ascii_lowercase()).collect();
    }

    /// Tells `page` it is shown in no window (`WasHidden`), so that it stops drawing, or shown
    /// again. The caller hides or shows its view.
    pub fn set_hidden(&self, page: PageId, hidden: bool) {
        self.with_host(page, |host| {
            // SAFETY: a valid host, on the main thread.
            if let Some(was_hidden) = unsafe { (*host).was_hidden } {
                // SAFETY: as above.
                unsafe { was_hidden(host, c_int::from(hidden)) };
            }
        });
    }

    /// Gives `page` the keyboard, through CEF, which puts it in the view inside the page that
    /// takes keys, or no page with `None`, taking it from the page that had it. CEF's wish to
    /// give it to any other page, from a script or a load, is refused (B3a). Asked again for
    /// the same page, it gives the keyboard again.
    pub fn allow_focus(&self, page: Option<PageId>) {
        let before = std::mem::replace(&mut self.hooks.pages().focus, page);
        let set = |page, focus| {
            self.with_host(page, |host| {
                // SAFETY: a valid host, on the main thread.
                if let Some(set_focus) = unsafe { (*host).set_focus } {
                    // SAFETY: as above.
                    unsafe { set_focus(host, focus) };
                }
            });
        };
        if let Some(before) = before.filter(|&before| Some(before) != page) {
            set(before, 0);
        }
        if let Some(page) = page {
            set(page, 1);
        }
    }

    /// Asks `request` of `page` over the DevTools protocol, with no port (B3c, B4b). Its answer
    /// comes as [`Event::Answered`] with the id this gives, that of the last message for a
    /// click, or never if the page does not answer; past [`handlers::MOST_ASKED`] messages of
    /// the page awaited, the oldest is no longer. An answer longer than `most` bytes, or than
    /// [`devtools::MAX_ANSWER`], is refused before any of it is copied. `None` if the page is
    /// not open, the request writes no message, or CEF refused one.
    pub fn devtools(&self, page: PageId, request: Request<'_>, most: usize) -> Option<u32> {
        let messages = devtools::messages(&request, || {
            let id = self.next_id.get();
            self.next_id.set(id.checked_add(1).unwrap_or(1));
            id
        });
        let last = messages.last()?.0;
        let mut sent = false;
        self.with_host(page, |host| {
            let observed = (self.hooks.pages().observed.iter()).any(|(open, _)| *open == page);
            // SAFETY: a valid host, on the main thread.
            if !observed && let Some(add) = unsafe { (*host).add_dev_tools_message_observer } {
                // SAFETY: as above; the observer lives for good, and CEF gives the
                // registration with a reference, which the page keeps until it closes.
                let registration = NonNull::new(unsafe { add(host, self.observer) });
                if let Some(registration) = registration {
                    let kept = (page, Registration(registration));
                    self.hooks.pages().observed.push(kept);
                }
            }
            {
                let mut pages = self.hooks.pages();
                let mine = (pages.asked.iter())
                    .filter(|(asked, _, _)| *asked == page)
                    .count();
                if mine >= handlers::MOST_ASKED
                    && let Some(oldest) =
                        pages.asked.iter().position(|(asked, _, _)| *asked == page)
                {
                    pages.asked.remove(oldest);
                }
                pages
                    .asked
                    .push((page, last, most.min(devtools::MAX_ANSWER)));
            }
            // SAFETY: a valid host, on the main thread.
            let Some(send) = (unsafe { (*host).send_dev_tools_message }) else {
                return;
            };
            sent = messages.iter().all(|(_, message)| {
                // SAFETY: as above; CEF copies the message, which lives over the call.
                unsafe { send(host, message.as_ptr().cast(), message.len()) != 0 }
            });
        });
        if !sent {
            (self.hooks.pages().asked).retain(|&(asked, id, _)| (asked, id) != (page, last));
        }
        sent.then(|| last.unsigned_abs())
    }

    /// oso gave CEF work: the pump is asked for a call at once, as CEF does not always ask for
    /// the calls the work needs (ADR 0206, B2).
    fn gave_work(&self) {
        (self.hooks.schedule)(Duration::ZERO);
    }

    /// Runs `act` on `page`'s browser, if the page is open.
    fn with_browser(&self, page: PageId, act: impl FnOnce(*mut cef_browser_t)) {
        let browser = {
            let pages = self.hooks.pages();
            pages
                .open
                .iter()
                .find(|(open, _)| *open == page)
                .map(|(_, browser)| browser.0)
        };
        if let Some(browser) = browser {
            act(browser.as_ptr());
            self.gave_work();
        }
    }

    /// Runs `act` on `page`'s host, if the page is open.
    fn with_host(&self, page: PageId, act: impl FnOnce(*mut cef_browser_host_t)) {
        self.with_browser(page, |browser| {
            // SAFETY: a browser oso holds a reference to, on the main thread.
            let get_host = unsafe { (*browser).get_host };
            // SAFETY: as above; CEF gives the host with a reference, given back below.
            let host = get_host.map_or(std::ptr::null_mut(), |get| unsafe { get(browser) });
            if host.is_null() {
                return;
            }
            act(host);
            // SAFETY: the host's reference, used no more.
            unsafe { give_back(host) };
        });
    }

    /// The pages whose views are to be taken out of the window now, as CEF closes them.
    pub fn closing(&self) -> Vec<PageId> {
        std::mem::take(&mut self.hooks.pages().closing)
    }

    /// How many pages have not closed yet, a page's new window that CEF is making counted: it
    /// is open once made, and CEF must not end meanwhile.
    pub fn open_pages(&self) -> usize {
        let pages = self.hooks.pages();
        pages.open.len() + usize::from(pages.popups.making())
    }

    /// The pages that have not closed yet, also those oso has not been told of: a page's new
    /// window made just now, whose [`Event::Popup`] is still on its way.
    pub fn open_page_ids(&self) -> Vec<PageId> {
        (self.hooks.pages().open.iter())
            .map(|(page, _)| *page)
            .collect()
    }

    /// Ends CEF, 35 to 90 ms (E9), if every page has closed.
    ///
    /// # Errors
    ///
    /// With a page still open, CEF would stop, so it is left running, and given back.
    pub fn shutdown(self) -> Result<(), Self> {
        if self.open_pages() > 0 {
            return Err(self);
        }
        for owner in self.agent_owners() {
            self.forget_agent_context(owner);
        }
        self.release_downloads();
        // SAFETY: CEF started on this thread and every browser has closed.
        unsafe { (self.hooks.table.shutdown)() };
        Ok(())
    }
}

/// The paths CEF is given, and its keychain item's names, as its strings, alive while its
/// settings are used.
struct Paths {
    keychain_service: CefText,
    keychain_account: CefText,
    helper: CefText,
    framework: CefText,
    app: CefText,
    profile: CefText,
    log_file: CefText,
}

impl Paths {
    /// The settings oso fixes, borrowing these paths.
    fn settings(&self) -> cef_settings_t {
        // SAFETY: CEF's structures hold integers, pointers and optional functions, for which
        // all zeros are valid: an empty string, off, or CEF's default.
        let mut settings: cef_settings_t = unsafe { std::mem::zeroed() };
        settings.size = size_of::<cef_settings_t>();
        settings.no_sandbox = 0;
        settings.browser_subprocess_path = self.helper.as_cef();
        settings.framework_dir_path = self.framework.as_cef();
        settings.main_bundle_path = self.app.as_cef();
        settings.multi_threaded_message_loop = 0;
        settings.external_message_pump = 1;
        settings.windowless_rendering_enabled = 0;
        settings.command_line_args_disabled = 1;
        settings.root_cache_path = self.profile.as_cef();
        settings.cache_path = self.profile.as_cef();
        settings.persist_session_cookies = 0;
        settings.log_file = self.log_file.as_cef();
        settings.log_severity = LOGSEVERITY_WARNING;
        settings.remote_debugging_port = 0;
        // Read only without the mock keychain, which the command line asks for then.
        settings.keychain_service_name = self.keychain_service.as_cef();
        settings.keychain_account_name = self.keychain_account.as_cef();
        settings
    }
}

/// `path` as CEF takes it.
fn text(path: &Path) -> Result<CefText, InitError> {
    CefText::of_path(path).ok_or_else(|| InitError::Path(path.to_owned()))
}

/// The directories of `extensions` as `--load-extension` takes them, joined by commas, or
/// `None` for none. A directory whose path holds a comma, or is not UTF-8, is refused, as it
/// would name other directories.
fn extension_list(extensions: &[(String, PathBuf)]) -> Result<Option<String>, InitError> {
    let mut dirs = Vec::new();
    for (_, dir) in extensions {
        match dir.to_str() {
            Some(text) if !text.contains(',') && dir.is_absolute() => dirs.push(text),
            _ => return Err(InitError::Path(dir.clone())),
        }
    }
    Ok((!dirs.is_empty()).then(|| dirs.join(",")))
}

/// The browser process's arguments: only its program, as oso's own arguments are not CEF's.
/// They live for good, as CEF may keep `argv`.
fn main_args(app: &Path) -> Result<cef_main_args_t, InitError> {
    let program = app.join("Contents/MacOS/oso");
    let program = CString::new(program.as_os_str().as_bytes())
        .map_err(|_| InitError::Path(program.clone()))?;
    let program: &'static mut CString = Box::leak(Box::new(program));
    let argv: &'static mut [*mut c_char; 2] = Box::leak(Box::new([
        program.as_ptr().cast_mut(),
        std::ptr::null_mut(),
    ]));
    Ok(cef_main_args_t {
        argc: 1,
        argv: argv.as_mut_ptr(),
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::{ALREADY_RUNNING, InitError, Paths, extension_list, main_args, text};
    use crate::capi::CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED;

    #[test]
    fn extensions_load_from_absolute_paths_without_commas() {
        let one = |dir: &str| vec![("id".to_owned(), PathBuf::from(dir))];
        assert_eq!(extension_list(&[]).unwrap(), None);
        let two = [one("/s/run/a"), one("/s/run/b")].concat();
        assert_eq!(
            extension_list(&two).unwrap().as_deref(),
            Some("/s/run/a,/s/run/b")
        );
        for refused in ["/s/a,b", "run/a"] {
            assert!(extension_list(&one(refused)).is_err(), "{refused}");
        }
    }

    #[test]
    fn another_process_on_the_profile_is_said_plainly() {
        assert_eq!(
            i64::from(ALREADY_RUNNING),
            i64::from(CEF_RESULT_CODE_NORMAL_EXIT_PROCESS_NOTIFIED)
        );
        assert!(
            InitError::Refused(ALREADY_RUNNING)
                .to_string()
                .starts_with("another oso runs the browser")
        );
        assert_eq!(
            InitError::Refused(1).to_string(),
            "CEF did not start (exit code 1)"
        );
    }
    use crate::strings::{self, CefText};

    #[test]
    fn oso_fixes_the_sandbox_the_pump_and_no_debugging_port() {
        let paths = Paths {
            keychain_service: CefText::new(super::KEYCHAIN_SERVICE),
            keychain_account: CefText::new(super::KEYCHAIN_ACCOUNT),
            helper: text(&PathBuf::from("/a/oso.app/h")).unwrap(),
            framework: text(&PathBuf::from("/a/oso.app/f")).unwrap(),
            app: text(&PathBuf::from("/a/oso.app")).unwrap(),
            profile: text(&PathBuf::from("/s/browser/profile")).unwrap(),
            log_file: text(&PathBuf::from("/s/browser/log/cef.log")).unwrap(),
        };
        let settings = paths.settings();
        assert_eq!(settings.no_sandbox, 0);
        assert_eq!(settings.external_message_pump, 1);
        assert_eq!(settings.command_line_args_disabled, 1);
        assert_eq!(settings.remote_debugging_port, 0);
        assert_eq!(settings.windowless_rendering_enabled, 0);
        // SAFETY: the settings borrow `paths`, which is alive.
        unsafe {
            assert_eq!(
                strings::read(&settings.root_cache_path),
                "/s/browser/profile"
            );
            assert_eq!(strings::read(&settings.cache_path), "/s/browser/profile");
            assert_eq!(strings::read(&settings.main_bundle_path), "/a/oso.app");
            assert_eq!(strings::read(&settings.javascript_flags), "");
            assert_eq!(
                strings::read(&settings.keychain_service_name),
                "oso Browser Safe Storage"
            );
            assert_eq!(strings::read(&settings.keychain_account_name), "oso");
        }
    }

    #[test]
    fn the_browser_process_has_its_program_alone() {
        let args = main_args(&PathBuf::from("/a/oso.app")).unwrap();
        assert_eq!(args.argc, 1);
        // SAFETY: `argv` holds the program and a null, for good.
        unsafe {
            let program = std::ffi::CStr::from_ptr(*args.argv);
            assert_eq!(program.to_str(), Ok("/a/oso.app/Contents/MacOS/oso"));
            assert!((*args.argv.add(1)).is_null());
        }
    }
}
