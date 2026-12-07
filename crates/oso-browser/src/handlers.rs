//! The objects oso hands CEF (ADR 0206, "The crates"): its app, the browser process's handler,
//! and one client for every page with its life span and request handlers. Each is made once,
//! when CEF starts, and lives as long as the process, as CEF can start only once in it; so
//! counting their references is not needed, and they count none. What CEF hands oso in a
//! callback comes with a reference of its own, which oso gives back before it returns.
//!
//! Must not depend on: `runtime`, which starts CEF with these.
//!
//! - A page's browser, as `create_browser_sync` gives it, is kept with its id until
//!   `OnBeforeClose`, which gives its reference back.
//! - `DoClose` answers that oso closes the page itself (ADR 0206, B1d): a page is a child view
//!   in oso's window, so CEF must not ask that window to close, as it would for a browser that
//!   is its own window (E1). oso takes the page's view out, and `OnBeforeClose` follows; the
//!   questions of a page that closes are given back unanswered.
//! - A browser oso did not make, as an extension's new tab, gets a client of its own, which
//!   loads nothing, tells oso what it would have loaded and closes it (`foreign`, B5b); its
//!   new windows are refused (`refuse_popup`).
//! - A page's new window is made by CEF in a spare view of oso's, never as a native window, and
//!   oso keeps it as a page of its own (`popups`, B4e-2). A page's dialogs, authentications and
//!   file choosers are held for oso's prompts (`dialogs`, B4e-1).
//! - A page's main frame's address and its title are told to oso, cut to a bound (`display`),
//!   and whether it loads and how far (`load`, `display`); the addresses of its icon, and the
//!   icon oso asked for, read within bounds (`favicons`).
//! - A null browser from CEF is ignored: what CEF hands over is checked, not trusted.
//! - A page takes the keyboard only when oso lets it (`focus`, B3a).
//! - The agent's pages have a client of their own, over a request context of their own, which
//!   loads only the agent's sites and refuses every question a page could ask (`agent`, B6a).
//! - A page's main frame and its new windows never go to a site oso sends to Brave; oso is told
//!   (`brave`, B4f).
//! - A file page loads its own address only, fetches nothing else from disk or the network,
//!   opens no window and downloads nothing, decided before every other rule (`files`, ADR 0206,
//!   "A listed file in a page: `W`").
//! - A frame loads only the schemes oso allows, a certificate error is refused, a new tab is
//!   never opened and no app is started for a scheme (`navigation`, B4d); every permission is
//!   refused (`permissions`); downloads go where oso says (`downloads`).
//! - A task waits an hour ahead on the main thread, posting itself again when it runs, so that a
//!   call of the pump with nothing to do ends at once (`far`, B2).

pub(crate) mod agent;
pub(crate) mod brave;
mod client;
pub(crate) mod devtools;
pub(crate) mod dialogs;
mod display;
pub(crate) mod downloads;
pub(crate) mod far;
pub(crate) mod favicons;
mod fedcm;
pub(crate) mod files;
mod focus;
mod foreign;
mod load;
mod navigation;
mod permissions;
pub(crate) mod popups;
mod prediction;
mod process;
mod refusal;

use std::ffi::c_int;
use std::path::PathBuf;
use std::ptr::NonNull;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::capi::{
    _cef_browser_settings_t, _cef_client_t, _cef_dictionary_value_t, _cef_frame_t,
    _cef_life_span_handler_t, _cef_request_handler_t, _cef_window_info_t, cef_app_t,
    cef_base_ref_counted_t, cef_browser_t, cef_client_t, cef_dev_tools_message_observer_t,
    cef_download_image_callback_t, cef_life_span_handler_t, cef_popup_features_t,
    cef_registration_t, cef_request_handler_t, cef_string_t, cef_task_t, cef_termination_status_t,
    cef_window_open_disposition_t,
};
use crate::strings::CefText;
use crate::table::Table;
use client::ClientData;
pub use refusal::Refusal;

/// A page: one browser of CEF's, by the id CEF gave it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PageId(pub(crate) c_int);

