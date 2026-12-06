//! A page's new windows (ADR 0206, "Browsing", B4e-2): `window.open`, a link with a target and
//! a form posted to one. CEF makes each, as Chromium would, but in a view of oso's: the spare
//! child view oso set aside ([`crate::Cef::set_popup_parent`]), hidden, which oso then takes as
//! the new page's, in a page buffer of its own. So the new page keeps its opener, a form's posted
//! data and what its opener writes into it; never a native window.
//!
//! Must not depend on: `runtime`.
//!
//! - A new window opens only after the person's gesture, at most [`MOST_A_LOAD`] for each load of
//!   its opener's main frame, and only while a spare view waits: else it is refused, and oso told.
//! - The new page is made with oso's client and settings, so everything refused or asked of a
//!   page is refused or asked of it.
//! - A new window at a site that goes to Brave is not made, nor one at an address that cannot be
//!   checked for it: oso is told, as for a main frame's (`brave`, B4f).
//! - A page lent to an agent opens none for a second after the agent's act on it (B6c).
//! - One new window is made at a time: the spare is taken from the time CEF is told where to put
//!   it until CEF made it, or gave it up.

use std::ffi::{c_int, c_void};
use std::ptr::NonNull;

use crate::capi::{
    _cef_browser_settings_t, _cef_client_t, _cef_dictionary_value_t, _cef_frame_t,
    _cef_life_span_handler_t, _cef_window_info_t, CEF_RUNTIME_STYLE_ALLOY,
    CEF_WOD_NEW_BACKGROUND_TAB, STATE_DISABLED, cef_browser_t, cef_popup_features_t, cef_string_t,
    cef_window_open_disposition_t,
};

use super::brave::{self, Rule};
use super::display::ADDRESS_UNITS;
use super::{Browser, Event, Hooks, PageId, Refusal, data, give_back, id_of};
use crate::strings::units;

/// The most new windows one load of a page's main frame opens; past them, the rest are refused.
pub(crate) const MOST_A_LOAD: u8 = 3;

/// Why a page's new window was refused (B4e-2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PopupRefused {
    /// It came with no click or key of the person's.
    NoGesture,
    /// Its opener's load opened [`MOST_A_LOAD`] already.
    TooMany,
    /// No spare view waits: another is being made, or oso is not ready.
    Busy,
}

/// The view oso set aside for the next new window, and its size in points.
pub(crate) struct Parent {
    pub(crate) view: NonNull<c_void>,
    pub(crate) width: u32,
    pub(crate) height: u32,
}

// SAFETY: as for `Browser`: an `NSView *` used on the main thread only, by `runtime` and the
// life span handler CEF calls there; in a `Mutex` only because `Hooks` is shared with CEF's
// other threads, which never touch it.
unsafe impl Send for Parent {}

/// A new window CEF is making in the spare view.
pub(crate) struct Making {
    opener: PageId,
    popup: c_int,
    parent: Parent,
    address: String,
    foreground: bool,
}

/// What the life span handler keeps of new windows, under the `Pages` lock.
#[derive(Default)]
pub(crate) struct Popups {
    /// The spare view, while one waits.
    pub(crate) parent: Option<Parent>,
    /// The window CEF is making, while it is.
    making: Option<Making>,
    /// How many each page's load opened.
    opened: Vec<(PageId, u8)>,
}

impl Popups {
    /// Whether CEF is making a new window: from the time it was told where to put it until it
    /// made it or gave it up.
    pub(crate) fn making(&self) -> bool {
        self.making.is_some()
    }
}

