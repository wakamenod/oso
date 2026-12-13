//! The agent's pages (ADR 0206, "The agent", B6a): a client of their own, and a request context
//! of their own, in memory, which `runtime` makes for them. So an agent's page holds none of the
//! person's cookies, history or extensions, and everything a page could ask of the person is
//! refused without asking.
//!
//! Must not depend on: `runtime`; these are among the objects it opens the agent's pages with.
//!
//! - Every frame of an agent's page, its main one and the others, redirects included, loads only
//!   `about:blank`, `about:srcdoc` and an address whose host the agent's list holds
//!   ([`agent_site`]), or one of the hosts the person let agents open ([`agent_host`]): over
//!   `https:`, or over `http:` for the person's own machine only. A main
//!   frame never loads a site that goes to Brave, which it does not open either. What is
//!   stopped is told (`Event::AgentRefused`).
//! - A new window, a JavaScript dialog (dismissed: an `alert` is closed, a `confirm` says no, a
//!   `prompt` gives nothing, and a page is always let go), an authentication, a file chooser and
//!   a download are refused; a new window and a dialog are told (`Event::AgentRefused`); permissions are refused as for every page. Nothing of an agent's
//!   page reaches the person as a question.
//! - No agent's page is made before CEF says its context is ready.
//! - Its addresses, titles, loads and closing are told as any page's, by the same handlers.
//! - A person's page lent to an agent is the person's, with the person's client and context;
//!   for a second after each of the agent's acts on it ([`guarded`], B6c), its new windows,
//!   downloads, dialogs and file choosers are refused as an agent's page's are.

use std::ffi::c_int;
use std::time::Instant;

use super::client::ClientData;
use super::display::{ADDRESS_UNITS, cut};
use super::navigation::{self, RequestData};
use super::{Event, Hooks, PageId, Refusal, brave, data, give_back, id_of, leak};
use crate::capi::{
    _cef_auth_callback_t, _cef_before_download_callback_t, _cef_browser_settings_t, _cef_browser_t,
    _cef_client_t, _cef_dialog_handler_t, _cef_dictionary_value_t, _cef_download_handler_t,
    _cef_download_item_t, _cef_file_dialog_callback_t, _cef_frame_t, _cef_jsdialog_callback_t,
    _cef_jsdialog_handler_t, _cef_life_span_handler_t, _cef_request_context_handler_t,
    _cef_request_context_t, _cef_request_handler_t, _cef_request_t, _cef_window_info_t,
    cef_browser_t, cef_client_t, cef_dialog_handler_t, cef_download_handler_t,
    cef_file_dialog_mode_t, cef_jsdialog_handler_t, cef_jsdialog_type_t, cef_life_span_handler_t,
    cef_popup_features_t, cef_request_context_handler_t, cef_request_handler_t, cef_string_list_t,
    cef_string_t, cef_window_open_disposition_t,
};

/// What oso refused an agent's page (B6a).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentRefusal {
    /// Its main frame would have gone to an address not on the agent's list, or to a site that
    /// goes to Brave.
    MainFrame,
    /// Another of its frames would have loaded an address not on the list.
    Frame,
    /// It would have opened a new window.
    Popup,
    /// It opened a JavaScript dialog, which was dismissed (ADR 0276, step 5): its kind and
    /// message, a site's text, cut to 4096 UTF-16 units; the event's address is the frame's
    /// origin.
    Dialog(super::dialogs::Dialog),
}

/// The hosts that may load over `http:` on the agent's list: the person's own machine's.
const LOOPBACK: &[&str] = &["localhost", "127.0.0.1", "[::1]"];

/// The host of `address` in ASCII, lowercased, if an agent's page may load it with `sites` the
/// agent's list: an `https:` address whose host `sites` lists, itself or as a subdomain of
/// one, or an `http:` one of such a host on the person's own machine.
pub fn agent_site(address: &str, sites: &[String]) -> Option<String> {
    // No user or password: what stands before an `@` could pass for the host where an address
    // is cut, and an agent's page has no use for them.
    let authority = address
        .split_once("://")
        .and_then(|(_, rest)| rest.split(['/', '?', '#', '\\']).next());
    if authority.is_none_or(|authority| authority.contains('@')) {
        return None;
    }
    let host = brave::brave_site(address, sites)?;
    let secure = address
        .get(..8)
        .is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    (secure || LOOPBACK.contains(&host.as_str())).then_some(host)
}

