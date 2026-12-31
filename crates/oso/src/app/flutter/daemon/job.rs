//! What the daemon's thread is asked, and what it tells the UI thread (ADR 0343, Devices and
//! emulators).
//!
//! Must not depend on: how the daemon is run or spoken to.

use std::path::PathBuf;

use super::super::find;
use super::super::kept::Package;
use super::super::near::Near;
use super::super::simulators::Simulator;
use super::super::wire::{Device, Emulator};
use crate::git::TrustedRoot;

/// The project a question is asked from.
#[derive(Debug)]
pub(in crate::app::flutter) struct Project {
    pub(in crate::app::flutter) trust: TrustedRoot,
    pub(in crate::app::flutter) near: Near,
    /// `[flutter] sdk`, as written.
    pub(in crate::app::flutter) sdk: Option<String>,
    /// `[flutter] env`: more variables it gets, by name.
    pub(in crate::app::flutter) env: Vec<String>,
}

impl Project {
    /// The SDK's `flutter` for this project, whose trust is checked first; else why there is none.
    pub(in crate::app::flutter) fn flutter(&self) -> Result<find::Program, String> {
        self.trust.check()?;
        if cfg!(not(unix)) {
            return Err("flutter is not started on this system yet".into());
        }
        let mut passed = Vec::new();
        let sdk = self.sdk.as_deref();
        (self.near)
            .sdk(sdk, self.trust.path(), &mut passed, find::flutter)
            .map_err(|why| {
                let all: Vec<String> = std::iter::once(why).chain(passed).collect();
                all.join("; ")
            })
    }
}

/// What the thread is asked. Each has a number, which what it comes to is told by.
#[derive(Debug)]
pub(in crate::app::flutter) enum Job {
    /// Tell which package the buffer is in.
    Place {
        number: u64,
        root: PathBuf,
        near: Near,
    },
    /// Tell that too, then the devices and the emulators, as they come.
    Ask { number: u64, project: Box<Project> },
    /// Start the emulator of this id and tell its device.
    Launch {
        number: u64,
        trust: TrustedRoot,
        emulator: String,
    },
    /// Tell of the device that `simulator` is, which is on, once it is listed.
    Await {
        number: u64,
        trust: TrustedRoot,
        simulator: Simulator,
    },
    /// End the daemon: a project it served is no longer trusted.
    Stop,
}

/// A buffer's package: what is kept for it goes by `package`, and `name` is for the person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Place {
    pub(in crate::app) package: Package,
    pub(in crate::app) name: String,
}

/// What the thread tells.
#[derive(Debug)]
pub(crate) enum Told {
    /// The package of the buffer that the job of this number names, or why there is none.
    Placed {
        number: u64,
        place: Result<Place, String>,
    },
    /// What there is now, each once the daemon told of it; `whole` once it did of both.
    Listed {
        devices: Option<Vec<Device>>,
        emulators: Option<Vec<Emulator>>,
        whole: bool,
    },
    /// The emulator the job of this number started is up as this device, or the device it waited
    /// for is listed.
    Up { number: u64, device: Device },
    /// The job of this number came to nothing, and why.
    Failed { number: u64, why: String },
    /// Something to say of the SDK found.
    Said(String),
}
