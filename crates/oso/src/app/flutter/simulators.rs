//! One choice of device for the device pane and a Flutter package (ADR 0357, step 6; ADR 0380, step 6):
//! the iOS simulators and Android emulators that oso lists, which of them a package is to run on, and
//! the wait until one is on and Flutter lists it. Both are called simulators here.
//!
//! Must not depend on: processes or how a device is shown. `device::asked` lists, opens and turns
//! on; on another system than macOS oso knows none.
//!
//! - Flutter names a simulator by its UDID, as `simctl` does, and lists it only while it is on.
//! - An Android emulator it names by the device's ID while that is off, which is what oso keeps. While
//!   it is on, its id is the serial of the moment, and the ID stands beside it as `emulatorId`.
//! - `simctl` is asked only once `flutter daemon` told of [`EMULATOR`], which it does for an Xcode
//!   that is there, and the Android SDK's emulator only once it told of one: so only for a trusted
//!   project.
//! - An Android emulator that Flutter lists and oso finds off is off if oso saw it on before. If not, it may
//!   be one that oso cannot reach, and an app runs on it all the same.
//! - What the author chose of step 6 is in the four functions under "The author's choices".

use std::collections::HashSet;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::path::PathBuf;

use oso_core::buffer::BufferId;

use super::super::App;
use super::daemon::{Job, Place};
use super::devices::{Launching, Pick, Row};
use super::kept::Chosen;
use super::runs::Wanted;
use super::wire::{Device, Emulator};
use crate::git::TrustedRoot;

/// Flutter's one emulator for every simulator. Its launch opens Apple's own program.
pub(super) const EMULATOR: &str = "apple_ios_simulator";

/// What Flutter's platform of an Android emulator begins with.
const ANDROID: &str = "android";

/// A simulator of an iPhone or an iPad, or an Android emulator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app) struct Simulator {
    /// Its UDID, which is Flutter's id for it, or the ID of the emulator's device.
    pub(in crate::app) id: String,
    pub(in crate::app) name: String,
    /// `iOS 26.5` or `Android 16`.
    pub(in crate::app) system: String,
    pub(in crate::app) on: bool,
    pub(in crate::app) android: bool,
}

impl Simulator {
    /// Whether `device`, which Flutter lists, is this one.
    pub(super) fn is(&self, device: &Device) -> bool {
        if self.android {
            device.emulator.as_ref() == Some(&self.id)
        } else {
            device.id == self.id
        }
    }

    fn kind(&self) -> &'static str {
        if self.android {
            "emulator"
        } else {
            "simulator"
        }
    }
}

/// How far the look at the simulators is, for the last question.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Look {
    /// The daemon did not say yet whether there can be any.
    #[default]
    Unasked,
    Asked,
    Told,
}

/// What is known of the simulators, and the one waited for.
#[derive(Default)]
pub(super) struct Simulators {
    list: Vec<Simulator>,
    /// The Android emulators that oso has seen on, by their IDs.
    were_on: HashSet<String>,
    look: Look,
    waking: Option<Waking>,
    /// `device-open` waits for the kept device of the package that this job finds, then of this.
    #[cfg(target_os = "macos")]
    first: Option<u64>,
    #[cfg(target_os = "macos")]
    first_of: Option<Place>,
    /// An agent's ask for a device waits for the same of its session's package (ADR 0382).
    #[cfg(target_os = "macos")]
    asked: Option<u64>,
    #[cfg(target_os = "macos")]
    asked_of: Option<Place>,
}

impl Simulators {
    /// A question begins: they are looked at again, and those known stay until then.
    pub(super) fn ask_again(&mut self) {
        self.look = Look::Unasked;
    }

    /// Whether they are still on their way.
    pub(super) fn coming(&self) -> bool {
        self.look == Look::Asked
    }

    pub(super) fn list(&self) -> &[Simulator] {
        &self.list
    }

