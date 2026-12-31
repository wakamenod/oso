//! The devices' thread, `oso-devices` (ADR 0357, step 1): it does one job at a time with `simctl`
//! and tells the UI thread what came of it. While it waits for a boot, which can take minutes, it
//! goes on with the other jobs.
//!
//! Must not depend on: the editor or what a window shows.
//!
//! - Every job has a [`Handle`], by which the UI thread stops it.
//! - A still that fails says what became of its device: the list is read once.

use std::collections::VecDeque;
use std::fs::File;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use super::live::{Blind, Came, Sight};
use super::simctl::{Failed, Handle, Kind, Simctl};
use super::stills::Stills;
use super::which::{Device, DeviceId, Power, Udid, Way};
use crate::channel::Reply;
use crate::saver::save_new;

/// How long oso's exit waits for the thread to take its directory away.
const LEAVE: Duration = Duration::from_millis(300);

/// What the thread is asked to do.
#[derive(Debug)]
pub(super) enum Job {
    /// Read the list of the simulators.
    List,
    /// Turn it on, if it is off, and wait until it is on.
    Boot(DeviceId),
    /// Take a still to show.
    Still(DeviceId),
    /// Take a still, and write it to the new file at this path.
    Save(DeviceId, PathBuf),
    ShutDown(DeviceId),
    Turn(DeviceId, Way),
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

/// What the thread tells.
#[derive(Debug)]
pub(in crate::app) enum Told {
    Listed(Result<Vec<Device>, String>),
    /// oso asked for its boot, which goes on: it was off.
    TurnedOn(DeviceId),
    /// The wait for a boot ended: it is on, or the wait was stopped or took too long, or why it
    /// did not turn on.
    Up(DeviceId, Result<bool, String>),
    Still(DeviceId, Result<File, Lost>),
    /// The picture was saved here, or why not.
    Saved(PathBuf, Result<(), String>),
    Down(DeviceId, Result<(), String>),
    /// It is turned, or why not.
    Turned(DeviceId, Result<(), String>),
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
        simctl: Simctl,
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

/// The simulator `id` is: `simctl` does every job.
fn simulator(id: &DeviceId) -> &Udid {
    match id {
        DeviceId::Simulator(udid) => udid,
    }
}

/// What the thread works with.
struct Serving {
    simctl: Simctl,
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
            let simctl = self.simctl.clone();
            let up = simctl.wait_for_boot(simulator(&id), &handle, &mut || {
                while let Ok((job, handle)) = queue.try_recv() {
                    self.serve(job, handle, &mut waits);
                }
            });
            let up = match up {
                Ok(()) => Ok(true),
                Err(Failed::Stopped | Failed::TimedOut(_)) => Ok(false),
                Err(failed) => Err(failed.to_string()),
            };
            (self.tell)(Told::Up(id, up));
        }
    }

    fn serve(&mut self, job: Job, handle: Arc<Handle>, waits: &mut Waits) {
        let told = match job {
            Job::List => {
                let list = self.simctl.list(&handle).map_err(|e| e.to_string());
                Told::Listed(list.map(|list| list.into_iter().map(Device::from).collect()))
            }
            Job::Boot(id) => match self.boot(&id, &handle) {
                Ok(Power::On) => Told::Up(id, Ok(true)),
                Ok(Power::Booting | Power::Off) => {
                    waits.push_back((id, handle));
                    return;
                }
                Err(why) => Told::Up(id, Err(why)),
            },
            Job::Still(id) => {
                let still = self.still(simulator(&id), Kind::Jpeg, &handle);
                let still = still.map_err(|failed| self.lost(simulator(&id), &failed, &handle));
                Told::Still(id, still)
            }
            Job::Save(id, path) => {
                let saved = (self.still(simulator(&id), Kind::Png, &handle))
                    .map_err(|e| e.to_string())
                    .and_then(|still| save_new(still, &path).map_err(|e| e.to_string()));
                Told::Saved(path, saved)
            }
            Job::ShutDown(id) => {
                let down = self.simctl.shut_down(simulator(&id), &handle);
                Told::Down(id, down.map_err(|e| e.to_string()))
            }
            Job::Turn(id, way) => {
                let turned = self.simctl.turn(simulator(&id), way, &handle);
                Told::Turned(id, turned.map_err(|e| e.to_string()))
            }
            Job::Paste(id, Pasted(text)) => {
                let copied = self.simctl.copy(simulator(&id), text, &handle);
                Told::Pasted(id, copied)
            }
        };
        (self.tell)(told);
    }

    /// Asks for `id` to turn on, and says so; how it is then. One that would not may be on by
    /// now, or turning on: the list says. A stop ends the wait alone, as the buffer says then.
    fn boot(&self, id: &DeviceId, handle: &Handle) -> Result<Power, String> {
        let Err(failed) = self.simctl.boot_whole(simulator(id), handle) else {
            (self.tell)(Told::TurnedOn(id.clone()));
            return Ok(Power::Booting);
        };
        match self.look(simulator(id), handle) {
            Ok(Some(power @ (Power::On | Power::Booting))) => Ok(power),
            _ => Err(failed.to_string()),
        }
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
