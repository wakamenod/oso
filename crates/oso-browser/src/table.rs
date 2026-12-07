//! The functions of CEF's framework the browser process calls, found with `dlsym` once the
//! framework is loaded and its API hash checked (ADR 0206): an `extern` block would break the
//! rule that keeps those in `oso-platform`, so they are pointers.
//!
//! Must not depend on: `runtime`, `handlers` or `strings`; this only finds functions.

use std::ffi::{c_int, c_void};

use oso_platform::library::Library;

use crate::capi::{
    cef_app_t, cef_browser_settings_t, cef_browser_t, cef_client_t, cef_dictionary_value_t,
    cef_main_args_t, cef_request_context_handler_t, cef_request_context_settings_t,
    cef_request_context_t, cef_settings_t, cef_string_list_t, cef_string_map_t, cef_string_t,
    cef_string_userfree_t, cef_task_t, cef_thread_id_t, cef_value_t, cef_window_info_t,
};

/// The functions, each with the signature its header gives for the pinned API version.
#[derive(Clone, Copy)]
pub(crate) struct Table {
    /// `int cef_initialize(const cef_main_args_t*, const cef_settings_t*, cef_app_t*,
    /// void* windows_sandbox_info)`.
    pub(crate) initialize: unsafe extern "C" fn(
        *const cef_main_args_t,
        *const cef_settings_t,
        *mut cef_app_t,
        *mut c_void,
    ) -> c_int,
    /// `void cef_shutdown(void)`.
    pub(crate) shutdown: unsafe extern "C" fn(),
    /// `void cef_do_message_loop_work(void)`.
    pub(crate) do_message_loop_work: unsafe extern "C" fn(),
    /// `int cef_get_exit_code(void)`: why `cef_initialize` failed.
    pub(crate) get_exit_code: unsafe extern "C" fn() -> c_int,
    /// `cef_browser_t* cef_browser_host_create_browser_sync(const cef_window_info_t*,
    /// cef_client_t*, const cef_string_t* url, const cef_browser_settings_t*,
    /// cef_dictionary_value_t* extra_info, cef_request_context_t*)`.
    pub(crate) create_browser_sync: unsafe extern "C" fn(
        *const cef_window_info_t,
        *mut cef_client_t,
        *const cef_string_t,
        *const cef_browser_settings_t,
        *mut cef_dictionary_value_t,
        *mut cef_request_context_t,
    ) -> *mut cef_browser_t,
    /// `int cef_post_delayed_task(cef_thread_id_t, cef_task_t*, int64_t delay_ms)`.
    pub(crate) post_delayed_task:
        unsafe extern "C" fn(cef_thread_id_t, *mut cef_task_t, i64) -> c_int,
    /// `void cef_string_userfree_utf16_free(cef_string_userfree_utf16_t)`.
    pub(crate) string_userfree_free: unsafe extern "C" fn(cef_string_userfree_t),
    /// `cef_string_map_t cef_string_map_alloc(void)`.
    pub(crate) string_map_alloc: unsafe extern "C" fn() -> cef_string_map_t,
    /// `size_t cef_string_map_size(cef_string_map_t)`.
    pub(crate) string_map_size: unsafe extern "C" fn(cef_string_map_t) -> usize,
    /// `int cef_string_map_key(cef_string_map_t, size_t index, cef_string_t* key)`: a copy
    /// the caller clears.
    pub(crate) string_map_key:
        unsafe extern "C" fn(cef_string_map_t, usize, *mut cef_string_t) -> c_int,
    /// `void cef_string_map_free(cef_string_map_t)`.
    pub(crate) string_map_free: unsafe extern "C" fn(cef_string_map_t),
    /// `void cef_string_utf16_clear(cef_string_utf16_t*)`.
    pub(crate) string_clear: unsafe extern "C" fn(*mut cef_string_t),
    /// `cef_string_list_t cef_string_list_alloc(void)` (B4e).
    pub(crate) string_list_alloc: unsafe extern "C" fn() -> cef_string_list_t,
    /// `void cef_string_list_append(cef_string_list_t, const cef_string_t*)`: a copy.
    pub(crate) string_list_append: unsafe extern "C" fn(cef_string_list_t, *const cef_string_t),
    /// `void cef_string_list_free(cef_string_list_t)`.
    pub(crate) string_list_free: unsafe extern "C" fn(cef_string_list_t),
    /// `size_t cef_string_list_size(cef_string_list_t)`.
    pub(crate) string_list_size: unsafe extern "C" fn(cef_string_list_t) -> usize,
    /// `int cef_string_list_value(cef_string_list_t, size_t index, cef_string_t* value)`: a
    /// copy the caller clears.
    pub(crate) string_list_value:
        unsafe extern "C" fn(cef_string_list_t, usize, *mut cef_string_t) -> c_int,
    /// `cef_request_context_t* cef_request_context_create_context(const
    /// cef_request_context_settings_t*, cef_request_context_handler_t*)` (B6a).
    pub(crate) request_context_create_context: unsafe extern "C" fn(
        *const cef_request_context_settings_t,
        *mut cef_request_context_handler_t,
    )
        -> *mut cef_request_context_t,
    /// `cef_request_context_t* cef_request_context_get_global_context(void)`: with a reference
    /// (ADR 0206, "A listed file in a page: `W`").
    pub(crate) request_context_get_global_context:
        unsafe extern "C" fn() -> *mut cef_request_context_t,
    /// `cef_value_t* cef_value_create(void)`: a new value, with a reference.
    pub(crate) value_create: unsafe extern "C" fn() -> *mut cef_value_t,
    /// `cef_string_userfree_t cef_format_url_for_security_display(const cef_string_t*
    /// origin_url)`: Chromium's own short form of an address for a person to judge its site by
    /// (ADR 0206, B2c), its name in Unicode only where Chromium's spoof checks let it.
    pub(crate) format_url_for_security_display:
        unsafe extern "C" fn(*const cef_string_t) -> cef_string_userfree_t,
}

