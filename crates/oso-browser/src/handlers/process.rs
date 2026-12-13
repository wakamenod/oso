//! oso's app for CEF, and its browser process's handler (ADR 0206, "Settings oso fixes"): the
//! browser process's command line holds only switches on oso's list, the pump is asked for
//! work when CEF wants it, oso is told once its context is ready, oso's extensions loaded and
//! no other (B5), every helper CEF starts is told to oso, renderers from the Renderer
//! helper (E1), and another process's start on the same profile opens nothing here.
//!
//! Must not depend on: `runtime`; this is one of the objects it starts CEF with.

use std::ffi::c_int;
use std::path::PathBuf;
use std::time::Duration;

use super::{Event, Hooks, data, fedcm, give_back, leak, prediction};
use crate::capi::{
    _cef_app_t, _cef_browser_process_handler_t, _cef_client_t, cef_app_t,
    cef_browser_process_handler_t, cef_client_t, cef_command_line_t, cef_string_t,
};
use crate::strings::{self, CefText};

/// The switches the browser process's command line may hold: those CEF writes from the
/// settings oso fixes, and those oso adds. CEF reads none from oso's own arguments
/// (`command_line_args_disabled`), so any other came from somewhere oso does not know, such as
/// `--remote-debugging-port`, `--no-sandbox` or `--load-extension`, and is dropped.
const ALLOWED: &[&str] = &[
    "browser-subprocess-path",
    "framework-dir-path",
    "main-bundle-path",
    "user-data-dir",
    "disk-cache-dir",
    "log-file",
    "log-severity",
    "lang",
    "resources-dir-path",
    "locales-dir-path",
    "enable-features",
    "disable-features",
    "disable-blink-features",
    "disable-component-update",
    "disable-chrome-login-prompt",
];

/// The switches oso adds, without a value: component updates would fetch code oso has not
/// checked, and a site's or a proxy's login goes to oso's prompts, `GetAuthCredentials`, not
/// to Chrome's own, which oso cannot show (ADR 0206, B4e).
const ADDED: &[&str] = &["disable-component-update", "disable-chrome-login-prompt"];

/// The switches oso gives its extensions' directories (step B5): those load, and every other
/// extension, as one an external provider or a policy names, is turned off.
const EXTENSION_SWITCHES: [&str; 2] = ["load-extension", "disable-extensions-except"];

/// The switch that turns every extension off, when oso loads none.
const NO_EXTENSIONS: &str = "disable-extensions";

/// The switches that turn Web Bluetooth off in the browser process too, by Chromium's kill
/// switch for its permission, a field trial forced with its parameter (ADR 0206, "Devices and
/// the local network"). Any such switch from elsewhere is dropped first, as neither is on the
/// list.
const BLUETOOTH_KILL_SWITCH: [(&str, &str); 2] = [
    ("force-fieldtrials", "PermissionsKillSwitch/oso"),
    (
        "force-fieldtrial-params",
        "PermissionsKillSwitch.oso:Bluetooth/blocked",
    ),
];

/// The extension switches oso adds, with their values, for `dirs`, the directories of those it
/// loads joined by commas, or none.
fn extension_switches(dirs: Option<&str>) -> Vec<(&'static str, Option<&str>)> {
    match dirs {
        Some(dirs) => EXTENSION_SWITCHES.map(|name| (name, Some(dirs))).to_vec(),
        None => vec![(NO_EXTENSIONS, None)],
    }
}

/// The switch for CEF's mock keychain, which oso adds where the profile is not to use the
/// person's keychain (ADR 0206, Q2), and drops elsewhere.
const MOCK_KEYCHAIN: &str = "use-mock-keychain";