/// What CEF told, as oso hears it. `Spawned` comes from CEF's launcher thread, the others
/// from the main thread while CEF works.
#[derive(Debug)]
pub enum Event {
    /// The page has closed (`OnBeforeClose`): CEF holds nothing of it any more.
    Closed(PageId),
    /// The page's renderer ended (`OnRenderProcessTerminated`), and why. The browser process,
    /// and oso, go on.
    RendererGone {
        page: PageId,
        why: &'static str,
        code: i32,
    },
    /// CEF starts a helper (`OnBeforeChildProcessLaunch`): its `--type` and its program, which
    /// is the Renderer helper for a renderer.
    Spawned { kind: String, program: PathBuf },
    /// A switch CEF's command line had that is not on oso's list, which was dropped.
    SwitchDropped(String),
    /// CEF's context is ready (`OnContextInitialized`): pages may be made. One made before,
    /// while the extensions load, may never load its first address (B5).
    ContextReady,
    /// The page's main frame shows another address (`OnAddressChange`), cut to 4096 UTF-16
    /// units. A site's text.
    Address { page: PageId, address: String },
    /// A browser oso did not make, as an extension's new tab or window, would have loaded
    /// `address` in its main frame, cut to 4096 UTF-16 units: it loads nothing and is closed
    /// (B5b). An extension's text.
    Opened { address: String },
    /// The page's title changed (`OnTitleChange`), cut to 512 UTF-16 units. A site's text.
    Title { page: PageId, title: String },
    /// The page started or stopped loading (`OnLoadingStateChange`).
    Loading { page: PageId, loading: bool },
    /// How far the page's load has got (`OnLoadingProgressChange`), from 0 to 100.
    Progress { page: PageId, percent: u8 },
    /// The page asked for something oso refuses (B4d), in its main frame for a scheme.
    Refused { page: PageId, refusal: Refusal },
    /// The page asks with a JavaScript dialog (B4e), `id` the question's, which
    /// [`crate::Cef::answer_dialog`] answers. A site's text.
    Dialog {
        page: PageId,
        id: u32,
        /// The address of the frame that asks, which may be another site's than the page's.
        origin: String,
        dialog: dialogs::Dialog,
    },
    /// The page's dialogs no longer stand, as it navigated: oso takes their prompts away (B4e).
    DialogsReset(PageId),
    /// A site, or a proxy, asks for a user name and a password (B4e), which
    /// [`crate::Cef::answer_auth`] gives. A site's text.
    Auth {
        page: PageId,
        id: u32,
        /// The address that asks, whose scheme says whether the answer goes unencrypted.
        origin: String,
        host: String,
        realm: String,
        proxy: bool,
    },
    /// The page asks for a file to upload, or several (B4e), which
    /// [`crate::Cef::choose_files`] gives.
    FileChooser {
        page: PageId,
        id: u32,
        multiple: bool,
    },
    /// The page `opener` opened a new window, which CEF made as `page` in the spare view oso
    /// set aside ([`crate::Cef::set_popup_parent`]), now `page`'s (B4e-2). `address` is what it
    /// was opened at, cut to 4096 UTF-16 units, a site's text; `foreground` unless it was asked
    /// for behind. oso keeps the page from now on, as one it made.
    Popup {
        opener: PageId,
        page: PageId,
        address: String,
        foreground: bool,
    },
    /// The page would have gone to `address`, in its main frame or a new window, whose host
    /// [`crate::Cef::set_brave_sites`] listed: it went nowhere (B4f). `gesture` if the person's
    /// click or key started it. A site's text, cut to 4096 UTF-16 units.
    BraveSite {
        page: PageId,
        address: String,
        gesture: bool,
    },
    /// A download of the page's, by CEF's id, and how it goes (B4d).
    Download {
        page: PageId,
        id: u32,
        state: downloads::DownloadState,
    },
    /// The answer to oso's DevTools message `id` to the page ([`crate::Cef::devtools`]): its
    /// bytes, at most `devtools::MAX_ANSWER`, or why there are none. A snapshot's are read by
    /// `devtools::screenshot_image`. A site's pixels or text, as untrusted bytes.
    Answered {
        page: PageId,
        id: u32,
        answer: Result<Vec<u8>, String>,
    },
    /// An agent's page would have loaded `address`, or opened a window at it, which oso refused
    /// (B6a). A site's text, cut to 4096 UTF-16 units.
    AgentRefused {
        page: PageId,
        address: String,
        refusal: agent::AgentRefusal,
    },
    /// The agent's request context is ready: its pages may be made (B6a).
    AgentReady,
    /// The page names other addresses for its icon (`OnFaviconURLChange`), at most 8, each at
    /// most 4096 UTF-16 units, the one it prefers first; [`crate::Cef::download_favicon`]
    /// fetches one. A site's text.
    FaviconAddresses {
        page: PageId,
        addresses: Vec<String>,
    },
    /// The icon oso last asked of the page, or none if it could not be fetched, decoded, or
    /// read at most 64 pixels a side. A site's pixels.
    Favicon {
        page: PageId,
        icon: Option<favicons::Favicon>,
    },
}

