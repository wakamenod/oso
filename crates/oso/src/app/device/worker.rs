//! The devices' thread, `oso-devices` (ADR 0357, step 1; ADR 0380, step 3): it does one job at a time,
//! with `simctl` for a simulator and `emulator` for an Android emulator, and tells the UI thread what came of it. While it waits for a boot, which can take minutes, it
//! goes on with the other jobs.
//!
//! Must not depend on: the editor or what a window shows.
//!
//! - Every job has a [`Handle`], by which the UI thread stops it.
//! - A still that fails says what became of its device: the list is read once.
//! - An emulator has no still to show, only one to save: asked for one, the thread says whether it is on.

use std::collections::VecDeque;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use oso_platform::process::Carried;

use super::emulator::{Began, Emulators};
use super::live::{Blind, Came, Sight};
use super::simctl::{Failed, Handle, Kind, Simctl};
use super::stills::Stills;
use super::which::{AvdId, Device, DeviceId, Folded, Power, Udid, Way};
use crate::channel::Reply;
use crate::saver::save_new;

/// How long oso's exit waits for the thread to take its directory away.
const LEAVE: Duration = Duration::from_millis(300);

/// What the thread is asked to do.
#[derive(Debug)]
pub(super) enum Job {
    /// Read these lists.
    List(Asked),
    /// Turn it on, if it is off, and wait until it is on.
    Boot(DeviceId),
    /// Take a still to show.
    Still(DeviceId),
    /// Take a still, and write it to the new file at this path.
    Save(DeviceId, PathBuf),
    /// With the process of an emulator that oso, or one before it, started.
    ShutDown(DeviceId, Option<Carried>),
    Turn(DeviceId, Way),
    /// Close it if it is open, or open it, or set it `half` open. `sdk` is the setting that names the Android SDK.
    Fold {
        id: DeviceId,
        half: bool,
        sdk: Option<String>,
    },
    /// Put the text on its pasteboard.
    Paste(DeviceId, Pasted),
}

/// A text for a device's pasteboard, which printed for debugging says nothing.
pub(super) struct Pasted(String);

impl From<String> for Pasted {
    fn from(text: String) -> Self {
        Self(text)
    }
}

impl std::fmt::Debug for Pasted {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Pasted(..)")
    }
}

/// What became of a device whose still failed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Lost {
    Off,
    /// Its boot goes on.
    Booting,
    Gone,
    /// It is on: why there is no still.
    Failed(String),
}

/// Which devices a list is of.
#[derive(Debug)]
pub(super) enum Asked {
    /// Those that Flutter's choice needs: a kind that it does not know starts no program.
    Flutters {
        simulators: bool,
        /// The emulators, with the setting that names the SDK.
        emulators: Option<Option<String>>,
    },
    /// Both, for the pane or an agent's ask, with the setting that names the SDK.
    All(Whose, Option<String>),
}

/// Who asked for a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Whose {
    /// The pane's prompt, for both kinds.
    Pane,
    Flutter,
    Agent,
}

/// What the thread tells.
#[derive(Debug)]
pub(in crate::app) enum Told {
    /// Those that were asked for of each kind, or why they are not known.
    Listed {
        whose: Whose,
        simulators: Option<Result<Vec<Device>, String>>,
        emulators: Option<Result<Vec<Device>, String>>,
    },
    /// oso asked for its boot, which goes on: it was off. An emulator's process.
    TurnedOn(DeviceId, Option<Carried>),
    /// The wait for a boot ended: it is on, or the wait was stopped or took too long, or why it
    /// did not turn on.
    Up(DeviceId, Result<bool, String>),
    Still(DeviceId, Result<File, Lost>),
    /// Whether an emulator is on, which has no still.
    Runs(DeviceId, bool),
    /// The picture was saved here, or why not.
    Saved(PathBuf, Result<(), String>),
    Down(DeviceId, Result<(), String>),
    /// It is turned, or why not.
    Turned(DeviceId, Result<(), String>),
    /// How it is folded now, none if it does not fold, or why it was not.
    Folded(DeviceId, Result<Option<Folded>, String>),
    /// A text is on its pasteboard, or why not, in oso's words alone.
    Pasted(DeviceId, Result<(), &'static str>),
    /// What came of the device's live picture of this run, which the frames' thread tells.
    Live(DeviceId, u64, Came),
    /// What an agent's look of this number saw of the device, which that thread tells too.
    Looked(DeviceId, u64, Result<Sight, Blind>),
    /// The answer to the look of this number is made.
    Answer(u64, Reply),
}

/// The thread, as the UI thread holds it.
pub(super) struct Worker {
    jobs: Sender<(Job, Arc<Handle>)>,
    /// Those of the jobs not told of yet, which an exit ends.
    handles: Vec<Arc<Handle>>,
    gone: Receiver<()>,
}

impl Worker {
    /// Starts the thread, which keeps its stills under `state` and gives each thing to `tell`.
    ///
    /// # Errors
    ///
    /// If the thread could not start.
    pub(super) fn start(
        (simctl, emulators): (Simctl, Emulators),
        state: Option<PathBuf>,
        tell: impl Fn(Told) + Send + 'static,
    ) -> std::io::Result<Self> {
        let (jobs, queue) = mpsc::channel();
        let (going, gone) = mpsc::channel();
        std::thread::Builder::new()
            .name("oso-devices".into())
            .spawn(move || {
                let mut serving = Serving {
                    simctl,
                    emulators,
                    state,
                    stills: None,
                    tell: Box::new(tell),
                };
                serving.run(&queue);
                // Its directory goes before the exit that waits is told.
                drop(serving);
                let _ = going.send(());
            })?;
        Ok(Self {
            jobs,
            handles: Vec::new(),
            gone,
        })
    }