/// Features oso turns off: the media router looks for devices on the local network, which
/// macOS asks the person about, Web Serial lists Bluetooth serial ports, which reaches
/// Bluetooth (ADR 0206, "Bluetooth"), and WebUSB and WebHID reach devices oso's browser has no
/// use for (ADR 0206, "Devices and the local network"). The rest reach Google with no page
/// asking (ADR 0206, "What CEF reaches on its own"): a preconnect to the default search engine,
/// the network time query, and AI Mode's eligibility check. `MacAppCodeSignClone` is
/// Chromium's copy of `oso.app` at each start, whose main executable is a hard link to the
/// running one: macOS then names the running oso by that throwaway copy, so a permission given
/// to what oso runs lands on it and does not stay, and a copy left by an oso that did not quit
/// cleanly stays until a reboot (ADR 0206, "Chromium's copy of `oso.app`").
const DISABLED_FEATURES: &[&str] = &[
    "MediaRouter",
    "DialMediaRouteProvider",
    "WebSerialAPI",
    "WebUSB",
    "WebHID",
    "PreconnectToSearch",
    "NetworkTimeServiceQuerying",
    "AimEnabled",
    "MacAppCodeSignClone",
];

/// The page APIs oso takes out of Blink: Web Bluetooth, and digital credentials, whose
/// cross-device flow uses Bluetooth as WebAuthn's hybrid transport does, so that no page
/// reaches Bluetooth through them (ADR 0206, "Bluetooth"); WebUSB; and Web Share, which opens
/// macOS's share sheet (ADR 0206, "Devices and the local network").
const DISABLED_BLINK_FEATURES: &[&str] = &[
    "WebBluetooth",
    "WebIdentityDigitalCredentials",
    "WebIdentityDigitalCredentialsCreation",
    "WebUSB",
    "WebShare",
];

/// Features oso turns on: Chromium's local network checks for WebRTC, so that a page's WebRTC
/// connection to the local network asks, as its other requests there do, and oso refuses
/// (ADR 0206, "Devices and the local network").
const ENABLED_FEATURES: &[&str] = &["LocalNetworkAccessChecksWebRTC"];

/// The switches whose value oso adds names to, with those names: what the line held before
/// stays, oso's come after it.
const NAME_LISTS: [(&str, &[&str]); 3] = [
    ("disable-features", DISABLED_FEATURES),
    ("disable-blink-features", DISABLED_BLINK_FEATURES),
    ("enable-features", ENABLED_FEATURES),
];

/// The value of a name-list switch that held `before`, with oso's `names` added.
fn with_names(before: &str, names: &[&str]) -> String {
    let ours = names.join(",");
    if before.is_empty() {
        ours
    } else {
        format!("{before},{ours}")
    }
}

