//! The runs of the helper that ask an emulator for one thing and end with a code (ADR 0380): which run, whether a
//! device has started, a still, a shutdown, a text on its clipboard, a turn and a fold.
//!
//! Must not depend on: a live picture, or oso's channel.

use std::io::{Read, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use super::curl::{Curls, Failure};
use super::found::{self, Found};
use super::wire;

/// How a short run ends: it did what it should, it does not know what was asked of it, there is no such
/// emulator, it took too long, the emulator did not take the call, or it runs but cannot be reached.
pub(super) const DONE: u8 = 0;
pub(super) const NOT_ASKED: u8 = 2;
pub(super) const NOT_THERE: u8 = 3;
pub(super) const TOO_LONG: u8 = 4;
pub(super) const NOT_TAKEN: u8 = 5;
pub(super) const NO_WAY: u8 = 6;

/// How long things take.
#[derive(Debug, Clone, Copy)]
pub struct Times {
    /// How long an emulator that was just started has to say that it runs, and then to listen.
    pub appears: Duration,
    /// How long its device has to start, with that.
    pub starts: Duration,
    /// How long it has to go.
    pub goes: Duration,
    /// How long its sensor has to turn.
    pub turns: Duration,
    /// How often it is looked.
    pub pace: Duration,
}

impl Default for Times {
    fn default() -> Self {
        Self {
            appears: Duration::from_secs(60),
            starts: Duration::from_secs(180),
            goes: Duration::from_secs(30),
            turns: Duration::from_secs(4),
            pace: Duration::from_millis(500),
        }
    }
}

/// The most bytes of a text to paste, as oso has it: of much more Android keeps none, and says nothing.
const MAX_PASTE: u64 = 100_000;

/// Does the short run that `args` name, and gives the code that the helper ends with. What it finds goes
/// to `out`, and what it is to paste comes from `text`.
pub fn short_run(
    args: &[&str],
    home: &Path,
    curls: &Curls,
    times: Times,
    (text, out): (impl Read, impl Write),
) -> u8 {
    match args {
        ["list"] => list(home, out),
        ["up", id] if found::is_id(id) => up(&|| found::one(home, id), curls, times),
        ["still", id] if found::is_id(id) => still(&|| found::one(home, id), curls, out),
        ["off", id] if found::is_id(id) => off(&|| found::one(home, id), curls, times),
        ["paste", id] if found::is_id(id) => paste(&|| found::one(home, id), curls, text),
        ["turn", id] if found::is_id(id) => turn(&|| found::one(home, id), curls, times),
        ["fold", id, angles @ ..] if found::is_id(id) => {
            match angles.iter().map(|of| degrees(of)).collect() {
                Some(angles) => fold(&|| found::one(home, id), curls, times, (angles, out)),
                None => NOT_ASKED,
            }
        }
        _ => NOT_ASKED,
    }
}

/// Writes the IDs of the devices whose emulators run and can be reached, one a line.
pub(super) fn list(home: &Path, mut out: impl Write) -> u8 {
    for found in found::all(home) {
        if writeln!(out, "{}", found.id).is_err() {
            return NOT_TAKEN;
        }
    }
    DONE
}

/// Writes a picture of the screen, as a PNG.
pub(super) fn still(find: Find<'_>, curls: &Curls, mut out: impl Write) -> u8 {
    let Some(found) = find() else {
        return NOT_THERE;
    };
    let answer = curls.call_for(&found, "getScreenshot", &[], wire::MAX_PNG);
    let png = answer.as_deref().ok().and_then(wire::png);
    match png.map(|png| out.write_all(png).and_then(|()| out.flush())) {
        Some(Ok(())) => DONE,
        _ => NOT_TAKEN,
    }
}

/// Puts the text that comes from `text` on the device's clipboard, where it stays. It is written nowhere else.
pub(super) fn paste(find: Find<'_>, curls: &Curls, text: impl Read) -> u8 {
    let mut whole = String::new();
    match text.take(MAX_PASTE + 1).read_to_string(&mut whole) {
        Ok(_) if whole.len() as u64 <= MAX_PASTE => {}
        _ => return NOT_ASKED,
    }
    let Some(found) = find() else {
        return NOT_THERE;
    };
    match curls.call(&found, "setClipboard", &wire::clip(&whole)) {
        Ok(_) => DONE,
        Err(failure) if failure.shuts() => NO_WAY,
        Err(_) => NOT_TAKEN,
    }
}

/// Looks for the emulator that is meant.
pub(super) type Find<'a> = &'a dyn Fn() -> Option<Found>;

/// Waits until the device has started. An emulator that refuses its token, or does not know the call, twice
/// in a row will not take a later one either: once alone may be of its first moments.
pub(super) fn up(find: Find<'_>, curls: &Curls, times: Times) -> u8 {
    let began = Instant::now();
    let mut was_there = false;
    // How the call before this one failed, and since when nobody listens.
    let (mut before, mut silent) = (None, None);
    while began.elapsed() < times.starts {
        match find() {
            Some(found) => {
                was_there = true;
                // It answers nothing for a while after it says that it runs.
                let failure = match curls.call(&found, "getStatus", &[]) {
                    Ok(status) if wire::has_started(&status) == Some(true) => return DONE,
                    Ok(_) => None,
                    Err(failure) => Some(failure),
                };
                // It may be about to open its port: only what stays so counts.
                let again = failure == before;
                let shut = matches!(failure, Some(Failure::Elsewhere | Failure::Unsure));
                silent =
                    (failure == Some(Failure::Nobody)).then(|| silent.unwrap_or_else(Instant::now));
                if shut && again || silent.is_some_and(|at| at.elapsed() > times.appears) {
                    return NO_WAY;
                }
                if again && matches!(failure, Some(Failure::Refused | Failure::Unknown)) {
                    return NOT_TAKEN;
                }
                before = failure;
            }
            None if was_there || began.elapsed() > times.appears => return NOT_THERE,
            None => {}
        }
        std::thread::sleep(times.pace);
    }
    TOO_LONG
}

/// Turns the device on its side, with its top to the left, or upright again if it is not, and waits until its
/// sensor says so: until then it tells of an angle between, and the next turn would go by that. Its picture
/// turns with it, and an app only if the device lets it.
pub(super) fn turn(find: Find<'_>, curls: &Curls, times: Times) -> u8 {
    let Some(found) = find() else {
        return NOT_THERE;
    };
    let now = || {
        let answer = curls.call(&found, "getPhysicalModel", &wire::angles_asked())?;
        wire::angles(&answer).ok_or(Failure::Wrong)
    };
    let turned = now().and_then(|[x, y, z]| {
        let to = if is_near(z, 0.0, 45.0) { 90.0 } else { 0.0 };
        curls.call(&found, "setPhysicalModel", &wire::angles_set([x, y, to]))?;
        Ok(to)
    });
    let to = match turned {
        Ok(to) => to,
        Err(failure) => return if failure.shuts() { NO_WAY } else { NOT_TAKEN },
    };
    let began = Instant::now();
    while began.elapsed() < times.turns {
        // It goes the last bit by itself.
        if now().is_ok_and(|[.., z]| is_near(z, to, 1.0)) {
            return DONE;
        }
        std::thread::sleep(times.pace.min(Duration::from_millis(100)));
    }
    TOO_LONG
}

/// An angle of a hinge, in plain digits.
fn degrees(text: &str) -> Option<u16> {
    let plain = text.len() <= 3 && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|&angle| plain && angle <= 360)
}