/// Whether `page`, a person's page lent to an agent, is under the guard of the agent's last
/// act ([`crate::Cef::guard_page`], B6c): if so, oso is told it refused `what`, as "a
/// download", and the caller refuses it. Guards past their time go.
pub(crate) fn guarded(hooks: &Hooks, page: PageId, what: &'static str) -> bool {
    let now = Instant::now();
    let guarded = {
        let mut pages = hooks.pages();
        pages.guarded.retain(|(_, until)| *until > now);
        pages.guarded.iter().any(|(held, _)| *held == page)
    };
    if guarded {
        let refusal = Refusal::Guarded(what);
        (hooks.events)(Event::Refused { page, refusal });
    }
    guarded
}

/// The host of `address`, in ASCII, lowercased, if an agent's page could load it were the host
/// listed: an `https:` address, or an `http:` one on the person's own machine, with no user or
/// password, whose host is plain ASCII letters, digits, dots, dashes and underscores, or an IPv6
/// address in brackets. The person is asked about such a host, shown as this gives it.
pub fn agent_host(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    if authority.contains('@') {
        return None;
    }
    let host = brave::web_host(authority)?;
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_');
    let ipv6 = |c: char| c.is_ascii_hexdigit() || matches!(c, '[' | ']' | ':' | '.');
    let fits = host.chars().all(plain) || (host.starts_with('[') && host.chars().all(ipv6));
    let reached = scheme.eq_ignore_ascii_case("https")
        || (scheme.eq_ignore_ascii_case("http") && LOOPBACK.contains(&host.as_str()));
    (fits && reached).then_some(host)
}

/// Whether a frame of an agent's page may load `address`, with `sites` the agent's list and
/// `hosts` those the person let agents open, each only itself: never one of more than
/// [`ADDRESS_UNITS`] UTF-16 units, of which oso read only part.
pub(crate) fn agent_may_load(address: &str, sites: &[String], hosts: &[String]) -> bool {
    if address.encode_utf16().count() > ADDRESS_UNITS {
        return false;
    }
    let lower = address.to_ascii_lowercase();
    lower == "about:blank"
        || lower == "about:srcdoc"
        || agent_site(address, sites).is_some()
        || agent_host(address).is_some_and(|host| hosts.contains(&host))
}

/// The objects an agent's page is opened with.
pub(crate) struct AgentObjects {
    pub(crate) client: *mut cef_client_t,
    pub(crate) context: *mut cef_request_context_handler_t,
}