/// The most DevTools messages of one page that wait for their answers: past it, the oldest is
/// no longer awaited.
pub(crate) const MOST_ASKED: usize = 16;

/// What the handlers share with `runtime`, made once and never freed.
pub(crate) struct Hooks {
    pub(crate) table: Table,
    /// Asks the main thread's pump to call `cef_do_message_loop_work` after the delay, from
    /// any thread.
    pub(crate) schedule: Box<dyn Fn(Duration) + Send + Sync>,
    /// Tells oso what happened, from any thread.
    pub(crate) events: Box<dyn Fn(Event) + Send + Sync>,
    /// The Renderer helper's program, for renderers (E1).
    pub(crate) renderer: CefText,
    /// The browser process asks for CEF's mock keychain, rather than oso's item in the
    /// person's (ADR 0206, Q2).
    pub(crate) mock_keychain: bool,
    /// The extensions' directories, joined by commas, for `--load-extension` and
    /// `--disable-extensions-except` (step B5): `None` loads none.
    pub(crate) extensions: Option<String>,
    /// The IDs of the extensions loaded, whose own pages a frame may load (step B5).
    pub(crate) extension_ids: Vec<String>,
    pub(crate) pages: Mutex<Pages>,
    /// The file pages open, with their allowed addresses, read on CEF's IO thread too
    /// (ADR 0206, "A listed file in a page: `W`").
    pub(crate) files: files::FilePages,
    /// Network prediction is off for the person's profile (`prediction`): no file page opens
    /// until it is.
    pub(crate) prediction_off: std::sync::atomic::AtomicBool,
}

// `Hooks` is read from CEF's other threads too, through a shared reference.
const _: () = {
    const fn shared<T: Sync>() {}
    shared::<Hooks>();
};

