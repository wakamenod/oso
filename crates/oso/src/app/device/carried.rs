//! The devices' buffers over a restart (ADR 0357, step 1): which device each shows, and whether
//! oso turned it on. Nothing is asked, turned on or shut down for it.
//!
//! Must not depend on: `simctl`: the next still says how a device does.
//!
//! - An emulator that oso started counts as its own only if its process still runs, told by its number and
//!   when it began (ADR 0380).

use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_platform::process::Carried;
use serde_json::Value;

use super::emulator::still_runs;
use super::shown::Shown;
use super::which::{AvdId, DeviceId, Udid};
use crate::app::App;
use crate::carry::{DeviceEntry, add_devices};

/// What is carried of `shown`, whose buffer is called `title`.
fn entry(shown: &Shown, title: String) -> DeviceEntry {
    DeviceEntry {
        title,
        id: shown.id.text().to_owned(),
        emulator: shown.id.is_emulator(),
        process: (shown.process).map(|process| (process.id(), process.started())),
        name: shown.name.clone(),
        system: shown.system.clone(),
        turned_on: shown.turned_on,
    }
}

/// Whether oso turned on what `entry` shows, and the process of an emulator that oso started, if that runs
/// still. It is there without the first if the emulator could not be reached.
fn still_ours(entry: &DeviceEntry) -> (bool, Option<Carried>) {
    if !entry.emulator {
        return (entry.turned_on, None);
    }
    let process = (entry.process).map(|(id, started)| Carried::new(id, started));
    let process = process.filter(|process| still_runs(Some(*process)));
    (entry.turned_on && process.is_some(), process)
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
    /// device's UDID or ID is not one.
    pub(in crate::app) fn device_handed_over(
        &mut self,
        entry: DeviceEntry,
        added: &mut Vec<BufferId>,
    ) -> Option<BufferId> {
        let id = match entry.emulator {
            false => DeviceId::Simulator(Udid::parse(&entry.id)?),
            true => DeviceId::Emulator(AvdId::parse(&entry.id)?),
        };
        let (turned_on, process) = still_ours(&entry);
        let buffer = self.add_shown(&entry.title, (id, entry.name, entry.system));
        added.push(buffer);
        if let Some(shown) = self.devices.of_buffer(buffer) {
            (shown.turned_on, shown.process) = (turned_on, process);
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

    #[test]
    fn an_emulator_is_ours_only_while_its_own_process_runs() {
        let me = std::process::id();
        let began = oso_platform::process::start_time(me).unwrap().unwrap();
        let entry = |process, turned_on| DeviceEntry {
            title: "*device: Pixel 9*".into(),
            id: "Pixel_9".into(),
            emulator: true,
            name: "Pixel 9".into(),
            system: "Android 16".into(),
            turned_on,
            process,
        };
        assert!(still_ours(&entry(Some((me, began)), true)).0);
        let before = began - std::time::Duration::from_secs(1);
        // Its number is another's now, or it is not known.
        for entry in [entry(Some((me, before)), true), entry(None, true)] {
            assert_eq!(still_ours(&entry), (false, None));
        }
        // One that could not be reached: nothing is asked about it, and that it runs is known.
        let process = Some(Carried::new(me, began));
        assert_eq!(
            still_ours(&entry(Some((me, began)), false)),
            (false, process)
        );
    }
}