    /// Whether `device` can be run on now. Flutter may list one for some seconds after it went off, so
    /// oso's own last look says of one, once it is there.
    pub(super) fn is_on(&self, device: &Device) -> bool {
        let looked = device.emulator.as_deref() == Some(EMULATOR)
            || (device.emulator.as_ref()).is_some_and(|id| self.were_on.contains(id));
        !looked || self.look == Look::Told && !self.is_off(device)
    }

    /// Whether oso found it off. An Android emulator that it never saw on may be one it cannot reach.
    fn is_off(&self, device: &Device) -> bool {
        (self.list.iter())
            .any(|of| of.is(device) && !of.on && (!of.android || self.were_on.contains(&of.id)))
    }

    /// An Android emulator that oso can reach is on.
    fn note_on(&mut self, simulator: &Simulator) {
        if simulator.android && !self.were_on.contains(&simulator.id) {
            self.were_on.insert(simulator.id.clone());
        }
    }

    fn has_android(&self, id: &str) -> bool {
        self.list.iter().any(|of| of.android && of.id == id)
    }

    /// Waits for none any more.
    pub(super) fn sleep(&mut self) {
        self.waking = None;
    }
}

/// A simulator to run on or to choose, and what for.
pub(super) struct Waking {
    pub(super) simulator: Simulator,
    pub(super) place: Place,
    pub(super) trust: TrustedRoot,
    /// The buffer whose package's app runs then.
    pub(super) run: Option<BufferId>,
    /// It becomes the package's device then.
    pub(super) keep: bool,
}

// The author's choices.

/// 1. Whether Flutter's own row for all simulators shows: only while none is known by its name.
fn shows_flutters_row(simulators: &Simulators) -> bool {
    simulators.list.is_empty() && !simulators.coming()
}

/// 2. Whether a run turns its simulator on by itself; else the choice opens.
const RUN_TURNS_ON: bool = true;

/// 4. The device a run is for: the one kept, else the one named, else the one in the pane, else the
///    only one.
pub(super) fn wanted<'a>(
    kept: Option<&'a Chosen>,
    named: Option<&'a str>,
    pane: Option<&'a Simulator>,
) -> Wanted<'a> {
    (kept.map(Wanted::Kept))
        .or(named.map(Wanted::Named))
        .or(pane.map(Wanted::Pane))
        .unwrap_or(Wanted::Only)
}

// Their rows, and which is meant.

/// The simulator that is `wanted`, of `simulators`: by its UDID, else by a name that one alone has.
pub(super) fn meant<'a>(wanted: Wanted<'_>, simulators: &'a [Simulator]) -> Option<&'a Simulator> {
    let by_id = |id: &str| simulators.iter().find(|of| of.id == id);
    let found = match wanted {
        Wanted::Kept(kept) => by_id(&kept.id),
        Wanted::Pane(pane) => by_id(&pane.id),
        Wanted::Named(named) => by_id(named).or_else(|| {
            let mut all = simulators.iter().filter(|of| of.name == named);
            all.next().filter(|_| all.next().is_none())
        }),
        Wanted::Only => None,
    };
    found.filter(|simulator| RUN_TURNS_ON || simulator.on)
}

