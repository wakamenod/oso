//! oso's own simulator between drawings (ADR 0360, step 7b): it is turned on for the first, stays on for
//! the next, and draws from a copy of the app.
//!
//! Must not depend on: the editor. All but [`Phones::leave`] waits for `simctl`, so it belongs on a thread.
//!
//! - It begins to turn on before the build, as both take long, and is waited for after it.
//! - **oso holds its lock from before it is turned on until after it is off** ([`Own`]). At oso's exit the
//!   shutdown only begins, as nothing is waited for there.
//! - `simctl` does not say how a program ended, nor all that it wrote. So the drawing program writes its
//!   errors to a file, and what counts is whether the picture is there.
//! - The program is no child of oso's: one that hangs or is stopped is ended by its ID, in oso's own device.

use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use oso_platform::file_meta::open_regular_here;

use super::build::Failed;
use super::drawing::{NOT_THERE, Run};
use super::simulator::own::{self, Needs, Not, Own};
use crate::app::device::simctl::own_set::{Model, OwnSet};
use crate::app::device::simctl::{self, Handle, Simctl, Udid};

/// What stands before the file that the drawing program writes its errors to.
const SAID: &str = "-OsoSaid";
/// The most bytes read of them, the last.
const MAX_SAID: u64 = 64 * 1024;
/// What it says if the app has no such function, as in `draw-iphone.swift`.
const NO_SUCH: &str = "oso: the app has no such preview";

/// The simulator, which is on or turns on.
pub(super) struct Phone {
    own: Own,
    udid: Udid,
    /// The model that the person picked, for which it is used.
    picked: Option<Model>,
    is_on: Cell<bool>,
    /// Whether its texts have the largest size, once this oso has set it: it is kept over a shutdown.
    large: Cell<Option<bool>>,
    /// A call of it failed, or its start was stopped: the next drawing turns it off and on.
    failed: Cell<bool>,
}

/// It, for whoever draws next.
#[derive(Default)]
pub(super) struct Phones {
    one: Mutex<Option<Phone>>,
    /// What is shut down at oso's exit, which cannot wait for a drawing.
    on: Mutex<Option<(OwnSet, Udid)>>,
    /// A test's.
    #[cfg(test)]
    pub(super) fake: Option<Simctl>,
}

/// It, for one drawing.
pub(super) struct Turn<'a>(MutexGuard<'a, Option<Phone>>);

impl Turn<'_> {
    pub(super) fn phone(&self) -> Option<&Phone> {
        self.0.as_ref()
    }
}

impl From<Not> for Failed {
    fn from(not: Not) -> Self {
        match not {
            Not::Failed(simctl::Failed::Stopped) => Self::Stopped,
            not => Self::Because(format!("oso's simulator cannot be used: {not}.")),
        }
    }
}

impl Phones {
    /// The simulator in the state directory `state`, which begins to turn on if it is off. A new one is
    /// made only as the model the person `agreed` to. One that is on as another model than the one `picked` is
    /// turned off first.
    pub(super) fn take(
        &self,
        state: &Path,
        (picked, agreed): (Option<&Model>, Option<&Model>),
        handle: &Handle,
    ) -> Result<Turn<'_>, Failed> {
        let mut one = locked(&self.one);
        let ends = match one.as_mut() {
            Some(phone) => phone.failed.get() || !phone.is_for((picked, agreed), handle)?,
            None => false,
        };
        if ends {
            self.turn_off(&mut one)?;
        }
        if one.is_none() {
            let own = Own::take(state, self.simctl()?)?;
            let udid = match own.needs(picked, handle)? {
                Needs::Made(udid) => udid,
                Needs::New(model) => {
                    let model = agreed_to(model, agreed)?;
                    own.make((&model, picked.is_some()), handle)?
                }
            };
            *locked(&self.on) = Some((own.set().clone(), udid.clone()));
            let started = own.set().start(&udid, handle);
            let phone = one.insert(Phone {
                own,
                udid,
                picked: picked.cloned(),
                is_on: Cell::new(false),
                large: Cell::new(None),
                // One that was stopped may never have begun, and would be waited for in vain.
                failed: Cell::new(started.is_err()),
            });
            phone.noted(started)?;
        }
        Ok(Turn(one))
    }

    /// The iPhones and iPads there are, and whether oso has a simulator of each.
    pub(super) fn models(&self, state: &Path) -> Result<Vec<(Model, bool)>, Not> {
        own::models(state, self.simctl()?)
    }

    /// Shuts it down, if this oso has turned it on, once no drawing uses it.
    pub(super) fn shut_down(&self) -> Result<(), Failed> {
        self.turn_off(&mut locked(&self.one))
    }

    fn turn_off(&self, one: &mut Option<Phone>) -> Result<(), Failed> {
        let Some(phone) = one.take() else {
            return Ok(());
        };
        let off = phone.own.shut_down(&Handle::default());
        *locked(&self.on) = None;
        Ok(off?)
    }

    /// Deletes it, on or off, and says whether there was one.
    pub(super) fn delete(&self, state: &Path) -> Result<bool, Not> {
        let mut one = locked(&self.one);
        *locked(&self.on) = None;
        let own = match one.take() {
            Some(phone) => Some(phone.own),
            None => Own::existing(state, self.simctl()?)?,
        };
        own.map_or(Ok(false), |own| own.delete(&Handle::default()))
    }

    /// At oso's exit: begins to shut it down, and waits for nothing.
    pub(super) fn leave(&self) {
        if let Some((set, udid)) = locked(&self.on).take()
            && let Err(e) = set.shut_down_alone(&udid)
        {
            log::warn!("the simulator for previews may stay on: {e}");
        }
    }

    #[cfg(not(test))]
    #[expect(clippy::unused_self, reason = "a test's has its own")]
    fn simctl(&self) -> Result<Simctl, Not> {
        Ok(Simctl::find()?)
    }

    #[cfg(test)]
    fn simctl(&self) -> Result<Simctl, Not> {
        Ok(self.fake.clone().expect("a test never calls the real one"))
    }
}