/// Makes the app and its browser process's handler, for good.
pub(super) fn make(hooks: &'static Hooks, foreign: *mut cef_client_t) -> *mut cef_app_t {
    let process = leak(
        cef_browser_process_handler_t {
            base: super::base::<cef_browser_process_handler_t>(),
            get_default_client: Some(get_default_client),
            on_context_initialized: Some(on_context_initialized),
            on_before_child_process_launch: Some(on_before_child_process_launch),
            on_schedule_message_pump_work: Some(on_schedule_message_pump_work),
            on_already_running_app_relaunch: Some(on_already_running_app_relaunch),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        (hooks, foreign),
    );
    leak(
        cef_app_t {
            base: super::base::<cef_app_t>(),
            on_before_command_line_processing: Some(on_before_command_line_processing),
            get_browser_process_handler: Some(get_browser_process_handler),
            // SAFETY: all zeros is valid for the rest: no function, so CEF's default.
            ..unsafe { std::mem::zeroed() }
        },
        (hooks, process),
    )
}

type AppData = (&'static Hooks, *mut cef_browser_process_handler_t);

unsafe extern "C" fn get_browser_process_handler(
    this: *mut _cef_app_t,
) -> *mut _cef_browser_process_handler_t {
    // SAFETY: CEF calls it on the app `make` made, with this data.
    let (_, process) = unsafe { data::<_, AppData>(this) };
    *process
}

unsafe extern "C" fn on_before_command_line_processing(
    this: *mut _cef_app_t,
    process_type: *const cef_string_t,
    line: *mut cef_command_line_t,
) {
    // SAFETY: as above.
    let (hooks, _) = unsafe { data::<_, AppData>(this) };
    // SAFETY: CEF's string, valid for the call.
    let browser_process = unsafe { strings::units(process_type) }.is_empty();
    if browser_process && !line.is_null() {
        // SAFETY: a valid command line, for the call.
        unsafe { keep_only_oso_s(hooks, line) };
    }
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(line) };
}

/// Drops every switch not on oso's list from `line`, telling oso each, then adds oso's.
///
/// # Safety
///
/// `line` is a valid command line of CEF's, for the call.
unsafe fn keep_only_oso_s(hooks: &Hooks, line: *mut cef_command_line_t) {
    let table = &hooks.table;
    // SAFETY: the caller's promise.
    let methods = unsafe { &*line };
    let (Some(get_switches), Some(remove), Some(append), Some(append_value), Some(get_value)) = (
        methods.get_switches,
        methods.remove_switch,
        methods.append_switch,
        methods.append_switch_with_value,
        methods.get_switch_value,
    ) else {
        return;
    };
    // SAFETY: a plain allocation, freed below.
    let map = unsafe { (table.string_map_alloc)() };
    if map.is_null() {
        return;
    }
    // SAFETY: `map` is a valid map, filled with copies.
    unsafe { get_switches(line, map) };
    let mut dropped = Vec::new();
    // SAFETY: `map` is valid.
    let count = unsafe { (table.string_map_size)(map) };
    for index in 0..count {
        // SAFETY: all zeros is an empty string.
        let mut key: cef_string_t = unsafe { std::mem::zeroed() };
        // SAFETY: `index` is below the map's size; `key` gets a copy, cleared below.
        if unsafe { (table.string_map_key)(map, index, &raw mut key) } == 0 {
            continue;
        }
        // SAFETY: `key` holds CEF's copy, read before it is cleared.
        let name = unsafe { strings::read(&raw const key) };
        // SAFETY: `key`'s copy is freed once.
        unsafe { (table.string_clear)(&raw mut key) };
        if !kept(&name, hooks.mock_keychain) {
            dropped.push(name);
        }
    }
    // SAFETY: `map` came from `string_map_alloc` and is freed once.
    unsafe { (table.string_map_free)(map) };
    for name in dropped {
        let cef = CefText::new(&name);
        // SAFETY: `cef` lives over the call, which copies it.
        unsafe { remove(line, &cef.as_cef()) };
        (hooks.events)(Event::SwitchDropped(name));
    }
    for name in added(hooks.mock_keychain) {
        let cef = CefText::new(name);
        // SAFETY: as above.
        unsafe { append(line, &cef.as_cef()) };
    }
    // oso's extensions, and no other: any `--load-extension` from elsewhere was dropped above.
    for (name, value) in extension_switches(hooks.extensions.as_deref()) {
        let name = CefText::new(name);
        match value {
            Some(value) => {
                let value = CefText::new(value);
                // SAFETY: as above.
                unsafe { append_value(line, &name.as_cef(), &value.as_cef()) };
            }
            // SAFETY: as above.
            None => unsafe { append(line, &name.as_cef()) },
        }
    }
    for (name, value) in BLUETOOTH_KILL_SWITCH {
        let (name, value) = (CefText::new(name), CefText::new(value));
        // SAFETY: as above.
        unsafe { append_value(line, &name.as_cef(), &value.as_cef()) };
    }
    for (switch, names) in NAME_LISTS {
        let name = CefText::new(switch);
        // SAFETY: as above; CEF gives a string to be freed by its taker.
        let before = unsafe { strings::take(table, get_value(line, &name.as_cef())) };
        let value = CefText::new(&with_names(&before, names));
        // SAFETY: as above.
        unsafe { append_value(line, &name.as_cef(), &value.as_cef()) };
    }
}

/// CEF's context is ready, so pages may be made: network prediction is turned off for the
/// person's profile (`prediction`), FedCM is blocked in it (`fedcm`), and oso is told.
unsafe extern "C" fn on_context_initialized(this: *mut _cef_browser_process_handler_t) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, ProcessData>(this) }.0;
    // SAFETY: CEF's function, on its UI thread: the global context, with a reference.
    let context = unsafe { (hooks.table.request_context_get_global_context)() };
    // SAFETY: as above; null or a valid context.
    let off = unsafe { prediction::turn_off(&hooks.table, context) };
    // SAFETY: as above. A profile it could not block FedCM in is one where FedCM's chooser
    // may still crash the browser process; nothing else oso does depends on it, so it is only
    // said in oso's log.
    if let Err(why) = unsafe { fedcm::block(context) } {
        log::warn!("FedCM could not be blocked in the person's profile: {why}");
    }
    // SAFETY: the reference it came with, used no more.
    unsafe { give_back(context) };
    let off = off.is_ok();
    (hooks.prediction_off).store(off, std::sync::atomic::Ordering::Release);
    (hooks.events)(Event::ContextReady);
}