impl Hooks {
    pub(crate) fn pages(&self) -> MutexGuard<'_, Pages> {
        self.pages.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The pages open, on the main thread only.
#[derive(Default)]
pub(crate) struct Pages {
    /// Each page's browser, with the reference `create_browser_sync` gave.
    pub(crate) open: Vec<(PageId, Browser)>,
    /// Pages whose `DoClose` came: their views are oso's to take out.
    pub(crate) closing: Vec<PageId>,
    /// The page oso lets take the keyboard, if any.
    pub(crate) focus: Option<PageId>,
    /// Each page's registration of the DevTools observer, once oso first asked it something.
    pub(crate) observed: Vec<(PageId, Registration)>,
    /// Questions that wait for oso's answer, and the last id given one (B4e).
    pub(crate) questions: Vec<dialogs::Held>,
    pub(crate) next_question: u32,
    /// Downloads that wait for oso to say where they go (B4d).
    pub(crate) downloads: Vec<downloads::Waiting>,
    /// Downloads oso refused, cancelled when CEF next says how they go.
    pub(crate) refused_downloads: Vec<u32>,
    /// oso's DevTools messages that wait for their answers, by page and id, each with the most
    /// bytes of its answer copied, the oldest first; at most `MOST_ASKED` a page.
    pub(crate) asked: Vec<(PageId, c_int, usize)>,
    /// The spare view for a page's next new window, the one being made, and how many each load
    /// opened (B4e-2).
    pub(crate) popups: popups::Popups,
    /// The sites that go to Brave, each a host in ASCII, lowercased (B4f).
    pub(crate) brave_sites: Vec<String>,
    /// The sites the agent's pages may load, each a host in ASCII, lowercased (B6a), and the
    /// hosts the person let agents open, each only itself.
    pub(crate) agent_sites: Vec<String>,
    pub(crate) agent_hosts: Vec<String>,
    /// Each agent's request context, by the owner number oso gave it, once its first page asked
    /// for it (B6a).
    pub(crate) agent_contexts: Vec<(u64, agent::AgentContext)>,
    /// The person's pages an agent acted on, lent to it, each with when its guard ends: no new
    /// window, download, dialog or chooser of it goes through until then (B6c).
    pub(crate) guarded: Vec<(PageId, Instant)>,
    /// The icon oso last asked of each page, by its address, until CEF gives it, as it waits
    /// for the cache and for Chromium's own request.
    pub(crate) favicons: favicons::IconAsks,
}

/// A registration of CEF's, with a reference oso holds: giving it back ends the registration.
pub(crate) struct Registration(pub(crate) NonNull<cef_registration_t>);

// SAFETY: as for `Browser`: used on the main thread only, in a `Mutex` only because `Hooks`
// is shared with CEF's other threads, which never touch the pages.
unsafe impl Send for Registration {}

/// A browser of CEF's, with a reference oso holds.
pub(crate) struct Browser(pub(crate) NonNull<cef_browser_t>);

// SAFETY: a `Browser` is only used on the main thread, by `runtime` and by the life span
// handler CEF calls there; it sits in a `Mutex` only because `Hooks` is shared with CEF's other
// threads, which never touch the pages.
unsafe impl Send for Browser {}

/// The objects CEF is given.
pub(crate) struct Handlers {
    pub(crate) app: *mut cef_app_t,
    pub(crate) client: *mut cef_client_t,
    /// The task that keeps the pump from waiting (`far`), posted once CEF has started.
    pub(crate) far: *mut cef_task_t,
    /// The observer of a page's DevTools answers (`devtools`).
    pub(crate) observer: *mut cef_dev_tools_message_observer_t,
    /// The agent's client and its context's handler (`agent`).
    pub(crate) agent: agent::AgentObjects,
    /// The callback an icon's download ends in (`favicons`).
    pub(crate) favicon: *mut cef_download_image_callback_t,
}

/// One of oso's objects: CEF's structure first, as CEF knows it, then what oso keeps with it.
#[repr(C)]
struct Object<C, D> {
    cef: C,
    data: D,
}

/// Makes oso's objects over `hooks`, for good.
pub(crate) fn make(hooks: &'static Hooks) -> Handlers {
    let life = leak(
        cef_life_span_handler_t {
            base: base::<cef_life_span_handler_t>(),
            on_before_popup: Some(popups::on_before_popup),
            on_before_popup_aborted: Some(popups::on_before_popup_aborted),
            on_before_dev_tools_popup: None,
            on_after_created: Some(popups::on_after_created),
            do_close: Some(do_close),
            on_before_close: Some(on_before_close),
        },
        hooks,
    );
    let request = leak(
        cef_request_handler_t {
            base: base::<cef_request_handler_t>(),
            on_before_browse: Some(navigation::on_before_browse),
            on_open_urlfrom_tab: Some(navigation::on_open_urlfrom_tab),
            get_resource_request_handler: Some(navigation::get_resource_request_handler),
            get_auth_credentials: Some(dialogs::get_auth_credentials),
            on_certificate_error: Some(navigation::on_certificate_error),
            on_select_client_certificate: Some(navigation::on_select_client_certificate),
            on_render_process_terminated: Some(on_render_process_terminated),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        (hooks, navigation::make_resource(hooks)),
    );
    let data = ClientData {
        life,
        request,
        jsdialog: dialogs::make_jsdialog(hooks),
        dialog: dialogs::make_dialog(hooks),
        display: display::make(hooks),
        load: load::make(hooks),
        focus: focus::make(hooks),
        permission: permissions::make(hooks),
        download: downloads::make(hooks),
    };
    let agent = agent::make(hooks, &data);
    let client = client::make(data);
    let foreign = foreign::make(hooks);
    Handlers {
        app: process::make(hooks, foreign),
        client,
        far: far::make(&hooks.table),
        observer: devtools::make(hooks),
        agent,
        favicon: favicons::make(hooks),
    }
}

/// Makes an object for good, and gives CEF's structure in it.
fn leak<C: 'static, D: 'static>(cef: C, data: D) -> *mut C {
    let object: &'static mut Object<C, D> = Box::leak(Box::new(Object { cef, data }));
    // CEF's structure is the object's first field, of a `repr(C)` struct.
    std::ptr::from_mut(object).cast()
}

/// What oso keeps with the object whose CEF structure is `this`.
///
/// # Safety
///
/// `this` is the structure of an `Object<C, D>` that `leak` made with this `D`.
unsafe fn data<'a, C, D>(this: *mut C) -> &'a D {
    // SAFETY: the caller's promise; objects are never freed.
    unsafe { &(*this.cast::<Object<C, D>>()).data }
}

/// The counting of references of an object that lives for good.
fn base<C>() -> cef_base_ref_counted_t {
    cef_base_ref_counted_t {
        size: size_of::<C>(),
        add_ref: Some(add_ref),
        release: Some(release),
        has_one_ref: Some(has_one_ref),
        has_at_least_one_ref: Some(has_at_least_one_ref),
    }
}

unsafe extern "C" fn add_ref(_: *mut cef_base_ref_counted_t) {}

/// Never the last reference: the object stays.
unsafe extern "C" fn release(_: *mut cef_base_ref_counted_t) -> c_int {
    0
}

unsafe extern "C" fn has_one_ref(_: *mut cef_base_ref_counted_t) -> c_int {
    1
}

unsafe extern "C" fn has_at_least_one_ref(_: *mut cef_base_ref_counted_t) -> c_int {
    1
}

/// Gives back the reference a structure of CEF's came with.
///
/// # Safety
///
/// `object` is null or a ref-counted structure of CEF's whose reference the caller holds and
/// does not use again.
pub(crate) unsafe fn give_back<T>(object: *mut T) {
    let base = object.cast::<cef_base_ref_counted_t>();
    // SAFETY: the caller's promise: a valid structure, whose first field is its base.
    if let Some(release) = unsafe { base.as_ref() }.and_then(|base| base.release) {
        // SAFETY: the reference is the caller's, given back once.
        unsafe { release(base) };
    }
}

/// Adds a reference to a structure of CEF's, as CEF takes one from each it is passed.
///
/// # Safety
///
/// `object` is null or a valid ref-counted structure of CEF's.
pub(crate) unsafe fn add_reference<T>(object: *mut T) {
    let base = object.cast::<cef_base_ref_counted_t>();
    // SAFETY: the caller's promise: a valid structure, whose first field is its base.
    if let Some(add_ref) = unsafe { base.as_ref() }.and_then(|base| base.add_ref) {
        // SAFETY: as above.
        unsafe { add_ref(base) };
    }
}

/// The id of `browser`, none if CEF handed a null one.
///
/// # Safety
///
/// `browser` is null or a valid `cef_browser_t`.
pub(crate) unsafe fn id_of(browser: *mut cef_browser_t) -> Option<PageId> {
    // SAFETY: the caller's promise.
    let get = unsafe { browser.as_ref() }?.get_identifier?;
    // SAFETY: as above; the function takes the browser itself.
    Some(PageId(unsafe { get(browser) }))
}

/// A new window of a browser oso did not make: refused (`foreign`, B5b).
pub(super) unsafe extern "C" fn refuse_popup(
    _: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
    frame: *mut _cef_frame_t,
    _: c_int,
    _: *const cef_string_t,
    _: *const cef_string_t,
    _: cef_window_open_disposition_t,
    _: c_int,
    _: *const cef_popup_features_t,
    _: *mut _cef_window_info_t,
    _: *mut *mut _cef_client_t,
    _: *mut _cef_browser_settings_t,
    _: *mut *mut _cef_dictionary_value_t,
    _: *mut c_int,
) -> c_int {
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // True cancels the popup.
    1
}

unsafe extern "C" fn do_close(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: null or a valid browser, whose reference is given back after.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return 1;
    };
    let mut pages = hooks.pages();
    if !pages.closing.contains(&page) {
        pages.closing.push(page);
    }
    // oso takes the page's view out of its window itself.
    1
}

unsafe extern "C" fn on_before_close(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    // SAFETY: as in `do_close`.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: as in `do_close`.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    hooks.files.forget(page);
    let questions: Vec<dialogs::Held> = {
        let mut pages = hooks.pages();
        let (theirs, others) = std::mem::take(&mut pages.questions)
            .into_iter()
            .partition(|held| held.page == page);
        pages.questions = others;
        theirs
    };
    for held in questions {
        // SAFETY: the reference CEF gave with the callback, used no more: unanswered.
        unsafe { held.give_back() };
    }
    let kept = {
        let mut pages = hooks.pages();
        pages.closing.retain(|closing| *closing != page);
        pages.asked.retain(|(asked, _, _)| *asked != page);
        pages.favicons.forget(page);
        popups::page_moved_away(&mut pages.popups, page);
        let at = pages
            .observed
            .iter()
            .position(|(observed, _)| *observed == page);
        if let Some(at) = at {
            let registration = pages.observed.swap_remove(at).1;
            // SAFETY: the reference `add_dev_tools_message_observer` gave, used no more.
            unsafe { give_back(registration.0.as_ptr()) };
        }
        let at = pages.open.iter().position(|(open, _)| *open == page);
        at.map(|at| pages.open.remove(at).1)
    };
    if let Some(kept) = kept {
        // SAFETY: the reference `create_browser_sync` gave, kept until now and used no more.
        unsafe { give_back(kept.0.as_ptr()) };
    }
    (hooks.events)(Event::Closed(page));
}

unsafe extern "C" fn on_render_process_terminated(
    this: *mut _cef_request_handler_t,
    browser: *mut cef_browser_t,
    status: cef_termination_status_t,
    code: c_int,
    _: *const cef_string_t,
) {
    // SAFETY: as in `do_close`.
    let hooks: &Hooks = unsafe { data::<_, navigation::RequestData>(this) }.0;
    // SAFETY: as in `do_close`.
    let page = unsafe { id_of(browser) };
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    (hooks.events)(Event::RendererGone {
        page,
        why: termination(status),
        code,
    });
}

/// Why a renderer ended, in words.
fn termination(status: cef_termination_status_t) -> &'static str {
    use crate::capi::{
        TS_ABNORMAL_TERMINATION, TS_EVICTED_FOR_MEMORY, TS_INTEGRITY_FAILURE, TS_LAUNCH_FAILED,
        TS_PROCESS_CRASHED, TS_PROCESS_OOM, TS_PROCESS_WAS_KILLED,
    };
    match status {
        TS_ABNORMAL_TERMINATION => "it ended abnormally",
        TS_PROCESS_WAS_KILLED => "it was killed",
        TS_PROCESS_CRASHED => "it crashed",
        TS_PROCESS_OOM => "it ran out of memory",
        TS_LAUNCH_FAILED => "it did not start",
        TS_INTEGRITY_FAILURE => "its code failed an integrity check",
        TS_EVICTED_FOR_MEMORY => "it was ended to free memory",
        _ => "for a reason CEF did not name",
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::c_int;

    use super::{base, leak, termination};
    use crate::capi::{TS_PROCESS_CRASHED, cef_base_ref_counted_t, cef_life_span_handler_t};

    #[test]
    fn an_object_lives_however_it_is_counted() {
        let base = base::<cef_life_span_handler_t>();
        assert_eq!(base.size, size_of::<cef_life_span_handler_t>());
        let object = leak(base, 7_u8).cast::<cef_base_ref_counted_t>();
        // SAFETY: `object` is a base made above, which lives for good.
        unsafe {
            let base = &*object;
            (base.add_ref.unwrap())(object);
            let last: c_int = (base.release.unwrap())(object);
            assert_eq!(last, 0);
            assert_eq!((base.release.unwrap())(object), 0);
            assert_eq!((base.has_at_least_one_ref.unwrap())(object), 1);
        }
    }

    #[test]
    fn a_renderer_s_end_is_said() {
        assert_eq!(termination(TS_PROCESS_CRASHED), "it crashed");
        assert_eq!(termination(99), "for a reason CEF did not name");
    }
}

/// The references a callback gives back, over a stand-in for CEF's browser.
#[cfg(test)]
mod reference_tests {
    use std::cell::Cell;
    use std::ffi::{c_int, c_void};
    use std::ptr::NonNull;
    use std::sync::{Arc, Mutex};

