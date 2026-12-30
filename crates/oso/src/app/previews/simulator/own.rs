//! oso's own simulator for previews (ADR 0360, step 7): `previews/simulator` in the state directory,
//! with a lock and a device set of its own.
//!
//! Must not depend on: the editor or the UI thread: it reads and writes the disk and waits for
//! `simctl`, so it belongs on a thread.
//!
//! - **One of each model for all osos of a person,** and one oso at a time: who has an [`Own`] holds the lock.
//!   A crash lets go of it.
//! - The set is oso's alone, so all that is in it is oso's, whatever its name. The person's devices are
//!   in another, which nothing here can name.

use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use oso_platform::privacy::PrivateDir;

use crate::app::device::simctl::own_set::{Made, Model, OwnSet, models_without_a_set};
use crate::app::device::simctl::{Failed, Handle, Power, Simctl, Udid};
use crate::sessions::record::lock_file;

const FOLDER: &str = "previews/simulator";
const LOCK: &str = "lock";
const SET: &str = "devices";
/// What the one is called in the set that is used while the person picks none. Another has its model behind it.
const NAME: &str = "oso previews";
/// How long another oso is waited for. A lock this oso has just let go of may look taken for some
/// milliseconds too: a child that is starting holds a copy of the file until it runs its program.
const WAIT: Duration = Duration::from_secs(2);

/// What the person is asked before it is made.
pub(super) fn question(model: &Model) -> String {
    format!(
        "Make a simulator for previews, {} with {}? It takes about 2 GB of disk. Yours in Xcode stay \
         as they are",
        model.name, model.system
    )
}

/// Why there is none, or why it did not do what it was asked.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app::previews) enum Not {
    InUse,
    /// No iOS that has a plain iPhone is installed.
    NoSystem,
    Folder(String),
    Failed(Failed),
}

impl std::fmt::Display for Not {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InUse => f.write_str("another oso is using the simulator for previews"),
            Self::NoSystem => f.write_str(
                "no iOS is installed for simulators. Xcode's settings install one, under Components",
            ),
            Self::Folder(why) => write!(f, "oso's folder for the simulator could not be used: {why}"),
            Self::Failed(failed) => failed.fmt(f),
        }
    }
}

impl From<Failed> for Not {
    fn from(failed: Failed) -> Self {
        Self::Failed(failed)
    }
}

/// The simulator that a drawing needs.
#[derive(Debug, PartialEq, Eq)]
pub(in crate::app::previews) enum Needs {
    Made(Udid),
    /// It would have to be made, as this.
    New(Model),
}

/// The place of the simulators, for this oso alone until it is dropped.
pub(in crate::app::previews) struct Own {
    set: OwnSet,
    _lock: File,
}

impl Own {
    /// The one in the state directory `state`, whose folder is made if need be.
    pub(in crate::app::previews) fn take(state: &Path, simctl: Simctl) -> Result<Self, Not> {
        let folder = PrivateDir::open(state.join(FOLDER)).map_err(|e| no_folder(&e))?;
        Self::lock(&folder, simctl, WAIT)
    }

    /// The same if oso ever made the folder.
    pub(in crate::app::previews) fn existing(
        state: &Path,
        simctl: Simctl,
    ) -> Result<Option<Self>, Not> {
        let folder = PrivateDir::existing(state.join(FOLDER)).map_err(|e| no_folder(&e))?;
        (folder.map(|folder| Self::lock(&folder, simctl, WAIT))).transpose()
    }

    fn lock(folder: &PrivateDir, simctl: Simctl, wait: Duration) -> Result<Self, Not> {
        let lock = lock_file(folder, LOCK, wait).map_err(|e| no_folder(&e))?;
        let lock = lock.ok_or_else(|| Not::Folder("it cannot be locked".into()))?;
        Ok(Self {
            set: set_in(folder, simctl)?,
            _lock: lock,
        })
    }

