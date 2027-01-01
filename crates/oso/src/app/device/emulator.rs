//! Android emulators on the devices' thread (ADR 0380, step 3): the list of them, the start of one that is
//! off, the wait until it is up, a still to save and the shutdown.
//!
//! Must not depend on: the editor or the UI thread, an emulator's token or its port's answers: the device
//! helper alone speaks to one, by the short runs of its `emulator`.
//!
//! - oso starts one only as the person opens it, and never one that it started and that still runs, or
//!   that the helper finds. The thread does one job after another, so no start meets a shutdown.
//! - **oso signals none.** It reaps those it started while it lives. They go on when it ends.
//! - One that runs without its interface cannot be told from one that is off before the start: the
//!   emulator refuses a second one of the same device, and ends. The words for an early end name both.

use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::time::Duration;

use oso_platform::process::{Carried, Child, Executable, Sink, Source, Spawn, spawn, start_time};

use super::call::to_its_end;
use super::simctl::{Failed, Handle};
use super::which::{AvdId, Device, DeviceId, Folded, Power};
use sdk::{Places, Sdk};

mod avds;
pub(super) mod sdk;
mod start;

/// How long a list has.
const LIST: Duration = Duration::from_secs(10);
/// How long the helper has for the wait and the shutdown, which have limits of their own, and a still.
const UP: Duration = Duration::from_secs(200);
const OFF: Duration = Duration::from_secs(45);
const STILL: Duration = Duration::from_secs(15);
const TURN: Duration = Duration::from_secs(20);
const PASTE: Duration = Duration::from_secs(10);
/// The most bytes read of a list, and of a still.
const MAX_LIST: usize = 64 << 10;
const MAX_STILL: usize = 64 << 20;

/// How the helper's short runs end, as its `emulator` has them.
const DONE: i32 = 0;
const NOT_THERE: i32 = 3;
const TOO_LONG: i32 = 4;
const NO_WAY: i32 = 6;

/// The device helper, for its short runs.
#[derive(Clone, Debug)]
pub(super) struct Calls {
    helper: Option<Executable>,
}

impl Calls {
    /// It `leaves` oso, or is waited for, and `reads` a text or nothing.
    fn spawn(&self, args: &[&str], leaves: bool, reads: bool) -> Result<Child, Failed> {
        let missing = || Failed::NotStarted("oso-device-helper is not beside oso".into());
        let args: Vec<OsString> = (["emulator"].iter().chain(args))
            .map(OsString::from)
            .collect();
        spawn(&Spawn {
            executable: self.helper.as_ref().ok_or_else(missing)?,
            args: &args,
            cwd: Some(Path::new("/")),
            project: None,
            inherit: &[],
            stdin: if reads { Source::Piped } else { Source::Closed },
            stdout: if leaves { Sink::Null } else { Sink::Piped },
            stderr: Sink::Null,
            own_process_group: !leaves,
            own_session: leaves,
            set: &[],
            terminal: None,
            pass_fd: None,
            args_logged: false,
        })
        .map_err(|e| Failed::NotStarted(e.to_string()))
    }

    /// The code that the run for `args` ends with, and what it wrote.
    fn run(
        &self,
        args: &[&str],
        bounds: (Duration, usize),
        on: (&Handle, &mut dyn FnMut() -> bool),
    ) -> Result<(Option<i32>, Vec<u8>), Failed> {
        self.run_with(args, None, bounds, on)
    }

    /// [`Self::run`] of one that reads `text`.
    fn run_with(
        &self,
        args: &[&str],
        text: Option<String>,
        (limit, most): (Duration, usize),
        (handle, meanwhile): (&Handle, &mut dyn FnMut() -> bool),
    ) -> Result<(Option<i32>, Vec<u8>), Failed> {
        if handle.stopped() {
            return Err(Failed::Stopped);
        }
        let child = self.spawn(args, false, text.is_some())?;
        let (status, wrote) = to_its_end(
            ("oso-device-helper", child),
            text.map(String::into_bytes),
            (limit, Some(most)),
            (handle, false, meanwhile),
        )?;
        Ok((status.code(), wrote))
    }

    /// Waits until `id` is up, doing `meanwhile` again and again, which stops the wait by a no.
    pub(super) fn up(
        &self,
        id: &AvdId,
        handle: &Handle,
        meanwhile: &mut dyn FnMut() -> bool,
    ) -> Result<Option<i32>, Failed> {
        let bounds = (UP, MAX_LIST);
        let (code, _) = self.run(&["up", id.as_str()], bounds, (handle, meanwhile))?;
        Ok(code)
    }