    use super::{Browser, Hooks, PageId, Pages, data, do_close, on_before_close};
    use crate::capi::{
        _cef_life_span_handler_t, TID_UI, cef_app_t, cef_base_ref_counted_t,
        cef_browser_settings_t, cef_browser_t, cef_client_t, cef_dictionary_value_t,
        cef_main_args_t, cef_request_context_t, cef_settings_t, cef_string_map_t, cef_string_t,
        cef_task_t, cef_thread_id_t, cef_window_info_t,
    };
    use crate::strings::CefText;
    use crate::table::Table;

    /// CEF's browser first, then how often its reference was given back.
    #[repr(C)]
    pub(super) struct FakeBrowser {
        pub(super) cef: cef_browser_t,
        pub(super) released: Cell<usize>,
    }

    unsafe extern "C" fn release(base: *mut cef_base_ref_counted_t) -> c_int {
        // SAFETY: only fake browsers, whose first field is the base, are counted here.
        let fake = unsafe { &*base.cast::<FakeBrowser>() };
        fake.released.set(fake.released.get() + 1);
        0
    }

    unsafe extern "C" fn identifier(_: *mut cef_browser_t) -> c_int {
        7
    }

    pub(super) fn fake_browser() -> Box<FakeBrowser> {
        // SAFETY: all zeros is valid for CEF's structure.
        let mut cef: cef_browser_t = unsafe { std::mem::zeroed() };
        cef.base.size = size_of::<cef_browser_t>();
        cef.base.release = Some(release);
        cef.get_identifier = Some(identifier);
        Box::new(FakeBrowser {
            cef,
            released: Cell::new(0),
        })
    }