impl Table {
    /// The functions from `library`, which `loader::check_api` has checked; `None` if one is
    /// missing.
    #[expect(
        clippy::missing_transmute_annotations,
        reason = "each field's type is the function's signature"
    )]
    pub(crate) fn find(library: &Library) -> Option<Self> {
        macro_rules! find {
            ($name:literal) => {{
                let symbol = library.symbol($name)?;
                // SAFETY: the field's type is the function's signature in the pinned API
                // version's headers, which `check_api` fixed for this framework; the address
                // came from `dlsym` on a library loaded for good.
                unsafe { std::mem::transmute(symbol.as_ptr()) }
            }};
        }
        Some(Self {
            initialize: find!(c"cef_initialize"),
            shutdown: find!(c"cef_shutdown"),
            do_message_loop_work: find!(c"cef_do_message_loop_work"),
            get_exit_code: find!(c"cef_get_exit_code"),
            create_browser_sync: find!(c"cef_browser_host_create_browser_sync"),
            post_delayed_task: find!(c"cef_post_delayed_task"),
            string_userfree_free: find!(c"cef_string_userfree_utf16_free"),
            string_map_alloc: find!(c"cef_string_map_alloc"),
            string_map_size: find!(c"cef_string_map_size"),
            string_map_key: find!(c"cef_string_map_key"),
            string_map_free: find!(c"cef_string_map_free"),
            string_clear: find!(c"cef_string_utf16_clear"),
            string_list_alloc: find!(c"cef_string_list_alloc"),
            string_list_append: find!(c"cef_string_list_append"),
            string_list_free: find!(c"cef_string_list_free"),
            string_list_size: find!(c"cef_string_list_size"),
            string_list_value: find!(c"cef_string_list_value"),
            request_context_create_context: find!(c"cef_request_context_create_context"),
            request_context_get_global_context: find!(c"cef_request_context_get_global_context"),
            value_create: find!(c"cef_value_create"),
            format_url_for_security_display: find!(c"cef_format_url_for_security_display"),
        })
    }
}