    /// A PNG of what `id` shows.
    ///
    /// # Errors
    ///
    /// Why there is none.
    pub(super) fn still(&self, id: &AvdId, handle: &Handle) -> Result<Vec<u8>, String> {
        let bounds = (STILL, MAX_STILL);
        match self.run(&["still", id.as_str()], bounds, (handle, &mut || true)) {
            Ok((Some(DONE), png)) => Ok(png),
            Ok((Some(NOT_THERE), _)) => Err("the emulator is not on".into()),
            Ok(_) => Err("the emulator gave no picture".into()),
            Err(failed) => Err(said(&failed)),
        }
    }

    /// Puts `text` on `id`'s clipboard. Why it did not is said in oso's words alone.
    pub(super) fn copy(
        &self,
        id: &AvdId,
        text: String,
        handle: &Handle,
    ) -> Result<(), &'static str> {
        let (args, bounds) = (["paste", id.as_str()], (PASTE, MAX_LIST));
        match self.run_with(&args, Some(text), bounds, (handle, &mut || true)) {
            Ok((Some(DONE), _)) => Ok(()),
            Ok((Some(NOT_THERE), _)) => Err("the emulator is not on"),
            Ok((Some(NO_WAY), _)) => Err("oso cannot reach it"),
            Ok(_) | Err(Failed::Said(_)) => Err("the emulator refused"),
            Err(Failed::NotStarted(_)) => Err("the device helper could not be started"),
            Err(Failed::Stopped) => Err("it was stopped"),
            Err(Failed::TimedOut(_)) => Err("the emulator took too long"),
        }
    }

    /// Lays `id` on its side, or sets it upright again.
    ///
    /// # Errors
    ///
    /// Why it was not turned.
    pub(super) fn turn(&self, id: &AvdId, handle: &Handle) -> Result<(), String> {
        let bounds = (TURN, MAX_LIST);
        match self.run(&["turn", id.as_str()], bounds, (handle, &mut || true)) {
            Ok((Some(DONE), _)) => Ok(()),
            Ok((Some(NOT_THERE), _)) => Err("the emulator is not on".into()),
            Ok((Some(TOO_LONG), _)) => Err("its sensor did not follow in time".into()),
            Ok((Some(NO_WAY), _)) => Err("oso cannot reach it".into()),
            Ok(_) => Err("the emulator refused".into()),
            Err(failed) => Err(said(&failed)),
        }
    }

    /// Sets the hinge of `id` to the first of `angles` that it is not near, or to the last, and gives which that is.
    fn fold(&self, id: &AvdId, angles: &[u16], handle: &Handle) -> Result<usize, String> {
        let angles: Vec<String> = angles.iter().map(u16::to_string).collect();
        let mut args = vec!["fold", id.as_str()];
        args.extend(angles.iter().map(String::as_str));
        match self.run(&args, (TURN, MAX_LIST), (handle, &mut || true)) {
            Ok((Some(DONE), wrote)) => (String::from_utf8_lossy(&wrote).trim().parse().ok())
                .filter(|&which| which < angles.len())
                .ok_or_else(|| "the device helper did not say how".into()),
            Ok((Some(NOT_THERE), _)) => Err("the emulator is not on".into()),
            Ok((Some(TOO_LONG), _)) => Err("its hinge did not follow in time".into()),
            Ok((Some(NO_WAY), _)) => Err("oso cannot reach it".into()),
            Ok(_) => Err("the emulator refused".into()),
            Err(failed) => Err(said(&failed)),
        }
    }

    /// Asks `id` to shut down and lets that go on by itself, as oso exits: nothing waits for it.
    ///
    /// # Errors
    ///
    /// If the helper does not start.
    pub(super) fn shut_down_alone(&self, id: &AvdId) -> Result<(), Failed> {
        self.spawn(&["off", id.as_str()], true, false).map(drop)
    }
}

/// Why a run did not do what it was asked, in words that name no tool of Apple's.
fn said(failed: &Failed) -> String {
    match failed {
        Failed::NotStarted(why) => format!("the device helper could not be started: {why}"),
        Failed::TimedOut(limit) => format!("the emulator took over {} s", limit.as_secs()),
        Failed::Stopped => "stopped".into(),
        Failed::Said(why) => why.clone(),
    }
}

/// How one is that was to be started.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Began {
    /// oso started it now: its process, if the system says when it began.
    Now(Option<Carried>),
    /// It runs already.
    Before,
}

