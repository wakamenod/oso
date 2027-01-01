//! Choosing a device (ADR 0357, step 1): the prompt, its rows, and the window the chosen one
//! shows in, before anything is turned on.
//!
//! Must not depend on: processes or the file system: the devices' thread lists and boots.

use std::sync::Arc;
use std::time::Instant;

use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::window::WindowId;

use super::shown::{Shown, State};
use super::simctl::Handle;
use super::which::{Device, DeviceId, Power};
use super::worker::{Asked, Job, Whose};
use crate::app::App;
use crate::app::other_window::{ACROSS, other_or_split};
use crate::channel::Connection;
use crate::commands::device::{CHOOSE_COMMAND, DEVICES_LIST};
use crate::sessions::spaces::Own;

const LOOKING: &str = "Looking for devices…";
const NONE: &str = "No simulator is installed (Xcode's settings, Components, adds one), and no Android emulator is there";
const NO_ROOM: &str = "There is no room for another window, so nothing was turned on";

/// What each of `devices` reads as in the prompt, which is its answer: its name, with its system
/// where two have one name, and its ID where that does not tell them apart either.
pub(super) fn rows(devices: &[Device]) -> Vec<String> {
    let alone = |text: &str, of: &dyn Fn(&Device) -> String| {
        devices.iter().filter(|device| of(device) == text).count() < 2
    };
    let name = |device: &Device| device.name.clone();
    let with_system = |device: &Device| format!("{}  [{}]", device.name, device.system);
    (devices.iter())
        .map(|device| {
            let short = [name(device), with_system(device)];
            if alone(&short[0], &name) {
                short[0].clone()
            } else if alone(&short[1], &with_system) {
                short[1].clone()
            } else {
                format!("{}  [{}]", device.name, device.id.text())
            }
        })
        .collect()
}

/// What stands beside the row of `device`: its system, and whether it is on.
pub(super) fn note(device: &Device) -> String {
    match device.power {
        Power::On => format!("{}, on", device.system),
        Power::Booting => format!("{}, turning on", device.system),
        Power::Off => device.system.clone(),
    }
}

impl App {
    pub(super) fn simulator_candidates(&self) -> Arc<[Candidate]> {
        let known = &self.devices.known;
        (rows(known).iter().zip(known))
            .map(|(row, device)| Candidate::new(row.as_str(), "", note(device).as_str()))
            .collect()
    }

    /// `device-open`: the prompt opens at once, with the devices known, and the list is read
    /// again.
    pub(super) fn open_device_prompt(&mut self) {
        let rows = self.simulator_candidates();
        let known = !rows.is_empty();
        self.editor.set_listed(DEVICES_LIST, rows);
        let from = self.editor.current().0.buffer();
        let Some(prompt) = self.open_host_prompt(CHOOSE_COMMAND) else {
            return;
        };
        self.devices.prompt = Some(prompt);
        self.devices.first = None;
        self.find_kept_simulator(from);
        if !known {
            self.editor.await_rows(prompt);
        }
        self.editor.prompt_says(LOOKING);
        self.devices.choosing = Some(prompt);
        if self.list_devices().is_none() {
            // The prompt waits for nothing: the echo area says why.
            (self.editor).give_rows(prompt, self.simulator_candidates(), false);
        }
    }

    /// Has the simulators and the emulators listed.
    pub(super) fn list_devices(&mut self) -> Option<Arc<Handle>> {
        self.list_all_devices(Whose::Pane)
    }

    /// The same for `whose`.
    pub(super) fn list_all_devices(&mut self, whose: Whose) -> Option<Arc<Handle>> {
        let sdk = self.configuration.device().android_sdk.clone();
        self.send_device(Job::List(Asked::All(whose, sdk)))
    }

    /// The lists that were asked for came: `whose` is each.
    pub(super) fn lists_came(
        &mut self,
        whose: Whose,
        simulators: Option<Result<Vec<Device>, String>>,
        emulators: Option<Result<Vec<Device>, String>>,
    ) {
        // An agent's ask needs both, whoever had them listed.
        let came = (simulators.as_ref().zip(emulators.as_ref()))
            .map(|(simulators, emulators)| [simulators.is_ok(), emulators.is_ok()]);
        match (simulators, emulators) {
            (Some(simulators), Some(emulators)) if whose == Whose::Pane => {
                self.devices_listed(simulators, emulators);
            }
            (simulators, emulators) => {
                self.some_devices_listed(simulators, emulators, whose == Whose::Flutter);
            }
        }
        if let Some(came) = came {
            self.device_ask_listed(came);
        }
    }

