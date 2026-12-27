//! The device helper's program (ADR 0357, step 2): the process that gets a simulator's live
//! picture for oso through CoreSimulator, a private framework of Apple's, so that a fault in it
//! never is in oso's own process, which holds every buffer.
//!
//! Must not depend on: `oso` or another helper; it has no window, and writes nothing but the
//! pictures into the memory oso gave it.
//!
//! - It takes its channel first, its end at descriptor 3, and stops if that is not one (exit 2).
//! - Its arguments are the device's UDID and the Xcode's developer directory.
//! - It then says how the device does until oso closes the channel: the library half's `serve`, over
//!   its `simulator`. After that it ends at once, also with a thread that hangs in the framework.

use std::process::ExitCode;

/// What the helper ends with if it has no channel, or was not given a device and an Xcode.
const REFUSED: u8 = 2;

fn main() -> ExitCode {
    #[cfg(target_os = "macos")]
    {
        run()
    }
    #[cfg(not(target_os = "macos"))]
    {
        // Simulators are on macOS only.
        ExitCode::from(REFUSED)
    }
}

#[cfg(target_os = "macos")]
fn run() -> ExitCode {
    use oso_device::channel::Channel;
    use oso_device_helper::serve::serve;
    use oso_device_helper::simulator;
    use oso_platform::control::ControlStream;

    let Ok(channel) = ControlStream::inherited().and_then(Channel::new) else {
        return ExitCode::from(REFUSED);
    };
    let mut args = std::env::args().skip(1);
    let (Some(udid), Some(xcode), None) = (args.next(), args.next(), args.next()) else {
        return ExitCode::from(REFUSED);
    };
    let served = serve(channel, move |news| simulator::open(&udid, &xcode, &news));
    oso_platform::process::end_now(i32::from(served.is_err()))
}