/// The rows of `devices`, then of the simulators that are none of them, then of the `emulators` that
/// none of them is.
pub(super) fn rows(
    devices: &[Device],
    emulators: &[Emulator],
    simulators: &Simulators,
) -> Vec<Row> {
    let devices: Vec<&Device> = (devices.iter())
        .filter(|device| !simulators.is_off(device))
        .collect();
    let known = |device: &Device| simulators.list.iter().find(|of| of.is(device));
    let up = |emulator: &&Emulator| {
        !(devices.iter()).any(|device| device.emulator.as_deref() == Some(&emulator.id))
            && match emulator.id.as_str() {
                EMULATOR => shows_flutters_row(simulators),
                // Flutter would open the emulator's own window.
                id => !simulators.coming() && !simulators.has_android(id),
            }
    };
    let listed = devices.iter().map(|device| match known(device) {
        // Flutter calls it `sdk gphone64 arm64`, and by an id that is another's the next time.
        Some(simulator) if simulator.android => Row {
            text: simulator.name.clone(),
            note: format!("{} emulator, on", simulator.system),
            system: Some(simulator.system.clone()),
            pick: Pick::Device(Chosen {
                id: simulator.id.clone(),
                name: simulator.name.clone(),
            }),
        },
        simulator => Row {
            text: device.name.clone(),
            note: device.platform.clone(),
            system: simulator.map(|simulator| simulator.system.clone()),
            pick: Pick::Device(Chosen {
                id: device.id.clone(),
                name: device.name.clone(),
            }),
        },
    });
    let others = (simulators.list.iter())
        .filter(|simulator| !devices.iter().any(|device| simulator.is(device)))
        .map(|simulator| Row {
            text: simulator.name.clone(),
            note: format!(
                "{} {}, {}",
                simulator.system,
                simulator.kind(),
                if simulator.on { "on" } else { "off" }
            ),
            system: Some(simulator.system.clone()),
            pick: Pick::Simulator(simulator.clone()),
        });
    let emulators = emulators.iter().filter(up).map(|emulator| Row {
        text: emulator.name.clone(),
        note: format!("{} emulator, not running", emulator.platform)
            .trim_start()
            .to_owned(),
        system: None,
        pick: Pick::Emulator {
            id: emulator.id.clone(),
            name: emulator.name.clone(),
        },
    });
    let mut rows: Vec<Row> = listed.chain(others).chain(emulators).collect();
    // One name twice: the system tells simulators apart, and the id what is left.
    tell_apart(&mut rows, |row| row.system.clone());
    tell_apart(&mut rows, |row| {
        let (Pick::Device(Chosen { id, .. })
        | Pick::Simulator(Simulator { id, .. })
        | Pick::Emulator { id, .. }) = &row.pick;
        Some(id.clone())
    });
    // A name can still read as another's with its id: the first counts.
    let mut seen = HashSet::new();
    rows.retain(|row| seen.insert(row.text.clone()));
    rows
}

/// Adds what `by` gives to those of `rows` that read the same.
fn tell_apart(rows: &mut [Row], by: impl Fn(&Row) -> Option<String>) {
    let texts: Vec<String> = rows.iter().map(|row| row.text.clone()).collect();
    for row in rows {
        let twice = texts.iter().filter(|text| **text == row.text).count() > 1;
        if twice && let Some(more) = by(row) {
            row.text = format!("{}  [{more}]", row.text);
        }
    }
}

/// What is said once the simulator `name` is waited for no more, and `package` was to run on it or
/// to have it as its device.
fn not_on(package: &str, name: &str, runs: bool) -> String {
    if runs {
        format!("{package} is not run: the wait for {name} ended")
    } else {
        format!("The wait for {name} ended: {package}'s device is as it was")
    }
}

impl App {
    /// The daemon told of `emulators`: the simulators are listed if there can be any.
    pub(super) fn look_for_simulators(&mut self, emulators: Option<&Vec<Emulator>>) {
        let Some(emulators) = emulators else {
            return;
        };
        if self.flutter.devices.simulators.look != Look::Unasked {
            return;
        }
        let apple = emulators.iter().any(|emulator| emulator.id == EMULATOR);
        let android = (emulators.iter())
            .any(|emulator| emulator.id != EMULATOR && emulator.platform.starts_with(ANDROID));
        let asked = (apple || android) && self.list_simulators(apple, android);
        let simulators = &mut self.flutter.devices.simulators;
        if asked {
            simulators.look = Look::Asked;
        } else {
            simulators.look = Look::Told;
            simulators.list.clear();
        }
    }

    /// Turns `waking`'s simulator on in the pane, or waits only for Flutter if it is on.
    pub(super) fn wake_simulator(&mut self, waking: Waking) {
        let devices = &mut self.flutter.devices;
        // The one asked for last is the one.
        devices.simulators.sleep();
        devices.stop_launching();
        if waking.simulator.on {
            return self.await_listed(waking);
        }
        match self.turn_simulator_on(&waking.simulator) {
            Ok(true) => self.await_listed(waking),
            Ok(false) => {
                (self.editor).echo(format!("Turning on {}…", waking.simulator.name));
                self.flutter.devices.simulators.waking = Some(waking);
            }
            Err(why) => self.editor.echo(why),
        }
    }

