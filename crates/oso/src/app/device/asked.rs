//! What Flutter's side asks of the devices (ADR 0357, step 6): the simulators there are, one of
//! them opened and turned on, and the one that is on in the pane.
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

fn simulator(device: &Device) -> Option<Simulator> {
    let DeviceId::Simulator(udid) = &device.id else {
        return None;
    };
    device.system.starts_with(IOS).then(|| Simulator {
        id: udid.as_str().to_owned(),
        name: device.name.clone(),
        system: device.system.clone(),
        on: device.power == Power::On,
    })
}

impl App {
    /// Has the list read, which [`App::simulators_told`] is told; whether it is.
    pub(in crate::app) fn list_simulators(&mut self) -> bool {
        self.send_device(Job::List(Asked::Simulators)).is_some()
    }

    /// The list came: tells Flutter's side.
    pub(super) fn tell_simulators(&mut self, came: bool) {
        let list = came.then(|| self.devices.known.iter().filter_map(simulator).collect());
        self.simulators_told(list);
    }

    /// Opens the simulator `id` beside the selected window and turns it on, as `device-open`
    /// does. Whether it is on already; if not, [`App::simulator_woke`] is told.
    ///
    /// # Errors
    ///
    /// Why nothing was turned on.
    pub(in crate::app) fn turn_simulator_on(&mut self, id: &str) -> Result<bool, String> {
        let device = (self.devices.known.iter())
            .find(|device| !device.id.is_emulator() && device.id.text() == id);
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
        let mut on = (self.devices.shown.iter())
            .filter(|shown| matches!(shown.state, State::On(_)) && shown.system.starts_with(IOS));
        let one = on.next().filter(|_| on.next().is_none())?;
        let DeviceId::Simulator(udid) = &one.id else {
            return None;
        };
        Some(Simulator {
            id: udid.as_str().to_owned(),
            name: one.name.clone(),
            system: one.system.clone(),
            on: true,
        })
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