/// Makes the agent's client over `shared`, the handlers of every page's client it keeps as they
/// are (its display, load, focus and permission handlers), and its context's handler, for good.
pub(super) fn make(hooks: &'static Hooks, shared: &ClientData) -> AgentObjects {
    let life = leak(
        cef_life_span_handler_t {
            base: super::base::<cef_life_span_handler_t>(),
            on_before_popup: Some(on_before_popup),
            on_before_popup_aborted: None,
            on_before_dev_tools_popup: None,
            on_after_created: Some(super::popups::on_after_created),
            do_close: Some(super::do_close),
            on_before_close: Some(super::on_before_close),
        },
        hooks,
    );
    let request = leak(
        cef_request_handler_t {
            base: super::base::<cef_request_handler_t>(),
            on_before_browse: Some(on_before_browse),
            on_open_urlfrom_tab: Some(navigation::on_open_urlfrom_tab),
            get_resource_request_handler: Some(navigation::get_resource_request_handler),
            get_auth_credentials: Some(get_auth_credentials),
            on_certificate_error: Some(navigation::on_certificate_error),
            on_select_client_certificate: Some(navigation::on_select_client_certificate),
            on_render_process_terminated: Some(super::renderer::on_render_process_terminated),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        (hooks, navigation::make_resource(hooks)),
    );
    let jsdialog = leak(
        cef_jsdialog_handler_t {
            base: super::base::<cef_jsdialog_handler_t>(),
            on_jsdialog: Some(on_jsdialog),
            on_before_unload_dialog: Some(super::dialogs::on_before_unload_dialog),
            on_reset_dialog_state: None,
            on_dialog_closed: None,
        },
        hooks,
    );
    let dialog = leak(
        cef_dialog_handler_t {
            base: super::base::<cef_dialog_handler_t>(),
            on_file_dialog: Some(on_file_dialog),
        },
        hooks,
    );
    let download = leak(
        cef_download_handler_t {
            base: super::base::<cef_download_handler_t>(),
            can_download: Some(can_download),
            on_before_download: Some(on_before_download),
            on_download_updated: None,
        },
        hooks,
    );
    let client = super::client::make(ClientData {
        life,
        request,
        jsdialog,
        dialog,
        display: shared.display,
        load: shared.load,
        focus: shared.focus,
        keyboard: shared.keyboard,
        permission: shared.permission,
        download,
    });
    let context = leak(
        cef_request_context_handler_t {
            base: super::base::<cef_request_context_handler_t>(),
            on_request_context_initialized: Some(on_request_context_initialized),
            get_resource_request_handler: None,
        },
        hooks,
    );
    AgentObjects { client, context }
}

/// An agent's context, with the reference CEF gave when it was made, and whether CEF has said
/// it is ready.
pub(crate) struct AgentContext {
    pub(crate) context: std::ptr::NonNull<_cef_request_context_t>,
    pub(crate) ready: bool,
}

// SAFETY: as for `Browser`: used on the main thread only, by `runtime` and the handler CEF calls
// there; in a `Mutex` only because `Hooks` is shared with CEF's other threads.
unsafe impl Send for AgentContext {}

/// An agent's context is ready: if it is one oso holds, oso is told that that agent's pages may
/// be made.
unsafe extern "C" fn on_request_context_initialized(
    this: *mut _cef_request_context_handler_t,
    context: *mut _cef_request_context_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    let held: Vec<(u64, std::ptr::NonNull<_cef_request_context_t>)> = (hooks.pages())
        .agent_contexts
        .iter()
        .filter(|(_, held)| !held.ready)
        .map(|(owner, held)| (*owner, held.context))
        .collect();
    // Each agent's profile predicts nothing either; its pages are no file page's, so this is
    // only the person's profile's rule kept the same.
    // SAFETY: CEF's context or null, on its UI thread.
    let _ = unsafe { super::prediction::turn_off(&hooks.table, context) };
    // FedCM's chooser crashes an Alloy-style browser in any profile (`fedcm`).
    // SAFETY: as above.
    if let Err(why) = unsafe { super::fedcm::block(context) } {
        log::warn!("FedCM could not be blocked in an agent's profile: {why}");
    }
    // SAFETY: a valid context or null, and ones oso holds, on the main thread.
    let found =
        (held.into_iter()).find(|(_, held)| unsafe { same_context(context, held.as_ptr()) });
    if let Some((owner, _)) = found {
        let mut pages = hooks.pages();
        if let Some((_, held)) = (pages.agent_contexts.iter_mut()).find(|(held, _)| *held == owner)
        {
            held.ready = true;
        }
        drop(pages);
        (hooks.events)(Event::AgentReady);
    }
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(context) };
}

/// Whether `context` and `held` are the same context.
///
/// # Safety
///
/// `context` is null or a valid context; `held` a valid one whose reference oso keeps.
unsafe fn same_context(
    context: *mut _cef_request_context_t,
    held: *mut _cef_request_context_t,
) -> bool {
    // SAFETY: the caller's promise.
    let Some(is_same) = (unsafe { context.as_ref() }).and_then(|context| context.is_same) else {
        return false;
    };
    // CEF gives back the reference a structure passed to it comes with, so one is added.
    // SAFETY: a valid structure, on the main thread.
    unsafe { super::add_reference(held) };
    // SAFETY: both valid, on the main thread.
    unsafe { is_same(context, held) != 0 }
}

