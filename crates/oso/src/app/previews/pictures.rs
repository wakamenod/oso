//! This oso's folder for one kind of drawing's pictures (ADR 0360): made at the first, with a folder
//! for each drawing in it.
//!
//! Must not depend on: who draws, or the UI thread: it reads and writes the disk, so it belongs on a
//! thread, but for [`Pictures::remove`] at oso's exit.

use std::fs::{self, DirBuilder};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use oso_platform::process;

use super::picture::Folder;
use crate::app::process_dir::ProcessDir;

pub(super) struct Pictures {
    /// Where every oso's folder is, in the state directory.
    all: &'static str,
    own: Mutex<Option<Arc<ProcessDir>>>,
    last: AtomicU64,
}

impl Pictures {
    pub(super) const fn new(all: &'static str) -> Self {
        Self {
            all,
            own: Mutex::new(None),
            last: AtomicU64::new(0),
        }
    }

    /// This oso's folder, in the state directory `state`.
    ///
    /// # Errors
    ///
    /// Why there is none, for a person.
    pub(super) fn directory(&self, state: Option<&Path>) -> Result<Arc<ProcessDir>, String> {
        let mut own = locked(&self.own);
        if let Some(own) = &*own {
            return Ok(Arc::clone(own));
        }
        let state = state.ok_or("oso has no state directory")?;
        let made = ProcessDir::open(state.join(self.all), process::start_time).map_err(failed)?;
        Ok(Arc::clone(own.insert(Arc::new(made))))
    }

    /// Its path, once there was a drawing.
    pub(super) fn path(&self) -> Option<PathBuf> {
        (locked(&self.own).as_ref()).map(|own| own.path().to_owned())
    }

    /// A new folder in it, for one drawing.
    ///
    /// # Errors
    ///
    /// Why there is none, for a person.
    pub(super) fn next(&self, state: Option<&Path>) -> Result<Arc<Folder>, String> {
        let own = self.directory(state)?;
        let number = self.last.fetch_add(1, Ordering::SeqCst) + 1;
        let next = own.path().join(number.to_string());
        (DirBuilder::new().recursive(true).mode(0o700))
            .create(&next)
            .map_err(failed)?;
        Ok(Arc::new(Folder::new(next)))
    }

    /// Removes all of it at oso's exit, whoever still holds it.
    pub(super) fn remove(&self) {
        if let Some(own) = locked(&self.own).take() {
            let _ = fs::remove_dir_all(own.path());
        }
    }
}

fn failed(e: impl std::fmt::Display) -> String {
    format!("oso's folder for pictures could not be made: {e}")
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