    /// The simulator is on: waits until Flutter lists it.
    fn await_listed(&mut self, waking: Waking) {
        (self.flutter.devices.simulators).note_on(&waking.simulator);
        let Waking {
            simulator,
            place,
            trust,
            run,
            keep,
        } = waking;
        let root = trust.path().to_owned();
        let awaited = simulator.clone();
        let number = self.send_flutter(|number| Job::Await {
            number,
            trust,
            simulator: awaited,
        });
        if let Some(number) = number {
            (self.editor).echo(format!("Waiting for Flutter to list {}…", simulator.name));
            self.flutter.devices.launching = Some(Launching {
                number,
                place,
                root,
                run,
                keep,
                simulator: Some(simulator),
            });
        }
    }

    /// Gives up the simulator waited for; what is to be said of it, if there was one.
    fn stop_simulator_wait(&mut self) -> Option<String> {
        let devices = &mut self.flutter.devices;
        if let Some(waking) = devices.simulators.waking.take() {
            let runs = waking.run.is_some();
            return Some(not_on(&waking.place.name, &waking.simulator.name, runs));
        }
        let launching = (devices.launching).take_if(|launching| launching.simulator.is_some())?;
        let name = launching.simulator?.name;
        Some(not_on(
            &launching.place.name,
            &name,
            launching.run.is_some(),
        ))
    }
}

/// What ends the wait.
impl App {
    /// Gives up the simulator waited for, if an app of the project at `root` is to run on it;
    /// whether one was.
    pub(super) fn stop_simulator_wait_of(&mut self, root: Option<&Path>) -> bool {
        let devices = &self.flutter.devices;
        let waking = &devices.simulators.waking;
        let ours = waking
            .as_ref()
            .is_some_and(|waking| waking.run.is_some() && Some(waking.trust.path()) == root)
            || (devices.launching.as_ref()).is_some_and(|launching| {
                launching.simulator.is_some()
                    && launching.run.is_some()
                    && Some(launching.root.as_path()) == root
            });
        ours && self.stop_simulator_wait().is_some()
    }
}

/// What the device pane asks and tells.
#[cfg(target_os = "macos")]
impl App {
    /// The list came, without those of a kind that did not.
    pub(in crate::app) fn simulators_told(&mut self, list: Vec<Simulator>) {
        let simulators = &mut self.flutter.devices.simulators;
        for simulator in list.iter().filter(|simulator| simulator.on) {
            simulators.note_on(simulator);
        }
        simulators.list = list;
        if simulators.coming() {
            simulators.look = Look::Told;
            self.devices_known();
        }
    }

    /// The wait for the boot of the simulator `id`, or the emulator if it is `android`, ended, and it is on
    /// or not.
    pub(in crate::app) fn simulator_woke(&mut self, id: &str, android: bool, on: bool) {
        let waking = &mut self.flutter.devices.simulators.waking;
        let its = |of: &Simulator| of.id == id && of.android == android;
        if let Some(waking) = waking.take_if(|waking| its(&waking.simulator)) {
            if on {
                self.await_listed(waking);
            } else {
                let runs = waking.run.is_some();
                (self.editor).echo(not_on(&waking.place.name, &waking.simulator.name, runs));
            }
        }
    }

    /// The buffer of the simulator `id`, or the emulator if it is `android`, was killed.
    pub(in crate::app) fn simulator_goes(&mut self, id: &str, android: bool) {
        let devices = &self.flutter.devices;
        let waking = (devices.simulators.waking.as_ref()).map(|waking| &waking.simulator);
        let launching = (devices.launching.as_ref()).and_then(|of| of.simulator.as_ref());
        if (waking.or(launching)).is_some_and(|of| of.id == id && of.android == android) {
            self.give_simulator_up();
        }
    }