/// True cancels: an address not on the agent's list, in any frame, or a site that goes to
/// Brave, in the main frame. oso is told what was stopped.
unsafe extern "C" fn on_before_browse(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    frame: *mut _cef_frame_t,
    request: *mut _cef_request_t,
    _: c_int,
    _: c_int,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, RequestData>(this) }.0;
    // SAFETY: CEF hands a valid frame or null.
    let is_main = unsafe { frame.as_ref() }.and_then(|methods| methods.is_main);
    // SAFETY: a valid frame's own function, which takes the frame itself.
    let main = is_main.is_some_and(|is_main| unsafe { is_main(frame) } != 0);
    // SAFETY: a valid request of CEF's or null, on the UI thread.
    let (address, whole) =
        unsafe { navigation::address_start(&hooks.table, request, ADDRESS_UNITS) };
    // An address longer than what was read is refused: cut, its user could pass for a listed
    // host.
    let refused = {
        let pages = hooks.pages();
        !whole
            || !agent_may_load(&address, &pages.agent_sites, &pages.agent_hosts)
            || (main && brave::brave_site(&address, &pages.brave_sites).is_some())
    };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(request) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if refused && let Some(page) = page {
        let refusal = if main {
            AgentRefusal::MainFrame
        } else {
            AgentRefusal::Frame
        };
        tell(hooks, page, address, refusal);
    }
    c_int::from(refused)
}

/// Tells oso what an agent's page was refused.
fn tell(hooks: &Hooks, page: PageId, address: String, refusal: AgentRefusal) {
    (hooks.events)(Event::AgentRefused {
        page,
        address,
        refusal,
    });
}

/// An agent's page opens no new window: refused, and oso told.
unsafe extern "C" fn on_before_popup(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
    frame: *mut _cef_frame_t,
    _: c_int,
    target: *const cef_string_t,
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
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: CEF's string or null, for the call.
    let address = unsafe { cut(target, ADDRESS_UNITS) };
    if let Some(page) = page {
        tell(hooks, page, address, AgentRefusal::Popup);
    }
    // True cancels the popup.
    1
}

/// No credentials: the request goes on without them.
unsafe extern "C" fn get_auth_credentials(
    _: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: c_int,
    _: *const cef_string_t,
    _: c_int,
    _: *const cef_string_t,
    _: *const cef_string_t,
    callback: *mut _cef_auth_callback_t,
) -> c_int {
    // SAFETY: each came with a reference, which nothing else uses; the callback is not run.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    0
}

/// Dismissed with no question: CEF closes an `alert`, says no to a `confirm` and gives nothing
/// to a `prompt`; oso is told what it was.
unsafe extern "C" fn on_jsdialog(
    this: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    origin: *const cef_string_t,
    kind: cef_jsdialog_type_t,
    message: *const cef_string_t,
    default: *const cef_string_t,
    callback: *mut _cef_jsdialog_callback_t,
    suppress: *mut c_int,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF's strings or null, for the call.
    let (dialog, origin) = unsafe {
        (
            super::dialogs::dialog_of(kind, message, default),
            cut(origin, ADDRESS_UNITS),
        )
    };
    // SAFETY: CEF gives a place for the answer, valid for the call, or null.
    if let Some(suppress) = unsafe { suppress.as_mut() } {
        *suppress = 1;
    }
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: each came with a reference, which nothing else uses; CEF runs the callback.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    if let Some(page) = page {
        tell(hooks, page, origin, AgentRefusal::Dialog(dialog));
    }
    0
}

/// Every file chooser is cancelled.
unsafe extern "C" fn on_file_dialog(
    _: *mut _cef_dialog_handler_t,
    browser: *mut _cef_browser_t,
    _: cef_file_dialog_mode_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    callback: *mut _cef_file_dialog_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel) {
        // SAFETY: as above.
        unsafe { cancel(callback) };
    }
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    1
}

/// False: an agent's page downloads nothing.
unsafe extern "C" fn can_download(
    _: *mut _cef_download_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
) -> c_int {
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    0
}

/// Not reached, as no download is allowed; were it, the callback goes unanswered, and false
/// leaves CEF's default, which cancels it in an Alloy page.
unsafe extern "C" fn on_before_download(
    _: *mut _cef_download_handler_t,
    browser: *mut _cef_browser_t,
    item: *mut _cef_download_item_t,
    _: *const cef_string_t,
    callback: *mut _cef_before_download_callback_t,
) -> c_int {
    // SAFETY: each came with a reference, which nothing else uses.
    unsafe { give_back(callback) };
    // SAFETY: as above.
    unsafe { give_back(item) };
    // SAFETY: as above.
    unsafe { give_back(browser) };
    0
}

#[cfg(test)]
mod tests {
    use super::{agent_host, agent_may_load, agent_site};