    /// The one of the model that the person `picked`; with none, the one used so far, else the plain iPhone
    /// of the newest iOS.
    pub(in crate::app::previews) fn needs(
        &self,
        picked: Option<&Model>,
        handle: &Handle,
    ) -> Result<Needs, Not> {
        let mut all = self.set.devices(handle)?;
        all.retain(|made| made.usable);
        let first = |is: &dyn Fn(&Made) -> bool| {
            let made = all.iter().find(|made| is(made));
            made.map(|made| Needs::Made(made.device.udid.clone()))
        };
        if picked.is_none()
            && let Some(made) = first(&|made| made.device.name == NAME)
        {
            return Ok(made);
        }
        let model = match picked {
            Some(model) => model.clone(),
            None => self.set.newest(handle)?.ok_or(Not::NoSystem)?,
        };
        Ok(first(&|made| made.is_a(&model)).unwrap_or(Needs::New(model)))
    }

    /// Makes one as `model`, off, which the person `picked` or not. Those whose system is gone are deleted.
    pub(in crate::app::previews) fn make(
        &self,
        (model, picked): (&Model, bool),
        handle: &Handle,
    ) -> Result<Udid, Not> {
        for made in self.set.devices(handle)? {
            if !made.usable {
                self.set.delete(&made.device.udid, handle)?;
            }
        }
        let name = match picked {
            true => format!("{NAME}: {}", model.name),
            false => NAME.to_owned(),
        };
        Ok(self.set.create(&name, model, handle)?)
    }

    /// The calls for what is drawn in it.
    pub(in crate::app::previews) const fn set(&self) -> &OwnSet {
        &self.set
    }

    /// Shuts down what is on in the set.
    pub(in crate::app::previews) fn shut_down(&self, handle: &Handle) -> Result<(), Not> {
        for Made { device, .. } in self.set.devices(handle)? {
            if device.power != Power::Off {
                self.set.shut_down(&device.udid, handle)?;
            }
        }
        Ok(())
    }

    /// Deletes all that is in the set, and says whether there was any.
    pub(in crate::app::previews) fn delete(&self, handle: &Handle) -> Result<bool, Not> {
        self.shut_down(handle)?;
        let all = self.set.devices(handle)?;
        for Made { device, .. } in &all {
            self.set.delete(&device.udid, handle)?;
        }
        Ok(!all.is_empty())
    }
}

/// The set in oso's `folder`, which is made if need be.
fn set_in(folder: &PrivateDir, simctl: Simctl) -> Result<OwnSet, Not> {
    let set = PrivateDir::open(folder.path().join(SET)).map_err(|e| no_folder(&e))?;
    Ok(OwnSet::at(simctl, set.path().to_owned()))
}

/// The iPhones and iPads there are, and whether one of each is made. It only reads, so it waits for no lock and for no
/// drawing. If oso never made the set, it makes none.
pub(in crate::app::previews) fn models(
    state: &Path,
    simctl: Simctl,
) -> Result<Vec<(Model, bool)>, Not> {
    let handle = Handle::default();
    let existing = |path: PathBuf| PrivateDir::existing(path).map_err(|e| no_folder(&e));
    let folder = existing(state.join(FOLDER))?;
    let set = folder.map(|folder| existing(folder.path().join(SET)));
    let (models, made) = match set.transpose()?.flatten() {
        Some(set) => {
            let set = OwnSet::at(simctl, set.path().to_owned());
            (set.models(&handle)?, set.devices(&handle)?)
        }
        None => (models_without_a_set(&simctl, &handle)?, Vec::new()),
    };
    if models.is_empty() {
        return Err(Not::NoSystem);
    }
    let is_made = |model: &Model| made.iter().any(|made| made.usable && made.is_a(model));
    Ok((models.into_iter().map(|model| (is_made(&model), model)))
        .map(|(made, model)| (model, made))
        .collect())
}

fn no_folder(e: &io::Error) -> Not {
    match e.kind() {
        io::ErrorKind::WouldBlock => Not::InUse,
        _ => Not::Folder(e.to_string()),
    }
}

#[cfg(test)]
pub(in crate::app::previews) mod tests;