/// `model`, if the person `agreed` to it.
fn agreed_to(model: Model, agreed: Option<&Model>) -> Result<Model, Failed> {
    match agreed == Some(&model) {
        true => Ok(model),
        false => Err(Failed::Asks(model)),
    }
}

impl Phone {
    pub(super) fn is_ipad(&self) -> bool {
        self.picked.as_ref().is_some_and(Model::is_ipad)
    }

    /// Whether it is the one for the model `picked`. If that one has to be made and the person has not
    /// `agreed`, this one stays on meanwhile.
    fn is_for(
        &mut self,
        (picked, agreed): (Option<&Model>, Option<&Model>),
        handle: &Handle,
    ) -> Result<bool, Failed> {
        if self.picked.as_ref() == picked {
            return Ok(true);
        }
        let is_it = match self.own.needs(picked, handle)? {
            Needs::Made(udid) => udid == self.udid,
            Needs::New(model) => agreed_to(model, agreed).map(|_| false)?,
        };
        if is_it {
            self.picked = picked.cloned();
        }
        Ok(is_it)
    }

    /// Waits until it is on, and says with `waits` when that begins and ends. Its texts then have the
    /// largest size if `large`, else the usual one.
    pub(super) fn wait(
        &self,
        large: bool,
        handle: &Handle,
        waits: &dyn Fn(bool),
    ) -> Result<(), Failed> {
        if !self.is_on.get() {
            waits(true);
            self.noted(self.own.set().wait(&self.udid, handle))?;
            self.is_on.set(true);
            waits(false);
        }
        if self.large.get() != Some(large) {
            // One that was stopped may have set it or not.
            self.large.set(None);
            self.noted(self.own.set().set_text_size(&self.udid, large, handle))?;
            self.large.set(Some(large));
        }
        Ok(())
    }

    /// Draws from `app`, whose ID is `id`, with the drawing program's `args`: how that ended, as far as is
    /// known, and what it said, which goes through a file in `folder`.
    pub(super) fn draw(
        &self,
        (app, id): (&Path, &str),
        mut args: Vec<OsString>,
        (folder, limit): (&Path, Duration),
        by: Run<'_>,
    ) -> Result<(Option<i32>, String), Failed> {
        let handle = &by.handle.simctl;
        let set = self.own.set();
        self.noted(set.install(&self.udid, app, handle))?;
        let to = folder.join("said");
        match fs::remove_file(&to) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Err(Failed::Because(format!("{} stays: {e}", to.display())));
            }
            _ => args.extend([SAID.into(), to.clone().into()]),
        }
        if by.handle.stopped() {
            return Err(Failed::Stopped);
        }
        // The last thing before the project's code runs.
        by.trust.check().map_err(Failed::Because)?;
        let ran = set.launch((&self.udid, id), args, limit, handle);
        if let Err(simctl::Failed::Stopped | simctl::Failed::TimedOut(_)) = ran {
            // The call ended, and the program goes on.
            if let Err(e) = set.terminate((&self.udid, id), &Handle::default()) {
                log::warn!("a preview that was ended may go on in the simulator: {e}");
                self.failed.set(true);
            }
        }
        match ran {
            Err(simctl::Failed::TimedOut(_)) => {
                let took = limit.as_secs();
                let why = format!("The preview took over {took} seconds and was ended.");
                return Err(Failed::Because(why));
            }
            ran => self.noted(ran)?,
        }
        let said = said(to);
        let is_there = !said.lines().any(|line| line == NO_SUCH);
        Ok(((!is_there).then_some(NOT_THERE), said))
    }

    /// `done`, and notes a failure: the device may be off, or gone.
    fn noted(&self, done: Result<(), simctl::Failed>) -> Result<(), Failed> {
        done.map_err(|failed| {
            let stopped = matches!(failed, simctl::Failed::Stopped);
            self.failed.set(self.failed.get() || !stopped);
            Not::Failed(failed).into()
        })
    }
}

/// The last that the drawing program wrote to the file `to`. The project's code runs there too, and may have
/// put anything in its place.
fn said(to: PathBuf) -> String {
    let read = || {
        let (mut file, found) = open_regular_here(&to).ok()??;
        let past = found.len().saturating_sub(MAX_SAID);
        std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(past)).ok()?;
        let mut bytes = Vec::new();
        file.take(MAX_SAID).read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    };
    read().unwrap_or_default()
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests;
