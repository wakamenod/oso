//! What a page asks the person (ADR 0206, "Browsing", B4e): JavaScript's `alert`, `confirm`
//! and `prompt`, a site's or a proxy's HTTP authentication, and a file to upload. Each is held,
//! its callback kept with the reference CEF gave, and told to oso, which asks the person in a
//! prompt of its own and answers later (`runtime`'s questions). A question before a page is left
//! is answered "leave" at once, as the person chose to leave it; a folder chooser and a save
//! chooser are refused. CEF's own dialogs, native windows over oso's run in a nested run loop,
//! are never shown.
//!
//! Must not depend on: `runtime`; these are among the objects it starts CEF with.
//!
//! - A message, a default text, a host and a realm are a site's text, cut to [`TEXT_UNITS`].
//! - A page lent to an agent asks nothing for a second after the agent's act on it (B6c): a
//!   dialog is dismissed, and a file chooser refused.

use std::ffi::c_int;
use std::ptr::NonNull;

use super::navigation::RequestData;
use super::{Event, Hooks, PageId, Refusal, data, give_back, id_of, leak};
use crate::capi::{
    _cef_auth_callback_t, _cef_browser_t, _cef_dialog_handler_t, _cef_file_dialog_callback_t,
    _cef_jsdialog_callback_t, _cef_jsdialog_handler_t, _cef_request_handler_t, FILE_DIALOG_OPEN,
    FILE_DIALOG_OPEN_MULTIPLE, JSDIALOGTYPE_ALERT, JSDIALOGTYPE_CONFIRM, cef_dialog_handler_t,
    cef_file_dialog_mode_t, cef_jsdialog_handler_t, cef_jsdialog_type_t, cef_string_list_t,
    cef_string_t,
};
use crate::strings::units;

/// The most UTF-16 units of a page's message, default text, host or realm oso takes.
const TEXT_UNITS: usize = 4096;

/// What a page asks with a JavaScript dialog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Dialog {
    /// `alert`: a message to dismiss.
    Alert { message: String },
    /// `confirm`: yes or no.
    Confirm { message: String },
    /// `prompt`: a text, `default` offered.
    Prompt { message: String, default: String },
}

/// A question held for oso's answer: its page, oso's id for it, and CEF's callback with its
/// reference.
pub(crate) struct Held {
    pub(crate) page: PageId,
    pub(crate) id: u32,
    pub(crate) callback: Callback,
}

/// The callback a held question answers through.
pub(crate) enum Callback {
    Dialog(NonNull<_cef_jsdialog_callback_t>),
    Auth(NonNull<_cef_auth_callback_t>),
    Files(NonNull<_cef_file_dialog_callback_t>),
}

// SAFETY: a held callback is put in on the main thread, or on CEF's IO thread for an
// authentication, and taken out on the main thread, always under the `Pages` lock; CEF's
// callbacks may be answered and released from any thread.
unsafe impl Send for Held {}

impl Held {
    /// Gives back the reference its callback came with, unanswered.
    ///
    /// # Safety
    ///
    /// The callback is CEF's, with the reference it gave, used no more.
    pub(crate) unsafe fn give_back(self) {
        match self.callback {
            // SAFETY: the caller's promise.
            Callback::Dialog(callback) => unsafe { give_back(callback.as_ptr()) },
            // SAFETY: as above.
            Callback::Auth(callback) => unsafe { give_back(callback.as_ptr()) },
            // SAFETY: as above.
            Callback::Files(callback) => unsafe { give_back(callback.as_ptr()) },
        }
    }
}

/// Holds `callback` for `page`, with the next id, and tells oso what `asked` makes of the id.
/// A question of a page that is not open, as one that closed meanwhile, is given back at
/// once, unanswered.
fn hold(hooks: &Hooks, page: PageId, callback: Callback, asked: impl FnOnce(u32) -> Event) {
    let held = {
        let mut pages = hooks.pages();
        if pages.open.iter().any(|(open, _)| *open == page) {
            pages.next_question = pages.next_question.wrapping_add(1).max(1);
            let id = pages.next_question;
            pages.questions.push(Held { page, id, callback });
            Ok(id)
        } else {
            Err(Held {
                page,
                id: 0,
                callback,
            })
        }
    };
    match held {
        Ok(id) => (hooks.events)(asked(id)),
        // SAFETY: the reference CEF gave with the callback, used no more: unanswered.
        Err(held) => unsafe { held.give_back() },
    }
}

