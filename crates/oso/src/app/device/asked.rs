//! What Flutter's side asks of the devices (ADR 0357, step 6; ADR 0380, step 6): the simulators and
//! emulators there are, one of them opened and turned on, and the one that is on in the pane.
//!
//! Must not depend on: processes or the file system: the devices' thread lists and boots.

use super::shown::State;
use super::which::{Device, DeviceId, Power};
use super::worker::{Asked, Job};
use crate::app::App;
use crate::app::flutter::simulators::Simulator;
use crate::commands::device::DEVICES_LIST;

/// What a system of iPhones and iPads begins with; a watch's or a television's is not listed.
const IOS: &str = "iOS ";

fn simulator(id: &DeviceId, name: &str, system: &str, on: bool) -> Option<Simulator> {
    let android = id.is_emulator();
    (android || system.starts_with(IOS)).then(|| Simulator {
        id: id.text().to_owned(),
        name: name.to_owned(),
        system: system.to_owned(),
        on,
        android,
    })
}

impl App {
    /// Has the list of the `simulators` and of the `emulators` read, which [`App::simulators_told`] is told;
    /// whether it is.
    pub(in crate::app) fn list_simulators(&mut self, simulators: bool, emulators: bool) -> bool {
        let sdk = || self.configuration.device().android_sdk.clone();
        let asked = Asked::Flutters {
            simulators,
            emulators: emulators.then(sdk),
        };
        self.send_device(Job::List(asked)).is_some()
    }

    /// The lists came, that of the simulators and that of the emulators, or not: tells Flutter's side.
    pub(super) fn tell_simulators(&mut self, [simulators, emulators]: [bool; 2]) {
        let came = |device: &&Device| {
            if device.id.is_emulator() {
                emulators
            } else {
                simulators
            }
        };
        let list = (self.devices.known.iter().filter(came)).filter_map(|device| {
            let on = device.power == Power::On;
            simulator(&device.id, &device.name, &device.system, on)
        });
        self.simulators_told(list.collect());
    }

    /// Opens `simulator` beside the selected window and turns it on, as `device-open`
    /// does. Whether it is on already; if not, [`App::simulator_woke`] is told.
    ///
    /// # Errors
    ///
    /// Why nothing was turned on.
    pub(in crate::app) fn turn_simulator_on(
        &mut self,
        simulator: &Simulator,
    ) -> Result<bool, String> {
        let its =
            |id: &DeviceId| id.is_emulator() == simulator.android && id.text() == simulator.id;
        let device = self.devices.known.iter().find(|device| its(&device.id));
        let Some(device) = device.cloned() else {
            return Err("That device is gone: choose again".into());
        };
        self.open_device(&device)?;
        match self.devices.of_id(&device.id) {
            Some(shown) if shown.boot.is_some() => Ok(false),
            Some(shown) if matches!(shown.state, State::On(_)) => Ok(true),
            _ => Err(format!("{} was not turned on", device.name)),
        }
    }

    /// The simulator that is on and has a buffer, if exactly one is.
    pub(in crate::app) fn simulator_in_pane(&self) -> Option<Simulator> {
        self.only_shown(|simulator| !simulator.android)
    }

    /// The simulator or emulator that is on and has a buffer, if exactly one is.
    pub(in crate::app) fn device_in_pane(&self) -> Option<Simulator> {
        self.only_shown(|_| true)
    }

    fn only_shown(&self, wanted: impl Fn(&Simulator) -> bool) -> Option<Simulator> {
        let mut on = (self.devices.shown.iter())
            .filter(|shown| matches!(shown.state, State::On(_)))
            .filter_map(|shown| simulator(&shown.id, &shown.name, &shown.system, true))
            .filter(wanted);
        on.next().filter(|_| on.next().is_none())
    }

    /// Puts the simulator `id` first in the prompt of `device-open`.
    pub(in crate::app) fn put_simulator_first(&mut self, id: &str) {
        self.devices.first = Some(id.to_owned());
        self.order_devices();
        // A prompt that still waits for its rows gets them in this order.
        if let Some(prompt) = self.devices.prompt
            && !self.devices.known.is_empty()
        {
            let rows = self.simulator_candidates();
            self.editor.set_listed(DEVICES_LIST, rows.clone());
            self.editor.give_rows(prompt, rows, false);
        }
    }

    /// Brings the simulator that is to be first to the head of the list.
    pub(super) fn order_devices(&mut self) {
        let first = self.devices.first.as_deref();
        (self.devices.known).sort_by_key(|device| Some(device.id.text()) != first);
    }
}
