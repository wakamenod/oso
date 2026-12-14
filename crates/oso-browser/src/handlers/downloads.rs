//! A page's downloads (ADR 0206, "Browsing", B4d, Q5): oso is told of each one asked, with the
//! name the site suggests and its address, and gives the place it goes, or refuses it, later;
//! then how it goes, until it is done or has failed. No dialog of CEF's is ever shown, and oso
//! opens nothing it downloaded.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.
//!
//! - The name and the address are a site's text, cut to [`NAME_UNITS`] and [`ADDRESS_UNITS`]
//!   before oso takes them.
//! - While a download runs, the callback CEF gave with its last update is kept, in place of the
//!   one before, so that oso may cancel it ([`crate::Cef::cancel_download`], ADR 0313, section
//!   11); it is given back once the download ends, or past [`MOST_RUNNING`].

use std::ffi::c_int;
use std::path::PathBuf;
use std::ptr::NonNull;

use super::{Event, Hooks, data, give_back, id_of, leak};
use crate::capi::{
    _cef_before_download_callback_t, _cef_browser_t, _cef_download_handler_t,
    _cef_download_item_callback_t, _cef_download_item_t, cef_before_download_callback_t,
    cef_download_handler_t, cef_download_item_callback_t, cef_string_t,
};
use crate::strings::{take_cut, units};

/// The most UTF-16 units of a suggested name oso takes.
const NAME_UNITS: usize = 1024;
/// The most UTF-16 units of a download's address oso takes.
const ADDRESS_UNITS: usize = 4096;
/// The most UTF-16 units of a finished download's path oso takes.
const PATH_UNITS: usize = 4096;

/// How a download goes, as oso is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DownloadState {
    /// The page asks to download: the name the site suggests and the download's address, both
    /// a site's text. oso answers with [`crate::Cef::download_to`] or
    /// [`crate::Cef::refuse_download`].
    Asked { suggested: String, address: String },
    /// How far it has got: the bytes received, of `total` when its size is known.
    Progress { received: u64, total: Option<u64> },
    /// It is done, at `path`, `bytes` long.
    Done { path: PathBuf, bytes: u64 },
    /// It was cancelled or interrupted.
    Failed(&'static str),
}

/// A download that waits for oso to say where it goes, with the reference to the callback
/// CEF gave.
pub(crate) struct Waiting {
    pub(crate) id: u32,
    pub(crate) callback: NonNull<cef_before_download_callback_t>,
}

// SAFETY: as for `Browser`: used on the main thread only, in a `Mutex` only because `Hooks` is
// shared with CEF's other threads, which never touch the pages.
unsafe impl Send for Waiting {}

/// A running download's callback from its last update, kept so that oso may cancel it.
pub(crate) struct Running {
    pub(crate) id: u32,
    pub(crate) callback: NonNull<cef_download_item_callback_t>,
}

// SAFETY: as for `Waiting`: CEF calls the download handler on its UI thread, which is oso's
// main thread, and oso cancels there; it is in a `Mutex` only because `Hooks` is shared.
unsafe impl Send for Running {}

/// The most running downloads whose callbacks are kept: past it, the oldest is given back, and
/// that download can no longer be cancelled.
pub(crate) const MOST_RUNNING: usize = 64;

/// Makes the download handler, for good.
pub(super) fn make(hooks: &'static Hooks) -> *mut cef_download_handler_t {
    leak(
        cef_download_handler_t {
            base: super::base::<cef_download_handler_t>(),
            can_download: Some(can_download),
            on_before_download: Some(on_before_download),
            on_download_updated: Some(on_download_updated),
        },
        hooks,
    )
}

/// True: a person's page may download; oso then says where. False for a page lent to an
/// agent just after the agent's act on it (B6c), and for a file page (ADR 0206, "A listed file
/// in a page: `W`"), which is told.
unsafe extern "C" fn can_download(
    this: *mut _cef_download_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    if let Some(page) = page
        && hooks.files.allowed(Some(page)).is_some()
    {
        let refusal = super::Refusal::FilePage("a download");
        (hooks.events)(super::Event::Refused { page, refusal });
        return 0;
    }
    let guarded = page.is_some_and(|page| super::agent::guarded(hooks, page, "a download"));
    c_int::from(!guarded)
}

