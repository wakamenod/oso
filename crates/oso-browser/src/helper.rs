//! The helper process's whole life (ADR 0206, "The crates"): CEF starts `oso Helper` for its
//! GPU process and utilities, and `oso Helper (Renderer)` for renderers, and both run
//! [`run_helper`] as their `main`. It starts Chromium's sandbox first, through the framework's
//! `libcef_sandbox`, then loads the framework from the bundle the helper is in, checks its API
//! hash as `loader` does, and runs the process CEF asked for, with no app of oso's: no oso code
//! runs in a renderer.
//!
//! Must not depend on: `crate`, the root, which only wires.
//!
//! The framework's signature is not checked here, which would hash some 355 MB in every helper:
//! the framework is inside oso's sealed bundle, the main process checked it before it started
//! CEF, and a Developer ID install also has library validation. A helper has no logger, so
//! what failed is told by its exit code alone; [`run_helper`] lists them.

/// The exit codes of a helper that did not run CEF's process. They sit apart from the small
/// numbers of Chromium's own result codes.
mod code {
    /// There is no browser in this build or on this system (ADR 0206, Q8).
    #[cfg(not(all(target_os = "macos", feature = "browser")))]
    pub(super) const UNSUPPORTED: i32 = 90;
    /// The executable is not in a helper app inside `Contents/Frameworks`.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const NOT_IN_BUNDLE: i32 = 91;
    /// An argument holds a NUL byte, or there are more than an `int` counts.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const ARGUMENTS: i32 = 92;
    /// `libcef_sandbox` was not loaded, or lacks its functions.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const NO_SANDBOX: i32 = 93;
    /// The sandbox did not start.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const SANDBOX_REFUSED: i32 = 94;
    /// The framework's library was not loaded.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const NO_FRAMEWORK: i32 = 95;
    /// The framework does not serve oso's API version with oso's hash, or has no
    /// `cef_execute_process`.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const OTHER_API: i32 = 96;
    /// CEF found no process type in the arguments: the helper was not started by CEF.
    #[cfg(all(target_os = "macos", feature = "browser"))]
    pub(super) const NOT_A_SUBPROCESS: i32 = 97;
}

/// Runs this helper process for CEF and gives its exit code: CEF's own for the process it ran,
/// or one of these if it ran none:
///
/// - 90: there is no browser in this build or on this system;
/// - 91: the executable is not in a helper app inside `oso.app/Contents/Frameworks`;
/// - 92: an argument holds a NUL byte;
/// - 93: the framework's `Libraries/libcef_sandbox.dylib` was not loaded;
/// - 94: the sandbox did not start;
/// - 95: the framework's library was not loaded;
/// - 96: the framework does not serve oso's CEF API version with its hash;
/// - 97: the arguments name no process type, so CEF did not start this helper.
#[cfg(all(target_os = "macos", feature = "browser"))]
#[must_use]
pub fn run_helper() -> i32 {
    run().unwrap_or_else(|code| code)
}

/// Without the browser there is no helper to run.
#[cfg(not(all(target_os = "macos", feature = "browser")))]
#[must_use]
pub fn run_helper() -> i32 {
    code::UNSUPPORTED
}

/// `void* cef_sandbox_initialize(int argc, char** argv)`, from `include/cef_sandbox_mac.h`:
/// a context, or null if the sandbox did not start.
#[cfg(all(target_os = "macos", feature = "browser"))]
type SandboxInitialize = unsafe extern "C" fn(
    argc: std::ffi::c_int,
    argv: *mut *mut std::ffi::c_char,
) -> *mut std::ffi::c_void;

/// `void cef_sandbox_destroy(void* sandbox_context)`.
#[cfg(all(target_os = "macos", feature = "browser"))]
type SandboxDestroy = unsafe extern "C" fn(context: *mut std::ffi::c_void);

/// `int cef_execute_process(const cef_main_args_t* args, cef_app_t* application,
/// void* windows_sandbox_info)`, from `include/capi/cef_app_capi.h`.
#[cfg(all(target_os = "macos", feature = "browser"))]
type ExecuteProcess = unsafe extern "C" fn(
    args: *const crate::capi::cef_main_args_t,
    application: *mut crate::capi::cef_app_t,
    windows_sandbox_info: *mut std::ffi::c_void,
) -> std::ffi::c_int;