/// The emulators of the person's SDK.
pub(super) struct Emulators {
    pub(super) calls: Calls,
    places: Places,
    /// The SDK that the last list found.
    sdk: Option<Sdk>,
    /// Those that oso started and that it has not seen end.
    started: Vec<(AvdId, Child)>,
}

impl Emulators {
    /// Closes `id` if it is open, or opens it, or sets it `half` open: how it is then. None if it does not fold
    /// so, by its settings. `written` is the setting that names the SDK.
    ///
    /// # Errors
    ///
    /// Why it was not folded.
    pub(super) fn fold(
        &self,
        id: &AvdId,
        half: bool,
        written: Option<&str>,
        handle: &Handle,
    ) -> Result<Option<Folded>, String> {
        let folder = avds::folder(&self.places);
        let folds = avds::folds(folder.as_deref(), id);
        let ways = match folds {
            None => return Ok(None),
            Some(folds) if half => vec![(folds.half, Folded::Half)],
            Some(folds) => vec![
                (Some(folds.closed), Folded::Closed),
                (Some(folds.open), Folded::Open),
            ],
        };
        let Some(angles) = ways
            .iter()
            .map(|(angle, _)| *angle)
            .collect::<Option<Vec<_>>>()
        else {
            return Ok(None);
        };
        // Looked for each time, as after a restart nothing was listed yet.
        let sdk = sdk::find(written, &self.places)?;
        if !sdk.is_some_and(|sdk| avds::follows(folder.as_deref(), id, &sdk.directory)) {
            return Err(UNTOLD.into());
        }
        let which = self.calls.fold(id, &angles, handle)?;
        Ok(ways.get(which).map(|(_, folded)| *folded))
    }

    /// Those of the SDK that `places` lead to, spoken to by `helper`.
    pub(super) fn new(helper: Option<Executable>, places: Places) -> Self {
        Self {
            calls: Calls { helper },
            places,
            sdk: None,
            started: Vec::new(),
        }
    }

    /// The person's Android devices; none without an SDK. `written` is the setting that names it.
    ///
    /// # Errors
    ///
    /// Why they are not known: the setting leads to no emulator, or the emulator gave no list.
    pub(super) fn list(
        &mut self,
        written: Option<&str>,
        handle: &Handle,
    ) -> Result<Vec<Device>, String> {
        self.sdk = sdk::find(written, &self.places)?;
        let Some(sdk) = &self.sdk else {
            return Ok(Vec::new());
        };
        let wrote = start::run(sdk, &["-list-avds".into()], false)
            .map_err(|e| Failed::NotStarted(e.to_string()))
            .and_then(|child| {
                let bounds = (LIST, Some(MAX_LIST));
                to_its_end(
                    ("The emulator", child),
                    None,
                    bounds,
                    (handle, false, &mut || true),
                )
            });
        let ids = match wrote {
            Ok((status, wrote)) if status.success() => avds::ids(&wrote),
            Ok(_) => {
                return Err("The Android emulator gave no list. `emulator -list-avds` in a terminal says why".into());
            }
            Err(Failed::NotStarted(why)) => {
                return Err(format!("The Android emulator could not be started: {why}"));
            }
            Err(failed) => return Err(format!("No list of Android emulators: {}", said(&failed))),
        };
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let running = self.running(handle);
        let folder = avds::folder(&self.places);
        let devices = ids.into_iter().map(|id| {
            let (name, system, size) = avds::said(folder.as_deref(), &id);
            let on = running.contains(&id);
            Device {
                id: DeviceId::Emulator(id),
                name,
                system,
                power: if on { Power::On } else { Power::Off },
                size,
            }
        });
        Ok(devices.collect())
    }

    /// Those that run and can be spoken to. None if the helper does not say: then a start is refused by the
    /// emulator itself.
    fn running(&self, handle: &Handle) -> Vec<AvdId> {
        let asked = (self.calls).run(&["list"], (LIST, MAX_LIST), (handle, &mut || true));
        match asked {
            Ok((Some(DONE), wrote)) => avds::ids(&wrote),
            Ok((code, _)) => {
                log::warn!("The device helper listed no emulators: it ended with {code:?}");
                Vec::new()
            }
            Err(failed) => {
                log::warn!("The device helper listed no emulators: {failed:?}");
                Vec::new()
            }
        }
    }

    /// Whether `id` runs and can be spoken to.
    pub(super) fn runs(&self, id: &AvdId, handle: &Handle) -> bool {
        self.running(handle).contains(id)
    }