/// What oso keeps with the browser process's handler: the hooks, and the client of browsers oso
/// did not make.
type ProcessData = (&'static Hooks, *mut cef_client_t);

/// The client CEF gives a browser it makes itself, as for an extension's new tab: oso's own
/// for such browsers, which loads nothing and closes them (B5b). Without one, CEF would leave
/// them unmanaged, in a window of Chrome's own.
unsafe extern "C" fn get_default_client(
    this: *mut _cef_browser_process_handler_t,
) -> *mut _cef_client_t {
    // SAFETY: CEF calls it on the handler `make` made, with this data.
    unsafe { data::<_, ProcessData>(this) }.1
}

unsafe extern "C" fn on_before_child_process_launch(
    this: *mut _cef_browser_process_handler_t,
    line: *mut cef_command_line_t,
) {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, ProcessData>(this) }.0;
    if !line.is_null() {
        // SAFETY: a valid command line, for the call.
        let spawned = unsafe { program_for(hooks, line) };
        (hooks.events)(spawned);
    }
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(line) };
}

/// Moves a renderer to the Renderer helper, and says what CEF starts.
///
/// # Safety
///
/// `line` is a valid command line of CEF's, for the call.
unsafe fn program_for(hooks: &Hooks, line: *mut cef_command_line_t) -> Event {
    let table = &hooks.table;
    // SAFETY: the caller's promise.
    let methods = unsafe { &*line };
    let kind = methods.get_switch_value.map_or_else(String::new, |get| {
        let name = CefText::new("type");
        // SAFETY: `name` lives over the call; CEF gives a string to be freed by its taker.
        unsafe { strings::take(table, get(line, &name.as_cef())) }
    });
    if kind == "renderer"
        && let Some(set) = methods.set_program
    {
        // SAFETY: the program's text lives in the hooks, for good; CEF copies it.
        unsafe { set(line, &hooks.renderer.as_cef()) };
    }
    let program = methods.get_program.map_or_else(String::new, |get| {
        // SAFETY: as above.
        unsafe { strings::take(table, get(line)) }
    });
    Event::Spawned {
        kind,
        program: PathBuf::from(program),
    }
}

/// Another process started CEF on this profile, which CEF refused, and told this one: nothing
/// is done. CEF's default would open a window of its own, outside oso's (ADR 0206, B1d, E7).
unsafe extern "C" fn on_already_running_app_relaunch(
    _: *mut _cef_browser_process_handler_t,
    line: *mut cef_command_line_t,
    _: *const cef_string_t,
) -> c_int {
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(line) };
    // True: handled, so CEF opens nothing.
    1
}

unsafe extern "C" fn on_schedule_message_pump_work(
    this: *mut _cef_browser_process_handler_t,
    delay_ms: i64,
) {
    // SAFETY: as in `on_before_child_process_launch`.
    let hooks: &Hooks = unsafe { data::<_, ProcessData>(this) }.0;
    (hooks.schedule)(delay(delay_ms));
}