/// The dialog of `kind` CEF asks, its `message` and `default` cut to [`TEXT_UNITS`].
///
/// # Safety
///
/// `message` and `default` are CEF's strings or null, for the call.
pub(super) unsafe fn dialog_of(
    kind: cef_jsdialog_type_t,
    message: *const cef_string_t,
    default: *const cef_string_t,
) -> Dialog {
    // SAFETY: the caller's promise.
    let message = unsafe { cut(message) };
    match kind {
        JSDIALOGTYPE_ALERT => Dialog::Alert { message },
        JSDIALOGTYPE_CONFIRM => Dialog::Confirm { message },
        _ => {
            // SAFETY: as above.
            let default = unsafe { cut(default) };
            Dialog::Prompt { message, default }
        }
    }
}

/// A site's text CEF gave, cut to [`TEXT_UNITS`].
///
/// # Safety
///
/// `text` is CEF's string or null, for the call.
unsafe fn cut(text: *const cef_string_t) -> String {
    // SAFETY: the caller's promise.
    let text = unsafe { units(text) };
    String::from_utf16_lossy(&text[..text.len().min(TEXT_UNITS)])
}

/// Makes the JavaScript dialog handler, for good.
pub(super) fn make_jsdialog(hooks: &'static Hooks) -> *mut cef_jsdialog_handler_t {
    leak(
        cef_jsdialog_handler_t {
            base: super::base::<cef_jsdialog_handler_t>(),
            on_jsdialog: Some(on_jsdialog),
            on_before_unload_dialog: Some(on_before_unload_dialog),
            on_reset_dialog_state: Some(on_reset_dialog_state),
            on_dialog_closed: None,
        },
        hooks,
    )
}

/// Makes the file dialog handler, for good.
pub(super) fn make_dialog(hooks: &'static Hooks) -> *mut cef_dialog_handler_t {
    leak(
        cef_dialog_handler_t {
            base: super::base::<cef_dialog_handler_t>(),
            on_file_dialog: Some(on_file_dialog),
        },
        hooks,
    )
}

/// Holds the dialog for oso's answer: true, as oso answers it later.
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
    // SAFETY: CEF calls it on the handler `make_jsdialog` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF's strings or null, for the call.
    let (dialog, origin) = unsafe { (dialog_of(kind, message, default), cut(origin)) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // A page lent to an agent asks nothing just after the agent's act on it (B6c): dismissed,
    // as an agent's page's dialogs are.
    if page.is_some_and(|page| super::agent::guarded(hooks, page, "a dialog")) {
        // SAFETY: CEF gives a place for the answer, valid for the call, or null.
        if let Some(suppress) = unsafe { suppress.as_mut() } {
            *suppress = 1;
        }
        // SAFETY: the callback's reference, used no more: CEF runs it.
        unsafe { give_back(callback) };
        return 0;
    }
    match (page, NonNull::new(callback)) {
        (Some(page), Some(callback)) => {
            let callback = Callback::Dialog(callback);
            hold(hooks, page, callback, |id| Event::Dialog {
                page,
                id,
                origin,
                dialog,
            });
        }
        // SAFETY: the callback's reference, used no more: CEF answers no.
        _ => unsafe { give_back(callback) },
    }
    1
}

/// The page's dialogs no longer stand, as it navigated: those held are given back, and oso is
/// told, to take their prompts away.
unsafe extern "C" fn on_reset_dialog_state(
    this: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
) {
    // SAFETY: CEF calls it on the handler `make_jsdialog` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let Some(page) = page else {
        return;
    };
    let gone: Vec<Held> = {
        let mut pages = hooks.pages();
        let (gone, kept) = std::mem::take(&mut pages.questions)
            .into_iter()
            .partition(|held| held.page == page && matches!(held.callback, Callback::Dialog(_)));
        pages.questions = kept;
        gone
    };
    for held in gone {
        // SAFETY: the reference CEF gave with the callback, used no more: CEF reset it.
        unsafe { held.give_back() };
    }
    (hooks.events)(Event::DialogsReset(page));
}

