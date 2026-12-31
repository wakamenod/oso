//! Dev-only tooling behind the `dev` feature: the control socket, `oso ctl`
//! `oso dev` and the timings benchmarks read (ADR 0016, ADR 0023, ADR 0032,
//! ADR 0046). Release builds never contain it, and CI checks this
//! (`just release-safety`).
//!
//! Must not depend on: `app`, `dispatch` or winit; the caller passes in the
//! `send` function that hands requests to the UI thread.

mod build_errors;
pub mod ctl;
pub mod fds;
#[cfg(target_os = "macos")]
mod no_window;
mod protocol;
mod restart;
mod server;
mod state;
pub mod supervisor;
mod timing;
mod watch;

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use oso_platform::clipboard::Source;
use oso_platform::control::{CleanupGuard, ControlDir, Socket};
use oso_render::Capture;
use serde_json::json;

pub use protocol::{ClipboardOp, ImeReport, Native, NativeKey, Reply, UiOp, WheelAt};
pub use server::{Passed, UiRequest};
pub use state::{
    ImeFacts, add_pixels, fold, get_state, get_text, grid_state, ime_state, screenshot_allowed,
    set_blocks, show_buffer, unfold, wheel_reply,
};
pub use timing::{FrameSpans, FrameWork, HandledKey, ReviewText, SecretWatch, Timings};

/// The option that sends emergency copies elsewhere, so that the end-to-end flows can
/// read them, and never touch the real ones. Only a dev build knows it.
const EMERGENCY_DIR_OPTION: &str = "--emergency-dir";

/// The option that shortens how long the UI thread may be in one event before the watchdog
/// writes copies, so that an end-to-end flow need not wait 5 s (ADR 0279). Only a dev build
/// knows it.
const HANG_AFTER_OPTION: &str = "--hang-after";

/// The dev options this instance took, for the instance an `oso-restart` starts, in the order
/// they are taken (ADR 0133).
pub fn restart_args(
    emergency: Option<&std::path::Path>,
    hang_after: Option<Duration>,
    clipboard: Source,
    config: Option<&std::path::Path>,
) -> Vec<OsString> {
    let mut args = Vec::new();
    if let Some(dir) = emergency {
        args.extend([EMERGENCY_DIR_OPTION.into(), dir.as_os_str().to_owned()]);
    }
    if let Some(limit) = hang_after {
        args.extend([
            HANG_AFTER_OPTION.into(),
            limit.as_millis().to_string().into(),
        ]);
    }
    if clipboard == Source::Memory {
        args.extend([CLIPBOARD_OPTION.into(), "memory".into()]);
    }
    if let Some(file) = config {
        args.extend([CONFIG_OPTION.into(), file.as_os_str().to_owned()]);
    }
    args
}

/// Takes `--emergency-dir DIR` from the front of `args`, if it is there, and returns the
/// rest with the directory. On its own the option stays, and is an unknown option.
pub fn take_emergency_dir(mut args: Vec<OsString>) -> (Vec<OsString>, Option<PathBuf>) {
    if args.len() < 2 || args[0] != EMERGENCY_DIR_OPTION {
        return (args, None);
    }
    let directory = PathBuf::from(args.remove(1));
    args.remove(0);
    (args, Some(directory))
}

/// Takes `--hang-after MS` from the front of `args`, if it is there with a number of
/// milliseconds above 0, and returns the rest with the limit. Otherwise the option stays,
/// and is an unknown option.
pub fn take_hang_after(mut args: Vec<OsString>) -> (Vec<OsString>, Option<Duration>) {
    if args.len() < 2 || args[0] != HANG_AFTER_OPTION {
        return (args, None);
    }
    let millis = args[1]
        .to_str()
        .and_then(|millis| millis.parse::<u64>().ok());
    let Some(millis @ 1..) = millis else {
        return (args, None);
    };
    args.drain(..2);
    (args, Some(Duration::from_millis(millis)))
}

/// The option that reads the user configuration from another file, so that the end-to-end
/// flows and benchmarks never read the person's (ADR 0108). Only a dev build knows it.
const CONFIG_OPTION: &str = "--config";

