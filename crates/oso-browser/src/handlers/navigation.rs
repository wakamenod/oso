//! Where a page may go (ADR 0206, "Browsing", B4d): the schemes its frames may load, the
//! certificate errors refused with no way past them, a client certificate never given, a new
//! tab never opened, and no other app ever started for a scheme. oso is told what was refused
//! in a page's main frame.
//!
//! Must not depend on: `runtime`; these are among the objects it starts CEF with.
//!
//! - A frame loads only [`PAGE_SCHEMES`] and `about:blank` or `about:srcdoc`: no `file:`,
//!   `chrome:`, `devtools:`, `view-source:`, `mailto:` or an app's scheme. Only the scheme is
//!   read of an address, at most [`SCHEME_UNITS`] of it, however long the address is.
//! - No request of a page's fetches a file (`may_fetch`, B5b): an extension's page shown in a
//!   page buffer could read one otherwise. An extension's own requests elsewhere, as its service
//!   worker's, go by what its manifest lets it reach, from which `extensions` takes files.
//! - A main frame never loads a site that goes to Brave (`brave`, B4f): oso is told, with whether
//!   the person's click or key started it. Its whole address is read only then, and only while
//!   sites are listed; one too long to check, or with a user or a password, is refused.
//! - oso's own download of a page's icon, marked (`favicons::MARK`), reads only the HTTP cache,
//!   and the end of Chromium's own request for a page's icon is told to the download that waits
//!   for it (ADR 0206, "An icon fetched once"). Only an icon request's whole address is read.
//! - A file page is the one exception to the rules above (`files`): its main frame loads its
//!   own `file:` address and nothing else, and its requests fetch only that address, its whole
//!   address read; its other frames keep the rules above.
//! - And `chrome-extension:` only with the ID of an extension this start loaded (B5): their
//!   own pages, and the frames they put in a page, as 1Password's menu in a field. Its ID is
//!   within those units.

use std::ffi::c_int;
use std::time::Duration;

use super::brave::{self, Rule};
use super::display::ADDRESS_UNITS;
use super::{Event, Hooks, Refusal, data, favicons, files, give_back, id_of, leak};
use crate::capi::{
    _cef_browser_t, _cef_callback_t, _cef_frame_t, _cef_request_handler_t, _cef_request_t,
    _cef_resource_request_handler_t, _cef_response_t, _cef_select_client_certificate_callback_t,
    _cef_sslinfo_t, _cef_x509_certificate_t, RT_FAVICON, RV_CANCEL, RV_CONTINUE,
    UR_FLAG_ONLY_FROM_CACHE, cef_errorcode_t, cef_resource_request_handler_t, cef_return_value_t,
    cef_string_t, cef_urlrequest_status_t, cef_window_open_disposition_t,
};
use crate::strings::units;
use crate::table::Table;

/// What oso keeps with the request handler: the hooks, and the resource request handler it
/// gives every request.
pub(super) type RequestData = (&'static Hooks, *mut cef_resource_request_handler_t);

/// The schemes a page's frames may load; and [`EXTENSION_SCHEME`], for the extensions oso
/// loaded only.
pub(crate) const PAGE_SCHEMES: &[&str] = &["http", "https", "data", "blob"];
/// The `about:` addresses a frame may load.
const ABOUTS: &[&str] = &["about:blank", "about:srcdoc"];
/// The scheme of an extension's own pages (B5).
const EXTENSION_SCHEME: &str = "chrome-extension";
/// The most UTF-16 units of an address read for its scheme, and an extension's ID after it:
/// `chrome-extension://`, 32 letters and `/` are 52.
const SCHEME_UNITS: usize = 64;

/// Whether a frame may load `start`, an address's first [`SCHEME_UNITS`] at most, with
/// `extensions` the IDs of the extensions loaded.
pub(crate) fn may_load(start: &str, extensions: &[String]) -> bool {
    let lower = start.to_ascii_lowercase();
    let Some((scheme, rest)) = lower.split_once(':') else {
        return false;
    };
    // A blob is its creator's: one of an extension's page is held to the same rule.
    if scheme == "blob" && rest.starts_with(EXTENSION_SCHEME) {
        return may_load(rest, extensions);
    }
    if scheme == EXTENSION_SCHEME {
        let id = rest
            .strip_prefix("//")
            .and_then(|rest| rest.split(['/', '?', '#']).next());
        // Only a whole ID, ended within what was read, is one of oso's.
        let ended = id.is_some_and(|id| rest.len() > id.len() + 2);
        return ended && id.is_some_and(|id| extensions.iter().any(|known| known == id));
    }
    PAGE_SCHEMES.contains(&scheme)
        || (scheme == "about" && ABOUTS.iter().any(|about| lower == *about))
}

/// The scheme of `start`, to name in a refusal, if it is a plain one: a letter, then letters,
/// digits, `+`, `-` and `.`, at most 32, lowercased.
pub(crate) fn plain_scheme(start: &str) -> Option<String> {
    let (scheme, _) = start.split_once(':')?;
    let mut chars = scheme.chars();
    let plain = chars.next().is_some_and(|c| c.is_ascii_alphabetic())
        && chars.all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c))
        && scheme.len() <= 32;
    plain.then(|| scheme.to_ascii_lowercase())
}

