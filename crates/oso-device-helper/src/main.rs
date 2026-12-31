//! The device helper's program (ADR 0357, step 2; ADR 0380, step 3): the process that gets a
//! device's live picture for oso, so that a fault in what gives it never is in oso's own process,
//! which holds every buffer. A simulator's comes through CoreSimulator, a private framework of
//! Apple's, and an Android emulator's from its interface for programs, through curl.
//!
//! Must not depend on: `oso` or another helper; it has no window, and writes nothing but the
//! pictures into the memory oso gave it.
//!
//! - Its arguments are a simulator's UDID and the Xcode's developer directory, or `emulator show` and
//!   the ID of an Android device. It takes its channel first then, its end at descriptor 3, and
//!   stops if that is not one (exit 2).
//! - With `emulator list`, `emulator up ID` or `emulator off ID` it has no channel: it does that and
//!   ends, with the codes of `emulator`.
//! - It then says how the device does until oso closes the channel: the library half's `serve`, over
//!   its `simulator` or its `emulator`. After that it ends at once, also with a thread that hangs in the framework.

use std::process::ExitCode;

/// What the helper ends with if it has no channel, or was not given a device.
const REFUSED: u8 = 2;

/// What speaks to an emulator: the one of macOS, whatever `PATH` says.
#[cfg(target_os = "macos")]
const CURL: &str = "/usr/bin/curl";

/// What says who listens at an emulator's port, before each call: the one of macOS too.
#[cfg(target_os = "macos")]
const LSOF: &str = "/usr/sbin/lsof";

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    {
        run()
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Devices are on macOS only.
        ExitCode::from(REFUSED)
    }
}

#[cfg(target_os = "macos")]
fn run() -> ExitCode {
    use oso_device::channel::Channel;
    use oso_device_helper::emulator::{self, Curls, Times};
    use oso_device_helper::serve::serve;
    use oso_device_helper::simulator;
    use oso_platform::control::ControlStream;
    use oso_platform::process::{Executable, end_now};

    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let emulators = || {
        Some((
            Curls::new(
                Executable::absolute(CURL).ok()?,
                Executable::absolute(LSOF).ok()?,
            ),
            std::env::home_dir()?,
        ))
    };
    if let ["emulator", asked @ ..] = &args[..]
        && !matches!(asked, ["show", _])
    {
        let Some((curls, home)) = emulators() else {
            return ExitCode::from(REFUSED);
        };
        let out = std::io::stdout();
        return ExitCode::from(emulator::short_run(
            asked,
            &home,
            &curls,
            Times::default(),
            out,
        ));
    }
    let Ok(channel) = ControlStream::inherited().and_then(Channel::new) else {
        return ExitCode::from(REFUSED);
    };
    let served = match args[..] {
        ["emulator", "show", id] => {
            let Some((curls, home)) = emulators() else {
                return ExitCode::from(REFUSED);
            };
            let (id, its) = (id.to_owned(), curls.clone());
            let ends = curls.at_the_end();
            let served = serve(channel, move |news| emulator::open(&id, &home, &its, news));
            drop(ends);
            served
        }
        [udid, xcode] => {
            let (udid, xcode) = (udid.to_owned(), xcode.to_owned());
            serve(channel, move |news| simulator::open(&udid, &xcode, &news))
        }
        _ => return ExitCode::from(REFUSED),
    };
    end_now(i32::from(served.is_err()))
}