/// Takes `--config FILE` from the front of `args`, if it is there, and returns the rest with
/// the file, made absolute: the agent channel never saves into its directory. On its own
/// the option stays, and is an unknown option.
pub fn take_config_file(mut args: Vec<OsString>) -> (Vec<OsString>, Option<PathBuf>) {
    if args.len() < 2 || args[0] != CONFIG_OPTION {
        return (args, None);
    }
    let file = PathBuf::from(args.remove(1));
    args.remove(0);
    let file = std::path::absolute(&file).unwrap_or(file);
    (args, Some(file))
}

/// The option that gives the editor a clipboard in memory, so that the end-to-end flows
/// never touch the person's (ADR 0074). Only a dev build knows it.
const CLIPBOARD_OPTION: &str = "--clipboard";

/// Takes `--clipboard memory` from the front of `args`, if it is there, and returns the
/// rest with the clipboard to use: the system's without it. Any other value stays, and is
/// an unknown option.
pub fn take_clipboard_option(mut args: Vec<OsString>) -> (Vec<OsString>, Source) {
    if args.len() < 2 || args[0] != CLIPBOARD_OPTION || args[1] != "memory" {
        return (args, Source::System);
    }
    args.drain(..2);
    (args, Source::Memory)
}

/// Appears in every binary built with the `dev` feature, and in no other.
/// `just release-safety` looks for it in release binaries.
pub const DEV_BUILD_MARKER: &str = "oso-dev-control-socket";

/// The running control socket, owned by the app.
pub struct DevState {
    dir: ControlDir,
    /// Removes the socket and screenshots when the app exits.
    _cleanup: CleanupGuard,
    next_screenshot: u32,
}

/// Ends an instance asked to show no window (ADR 0381) that would work on the person's own state,
/// before it has read any of it.
#[cfg(target_os = "macos")]
pub fn check_state_of_no_window() {
    use oso_platform::privacy::{STATE_DIR_VARIABLE, state_home};
    if oso_platform::window::no_window_asked() {
        let state = std::env::var_os(STATE_DIR_VARIABLE).map(PathBuf::from);
        let persons = state_home().map(|home| home.join("oso"));
        end_if(no_window::refusal(state.as_deref(), persons.as_deref()));
    }
}

/// Ends an instance asked to show no window whose control socket did not start.
#[cfg(target_os = "macos")]
pub fn check_socket_of_no_window(dev: Option<&DevState>) {
    if dev.is_none() && oso_platform::window::no_window_asked() {
        end_if(Some(
            "OSO_DEV_NO_WINDOW needs the dev socket, which did not start",
        ));
    }
}

#[cfg(target_os = "macos")]
#[expect(
    clippy::disallowed_macros,
    reason = "command-line output, with no window to say it in"
)]
fn end_if(refusal: Option<&str>) {
    if let Some(refusal) = refusal {
        eprintln!("oso: {refusal}");
        std::process::exit(2);
    }
}

/// Starts the control socket. `send` hands a request to the UI thread and
/// returns false once the UI is gone. Failing to start is logged and leaves
/// the app running without a socket.
pub fn start<S>(send: S) -> Option<DevState>
where
    S: Fn(UiRequest) -> bool + Clone + Send + 'static,
{
    let since = std::time::Instant::now();
    let started = (|| {
        let dir = ControlDir::open()?;
        let listener = dir.listen(Socket::Dev)?;
        let socket = listener.socket_path();
        let cleanup = listener.cleanup_guard();
        server::spawn(listener, send)?;
        // Probing other instances' sockets may block, so it runs on its own
        // thread rather than delaying the first frame.
        let stale = dir.clone();
        thread::Builder::new()
            .name("oso-control-cleanup".into())
            .spawn(move || stale.remove_stale())?;
        Ok::<_, std::io::Error>((dir, cleanup, socket))
    })();
    match started {
        Ok((dir, cleanup, socket)) => {
            log::info!(
                "{DEV_BUILD_MARKER}: listening on {} (started in {:?})",
                socket.display(),
                since.elapsed()
            );
            Some(DevState {
                dir,
                _cleanup: cleanup,
                next_screenshot: 1,
            })
        }
        Err(e) => {
            log::error!("{DEV_BUILD_MARKER}: not started: {e}");
            None
        }
    }
}

