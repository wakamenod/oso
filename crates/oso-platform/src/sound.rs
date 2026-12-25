//! The sound for what waits for the person (ADR 0358): playing one from memory, and whether anybody may
//! be there to hear it. On macOS; elsewhere it plays nothing and knows nothing.
//!
//! Must not depend on: `clipboard`, `control`, `file_meta`, `host`, `notify`, `privacy`,
//! `process`, `random`, `text`, `thread_time` or `window`.
//!
//! - No file is read, and no sound of the system's is named: the caller gives the bytes.
//! - Of the person's input it asks for one number, the seconds since the last of any kind: never
//!   which key, which device, where or in which app. No event is posted, tapped or listened to.
//! - The computer's volume is never changed.

use std::time::Duration;

#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(not(target_os = "macos"))]
use none as backend;

/// Plays the sound `wav` holds, a whole WAV file's bytes, once at `volume`, from 0 to 1 of the
/// computer's own, and returns as it ended: for a thread of its own, as the first play in a process
/// takes hundreds of milliseconds to start. Whether it played.
pub fn play(wav: &[u8], volume: f32) -> bool {
    backend::play(wav, volume.clamp(0.0, 1.0))
}

/// Whether the main display sleeps, as far as the system says.
pub fn display_asleep() -> bool {
    backend::display_asleep()
}

/// How long ago the last input of any kind on this computer was, if the system says.
pub fn since_input() -> Option<Duration> {
    backend::since_input()
}

#[cfg(target_os = "macos")]
mod macos {
    use std::time::Duration;

    use objc2::AnyThread;
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::NSSound;
    use objc2_core_graphics::{
        CGDisplayIsAsleep, CGEventSource, CGEventSourceStateID, CGEventType, CGMainDisplayID,
    };
    use objc2_foundation::NSData;

    /// Core Graphics' `kCGAnyInputEventType`, which the bindings do not name.
    const ANY_INPUT: CGEventType = CGEventType(u32::MAX);

    /// What the device may still have to play as the sound's length is over.
    const TAIL: Duration = Duration::from_millis(500);

    /// The longest it waits for a sound to end.
    const LONGEST: Duration = Duration::from_secs(5);

    pub(super) fn play(wav: &[u8], volume: f32) -> bool {
        autoreleasepool(|_| {
            let data = NSData::with_bytes(wav);
            let Some(sound) = NSSound::initWithData(NSSound::alloc(), &data) else {
                return false;
            };
            sound.setVolume(volume);
            if !sound.play() {
                return false;
            }
            // With no run loop here, it is not told that it ended: its length says so, and a sound
            // played once is not played again.
            let length = Duration::try_from_secs_f64(sound.duration()).unwrap_or(LONGEST);
            std::thread::sleep((length + TAIL).min(LONGEST));
            sound.stop();
            true
        })
    }

    pub(super) fn display_asleep() -> bool {
        CGDisplayIsAsleep(CGMainDisplayID())
    }

    pub(super) fn since_input() -> Option<Duration> {
        // The hardware's state, not the session's, which what a program types counts in.
        let seconds = CGEventSource::seconds_since_last_event_type(
            CGEventSourceStateID::HIDSystemState,
            ANY_INPUT,
        );
        Duration::try_from_secs_f64(seconds).ok()
    }
}

#[cfg(not(target_os = "macos"))]
mod none {
    use std::time::Duration;

    pub(super) fn play(_wav: &[u8], _volume: f32) -> bool {
        false
    }

    pub(super) fn display_asleep() -> bool {
        false
    }

    pub(super) fn since_input() -> Option<Duration> {
        None
    }
}