    /// What Flutter's side asked for, which is told, or an agent's ask, came or not. What is known of a kind
    /// that did not come stays, and the prompt waits on for its own list.
    fn some_devices_listed(
        &mut self,
        simulators: Option<Result<Vec<Device>, String>>,
        emulators: Option<Result<Vec<Device>, String>>,
        flutters: bool,
    ) {
        let lists = [(simulators, false), (emulators, true)];
        let came = lists.map(|(list, emulators)| {
            let Some(Ok(list)) = list else {
                return false;
            };
            let known = std::mem::take(&mut self.devices.known);
            self.devices.known = with_kind(known, list, emulators);
            true
        });
        self.order_devices();
        if flutters {
            self.tell_simulators(came);
        }
        let rows = self.simulator_candidates();
        self.editor.set_listed(DEVICES_LIST, rows);
    }

    /// The lists came, or why they did not. One of a kind stands without the other's, and what is wrong with
    /// that is said once.
    fn devices_listed(
        &mut self,
        simulators: Result<Vec<Device>, String>,
        emulators: Result<Vec<Device>, String>,
    ) {
        let came = [simulators.is_ok(), emulators.is_ok()];
        let kinds = [simulators, emulators];
        let whys: Vec<&String> = kinds
            .iter()
            .filter_map(|kind| kind.as_ref().err())
            .collect();
        let why = match whys[..] {
            [] => {
                self.devices.said = None;
                None
            }
            _ => Some(
                whys.into_iter()
                    .map(String::as_str)
                    .collect::<Vec<_>>()
                    .join(". "),
            ),
        };
        let mut list: Vec<Device> = kinds.into_iter().flatten().flatten().collect();
        list.sort_by_key(|device| device.power != Power::On);
        let none = list.is_empty();
        // What was known stands if nothing is known now.
        if !none || why.is_none() {
            self.devices.known = list;
            self.order_devices();
        }
        let why = match why {
            Some(why) if none => Some(why),
            Some(why) => (self.devices.said.as_ref() != Some(&why)).then(|| {
                self.devices.said = Some(why.clone());
                why
            }),
            None => none.then(|| NONE.to_owned()),
        };
        self.tell_simulators(came);
        let rows = self.simulator_candidates();
        self.editor.set_listed(DEVICES_LIST, rows.clone());
        let Some(prompt) = self.devices.choosing.take() else {
            return;
        };
        self.editor.give_rows(prompt, rows, false);
        let innermost = self.editor.prompt().map(oso_core::minibuffer::Prompt::id);
        match why {
            Some(why) if innermost == Some(prompt) => self.editor.prompt_says(why),
            Some(why) => self.editor.echo(why),
            None => {}
        }
    }

    /// Shows the device whose row reads `answer`, turning it on if it is off.
    pub(super) fn choose_device(&mut self, answer: &str) {
        let at = rows(&self.devices.known)
            .iter()
            .position(|row| row == answer);
        let Some(device) = at.map(|at| self.devices.known[at].clone()) else {
            return self.editor.echo("That device is gone: choose again");
        };
        if let Err(why) = self.open_device(&device) {
            self.editor.echo(why);
        }
    }