    fn sites(list: &[&str]) -> Vec<String> {
        list.iter().map(|&site| site.to_owned()).collect()
    }

    #[test]
    fn an_agent_loads_only_listed_hosts_over_https_or_its_own_machine_over_http() {
        let listed = sites(&["docs.rs", "127.0.0.1", "localhost"]);
        for (address, host) in [
            ("https://docs.rs/", "docs.rs"),
            ("https://serde.docs.rs/a?b#c", "serde.docs.rs"),
            ("http://127.0.0.1:8765/a.html", "127.0.0.1"),
            ("https://127.0.0.1/", "127.0.0.1"),
            ("http://localhost:3000/", "localhost"),
        ] {
            assert_eq!(
                agent_site(address, &listed).as_deref(),
                Some(host),
                "{address}"
            );
        }
        for address in [
            "http://docs.rs/",
            "https://notdocs.rs/",
            "https://docs.rs.evil.test/",
            "https://evil.test/?u=https://docs.rs/",
            "http://[::1]:8000/",
            "data:text/html,https://docs.rs/",
            "blob:https://docs.rs/1",
            "chrome-extension://docs.rs/",
            "file:///etc/hosts",
            "https://user@docs.rs/",
            "https://docs.rs@evil.test/",
            "",
        ] {
            assert_eq!(agent_site(address, &listed), None, "{address}");
        }
        assert_eq!(agent_site("https://docs.rs/", &[]), None);
    }

    #[test]
    fn a_host_the_person_let_agents_open_is_itself_only() {
        let hosts = sites(&["example.com", "localhost"]);
        for address in [
            "https://example.com/a?b",
            "https://EXAMPLE.com:8443/",
            "http://localhost:8765/set",
        ] {
            assert!(agent_may_load(address, &[], &hosts), "{address}");
        }
        for address in [
            "https://www.example.com/",
            "http://example.com/",
            "https://example.com.evil.test/",
            "https://user@example.com/",
            "https://localhost.evil.test/",
        ] {
            assert!(!agent_may_load(address, &[], &hosts), "{address}");
        }
    }

    #[test]
    fn only_a_plain_https_host_or_one_on_this_machine_is_asked_about() {
        for (address, host) in [
            ("https://Docs.RS/x", "docs.rs"),
            ("https://xn--bcher-kva.example/", "xn--bcher-kva.example"),
            ("http://127.0.0.1:8765/", "127.0.0.1"),
            ("http://[::1]/", "[::1]"),
            ("https://[2001:db8::1]:8443/", "[2001:db8::1]"),
        ] {
            assert_eq!(agent_host(address).as_deref(), Some(host), "{address}");
        }
        for address in [
            "http://example.com/",
            "https://bücher.example/",
            "https://a@b.example/",
            "ftp://example.com/",
            "data:text/html,x",
            "https://exa mple.com/",
            "https:///x",
        ] {
            assert_eq!(agent_host(address), None, "{address}");
        }
    }

    #[test]
    fn an_agents_frame_loads_blank_and_listed_addresses_only() {
        let listed = sites(&["docs.rs"]);
        for address in [
            "about:blank",
            "ABOUT:BLANK",
            "about:srcdoc",
            "https://docs.rs/",
        ] {
            assert!(agent_may_load(address, &listed, &[]), "{address}");
        }
        for address in [
            "about:flags",
            "about:blank#x",
            "data:text/html,x",
            "https://example.com/",
        ] {
            assert!(!agent_may_load(address, &listed, &[]), "{address}");
        }
        assert!(!agent_may_load("https://docs.rs/", &[], &[]));
        // An address longer than oso reads is refused whole: cut, its user could pass for a
        // listed host.
        let units = super::ADDRESS_UNITS;
        let head = "https://".len();
        let long = format!(
            "https://{}.docs.rs@evil.test/",
            "a".repeat(units - head - ".docs.rs".len())
        );
        assert!(!agent_may_load(&long, &listed, &[]));
        let cut: String = long.chars().take(units + 1).collect();
        assert!(!agent_may_load(&cut, &listed, &[]));
        let fits = format!(
            "https://docs.rs/{}",
            "a".repeat(units - "https://docs.rs/".len())
        );
        assert!(agent_may_load(&fits, &listed, &[]));
        assert!(!agent_may_load(&format!("{fits}a"), &listed, &[]));
    }
}