    /// Hands it `job`, and gives how to stop it.
    pub(super) fn send(&mut self, job: Job) -> Arc<Handle> {
        let handle = Arc::new(Handle::default());
        // Done with, once the thread holds it no more.
        self.handles.retain(|handle| Arc::strong_count(handle) > 1);
        self.handles.push(Arc::clone(&handle));
        // It fails only once the thread is gone, which it goes only with this.
        let _ = self.jobs.send((job, Arc::clone(&handle)));
        handle
    }

    /// Ends what runs, at oso's exit, and waits a moment for the thread to go.
    pub(super) fn leave(self) {
        let Self {
            jobs,
            handles,
            gone,
        } = self;
        for handle in &handles {
            handle.end();
        }
        drop(jobs);
        let _ = gone.recv_timeout(LEAVE);
    }
}

/// What the thread works with.
struct Serving {
    simctl: Simctl,
    emulators: Emulators,
    state: Option<PathBuf>,
    /// Made at the first still.
    stills: Option<Stills>,
    tell: Box<dyn Fn(Told)>,
}

/// The boots waited for, one after another.
type Waits = VecDeque<(DeviceId, Arc<Handle>)>;

impl Serving {
    fn run(&mut self, queue: &Receiver<(Job, Arc<Handle>)>) {
        let mut waits = Waits::new();
        loop {
            let Some((id, handle)) = waits.pop_front() else {
                match queue.recv() {
                    Ok((job, handle)) => self.serve(job, handle, &mut waits),
                    Err(_) => return,
                }
                continue;
            };
            let up = match &id {
                DeviceId::Simulator(udid) => {
                    let simctl = self.simctl.clone();
                    let up = simctl.wait_for_boot(udid, &handle, &mut || {
                        self.serve_queued(queue, &mut waits);
                    });
                    match up {
                        Ok(()) => Ok(true),
                        Err(Failed::Stopped | Failed::TimedOut(_)) => Ok(false),
                        Err(failed) => Err(failed.to_string()),
                    }
                }
                DeviceId::Emulator(avd) => {
                    let (calls, mut went) = (self.emulators.calls.clone(), false);
                    let up = calls.up(avd, &handle, &mut || {
                        self.serve_queued(queue, &mut waits);
                        // Told once, and the run that is stopped by it may take a while to end.
                        went |= self.emulators.went(avd);
                        !went
                    });
                    self.emulators.came_up(avd, went, up)
                }
            };
            (self.tell)(Told::Up(id, up));
        }
    }

    fn serve_queued(&mut self, queue: &Receiver<(Job, Arc<Handle>)>, waits: &mut Waits) {
        while let Ok((job, handle)) = queue.try_recv() {
            self.serve(job, handle, waits);
        }
        // One that waits behind another may be waited for no more: it hears so now, not after the other.
        waits.retain(|(id, handle)| {
            let stopped = handle.stopped();
            if stopped {
                (self.tell)(Told::Up(id.clone(), Ok(false)));
            }
            !stopped
        });
    }