    /// Shows `device` in another window, turning it on if it is off.
    ///
    /// # Errors
    ///
    /// That there is no room for a window, so nothing was turned on.
    pub(super) fn open_device(&mut self, device: &Device) -> Result<(), &'static str> {
        self.open_device_at(device, None)
    }

    /// As [`Self::open_device`], but in the windows of `away`, which are not in front, for the session of that
    /// connection, unless a window in front shows the device already.
    pub(super) fn open_device_at(
        &mut self,
        device: &Device,
        away: Option<(Connection, Own)>,
    ) -> Result<(), &'static str> {
        let there = (self.devices.of_id(&device.id)).map(|shown| shown.buffer);
        // The window first: with no room for one, nothing is turned on.
        let seen = there.filter(|buffer| self.device_seen(*buffer).0);
        let (window, buffer) = match (seen, away) {
            (Some(buffer), _) => (None, buffer),
            (None, Some(away)) => (None, self.place_device_away(away, device, there)?),
            (None, None) => {
                let window = other_or_split(&mut self.editor, Some(ACROSS)).map_err(|_| NO_ROOM)?;
                let buffer = there.unwrap_or_else(|| self.add_device(device));
                (Some(window), buffer)
            }
        };
        if let Some(shown) = self.devices.of_buffer(buffer) {
            shown.told_size = device.size;
        }
        if let Some(window) = window {
            self.show_device(window, buffer);
        }
        self.start_device(device, buffer);
        self.request_redraw();
        Ok(())
    }

    fn show_device(&mut self, window: WindowId, buffer: BufferId) {
        self.editor.show_in(window, buffer);
    }

    /// Makes the buffer of `device`, which was not shown.
    pub(super) fn add_device(&mut self, device: &Device) -> BufferId {
        let (id, name) = (device.id.clone(), device.name.clone());
        let title = self.device_title(&name, &device.system);
        self.add_shown(&title, (id, name, device.system.clone()))
    }

    /// Its buffer's name, no other device's.
    fn device_title(&self, name: &str, system: &str) -> String {
        let taken = |title: &str| {
            (self.devices.shown.iter())
                .filter_map(|shown| self.editor.buffer(shown.buffer))
                .any(|buffer| buffer.name() == title)
        };
        let plain = format!("*device: {name}*");
        if !taken(&plain) {
            return plain;
        }
        let with_system = format!("*device: {name}, {system}*");
        if !taken(&with_system) {
            return with_system;
        }
        (2..)
            .map(|n| format!("*device: {name}, {system}*<{n}>"))
            .find(|title| !taken(title))
            .unwrap_or(plain)
    }

    /// Adds the buffer called `title` of the device that is `of`: its ID, name and system.
    pub(super) fn add_shown(&mut self, title: &str, of: (DeviceId, String, String)) -> BufferId {
        let label = format!("{} · {}", of.1, of.2);
        let buffer = self.editor.add_device(title, label);
        let mut shown = Shown::new(of, buffer);
        // One that oso turned on before, whose buffer was killed and which stayed on.
        let left = &mut self.devices.left;
        if let Some(at) = left.iter().position(|left| left.id == shown.id) {
            shown.process = left.remove(at).process;
            shown.turned_on = true;
        }
        self.devices.shown.push(shown);
        buffer
    }

    /// Boots `device`, or takes its first still if the list said it is on.
    fn start_device(&mut self, device: &Device, buffer: BufferId) {
        let now = Instant::now();
        let Some(shown) = self.devices.of_buffer(buffer) else {
            return;
        };
        // Its boot is waited for already.
        if let Some(boot) = &shown.boot {
            shown.again = boot.stopped();
            return;
        }
        if matches!(shown.state, State::GoingOff) {
            let said = format!(
                "{} is shutting down: open it again once it is off",
                device.name
            );
            return self.editor.echo(said);
        }
        if device.power == Power::On {
            if !matches!(shown.state, State::On(_)) {
                shown.becomes(State::On(None));
            }
            return shown.wanted_again(now);
        }
        self.boot_device(&device.id, buffer);
    }

    /// Has `id` turned on, which `buffer` shows, and waits for it.
    pub(super) fn boot_device(&mut self, id: &DeviceId, buffer: BufferId) {
        let now = Instant::now();
        match self.send_device(Job::Boot(id.clone())) {
            Some(handle) => {
                if let Some(shown) = self.devices.of_buffer(buffer) {
                    shown.boots(handle, now);
                }
            }
            None => {
                if let Some(shown) = self.devices.of_buffer(buffer) {
                    shown.becomes(State::Failed(
                        "The devices' thread could not be started.".into(),
                    ));
                }
            }
        }
    }
}

/// `known` with `these` in place of its own `emulators`, or simulators, those that are on first.
fn with_kind(known: Vec<Device>, these: Vec<Device>, emulators: bool) -> Vec<Device> {
    let others = (known.into_iter()).filter(|device| device.id.is_emulator() != emulators);
    let mut list: Vec<Device> = if emulators {
        others.chain(these).collect()
    } else {
        these.into_iter().chain(others).collect()
    };
    list.sort_by_key(|device| device.power != Power::On);
    list
}

#[cfg(test)]
mod tests {
    use super::super::which::{AvdId, Device, DeviceId, Power, Udid};
    use super::{rows, with_kind};

    fn device(last: char, name: &str, system: &str) -> Device {
        Device {
            id: DeviceId::Simulator(
                Udid::parse(&format!("0A1B2C3D-0000-4000-8000-00000000000{last}")).unwrap(),
            ),
            name: name.into(),
            system: system.into(),
            power: Power::Off,
            size: None,
        }
    }

    #[test]
    fn one_kind_listed_alone_leaves_the_other() {
        let pixel = Device {
            id: DeviceId::Emulator(AvdId::parse("Pixel_9").unwrap()),
            power: Power::On,
            ..device('F', "Pixel 9", "Android 16")
        };
        let known = vec![pixel.clone(), device('A', "iPhone 17", "iOS 26.5")];
        let new = device('B', "iPhone 18", "iOS 27.0");
        let list = with_kind(known.clone(), vec![new.clone()], false);
        assert_eq!(list, [pixel.clone(), new]);
        assert_eq!(with_kind(known.clone(), Vec::new(), false), [pixel]);
        assert_eq!(with_kind(known.clone(), Vec::new(), true), known[1..]);
    }

    #[test]
    fn no_two_rows_read_the_same() {
        let devices = [
            device('A', "iPhone 17", "iOS 26.5"),
            device('B', "iPhone 17", "iOS 26.2"),
            device('C', "iPad mini", "iOS 26.5"),
            device('D', "Mine", "iOS 26.5"),
            device('E', "Mine", "iOS 26.5"),
        ];
        assert_eq!(
            rows(&devices),
            [
                "iPhone 17  [iOS 26.5]",
                "iPhone 17  [iOS 26.2]",
                "iPad mini",
                "Mine  [0A1B2C3D-0000-4000-8000-00000000000D]",
                "Mine  [0A1B2C3D-0000-4000-8000-00000000000E]",
            ]
        );
    }
}