/// The person chose to leave the page: "leave", at once, with no question.
pub(super) unsafe extern "C" fn on_before_unload_dialog(
    _: *mut _cef_jsdialog_handler_t,
    browser: *mut _cef_browser_t,
    _: *const cef_string_t,
    _: c_int,
    callback: *mut _cef_jsdialog_callback_t,
) -> c_int {
    // SAFETY: a valid callback or null, for the call.
    if let Some(cont) = unsafe { callback.as_ref() }.and_then(|callback| callback.cont) {
        // SAFETY: as above; 1 lets the page be left, with no text.
        unsafe { cont(callback, 1, std::ptr::null()) };
    }
    // SAFETY: CEF gave it with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    // SAFETY: as above.
    unsafe { give_back(callback) };
    1
}

/// Holds a chooser of one file or several for oso's answer; refuses one of a folder or one to
/// save to.
unsafe extern "C" fn on_file_dialog(
    this: *mut _cef_dialog_handler_t,
    browser: *mut _cef_browser_t,
    mode: cef_file_dialog_mode_t,
    _: *const cef_string_t,
    _: *const cef_string_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    _: cef_string_list_t,
    callback: *mut _cef_file_dialog_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the handler `make_dialog` made, with the hooks.
    let hooks: &Hooks = unsafe { data::<_, &'static Hooks>(this) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let kind = mode == FILE_DIALOG_OPEN || mode == FILE_DIALOG_OPEN_MULTIPLE;
    // A page lent to an agent has none just after the agent's act on it (B6c).
    let guarded = page.is_some_and(|page| super::agent::guarded(hooks, page, "a file chooser"));
    let taken = kind && !guarded;
    match (page, NonNull::new(callback), taken) {
        (Some(page), Some(callback), true) => {
            let multiple = mode == FILE_DIALOG_OPEN_MULTIPLE;
            let held = Callback::Files(callback);
            hold(hooks, page, held, |id| Event::FileChooser {
                page,
                id,
                multiple,
            });
        }
        (page, _, _) => {
            // SAFETY: a valid callback or null, for the call.
            if let Some(cancel) = unsafe { callback.as_ref() }.and_then(|callback| callback.cancel)
            {
                // SAFETY: as above.
                unsafe { cancel(callback) };
            }
            // SAFETY: the callback's reference, used no more.
            unsafe { give_back(callback) };
            if let Some(page) = page.filter(|_| !guarded) {
                let refusal = Refusal::FileChooser;
                (hooks.events)(Event::Refused { page, refusal });
            }
        }
    }
    1
}

/// Holds a site's or a proxy's HTTP authentication for oso's answer.
pub(super) unsafe extern "C" fn get_auth_credentials(
    this: *mut _cef_request_handler_t,
    browser: *mut _cef_browser_t,
    origin: *const cef_string_t,
    proxy: c_int,
    host: *const cef_string_t,
    _: c_int,
    realm: *const cef_string_t,
    _: *const cef_string_t,
    callback: *mut _cef_auth_callback_t,
) -> c_int {
    // SAFETY: CEF calls it on the request handler `handlers::make` made, with its data.
    let hooks: &Hooks = unsafe { data::<_, RequestData>(this) }.0;
    // SAFETY: CEF's strings or null, for the call.
    let (host, realm, origin) = unsafe { (cut(host), cut(realm), cut(origin)) };
    // SAFETY: CEF hands a valid browser or null, with a reference given back below.
    let page = unsafe { id_of(browser) };
    // SAFETY: it came with a reference, which nothing else uses.
    unsafe { give_back(browser) };
    let (Some(page), Some(callback)) = (page, NonNull::new(callback)) else {
        // SAFETY: the callback's reference, used no more: no credentials.
        unsafe { give_back(callback) };
        return 0;
    };
    let proxy = proxy != 0;
    hold(hooks, page, Callback::Auth(callback), |id| Event::Auth {
        page,
        id,
        origin,
        host,
        realm,
        proxy,
    });
    1
}
