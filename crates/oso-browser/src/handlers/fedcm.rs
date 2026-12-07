//! FedCM blocked for a whole profile (ADR 0206, "FedCM"): the default of Chromium's
//! `FEDERATED_IDENTITY_API` content setting set to block, on the global request context once
//! it is ready and on each agent's. Chromium 158 shows FedCM's account chooser through Chrome's
//! own dialog code, which reads the tab's browser window, and a CEF Alloy-style browser, as all
//! of oso's are, has none: the browser process crashed as a signed-in Google account was
//! offered, as on Notion. Blocked, a page's FedCM request is refused before any account is
//! fetched, and a sign-in such as Google's falls back to its popup or redirect.
//!
//! Must not depend on: `runtime`; the handlers block it as each context becomes ready.

use crate::capi::{
    CEF_CONTENT_SETTING_TYPE_FEDERATED_IDENTITY_API, CEF_CONTENT_SETTING_VALUE_BLOCK,
    cef_request_context_t,
};

/// Blocks FedCM in `context`'s profile; why not, if it could not.
///
/// # Safety
///
/// `context` is null or a valid request context of CEF's, on CEF's UI thread.
pub(crate) unsafe fn block(context: *mut cef_request_context_t) -> Result<(), String> {
    // SAFETY: the caller's promise.
    let methods = unsafe { context.as_ref() }.ok_or("no request context")?;
    let (Some(set), Some(get)) = (methods.set_content_setting, methods.get_content_setting) else {
        return Err("no content settings".to_owned());
    };
    let kind = CEF_CONTENT_SETTING_TYPE_FEDERATED_IDENTITY_API;
    // SAFETY: a valid context's own function, on the UI thread; with both addresses null it
    // sets the profile's default.
    unsafe {
        set(
            context,
            std::ptr::null(),
            std::ptr::null(),
            kind,
            CEF_CONTENT_SETTING_VALUE_BLOCK,
        )
    };
    // SAFETY: as above; with both addresses null it reads the profile's default.
    let now = unsafe { get(context, std::ptr::null(), std::ptr::null(), kind) };
    if now != CEF_CONTENT_SETTING_VALUE_BLOCK {
        return Err(format!("FedCM's default is {now}, not blocked"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::block;
    use crate::capi::{
        CEF_CONTENT_SETTING_TYPE_FEDERATED_IDENTITY_API, CEF_CONTENT_SETTING_VALUE_ALLOW,
        CEF_CONTENT_SETTING_VALUE_BLOCK, CEF_CONTENT_SETTING_VALUE_DEFAULT,
        cef_content_setting_types_t, cef_content_setting_values_t, cef_request_context_t,
        cef_string_t,
    };

    /// What a stand-in context's setter was given: whether both addresses were null, the
    /// setting and its value.
    type Given = (
        bool,
        cef_content_setting_types_t,
        cef_content_setting_values_t,
    );

    /// A stand-in for CEF's request context, with what its setter was last given and whether
    /// it keeps an allow instead, as a context that refuses the setting would.
    #[repr(C)]
    struct Stand {
        context: cef_request_context_t,
        given: Cell<Option<Given>>,
        refuses: bool,
    }

    impl Stand {
        fn new(with_functions: bool, refuses: bool) -> Self {
            // SAFETY: CEF's structures hold integers, pointers and optional functions, for
            // which all zeros are valid.
            let mut context: cef_request_context_t = unsafe { std::mem::zeroed() };
            if with_functions {
                context.set_content_setting = Some(set);
                context.get_content_setting = Some(get);
            }
            Self {
                context,
                given: Cell::new(None),
                refuses,
            }
        }
    }

    /// # Safety
    ///
    /// `this` is the context of a live `Stand`, its first field.
    unsafe fn stand<'a>(this: *mut cef_request_context_t) -> &'a Stand {
        // SAFETY: the caller's promise; `Stand` is `repr(C)` with the context first.
        unsafe { &*this.cast::<Stand>() }
    }

    unsafe extern "C" fn set(
        this: *mut cef_request_context_t,
        requesting: *const cef_string_t,
        top_level: *const cef_string_t,
        kind: cef_content_setting_types_t,
        value: cef_content_setting_values_t,
    ) {
        // SAFETY: only `Stand`'s contexts hold this function.
        let stand = unsafe { stand(this) };
        let value = if stand.refuses {
            CEF_CONTENT_SETTING_VALUE_ALLOW
        } else {
            value
        };
        let addresses_null = requesting.is_null() && top_level.is_null();
        stand.given.set(Some((addresses_null, kind, value)));
    }

    unsafe extern "C" fn get(
        this: *mut cef_request_context_t,
        _: *const cef_string_t,
        _: *const cef_string_t,
        kind: cef_content_setting_types_t,
    ) -> cef_content_setting_values_t {
        // SAFETY: as above.
        match unsafe { stand(this) }.given.get() {
            Some((_, set, value)) if set == kind => value,
            _ => CEF_CONTENT_SETTING_VALUE_DEFAULT,
        }
    }

    #[test]
    fn fedcm_is_blocked_for_the_whole_profile() {
        let mut stand = Stand::new(true, false);
        // SAFETY: a stand-in context, valid over the call.
        assert_eq!(unsafe { block(&raw mut stand.context) }, Ok(()));
        let blocked = (
            true,
            CEF_CONTENT_SETTING_TYPE_FEDERATED_IDENTITY_API,
            CEF_CONTENT_SETTING_VALUE_BLOCK,
        );
        assert_eq!(stand.given.get(), Some(blocked));
    }

    #[test]
    fn a_setting_that_did_not_hold_is_said() {
        let mut stand = Stand::new(true, true);
        // SAFETY: as above.
        assert!(unsafe { block(&raw mut stand.context) }.is_err());
    }

    #[test]
    fn no_context_or_no_functions_is_said() {
        // SAFETY: null is allowed.
        assert!(unsafe { block(std::ptr::null_mut()) }.is_err());
        let mut stand = Stand::new(false, false);
        // SAFETY: a stand-in context, valid over the call.
        assert!(unsafe { block(&raw mut stand.context) }.is_err());
    }
}