    /// `C-g`: gives up the simulator waited for, if one is.
    pub(in crate::app) fn give_simulator_up(&mut self) {
        if let Some(said) = self.stop_simulator_wait() {
            self.editor.echo(said);
        }
    }

    /// Whether a simulator is waited for, which `C-g` ends.
    pub(in crate::app) fn waits_for_simulator(&self) -> bool {
        let devices = &self.flutter.devices;
        devices.simulators.waking.is_some()
            || (devices.launching.as_ref()).is_some_and(|of| of.simulator.is_some())
    }

    /// `device-open` from `buffer`: finds the simulator kept for its package, to come first.
    pub(in crate::app) fn find_kept_simulator(&mut self, buffer: BufferId) {
        let root = (self.editor.buffer(buffer))
            .and_then(|shown| shown.project())
            .and_then(|id| self.editor.project(id))
            .map(|project| project.root().to_path_buf());
        let Some(root) = root.filter(|_| self.flutter_package_found()) else {
            return;
        };
        self.read_flutter_projects();
        let near = super::near::Near::of(&self.editor, buffer);
        let number = self.send_flutter(|number| Job::Place { number, root, near });
        let simulators = &mut self.flutter.devices.simulators;
        simulators.first = number;
        simulators.first_of = None;
    }

    /// Finds the simulator kept for the package at `from`, in the trusted project at `root`, for an agent's
    /// ask: [`App::device_ask_kept`] is told. Whether it will be.
    pub(in crate::app) fn find_asked_simulator(&mut self, from: &Path, root: PathBuf) -> bool {
        self.read_flutter_projects();
        let trusted: Vec<PathBuf> = (self.editor.trust_list().into_iter())
            .flat_map(|list| list.roots().iter().map(|root| root.path.clone()))
            .collect();
        let near = super::near::Near::at(from, &trusted);
        let number = self.send_flutter(|number| Job::Place { number, root, near });
        let simulators = &mut self.flutter.devices.simulators;
        simulators.asked = number;
        simulators.asked_of = None;
        number.is_some()
    }

    /// The package of the job `number` is found, or not.
    pub(super) fn kept_simulator_placed(&mut self, number: u64, place: Result<&Place, &String>) {
        let simulators = &mut self.flutter.devices.simulators;
        if simulators.first.take_if(|job| *job == number).is_some() {
            simulators.first_of = place.ok().cloned();
            self.put_kept_simulator_first();
        }
        let simulators = &mut self.flutter.devices.simulators;
        if simulators.asked.take_if(|job| *job == number).is_some() {
            simulators.asked_of = place.ok().cloned();
            match place {
                Ok(_) => self.tell_asked_simulator(),
                Err(_) => self.device_ask_kept(None),
            }
        }
    }

    /// Puts the simulator kept for the package first, once both are known.
    pub(super) fn put_kept_simulator_first(&mut self) {
        if !self.kept_is_known() {
            return;
        }
        if let Some(place) = self.flutter.devices.simulators.first_of.take()
            && let Some(kept) = self.kept_device(&place.package)
        {
            let id = kept.id.clone();
            self.put_simulator_first(&id);
        }
        self.tell_asked_simulator();
    }

    /// Tells an agent's ask which simulator is kept for its package, once that is known.
    fn tell_asked_simulator(&mut self) {
        if self.kept_is_known()
            && let Some(place) = self.flutter.devices.simulators.asked_of.take()
        {
            let kept = self.kept_device(&place.package).map(|kept| kept.id.clone());
            self.device_ask_kept(kept);
        }
    }
}

/// No system but macOS has simulators.
#[cfg(not(target_os = "macos"))]
impl App {
    fn list_simulators(&mut self, _: bool, _: bool) -> bool {
        false
    }

    fn turn_simulator_on(&mut self, _: &Simulator) -> Result<bool, String> {
        Err("There is no simulator on this system".into())
    }

    pub(super) fn device_in_pane(&self) -> Option<Simulator> {
        None
    }
}

#[cfg(test)]
mod tests;