/// How near a hinge is to an angle that it counts as being there: so far open a device is still closed.
const NEAR: f32 = 30.0;

/// Sets the device's hinge to the first of these `angles` that it is not near, or else to the last, and writes which
/// that is, from 0. So with closed before open it closes, unless it is closed.
pub(super) fn fold(
    find: Find<'_>,
    curls: &Curls,
    times: Times,
    (angles, mut out): (Vec<u16>, impl Write),
) -> u8 {
    let Some(found) = find() else {
        return NOT_THERE;
    };
    let now = || {
        let answer = curls.call(&found, "getPhysicalModel", &wire::hinge_asked())?;
        wire::hinge(&answer).ok_or(Failure::Wrong)
    };
    let set = now().and_then(|is| {
        let all: Vec<(usize, f32)> = (angles.iter().map(|&angle| f32::from(angle)))
            .enumerate()
            .collect();
        let first = all.iter().find(|(_, to)| (to - is).abs() > NEAR);
        let to = *first.or(all.last()).ok_or(Failure::Wrong)?;
        curls.call(&found, "setPhysicalModel", &wire::hinge_set(to.1))?;
        Ok(to)
    });
    let (which, to) = match set {
        Ok(to) => to,
        Err(failure) => return if failure.shuts() { NO_WAY } else { NOT_TAKEN },
    };
    let began = Instant::now();
    while began.elapsed() < times.turns {
        if now().is_ok_and(|is| (is - to).abs() < 1.0) {
            return match writeln!(out, "{which}").and_then(|()| out.flush()) {
                Ok(()) => DONE,
                Err(_) => NOT_TAKEN,
            };
        }
        std::thread::sleep(times.pace.min(Duration::from_millis(100)));
    }
    TOO_LONG
}

/// Whether two angles are less than `by` degrees apart, whichever way round.
fn is_near(one: f32, other: f32, by: f32) -> bool {
    let apart = (one - other).rem_euclid(360.0);
    apart.min(360.0 - apart) < by
}

/// Asks the emulator to shut down, and waits until its process is gone. It is never signalled.
pub(super) fn off(find: Find<'_>, curls: &Curls, times: Times) -> u8 {
    let Some(found) = find() else {
        return NOT_THERE;
    };
    let took = curls.call(&found, "setVmState", &wire::shut_down());
    // It may go before it has answered.
    let may_go = matches!(
        took,
        Ok(_) | Err(Failure::Ended | Failure::Late | Failure::Wrong)
    );
    let began = Instant::now();
    while began.elapsed() < times.goes {
        if matches!(found.process.runs(), Ok(false)) {
            return DONE;
        }
        if !may_go {
            let shut = took.is_err_and(Failure::shuts);
            return if shut { NO_WAY } else { NOT_TAKEN };
        }
        std::thread::sleep(times.pace);
    }
    TOO_LONG
}