/// Whether the browser process's command line keeps the switch `name`, with the mock keychain
/// or without.
fn kept(name: &str, mock_keychain: bool) -> bool {
    ALLOWED.contains(&name) || (mock_keychain && name == MOCK_KEYCHAIN)
}

/// The switches oso adds, with the mock keychain or without.
fn added(mock_keychain: bool) -> impl Iterator<Item = &'static str> {
    ADDED
        .iter()
        .copied()
        .chain(mock_keychain.then_some(MOCK_KEYCHAIN))
}

/// The delay CEF asks for, none if it is not positive. CEF gives whole milliseconds, cut
/// down from its next task's time, so a positive one is made a millisecond longer: a call
/// before that task is due would wait for it, inside CEF, on the main thread (B2).
fn delay(ms: i64) -> Duration {
    match u64::try_from(ms) {
        Ok(0) | Err(_) => Duration::ZERO,
        Ok(ms) => Duration::from_millis(ms.saturating_add(1)),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{
        BLUETOOTH_KILL_SWITCH, MOCK_KEYCHAIN, NAME_LISTS, added, delay, extension_switches, kept,
        with_names,
    };

    /// The names oso adds to the switch `switch`.
    fn names_of(switch: &str) -> &'static [&'static str] {
        (NAME_LISTS.iter())
            .find(|(name, _)| *name == switch)
            .map_or(&[], |(_, names)| names)
    }

    #[test]
    fn the_page_apis_that_reach_bluetooth_are_off() {
        // Chromium 158 asks macOS for Bluetooth through these without checking that oso's
        // Info.plist allows it, which macOS answers by ending the process (ADR 0206,
        // "Bluetooth").
        for api in [
            "WebBluetooth",
            "WebIdentityDigitalCredentials",
            "WebIdentityDigitalCredentialsCreation",
        ] {
            assert!(names_of("disable-blink-features").contains(&api), "{api}");
        }
        assert!(names_of("disable-features").contains(&"WebSerialAPI"));
        // The media router's local network search stays off.
        for feature in ["MediaRouter", "DialMediaRouteProvider"] {
            assert!(names_of("disable-features").contains(&feature), "{feature}");
        }
        // WebAuthn stays: a security key over USB keeps working.
        assert!(!names_of("disable-blink-features").contains(&"WebAuth"));
    }

    #[test]
    fn the_device_apis_oso_has_no_use_for_are_off() {
        // ADR 0206, "Devices and the local network".
        for feature in ["WebUSB", "WebHID"] {
            assert!(names_of("disable-features").contains(&feature), "{feature}");
        }
        for api in ["WebUSB", "WebShare"] {
            assert!(names_of("disable-blink-features").contains(&api), "{api}");
        }
        let webrtc = "LocalNetworkAccessChecksWebRTC";
        assert!(names_of("enable-features").contains(&webrtc));
    }

    #[test]
    fn chromium_makes_no_copy_of_the_app() {
        // ADR 0206, "Chromium's copy of `oso.app`": the feature's name, which Chromium derives
        // from `kMacAppCodeSignClone`, is off, and nothing turns it on.
        let clone = "MacAppCodeSignClone";
        assert!(names_of("disable-features").contains(&clone));
        assert!(!names_of("enable-features").contains(&clone));
    }

    #[test]
    fn web_bluetooth_is_off_in_the_browser_process_too() {
        // Chromium's kill switch for Web Bluetooth's permission, read by
        // `ChromeBluetoothDelegate::AllowWebBluetooth`: the trial forced, and its parameter.
        let [(trials, trial), (params, param)] = BLUETOOTH_KILL_SWITCH;
        assert_eq!(
            (trials, params),
            ("force-fieldtrials", "force-fieldtrial-params")
        );
        let group = trial.strip_prefix("PermissionsKillSwitch/").unwrap();
        assert_eq!(
            param,
            format!("PermissionsKillSwitch.{group}:Bluetooth/blocked")
        );
        // From elsewhere, each is dropped before oso's are added.
        assert!(!kept(trials, true) && !kept(params, true));
    }

    /// The usage text `Info.plist` gives for `key`, if it has one.
    fn usage_text(key: &str) -> Option<&'static str> {
        let plist = include_str!("../../../../packaging/macos/Info.plist");
        let key = format!("<key>{key}</key>");
        let after = plist.split_once(&key).map(|(_, after)| after.trim_start());
        after
            .and_then(|after| after.strip_prefix("<string>"))
            .and_then(|after| after.split_once("</string>"))
            .map(|(text, _)| text)
    }

    #[test]
    fn the_bundle_lets_macos_ask_about_bluetooth() {
        // WebAuthn's hybrid transport still asks macOS for Bluetooth, as no switch stops it;
        // without a usage text macOS ends oso when it does (ADR 0206, "Bluetooth").
        let text = usage_text("NSBluetoothAlwaysUsageDescription");
        assert!(
            text.is_some_and(|text| text.contains("does not use Bluetooth")),
            "{text:?}"
        );
    }

    #[test]
    fn the_bundle_says_what_the_local_network_is_for() {
        // A page on the local network, or a page's WebRTC, makes macOS ask about it, and its
        // question names oso's one use (ADR 0206, "Devices and the local network").
        let text = usage_text("NSLocalNetworkUsageDescription");
        assert!(
            text.is_some_and(|text| text.contains("pages you open on it")),
            "{text:?}"
        );
    }

    #[test]
    fn oso_s_names_follow_those_the_line_held() {
        for (switch, names) in NAME_LISTS {
            assert!(kept(switch, false), "{switch}");
            assert_eq!(with_names("", names), names.join(","));
            assert_eq!(
                with_names("Other", names),
                format!("Other,{}", names.join(","))
            );
        }
    }

    #[test]
    fn oso_s_extensions_load_and_no_other_or_none_at_all() {
        assert_eq!(
            extension_switches(Some("/r/a,/r/b")),
            [
                ("load-extension", Some("/r/a,/r/b")),
                ("disable-extensions-except", Some("/r/a,/r/b")),
            ]
        );
        assert_eq!(extension_switches(None), [("disable-extensions", None)]);
        // From elsewhere, each is dropped before oso's are added.
        for name in [
            "load-extension",
            "disable-extensions-except",
            "disable-extensions",
        ] {
            assert!(!kept(name, true), "{name}");
        }
    }

    #[test]
    fn oso_s_own_switches_are_allowed_and_the_dangerous_are_not() {
        for mock in [true, false] {
            for added in added(mock) {
                assert!(kept(added, mock), "{added}");
            }
        }
        for allowed in [
            "user-data-dir",
            "log-file",
            "browser-subprocess-path",
            "disable-features",
        ] {
            assert!(kept(allowed, false), "{allowed}");
        }
        for danger in [
            "remote-debugging-port",
            "remote-debugging-pipe",
            "remote-allow-origins",
            "no-sandbox",
            "load-extension",
            "disable-extensions-except",
            "disable-web-security",
            "single-process",
        ] {
            assert!(!kept(danger, true), "{danger}");
        }
    }

    #[test]
    fn the_mock_keychain_is_asked_for_only_where_it_is_wanted() {
        assert!(added(true).any(|name| name == MOCK_KEYCHAIN));
        assert!(kept(MOCK_KEYCHAIN, true));
        // Without it, the switch is neither added nor kept from elsewhere.
        assert!(!added(false).any(|name| name == MOCK_KEYCHAIN));
        assert!(!kept(MOCK_KEYCHAIN, false));
    }

    #[test]
    fn a_delay_below_zero_is_none() {
        assert_eq!(delay(-5), Duration::ZERO);
        assert_eq!(delay(0), Duration::ZERO);
        assert_eq!(delay(33), Duration::from_millis(34));
        assert_eq!(delay(i64::MAX), Duration::from_millis(1 << 63));
    }
}