/// The helper's life: the sandbox, then the framework and CEF's process.
#[cfg(all(target_os = "macos", feature = "browser"))]
fn run() -> Result<i32, i32> {
    use oso_platform::library::Library;

    // Resolved through links, so that a link to the helper finds no framework beside the link.
    let exe = std::env::current_exe()
        .and_then(std::fs::canonicalize)
        .map_err(|_| code::NOT_IN_BUNDLE)?;
    let framework = framework_of(&exe).ok_or(code::NOT_IN_BUNDLE)?;
    let mut args = Arguments::of_this_process()?;

    let sandbox = Library::open(&framework.join("Libraries/libcef_sandbox.dylib"))
        .map_err(|_| code::NO_SANDBOX)?;
    let initialize = sandbox
        .symbol(c"cef_sandbox_initialize")
        .ok_or(code::NO_SANDBOX)?;
    let destroy = sandbox
        .symbol(c"cef_sandbox_destroy")
        .ok_or(code::NO_SANDBOX)?;
    // SAFETY: both have these signatures in `cef_sandbox_mac.h` of every CEF with
    // `libcef_sandbox`; the addresses came from `dlsym` on a library loaded for good.
    let initialize: SandboxInitialize = unsafe { std::mem::transmute(initialize.as_ptr()) };
    // SAFETY: as above.
    let destroy: SandboxDestroy = unsafe { std::mem::transmute(destroy.as_ptr()) };
    let (argc, argv) = args.c();
    // SAFETY: `argv` holds `argc` NUL-terminated strings and a null after them, all owned by
    // `args`, which outlives the sandbox's context.
    let context = unsafe { initialize(argc, argv) };
    if context.is_null() {
        return Err(code::SANDBOX_REFUSED);
    }
    let result = execute(&framework, &mut args);
    // SAFETY: `context` came from `cef_sandbox_initialize` and is destroyed once, after CEF's
    // process has returned.
    unsafe { destroy(context) };
    result
}

/// Loads the framework, checks its API hash and runs CEF's process with `args`.
#[cfg(all(target_os = "macos", feature = "browser"))]
fn execute(framework: &std::path::Path, args: &mut Arguments) -> Result<i32, i32> {
    use oso_platform::library::Library;

    let library =
        Library::open(&framework.join(crate::loader::LIBRARY)).map_err(|_| code::NO_FRAMEWORK)?;
    crate::loader::check_api(&library).map_err(|_| code::OTHER_API)?;
    let symbol = library
        .symbol(c"cef_execute_process")
        .ok_or(code::OTHER_API)?;
    // SAFETY: `cef_execute_process` has this signature for the API version `check_api` has
    // just fixed; the address came from `dlsym` on a library loaded for good.
    let execute: ExecuteProcess = unsafe { std::mem::transmute(symbol.as_ptr()) };
    let (argc, argv) = args.c();
    let main_args = crate::capi::cef_main_args_t { argc, argv };
    // SAFETY: `main_args` points at strings `args` owns for the call; CEF takes a null
    // application, and the Windows sandbox information is null on macOS.
    let code = unsafe { execute(&main_args, std::ptr::null_mut(), std::ptr::null_mut()) };
    // CEF gives -1 when there is no process type to run, as for a browser process.
    if code < 0 {
        Err(code::NOT_A_SUBPROCESS)
    } else {
        Ok(code)
    }
}