    /// Whether oso started `id`, and it has not ended.
    fn is_ours(&mut self, id: &AvdId) -> bool {
        self.started
            .retain_mut(|(_, child)| !matches!(child.try_wait(), Ok(Some(_))));
        self.started.iter().any(|(its, _)| its == id)
    }

    /// Starts `id`, unless it runs.
    ///
    /// # Errors
    ///
    /// Why it was not started.
    pub(super) fn start(&mut self, id: &AvdId, handle: &Handle) -> Result<Began, String> {
        if self.is_ours(id) || self.runs(id, handle) {
            return Ok(Began::Before);
        }
        if handle.stopped() {
            return Err("stopped".into());
        }
        let Some(sdk) = &self.sdk else {
            return Err("There is no Android SDK any more: choose the device again".into());
        };
        let begun = start::run(sdk, &start::arguments(id, start::port()), true);
        let child = begun.map_err(|e: io::Error| format!("The emulator did not start: {e}"))?;
        let process = start_time(child.id()).ok().flatten();
        let process = process.map(|started| Carried::new(child.id(), started));
        self.started.push((id.clone(), child));
        Ok(Began::Now(process))
    }

    /// Whether oso started `id` and it ended since with an error. One that ended well may have left its
    /// work to another process, which the helper sees.
    pub(super) fn went(&mut self, id: &AvdId) -> bool {
        let mut went = false;
        self.started
            .retain_mut(|(its, child)| match child.try_wait() {
                Ok(Some(status)) => {
                    went |= its == id && !status.success();
                    false
                }
                _ => true,
            });
        went
    }

    /// What the wait for `id` came to, which `went` meanwhile or not: it is up, or it was waited for long
    /// enough.
    ///
    /// # Errors
    ///
    /// Why it cannot be shown, in words for the pane.
    pub(super) fn came_up(
        &mut self,
        id: &AvdId,
        went: bool,
        up: Result<Option<i32>, Failed>,
    ) -> Result<bool, String> {
        let ended = || {
            let id = id.as_str();
            format!(
                "The emulator ended by itself. If this device runs already, close it there and open it \
                 here. If not, run “emulator -avd {id}” in a terminal to see why."
            )
        };
        match up {
            _ if went => Err(ended()),
            Ok(Some(DONE)) => Ok(true),
            Ok(Some(TOO_LONG)) | Err(Failed::Stopped | Failed::TimedOut(_)) => Ok(false),
            Ok(Some(NO_WAY)) => Err(NO_WAY_IN.into()),
            Ok(Some(NOT_THERE)) if self.is_ours(id) => Err(NO_WAY_IN.into()),
            Ok(Some(NOT_THERE)) => Err(ended()),
            Ok(_) => Err("The emulator runs, but refuses what oso asks.".into()),
            Err(failed) => Err(said(&failed)),
        }
    }

    /// Asks `id` to shut down, and waits until it is off. `process` is its own, if an oso started it: while that
    /// runs, it is not off, though the helper finds none.
    ///
    /// # Errors
    ///
    /// Why it is still on, in words for the pane.
    pub(super) fn shut_down(
        &mut self,
        id: &AvdId,
        process: Option<Carried>,
        handle: &Handle,
    ) -> Result<(), String> {
        let bounds = (OFF, MAX_LIST);
        let off = (self.calls).run(&["off", id.as_str()], bounds, (handle, &mut || true));
        match off {
            Ok((Some(DONE), _)) => Ok(()),
            Ok((Some(NO_WAY), _)) => Err(NO_WAY_IN.into()),
            Ok((Some(NOT_THERE), _)) if self.is_ours(id) || still_runs(process) => {
                Err(NO_WAY_IN.into())
            }
            Ok((Some(NOT_THERE), _)) => Ok(()),
            Ok((Some(TOO_LONG), _)) => Err("It did not shut down in time.".into()),
            Ok(_) => Err("It refused to shut down.".into()),
            Err(failed) => Err(said(&failed)),
        }
    }
}

/// Whether the `process` that an oso started runs still, and is that one.
pub(super) fn still_runs(process: Option<Carried>) -> bool {
    process.is_some_and(|process| process.runs().unwrap_or(false))
}

/// Why a foldable that is not of the Pixel Fold's kind is not folded.
const UNTOLD: &str = "the emulator tells its Android of that only from a window of its own";

/// One whose interface is not where the helper would call it, as when another program has its port.
pub(super) const NO_WAY_IN: &str = "It runs, but oso cannot reach it. Quit it in Activity Monitor, where its name \
                         begins with qemu-system, then open it here.";

#[cfg(test)]
mod tests;