/// CEF asks whether `browser` may open a window: made in the spare view if it may.
pub(super) unsafe extern "C" fn on_before_popup(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
    frame: *mut _cef_frame_t,
    popup: c_int,
    target: *const cef_string_t,
    _: *const cef_string_t,
    disposition: cef_window_open_disposition_t,
    gesture: c_int,
    _: *const cef_popup_features_t,
    window: *mut _cef_window_info_t,
    _: *mut *mut _cef_client_t,
    settings: *mut _cef_browser_settings_t,
    _: *mut *mut _cef_dictionary_value_t,
    _: *mut c_int,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let opener = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(frame) };
    // SAFETY: CEF's string or null, for the call.
    let target = unsafe { units(target) };
    let whole = target.len() <= ADDRESS_UNITS;
    let address = String::from_utf16_lossy(&target[..target.len().min(ADDRESS_UNITS)]);
    let Some(opener) = opener else {
        return 1;
    };
    // A file page opens none (ADR 0206, "A listed file in a page: `W`").
    if hooks.files.allowed(Some(opener)).is_some() {
        let refusal = Refusal::FilePage("a new window");
        (hooks.events)(Event::Refused {
            page: opener,
            refusal,
        });
        return 1;
    }
    // A page lent to an agent opens none just after the agent's act on it (B6c).
    if super::agent::guarded(hooks, opener, "a new window") {
        return 1;
    }
    // A site that goes to Brave opens no window here, nor an address not checked for it (B4f).
    match brave::rule(&address, &hooks.pages().brave_sites, whole) {
        Rule::Oso => {}
        Rule::Brave(_) => {
            (hooks.events)(Event::BraveSite {
                page: opener,
                address,
                gesture: gesture != 0,
            });
            return 1;
        }
        Rule::Unchecked => {
            let refusal = Refusal::Unchecked;
            (hooks.events)(Event::Refused {
                page: opener,
                refusal,
            });
            return 1;
        }
    }
    let taken = take_parent(hooks, opener, gesture != 0);
    let parent = match taken {
        Ok(parent) => parent,
        Err(refused) => {
            let refusal = Refusal::Popup(refused);
            (hooks.events)(Event::Refused {
                page: opener,
                refusal,
            });
            return 1;
        }
    };
    // SAFETY: CEF's structures for the new window, valid for the call, or null.
    let (Some(window), Some(settings)) = (unsafe { window.as_mut() }, unsafe { settings.as_mut() })
    else {
        hooks.pages().popups.parent = Some(parent);
        return 1;
    };
    window.parent_view = parent.view.as_ptr();
    window.bounds.x = 0;
    window.bounds.y = 0;
    window.bounds.width = c_int::try_from(parent.width).unwrap_or(c_int::MAX);
    window.bounds.height = c_int::try_from(parent.height).unwrap_or(c_int::MAX);
    window.hidden = 0;
    window.runtime_style = CEF_RUNTIME_STYLE_ALLOY;
    // As for every page (B4d): no copying or pasting through `document.execCommand`.
    settings.javascript_access_clipboard = STATE_DISABLED;
    settings.javascript_dom_paste = STATE_DISABLED;
    hooks.pages().popups.making = Some(Making {
        opener,
        popup,
        parent,
        address,
        foreground: disposition != CEF_WOD_NEW_BACKGROUND_TAB,
    });
    0
}

/// The spare view for a new window of `opener`'s, or why it opens none.
fn take_parent(hooks: &Hooks, opener: PageId, gesture: bool) -> Result<Parent, PopupRefused> {
    if !gesture {
        return Err(PopupRefused::NoGesture);
    }
    let mut pages = hooks.pages();
    let popups = &mut pages.popups;
    let at = match popups.opened.iter().position(|(page, _)| *page == opener) {
        Some(at) => at,
        None => {
            popups.opened.push((opener, 0));
            popups.opened.len() - 1
        }
    };
    if popups.opened[at].1 >= MOST_A_LOAD {
        return Err(PopupRefused::TooMany);
    }
    if popups.making.is_some() {
        return Err(PopupRefused::Busy);
    }
    let parent = popups.parent.take().ok_or(PopupRefused::Busy)?;
    popups.opened[at].1 += 1;
    Ok(parent)
}

/// CEF gave up the new window `popup` of `browser`: the spare view waits again.
pub(super) unsafe extern "C" fn on_before_popup_aborted(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
    popup: c_int,
) {
    // SAFETY: as in `on_before_popup`.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: as in `on_before_popup`.
    let opener = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let mut pages = hooks.pages();
    let popups = &mut pages.popups;
    let ours = (popups.making.as_ref())
        .is_some_and(|making| Some(making.opener) == opener && making.popup == popup);
    if ours && let Some(making) = popups.making.take() {
        popups.parent.get_or_insert(making.parent);
    }
}

