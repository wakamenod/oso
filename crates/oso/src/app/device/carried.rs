//! The devices' buffers over a restart (ADR 0357, step 1): which device each shows, and whether
//! oso turned it on. Nothing is asked, turned on or shut down for it.
//!
//! Must not depend on: `simctl`: the next still says how a device does.

use std::time::Instant;

use oso_core::buffer::BufferId;
use serde_json::Value;

use super::shown::Shown;
use super::which::{DeviceId, Udid};
use crate::app::App;
use crate::carry::{DeviceEntry, add_devices};

/// What is carried of `shown`, whose buffer is called `title`.
fn entry(shown: &Shown, title: String) -> DeviceEntry {
    let DeviceId::Simulator(udid) = &shown.id;
    DeviceEntry {
        title,
        udid: udid.as_str().to_owned(),
        name: shown.name.clone(),
        system: shown.system.clone(),
        turned_on: shown.turned_on,
    }
}

impl App {
    /// Adds the devices' buffers to the exported `state`.
    pub(in crate::app) fn carry_devices(&self, state: &mut Value) {
        let devices: Vec<(u64, DeviceEntry)> = (self.devices.shown.iter())
            .filter_map(|shown| {
                let title = self.editor.buffer(shown.buffer)?.name().to_owned();
                Some((shown.buffer.get(), entry(shown, title)))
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
        let id = DeviceId::Simulator(Udid::parse(&entry.udid)?);
        let buffer = self.add_shown(&entry.title, (id, entry.name, entry.system));
        added.push(buffer);
        if let Some(shown) = self.devices.of_buffer(buffer) {
            shown.turned_on = entry.turned_on;
            shown.wanted(Instant::now());
        }
        Some(buffer)
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;
    use serde_json::json;

    use super::*;

    #[test]
    fn a_simulator_is_carried_by_its_udid_as_older_versions_read_it() {
        let udid = "0A1B2C3D-0000-4000-8000-00000000000A";
        let id = DeviceId::Simulator(Udid::parse(udid).unwrap());
        let buffer = Editor::default().window().buffer();
        let mut shown = Shown::new((id, "iPhone 17".into(), "iOS 26.5".into()), buffer);
        shown.turned_on = true;
        let title = "*device: iPhone 17*";
        let mut state = json!({ "buffers": [] });
        add_devices(&mut state, &[(7, entry(&shown, title.into()))]);
        assert_eq!(
            state["buffers"][0]["device"],
            json!({
                "title": title,
                "udid": udid,
                "name": "iPhone 17",
                "system": "iOS 26.5",
                "turned_on": true,
            })
        );
    }
}