    unsafe extern "C" fn none() {}
    unsafe extern "C" fn zero() -> c_int {
        0
    }
    unsafe extern "C" fn initialize(
        _: *const cef_main_args_t,
        _: *const cef_settings_t,
        _: *mut cef_app_t,
        _: *mut c_void,
    ) -> c_int {
        0
    }
    unsafe extern "C" fn create(
        _: *const cef_window_info_t,
        _: *mut cef_client_t,
        _: *const cef_string_t,
        _: *const cef_browser_settings_t,
        _: *mut cef_dictionary_value_t,
        _: *mut cef_request_context_t,
    ) -> *mut cef_browser_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn string(_: *mut cef_string_t) {}
    unsafe extern "C" fn map() -> cef_string_map_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn map_size(_: cef_string_map_t) -> usize {
        0
    }
    unsafe extern "C" fn map_key(_: cef_string_map_t, _: usize, _: *mut cef_string_t) -> c_int {
        0
    }
    unsafe extern "C" fn map_free(_: cef_string_map_t) {}

    /// Takes only a task on the main thread, an hour ahead.
    unsafe extern "C" fn post_delayed(
        thread: cef_thread_id_t,
        task: *mut cef_task_t,
        ms: i64,
    ) -> c_int {
        c_int::from(thread == TID_UI && !task.is_null() && ms == super::far::FAR_MS)
    }