/// Keeps the callback until oso says where the download goes, and tells oso.
unsafe extern "C" fn on_before_download(
    this: *mut _cef_download_handler_t,
    browser: *mut _cef_browser_t,
    item: *mut _cef_download_item_t,
    suggested: *const cef_string_t,
    callback: *mut _cef_before_download_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid item or null, for the call.
    let methods = unsafe { item.as_ref() };
    // SAFETY: a valid item's own function.
    let id = (methods.and_then(|item| item.get_id)).map(|get| unsafe { get(item) });
    // SAFETY: as above; the string is CEF's to be freed by its taker.
    let url = (methods.and_then(|item| item.get_url)).map(|get| unsafe { get(item) });
    // SAFETY: a string of CEF's or null, freed here.
    let address = url.map_or_else(String::new, |url| unsafe {
        take_cut(&hooks.table, url, ADDRESS_UNITS)
    });
    // SAFETY: CEF's string or null, for the call.
    let suggested = unsafe { units(suggested) };
    let suggested = String::from_utf16_lossy(&suggested[..suggested.len().min(NAME_UNITS)]);
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(item) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    // A page lent to an agent downloads nothing just after the agent's act on it (B6c): false
    // leaves CEF's default, which cancels it in an Alloy page.
    if page.is_some_and(|page| super::agent::guarded(hooks, page, "a download")) {
        // SAFETY: the callback's reference, used no more.
        unsafe { give_back(callback) };
        return 0;
    }
    let (Some(page), Some(id), Some(callback)) = (page, id, NonNull::new(callback)) else {
        // SAFETY: the callback's reference, used no more: the download goes nowhere.
        unsafe { give_back(callback) };
        return 1;
    };
    hooks.pages().downloads.push(Waiting { id, callback });
    let state = DownloadState::Asked { suggested, address };
    (hooks.events)(Event::Download { page, id, state });
    // True: oso answers later.
    1
}

/// Tells oso how a download goes, and cancels one oso refused.
unsafe extern "C" fn on_download_updated(
    this: *mut _cef_download_handler_t,
    browser: *mut _cef_browser_t,
    item: *mut _cef_download_item_t,
    callback: *mut _cef_download_item_callback_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid item or null, for the call.
    let state = unsafe { item.as_ref() }.and_then(|methods| {
        let ask = |get: Option<unsafe extern "C" fn(*mut _cef_download_item_t) -> c_int>| {
            // SAFETY: a valid item's own function.
            get.is_some_and(|get| unsafe { get(item) } != 0)
        };
        // SAFETY: as above.
        let id = methods.get_id.map(|get| unsafe { get(item) })?;
        let state = if ask(methods.is_complete) {
            // SAFETY: as above; the string is CEF's to be freed by its taker.
            let path = methods.get_full_path.map(|get| unsafe { get(item) });
            // SAFETY: a string of CEF's or null, freed here.
            let path = path.map_or_else(String::new, |path| unsafe {
                take_cut(&hooks.table, path, PATH_UNITS)
            });
            // SAFETY: as above.
            let bytes = methods
                .get_received_bytes
                .map_or(0, |get| unsafe { get(item) });
            DownloadState::Done {
                path: PathBuf::from(path),
                bytes: u64::try_from(bytes).unwrap_or(0),
            }
        } else if ask(methods.is_canceled) {
            DownloadState::Failed("cancelled")
        } else if ask(methods.is_interrupted) {
            DownloadState::Failed("interrupted")
        } else {
            // SAFETY: as above.
            let received = methods
                .get_received_bytes
                .map_or(0, |get| unsafe { get(item) });
            // SAFETY: as above; CEF's total is 0 or less when the size is unknown.
            let total = methods
                .get_total_bytes
                .map_or(0, |get| unsafe { get(item) });
            DownloadState::Progress {
                received: u64::try_from(received).unwrap_or(0),
                total: u64::try_from(total).ok().filter(|total| *total > 0),
            }
        };
        Some((id, state))
    });
    let refused = state
        .as_ref()
        .is_some_and(|(id, _)| hooks.pages().refused_downloads.contains(id));
    if refused {
        // SAFETY: a valid callback or null, for the call.
        if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel) {
            // SAFETY: as above.
            unsafe { cancel(callback) };
        }
    }
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    let running = matches!(state, Some((_, DownloadState::Progress { .. }))) && !refused;
    let id = state.as_ref().map(|(id, _)| *id);
    if !keep_callback(hooks, id, running, NonNull::new(callback)) {
        // SAFETY: it came with a reference, which nothing else uses.
        unsafe { give_back(callback) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(item) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let (Some(page), Some((id, state)), false) = (page, state, refused) {
        (hooks.events)(Event::Download { page, id, state });
    }
}

/// Keeps `callback` as download `id`'s while it is `running`, in place of the one kept before,
/// which is given back, as is the oldest past [`MOST_RUNNING`]: `true` if it was kept. Once the
/// download ends, none is kept.
fn keep_callback(
    hooks: &Hooks,
    id: Option<u32>,
    running: bool,
    callback: Option<NonNull<cef_download_item_callback_t>>,
) -> bool {
    let Some(id) = id else {
        return false;
    };
    let (kept, given_up) = {
        let mut pages = hooks.pages();
        let before = (pages.running_downloads.iter())
            .position(|kept| kept.id == id)
            .map(|at| pages.running_downloads.remove(at).callback);
        let mut oldest = None;
        let kept = match callback {
            Some(callback) if running => {
                if pages.running_downloads.len() >= MOST_RUNNING {
                    oldest = Some(pages.running_downloads.remove(0).callback);
                }
                pages.running_downloads.push(Running { id, callback });
                true
            }
            _ => false,
        };
        (kept, [before, oldest])
    };
    // Given back outside the lock: a release may end the object.
    for callback in given_up.into_iter().flatten() {
        // SAFETY: a kept callback's reference, which nothing uses any more.
        unsafe { give_back(callback.as_ptr()) };
    }
    kept
}