/// The framework beside the helper app that holds `exe`: `exe` is
/// `…/Contents/Frameworks/<helper>.app/Contents/MacOS/<name>`, and the framework is in that
/// `Frameworks`, found by taking parents, never by joining `..`. None if `exe` is not in such a
/// place, or its path is not absolute or holds `.` or `..`.
#[cfg(all(target_os = "macos", feature = "browser"))]
fn framework_of(exe: &std::path::Path) -> Option<std::path::PathBuf> {
    use std::path::Component;

    let plain = exe
        .components()
        .all(|part| matches!(part, Component::RootDir | Component::Normal(_)));
    if !exe.is_absolute() || !plain {
        return None;
    }
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let helper = contents.parent()?;
    let frameworks = helper.parent()?;
    let fits = macos.file_name()? == "MacOS"
        && contents.file_name()? == "Contents"
        && helper.extension()? == "app"
        && frameworks.file_name()? == "Frameworks";
    fits.then(|| frameworks.join(crate::loader::FRAMEWORK))
}

/// This process's arguments as C strings, owned for the whole of the helper's life, as CEF
/// and the sandbox read `argv` and may keep it.
#[cfg(all(target_os = "macos", feature = "browser"))]
struct Arguments {
    /// Each argument with its NUL.
    strings: Vec<Vec<u8>>,
    /// Pointers into `strings`, then a null, as C's `argv` ends.
    pointers: Vec<*mut std::ffi::c_char>,
}

#[cfg(all(target_os = "macos", feature = "browser"))]
impl Arguments {
    fn of_this_process() -> Result<Self, i32> {
        use std::os::unix::ffi::OsStringExt as _;

        let mut strings = std::env::args_os()
            .map(|arg| std::ffi::CString::new(arg.into_vec()).map(|c| c.into_bytes_with_nul()))
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| code::ARGUMENTS)?;
        std::ffi::c_int::try_from(strings.len()).map_err(|_| code::ARGUMENTS)?;
        let mut pointers: Vec<_> = strings
            .iter_mut()
            .map(|string| string.as_mut_ptr().cast())
            .collect();
        pointers.push(std::ptr::null_mut());
        Ok(Self { strings, pointers })
    }

    /// `argc` and `argv`, valid while `self` is neither moved from nor dropped.
    fn c(&mut self) -> (std::ffi::c_int, *mut *mut std::ffi::c_char) {
        // Checked to fit when made.
        let argc = std::ffi::c_int::try_from(self.strings.len()).unwrap_or(std::ffi::c_int::MAX);
        (argc, self.pointers.as_mut_ptr())
    }
}

#[cfg(all(test, target_os = "macos", feature = "browser"))]
mod tests {
    use std::path::{Path, PathBuf};

    use super::{Arguments, framework_of};

    #[test]
    fn the_framework_is_beside_the_helper_app() {
        let framework = PathBuf::from(
            "/Users/a/Applications/oso.app/Contents/Frameworks/Chromium Embedded Framework.framework",
        );
        for helper in ["oso Helper", "oso Helper (Renderer)"] {
            let exe = format!(
                "/Users/a/Applications/oso.app/Contents/Frameworks/{helper}.app/Contents/MacOS/{helper}"
            );
            assert_eq!(framework_of(Path::new(&exe)), Some(framework.clone()));
        }
    }

    #[test]
    fn a_helper_elsewhere_finds_no_framework() {
        for exe in [
            "oso.app/Contents/Frameworks/oso Helper.app/Contents/MacOS/oso Helper",
            "/a/oso.app/Contents/Frameworks/../Frameworks/h.app/Contents/MacOS/h",
            "/a/oso.app/Contents/Frameworks/h/Contents/MacOS/h",
            "/a/oso.app/Contents/Library/h.app/Contents/MacOS/h",
            "/a/oso.app/Contents/Frameworks/h.app/Contents/Resources/h",
            "/a/oso.app/Contents/Frameworks/h.app/Other/MacOS/h",
            "/target/debug/oso-browser-helper",
            "/h",
        ] {
            assert_eq!(framework_of(Path::new(exe)), None, "{exe}");
        }
    }

    #[test]
    fn argv_ends_with_a_null() {
        let mut args = Arguments::of_this_process().unwrap();
        let (argc, argv) = args.c();
        let argc = usize::try_from(argc).unwrap();
        assert_eq!(argc, std::env::args_os().count());
        // SAFETY: `argv` holds `argc + 1` pointers, owned by `args`, which is alive.
        let last = unsafe { *argv.add(argc) };
        assert!(last.is_null());
    }
}