    fn serve(&mut self, job: Job, handle: Arc<Handle>, waits: &mut Waits) {
        let told = match job {
            Job::List(asked) => {
                let (whose, simulators, emulators) = match asked {
                    Asked::Flutters {
                        simulators,
                        emulators,
                    } => (Whose::Flutter, simulators, emulators),
                    Asked::All(whose, sdk) => (whose, true, Some(sdk)),
                };
                Told::Listed {
                    whose,
                    simulators: simulators.then(|| {
                        let list = self.simctl.list(&handle).map_err(|e| e.to_string())?;
                        Ok(list.into_iter().map(Device::from).collect())
                    }),
                    emulators: emulators.map(|sdk| self.emulators.list(sdk.as_deref(), &handle)),
                }
            }
            Job::Boot(id) => match self.boot(&id, &handle) {
                Ok(Power::On) => Told::Up(id, Ok(true)),
                Ok(Power::Booting | Power::Off) => {
                    waits.push_back((id, handle));
                    return;
                }
                Err(why) => Told::Up(id, Err(why)),
            },
            Job::Still(id) => match &id {
                DeviceId::Simulator(udid) => {
                    let still = self.still(udid, Kind::Jpeg, &handle);
                    let still = still.map_err(|failed| self.lost(udid, &failed, &handle));
                    Told::Still(id, still)
                }
                DeviceId::Emulator(avd) => {
                    let runs = self.emulators.runs(avd, &handle);
                    Told::Runs(id, runs)
                }
            },
            Job::Save(id, path) => {
                let saved = self.save(&id, &path, &handle);
                Told::Saved(path, saved)
            }
            Job::ShutDown(id, process) => {
                let down = match &id {
                    DeviceId::Simulator(udid) => {
                        (self.simctl.shut_down(udid, &handle)).map_err(|e| e.to_string())
                    }
                    DeviceId::Emulator(avd) => self.emulators.shut_down(avd, process, &handle),
                };
                Told::Down(id, down)
            }
            Job::Turn(id, way) => {
                let turned = match &id {
                    DeviceId::Simulator(udid) => {
                        (self.simctl.turn(udid, way, &handle)).map_err(|e| e.to_string())
                    }
                    // The helper asks the device how it lies.
                    DeviceId::Emulator(avd) => self.emulators.calls.turn(avd, &handle),
                };
                Told::Turned(id, turned)
            }
            Job::Fold { id, half, sdk } => {
                let folded = match &id {
                    // No iPhone or iPad folds.
                    DeviceId::Simulator(_) => Ok(None),
                    DeviceId::Emulator(avd) => {
                        (self.emulators).fold(avd, half, sdk.as_deref(), &handle)
                    }
                };
                Told::Folded(id, folded)
            }
            Job::Paste(id, Pasted(text)) => {
                let copied = match &id {
                    DeviceId::Simulator(udid) => self.simctl.copy(udid, text, &handle),
                    DeviceId::Emulator(avd) => self.emulators.calls.copy(avd, text, &handle),
                };
                Told::Pasted(id, copied)
            }
        };
        (self.tell)(told);
    }

    /// Asks for `id` to turn on, and says so; how it is then. One that would not may be on by
    /// now, or turning on: the list says. A stop ends the wait alone, as the buffer says then.
    fn boot(&mut self, id: &DeviceId, handle: &Handle) -> Result<Power, String> {
        let udid = match id {
            DeviceId::Simulator(udid) => udid,
            DeviceId::Emulator(avd) => return self.start(id, avd, handle),
        };
        let Err(failed) = self.simctl.boot_whole(udid, handle) else {
            (self.tell)(Told::TurnedOn(id.clone(), None));
            return Ok(Power::Booting);
        };
        match self.look(udid, handle) {
            Ok(Some(power @ (Power::On | Power::Booting))) => Ok(power),
            _ => Err(failed.to_string()),
        }
    }

    /// The same of the emulator `avd`, which is waited for also if it runs: it may be starting.
    fn start(&mut self, id: &DeviceId, avd: &AvdId, handle: &Handle) -> Result<Power, String> {
        if let Began::Now(process) = self.emulators.start(avd, handle)? {
            (self.tell)(Told::TurnedOn(id.clone(), process));
        }
        Ok(Power::Booting)
    }

    /// Writes a picture of `id` to the new file at `path`.
    fn save(&mut self, id: &DeviceId, path: &Path, handle: &Handle) -> Result<(), String> {
        match id {
            DeviceId::Simulator(udid) => {
                let still = self.still(udid, Kind::Png, handle);
                save_new(still.map_err(|e| e.to_string())?, path)
            }
            DeviceId::Emulator(avd) => {
                save_new(&self.emulators.calls.still(avd, handle)?[..], path)
            }
        }
        .map_err(|e| e.to_string())
    }

    fn still(&mut self, udid: &Udid, kind: Kind, handle: &Handle) -> Result<File, Failed> {
        let refused = |e: std::io::Error| Failed::Said(format!("the still has no place: {e}"));
        let stills = match &mut self.stills {
            Some(stills) => stills,
            none => {
                let state = (self.state.as_deref())
                    .ok_or_else(|| refused(std::io::Error::other("no state directory")))?;
                let started = oso_platform::process::start_time;
                none.insert(Stills::open(state, started).map_err(refused)?)
            }
        };
        let simctl = &self.simctl;
        stills.take(
            |into| simctl.still(udid, kind, into, handle),
            |e| Failed::Said(e.to_string()),
        )
    }

    /// What became of `udid`, whose still `failed`.
    fn lost(&self, udid: &Udid, failed: &Failed, handle: &Handle) -> Lost {
        match self.look(udid, handle) {
            Ok(None) => Lost::Gone,
            Ok(Some(Power::Off)) => Lost::Off,
            Ok(Some(Power::Booting)) => Lost::Booting,
            Ok(Some(Power::On)) | Err(_) => Lost::Failed(failed.to_string()),
        }
    }

    /// How `udid` is, as the list says; `None` if it is not there.
    fn look(&self, udid: &Udid, handle: &Handle) -> Result<Option<Power>, Failed> {
        let list = self.simctl.list(handle)?;
        Ok(list.iter().find(|of| of.udid == *udid).map(|of| of.power))
    }
}

#[cfg(test)]
mod tests;