    unsafe extern "C" fn list() -> crate::capi::cef_string_list_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn list_append(_: crate::capi::cef_string_list_t, _: *const cef_string_t) {}
    unsafe extern "C" fn list_free(_: crate::capi::cef_string_list_t) {}
    unsafe extern "C" fn list_size(_: crate::capi::cef_string_list_t) -> usize {
        0
    }
    unsafe extern "C" fn list_value(
        _: crate::capi::cef_string_list_t,
        _: usize,
        _: *mut cef_string_t,
    ) -> c_int {
        0
    }
    unsafe extern "C" fn context(
        _: *const crate::capi::cef_request_context_settings_t,
        _: *mut crate::capi::cef_request_context_handler_t,
    ) -> *mut cef_request_context_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn global() -> *mut cef_request_context_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn value() -> *mut crate::capi::cef_value_t {
        std::ptr::null_mut()
    }
    unsafe extern "C" fn format(_: *const cef_string_t) -> crate::capi::cef_string_userfree_t {
        std::ptr::null_mut()
    }

    /// Hooks over a table of stand-ins, which the tests below never reach.
    pub(super) fn hooks(told: Arc<Mutex<Vec<String>>>) -> &'static Hooks {
        let table = Table {
            initialize,
            shutdown: none,
            do_message_loop_work: none,
            get_exit_code: zero,
            create_browser_sync: create,
            post_delayed_task: post_delayed,
            string_userfree_free: string,
            string_map_alloc: map,
            string_map_size: map_size,
            string_map_key: map_key,
            string_map_free: map_free,
            string_clear: string,
            string_list_alloc: list,
            string_list_append: list_append,
            string_list_free: list_free,
            string_list_size: list_size,
            string_list_value: list_value,
            request_context_create_context: context,
            request_context_get_global_context: global,
            value_create: value,
            format_url_for_security_display: format,
        };
        Box::leak(Box::new(Hooks {
            table,
            schedule: Box::new(|_| {}),
            events: Box::new(move |event| told.lock().unwrap().push(format!("{event:?}"))),
            renderer: CefText::new("renderer"),
            mock_keychain: true,
            extensions: None,
            extension_ids: Vec::new(),
            pages: Mutex::new(Pages::default()),
            files: super::files::FilePages::default(),
            prediction_off: std::sync::atomic::AtomicBool::new(false),
        }))
    }