impl DevState {
    /// Finishes a screenshot on a background thread: waits for the GPU,
    /// encodes the PNG and writes it into the control directory, then
    /// replies with its path.
    pub fn finish_screenshot(&mut self, capture: Capture, reply: mpsc::Sender<Reply>) {
        let name = format!("screenshot-{}.png", self.next_screenshot);
        self.next_screenshot += 1;
        let dir = self.dir.clone();
        let spawned = thread::Builder::new()
            .name("oso-screenshot".into())
            .spawn(move || {
                let _ = reply.send(write_screenshot(capture, &dir, &name));
            });
        // On failure the reply sender is dropped, which the client sees as
        // an error.
        if let Err(e) = spawned {
            log::warn!("cannot start the screenshot thread: {e}");
        }
    }
}

fn write_screenshot(capture: Capture, dir: &ControlDir, name: &str) -> Reply {
    let image = capture.wait().map_err(|e| e.to_string())?;
    let png = crate::channel::png::encode(&image);
    let path = dir
        .write_private_file(name, &png)
        .map_err(|e| e.to_string())?;
    let path = path
        .into_os_string()
        .into_string()
        .map_err(|path| format!("the screenshot path is not UTF-8: {path:?}"))?;
    Ok(json!({ "path": path, "width": image.width, "height": image.height }))
}

#[cfg(test)]
mod tests {
    use super::{take_config_file, take_emergency_dir, take_hang_after};
    use std::ffi::OsString;
    use std::path::PathBuf;

    fn args(args: &[&str]) -> Vec<OsString> {
        args.iter().map(Into::into).collect()
    }

    #[test]
    fn the_emergency_directory_option_comes_first_or_means_nothing() {
        assert_eq!(
            take_emergency_dir(args(&["--emergency-dir", "/d", "--", "f"])),
            (args(&["--", "f"]), Some(PathBuf::from("/d")))
        );
        assert_eq!(take_emergency_dir(args(&["f"])), (args(&["f"]), None));
        assert_eq!(
            take_emergency_dir(args(&["--emergency-dir"])),
            (args(&["--emergency-dir"]), None)
        );
        assert_eq!(
            take_emergency_dir(args(&["f", "--emergency-dir", "/d"])),
            (args(&["f", "--emergency-dir", "/d"]), None)
        );
    }

    #[test]
    fn the_hang_option_comes_first_with_milliseconds_above_0_or_means_nothing() {
        assert_eq!(
            take_hang_after(args(&["--hang-after", "800", "--", "f"])),
            (
                args(&["--", "f"]),
                Some(std::time::Duration::from_millis(800))
            )
        );
        for kept in [
            &["--hang-after", "0"][..],
            &["--hang-after", "soon"],
            &["--hang-after"],
            &["f", "--hang-after", "800"],
        ] {
            assert_eq!(take_hang_after(args(kept)), (args(kept), None));
        }
    }

    #[test]
    fn the_config_option_comes_first_and_its_file_is_made_absolute() {
        let absolute = if cfg!(windows) {
            r"C:\c\config.toml"
        } else {
            "/c/config.toml"
        };
        assert_eq!(
            take_config_file(args(&["--config", absolute, "--", "f"])),
            (args(&["--", "f"]), Some(PathBuf::from(absolute)))
        );
        let (rest, file) = take_config_file(args(&["--config", "c.toml"]));
        assert!(rest.is_empty());
        let file = file.unwrap();
        assert!(file.is_absolute() && file.ends_with("c.toml"), "{file:?}");
        assert_eq!(
            take_config_file(args(&["f", "--config", "c.toml"])),
            (args(&["f", "--config", "c.toml"]), None)
        );
    }
}
