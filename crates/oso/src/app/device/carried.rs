//! The devices' buffers over a restart (ADR 0357, step 1): which device each shows, and whether
//! oso turned it on. Nothing is asked, turned on or shut down for it.
//!
//! Must not depend on: `simctl`: the next still says how a device does.

use std::time::Instant;

use oso_core::buffer::BufferId;
use serde_json::Value;

use super::simctl::Udid;
use crate::app::App;
use crate::carry::{DeviceEntry, add_devices};

impl App {
    /// Adds the devices' buffers to the exported `state`.
    pub(in crate::app) fn carry_devices(&self, state: &mut Value) {
        let devices: Vec<(u64, DeviceEntry)> = (self.devices.shown.iter())
            .filter_map(|shown| {
                let entry = DeviceEntry {
                    title: self.editor.buffer(shown.buffer)?.name().to_owned(),
                    udid: shown.udid.as_str().to_owned(),
                    name: shown.name.clone(),
                    system: shown.system.clone(),
                    turned_on: shown.turned_on,
                };
                Some((shown.buffer.get(), entry))
            })
            .collect();
        add_devices(state, &devices);
    }

    /// The buffer of a device the instance before showed, made again; none for an entry whose
    /// device's UDID is not one.
    pub(in crate::app) fn device_handed_over(
        &mut self,
        entry: DeviceEntry,
        added: &mut Vec<BufferId>,
    ) -> Option<BufferId> {
        let udid = Udid::parse(&entry.udid)?;
        let buffer = self.add_shown(&entry.title, (udid, entry.name, entry.system));
        added.push(buffer);
        if let Some(shown) = self.devices.of_buffer(buffer) {
            shown.turned_on = entry.turned_on;
            shown.wanted(Instant::now());
        }
        Some(buffer)
    }
}