    #[test]
    fn the_far_task_waits_an_hour_on_the_main_thread() {
        let hooks = hooks(Arc::default());
        let task = super::make(hooks).far;
        // SAFETY: the stand-in table takes the task; `task` is the one `make` made.
        assert!(unsafe { super::far::post(&hooks.table, task) });
        // SAFETY: as CEF runs it: the task `make` made, which posts itself again.
        unsafe { ((*task).execute.unwrap())(task) };
    }

    pub(super) fn life_span(hooks: &'static Hooks) -> *mut _cef_life_span_handler_t {
        let handlers = super::make(hooks);
        let client: *mut cef_client_t = handlers.client;
        // SAFETY: `make` made the client with its handlers, for good.
        unsafe { data::<_, super::client::ClientData>(client) }.life
    }

    #[test]
    fn a_closing_page_gives_back_each_reference_once() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let hooks = hooks(Arc::clone(&told));
        let life = life_span(hooks);
        let fake = fake_browser();
        let browser = NonNull::from(&fake.cef);
        // As `create_browser_sync` gave it, kept with the page.
        hooks.pages().open.push((PageId(7), Browser(browser)));

        // SAFETY: the handler and a browser with a reference for the call.
        assert_eq!(unsafe { do_close(life, browser.as_ptr()) }, 1);
        assert_eq!(fake.released.get(), 1);
        assert_eq!(hooks.pages().closing, [PageId(7)]);

        // SAFETY: as above.
        unsafe { on_before_close(life, browser.as_ptr()) };
        // The call's reference and the page's, each once.
        assert_eq!(fake.released.get(), 3);
        assert!(hooks.pages().open.is_empty());
        assert!(hooks.pages().closing.is_empty());
        assert_eq!(*told.lock().unwrap(), ["Closed(PageId(7))"]);
    }

    #[test]
    fn a_null_browser_is_ignored() {
        let told = Arc::new(Mutex::new(Vec::new()));
        let life = life_span(hooks(Arc::clone(&told)));
        // SAFETY: CEF may hand a null browser; nothing is read from it.
        unsafe {
            assert_eq!(do_close(life, std::ptr::null_mut()), 1);
        }
        // SAFETY: as above.
        unsafe { on_before_close(life, std::ptr::null_mut()) };
        assert!(told.lock().unwrap().is_empty());
    }
}