/// The resource request handler every request gets: it starts no app for a scheme, and lets
/// oso's own icon downloads read only the cache, after Chromium's own requests (`favicons`).
pub(super) fn make_resource(hooks: &'static Hooks) -> *mut cef_resource_request_handler_t {
    leak(
        cef_resource_request_handler_t {
            base: super::base::<cef_resource_request_handler_t>(),
            on_before_resource_load: Some(on_before_resource_load),
            on_resource_load_complete: Some(on_resource_load_complete),
            on_protocol_execution: Some(on_protocol_execution),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        hooks,
    )
}

/// Whether a request of a page's may fetch `start`, an address's first [`SCHEME_UNITS`] at
/// most: anything but a file, which an extension's page could otherwise read (B5b).
pub(crate) fn may_fetch(start: &str) -> bool {
    let scheme = start.split_once(':').map(|(scheme, _)| scheme);
    !scheme.is_some_and(|scheme| scheme.eq_ignore_ascii_case("file"))
}

/// Cancels a request for a file, from any of oso's pages, an extension's own included, and every
/// request of a file page's but its own address's (`files`); oso's own icon download reads only
/// the cache.
unsafe extern "C" fn on_before_resource_load(
    this: *mut _cef_resource_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    callback: *mut _cef_callback_t,
) -> cef_return_value_t {
    // SAFETY: CEF calls it on the handler `make_resource` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let file = hooks.files.allowed(unsafe { id_of(browser) });
    let most = if file.is_some() {
        ADDRESS_UNITS
    } else {
        SCHEME_UNITS
    };
    // SAFETY: a valid request of CEF's or null, for the call.
    let (start, whole) = unsafe { address_start(&hooks.table, request, most) };
    // SAFETY: as above.
    if let Some((_, true)) = unsafe { icon_request(hooks, request) } {
        // SAFETY: as above, and a request CEF lets this handler change.
        unsafe { cache_only(request) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    let may = match file {
        Some(allowed) => files::may_request(&allowed, &start, whole),
        None => may_fetch(&start),
    };
    if may { RV_CONTINUE } else { RV_CANCEL }
}

/// An icon request's address, and whether it is oso's own download, marked
/// (`favicons::MARK`); `None` for any other request, or an address too long to read whole.
///
/// # Safety
///
/// `request` is a valid request of CEF's or null, for the call.
unsafe fn icon_request(hooks: &Hooks, request: *mut _cef_request_t) -> Option<(String, bool)> {
    // SAFETY: the caller's promise.
    let kind = unsafe { request.as_ref() }?.get_resource_type?;
    // SAFETY: as above; the request's own function, on it.
    if unsafe { kind(request) } != RT_FAVICON {
        return None;
    }
    // SAFETY: as above.
    let (address, whole) = unsafe { address_start(&hooks.table, request, ADDRESS_UNITS) };
    if !whole {
        return None;
    }
    Some(match favicons::unmarked(&address) {
        Some(bare) => (bare.to_owned(), true),
        None => (address, false),
    })
}

/// Lets `request` read only the HTTP cache, never the network.
///
/// # Safety
///
/// `request` is a valid request of CEF's, which CEF lets the handler change, for the call.
unsafe fn cache_only(request: *mut _cef_request_t) {
    // SAFETY: the caller's promise.
    let Some(methods) = (unsafe { request.as_ref() }) else {
        return;
    };
    let (Some(get_flags), Some(set_flags)) = (methods.get_flags, methods.set_flags) else {
        return;
    };
    let only = c_int::try_from(UR_FLAG_ONLY_FROM_CACHE).unwrap_or(c_int::MAX);
    // SAFETY: as above; the request's own functions, on it.
    unsafe { set_flags(request, get_flags(request) | only) };
}

/// A request ended: Chromium's own request for a page's icon lets oso's download that waited
/// for it read the cache again (`favicons`).
unsafe extern "C" fn on_resource_load_complete(
    this: *mut _cef_resource_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    response: *mut _cef_response_t,
    _: cef_urlrequest_status_t,
    _: i64,
) {
    // SAFETY: CEF calls it on the handler `make_resource` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid request of CEF's or null, for the call.
    let icon = unsafe { icon_request(hooks, request) };
    // SAFETY: CEF hands a valid browser or null.
    let page = unsafe { id_of(browser) };
    if let (Some((address, false)), Some(page)) = (icon, page)
        && hooks.pages().favicons.chromium_fetched(page, &address)
    {
        (hooks.schedule)(Duration::ZERO);
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(response) };
    // SAFETY: as above.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
}

/// The first `most` UTF-16 units of `request`'s address, and whether that is all of it, the
/// string CEF gave freed.
///
/// # Safety
///
/// `request` is a valid request of CEF's or null, on the thread CEF calls with it.
pub(super) unsafe fn address_start(
    table: &Table,
    request: *mut _cef_request_t,
    most: usize,
) -> (String, bool) {
    // SAFETY: the caller's promise.
    let Some(get_url) = unsafe { request.as_ref() }.and_then(|request| request.get_url) else {
        return (String::new(), true);
    };
    // SAFETY: as above; the string is CEF's to be freed by its taker.
    let url = unsafe { get_url(request) };
    if url.is_null() {
        return (String::new(), true);
    }
    // SAFETY: a valid string of CEF's, read before it is freed.
    let start = unsafe { units(url) };
    let whole = start.len() <= most;
    let start = String::from_utf16_lossy(&start[..start.len().min(most)]);
    // SAFETY: CEF gave it to be freed by its taker, once.
    unsafe { (table.string_userfree_free)(url) };
    (start, whole)
}

/// True cancels: an address of a scheme no frame may load, or, in the main frame, one whose host
/// goes to Brave or that cannot be checked for it (B4f). A refusal in the main frame is told,
/// and a site that goes to Brave. A file page's main frame loads only its own address, decided
/// first (`files`).
pub(super) unsafe extern "C" fn on_before_browse(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    gesture: c_int,
    redirect: c_int,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `handlers::make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, RequestData>(this) }.0;
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    let file = if main {
        hooks.files.allowed(page)
    } else {
        None
    };
    // The whole address only where it is compared: a main frame's, with sites listed for
    // Brave, or a file page's.
    let most = if main && (file.is_some() || !hooks.pages().brave_sites.is_empty()) {
        ADDRESS_UNITS
    } else {
        SCHEME_UNITS
    };
    // SAFETY: a valid request of CEF's or null, on the UI thread.
    let (address, whole) = unsafe { address_start(&hooks.table, request, most) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let (Some(allowed), Some(page)) = (file, page) {
        let refusal = files::main_frame_refusal(&allowed, &address, whole, redirect != 0);
        if let Some(what) = refusal {
            let refusal = Refusal::FilePage(what);
            (hooks.events)(Event::Refused { page, refusal });
        }
        return c_int::from(refusal.is_some());
    }
    let start: String = address.chars().take(SCHEME_UNITS).collect();
    let refused = !may_load(&start, &hooks.extension_ids);
    let rule = if main {
        brave::rule(&address, &hooks.pages().brave_sites, whole)
    } else {
        Rule::Oso
    };
    let stopped = refused || rule != Rule::Oso;
    match (refused, rule, main, page) {
        (true, _, true, Some(page)) => {
            let refusal = Refusal::Scheme(plain_scheme(&start).unwrap_or_default());
            (hooks.events)(Event::Refused { page, refusal });
        }
        (false, Rule::Brave(_), _, Some(page)) => (hooks.events)(Event::BraveSite {
            page,
            address,
            gesture: gesture != 0,
        }),
        (false, Rule::Unchecked, _, Some(page)) => (hooks.events)(Event::Refused {
            page,
            refusal: Refusal::Unchecked,
        }),
        _ => {}
    }
    c_int::from(stopped)
}

/// True cancels: a page opens no new tab, as with Cmd and a click (popups are B4e's).
pub(super) unsafe extern "C" fn on_open_urlfrom_tab(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    _: *const cef_string_t,
    _: cef_window_open_disposition_t,
    _: c_int,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `handlers::make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, RequestData>(this) }.0;
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        (hooks.events)(Event::Refused {
            page,
            refusal: Refusal::NewTab,
        });
    }
    1
}

/// Every request gets the handler that starts no app; CEF's own handling stays.
pub(super) unsafe extern "C" fn get_resource_request_handler(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    _: c_int,
    _: c_int,
    _: *const cef_string_t,
    _: *mut c_int,
) -> *mut _cef_resource_request_handler_t {
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    // SAFETY: CEF calls it on the request handler `handlers::make` made, with its data.
    unsafe { data::<_, RequestData>(this) }.1
}

/// No app is ever started for a scheme.
unsafe extern "C" fn on_protocol_execution(
    _: *mut _cef_resource_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    allow_os_execution: *mut c_int,
) {
    // SAFETY: CEF gives a place for the answer, valid for the call, or null.
    if let Some(allow) = unsafe { allow_os_execution.as_mut() } {
        *allow = 0;
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
}

/// False cancels the request at once: a certificate error is refused, with no way past it.
pub(super) unsafe extern "C" fn on_certificate_error(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    _: cef_errorcode_t,
    _: *const cef_string_t,
    _: *mut _cef_sslinfo_t,
    callback: *mut _cef_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `handlers::make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, RequestData>(this) }.0;
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses; the callback is not run.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        (hooks.events)(Event::Refused {
            page,
            refusal: Refusal::Certificate,
        });
    }
    0
}

/// No client certificate is ever given: the request goes on without one.
pub(super) unsafe extern "C" fn on_select_client_certificate(
    _: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    _: c_int,
    _: *const cef_string_t,
    _: c_int,
    _: usize,
    _: *const *mut _cef_x509_certificate_t,
    callback: *mut _cef_select_client_certificate_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(select) = unsafe { callback.as_ref() }.and_then(|callback| callback.select) {
        // SAFETY: as above; null selects no certificate.
        unsafe { select(callback, std::ptr::null_mut()) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

#[cfg(test)]
mod tests {
    use super::{may_load, plain_scheme};

    #[test]
    fn a_frame_loads_web_inline_and_blank_addresses_only() {
        for taken in [
            "https://example.com/",
            "HTTP://x",
            "data:text/html,x",
            "blob:https://example.com/1",
            "about:blank",
            "about:srcdoc",
        ] {
            assert!(may_load(taken, &[]), "{taken}");
        }
        for refused in [
            "file:///etc/passwd",
            "chrome://flags",
            "about:flags",
            "devtools://x",
            "view-source:https://x",
            "mailto:a@b",
            "javascript:1",
            "zoommtg://x",
            "",
            "nothing",
        ] {
            assert!(!may_load(refused, &[]), "{refused}");
        }
        assert_eq!(plain_scheme("MAILTO:a").as_deref(), Some("mailto"));
        for refused in ["file:///etc/hosts", "FILE://x", "file:"] {
            assert!(!super::may_fetch(refused), "{refused}");
        }
        for taken in [
            "https://a/",
            "chrome-extension://x/a.js",
            "data:,",
            "blob:x",
            "filex:y",
        ] {
            assert!(super::may_fetch(taken), "{taken}");
        }
    }

    #[test]
    fn an_extensions_pages_load_only_with_the_id_of_one_loaded() {
        let ublock = "ddkjiahejlhfcafbddmgiahcphecmpfh";
        let loaded = [ublock.to_owned()];
        let page = format!("chrome-extension://{ublock}/dashboard.html");
        // As the handler reads it: its first 64 units.
        assert!(may_load(&page[..64.min(page.len())], &loaded));
        assert!(may_load(&format!("Chrome-Extension://{ublock}/"), &loaded));
        assert!(!may_load(&page, &[]));
        assert!(may_load(
            &format!("blob:chrome-extension://{ublock}/1"),
            &loaded
        ));
        for refused in [
            "chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/popup/index.html".to_owned(),
            format!("chrome-extension://{ublock}"),
            format!("chrome-extension://{ublock}x/"),
            format!("chrome-extension:{ublock}/"),
            "chrome-extension:///x".to_owned(),
            "blob:chrome-extension://aeblfdkhhhdcdjpifhhbdiojplfjncoa/1".to_owned(),
        ] {
            assert!(!may_load(&refused, &loaded), "{refused}");
        }
        assert_eq!(plain_scheme("a b:c"), None);
        assert_eq!(plain_scheme(&format!("{}:x", "a".repeat(40))), None);
    }
}