/// A browser was made: if it is the new window CEF was making, oso keeps it as a page, with the
/// reference CEF gave, and is told. A page oso made itself is kept from `create_browser_sync`.
pub(super) unsafe extern "C" fn on_after_created(
    this: *mut _cef_life_span_handler_t,
    browser: *mut cef_browser_t,
) {
    // SAFETY: as in `on_before_popup`.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: a valid browser or null, whose own function takes the browser itself.
    let popup = unsafe { browser.as_ref() }
        .and_then(|methods| methods.is_popup)
        .is_some_and(|is_popup| unsafe { is_popup(browser) } != 0);
    // SAFETY: as in `on_before_popup`.
    let page = unsafe { id_of(browser) };
    let made = if popup {
        hooks.pages().popups.making.take()
    } else {
        None
    };
    let (Some(page), Some(made), Some(kept)) = (page, made, NonNull::new(browser)) else {
        // SAFETY: it came with a reference, which nothing else uses.
        unsafe { give_back(browser) };
        return;
    };
    hooks.pages().open.push((page, Browser(kept)));
    (hooks.events)(Event::Popup {
        opener: made.opener,
        page,
        address: made.address,
        foreground: made.foreground,
    });
}

/// `page`'s main frame shows another address: its count of new windows starts again.
pub(super) fn page_moved(hooks: &Hooks, page: PageId) {
    page_moved_away(&mut hooks.pages().popups, page);
}

/// Forgets `page`'s count of new windows, as it moved on or closed.
pub(super) fn page_moved_away(popups: &mut Popups, page: PageId) {
    popups.opened.retain(|(opened, _)| *opened != page);
}

#[cfg(test)]
mod tests {
    use std::ffi::c_void;
    use std::ptr::{self, NonNull};
    use std::sync::Arc;

    use super::super::reference_tests::{fake_browser, hooks, life_span};
    use super::{Parent, on_before_popup, on_before_popup_aborted};
    use crate::capi::{_cef_browser_settings_t, _cef_window_info_t, CEF_WOD_NEW_FOREGROUND_TAB};

    #[test]
    fn a_new_window_counts_as_being_made_until_cef_made_it_or_gave_it_up() {
        let hooks = hooks(Arc::default());
        let life = life_span(hooks);
        let opener = fake_browser();
        let browser = NonNull::from(&opener.cef).as_ptr();
        let mut view = 0_u8;
        let view = NonNull::from(&mut view).cast::<c_void>();
        hooks.pages().popups.parent = Some(Parent {
            view,
            width: 800,
            height: 600,
        });
        // SAFETY: all zeros is valid for both of CEF's structures.
        let mut window: _cef_window_info_t = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        let mut settings: _cef_browser_settings_t = unsafe { std::mem::zeroed() };
        // SAFETY: the handler, a browser with a reference for the call, no frame or target, and
        // CEF's structures for the new window; a gesture came.
        let refused = unsafe {
            on_before_popup(
                life,
                browser,
                ptr::null_mut(),
                5,
                ptr::null(),
                ptr::null(),
                CEF_WOD_NEW_FOREGROUND_TAB,
                1,
                ptr::null(),
                &mut window,
                ptr::null_mut(),
                &mut settings,
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        assert_eq!(refused, 0);
        assert_eq!(window.parent_view, view.as_ptr());
        // Not open yet, and not closed either: CEF must not end meanwhile.
        assert!(hooks.pages().popups.making());
        assert!(hooks.pages().popups.parent.is_none());

        // SAFETY: the handler and a browser with a reference for the call.
        unsafe { on_before_popup_aborted(life, browser, 5) };
        assert!(!hooks.pages().popups.making());
        assert!(hooks.pages().popups.parent.is_some());
        // The reference of each call, given back once.
        assert_eq!(opener.released.get(), 2);
    }
}
