//! What oso asked `flutter daemon` and what it told so far (ADR 0343, Devices and emulators): the
//! requests with no answer yet, and the devices and emulators there are.
//!
//! Must not depend on: processes, threads or the editor; `daemon` carries the lines.

use std::collections::HashMap;

use serde_json::json;

use super::wire::{self, Device, Emulator, MAX_LISTED, Said};

/// The most requests with no answer yet. A request is short, so that all of them fit in the pipe
/// and a write never waits.
const MAX_ASKED: usize = 32;

/// What oso asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Question {
    /// To be told of devices as they come and go.
    Enable,
    Devices,
    Emulators,
    /// To start the emulator of this id.
    Launch(String),
}

/// What a line changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Heard {
    Nothing,
    /// The devices or the emulators are others, or were told for the first time.
    Listed,
    /// The emulator of this id did not start, and why.
    NotLaunched(String, String),
}

/// One daemon's talk.
#[derive(Debug, Default)]
pub(super) struct Talk {
    last: u64,
    asked: HashMap<u64, Question>,
    pub(super) devices: Vec<Device>,
    pub(super) emulators: Vec<Emulator>,
    told_devices: bool,
    told_emulators: bool,
}

impl Talk {
    /// The line that asks `question`; none while the same is asked, or too many are.
    pub(super) fn ask(&mut self, question: Question) -> Option<Vec<u8>> {
        if self.asked.len() >= MAX_ASKED || self.asked.values().any(|asked| *asked == question) {
            return None;
        }
        let (method, params) = match &question {
            Question::Enable => ("device.enable", None),
            Question::Devices => ("device.getDevices", None),
            Question::Emulators => ("emulator.getEmulators", None),
            Question::Launch(id) => ("emulator.launch", Some(json!({ "emulatorId": id }))),
        };
        self.last += 1;
        self.asked.insert(self.last, question);
        Some(wire::request(self.last, method, params))
    }

    /// Whether both lists were told, or refused.
    pub(super) fn whole(&self) -> bool {
        self.told_devices && self.told_emulators
    }

    /// The devices, once any was told.
    pub(super) fn devices(&self) -> Option<Vec<Device>> {
        (self.told_devices || !self.devices.is_empty()).then(|| self.devices.clone())
    }

    /// The emulators, once they were told.
    pub(super) fn emulators(&self) -> Option<Vec<Emulator>> {
        self.told_emulators.then(|| self.emulators.clone())
    }

    /// Takes what the daemon said.
    pub(super) fn hear(&mut self, said: Said) -> Heard {
        match said {
            Said::Words => Heard::Nothing,
            Said::Event { name, params } => {
                let Some(device) = wire::device(&params) else {
                    return Heard::Nothing;
                };
                match name.as_str() {
                    "device.added" => self.add(device),
                    "device.removed" => {
                        let before = self.devices.len();
                        self.devices.retain(|known| known.id != device.id);
                        changed(self.devices.len() != before)
                    }
                    _ => Heard::Nothing,
                }
            }
            Said::Answer { id, result } => {
                // One oso did not ask, or was answered already.
                let Some(question) = self.asked.remove(&id) else {
                    return Heard::Nothing;
                };
                match (question, result) {
                    (Question::Devices, result) => {
                        let first = !std::mem::replace(&mut self.told_devices, true);
                        let Ok(list) = result else {
                            return changed(first);
                        };
                        let devices = wire::listed(&list, wire::device);
                        let other = devices != self.devices;
                        self.devices = devices;
                        changed(first || other)
                    }
                    (Question::Emulators, result) => {
                        let first = !std::mem::replace(&mut self.told_emulators, true);
                        let Ok(list) = result else {
                            return changed(first);
                        };
                        let emulators = wire::listed(&list, wire::emulator);
                        let other = emulators != self.emulators;
                        self.emulators = emulators;
                        changed(first || other)
                    }
                    (Question::Launch(emulator), Err(why)) => Heard::NotLaunched(emulator, why),
                    (Question::Launch(_) | Question::Enable, _) => Heard::Nothing,
                }
            }
        }
    }

    fn add(&mut self, device: Device) -> Heard {
        if let Some(known) = self.devices.iter_mut().find(|known| known.id == device.id) {
            let other = *known != device;
            *known = device;
            return changed(other);
        }
        let room = self.devices.len() < MAX_LISTED;
        if room {
            self.devices.push(device);
        }
        changed(room)
    }
}

fn changed(changed: bool) -> Heard {
    if changed {
        Heard::Listed
    } else {
        Heard::Nothing
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    fn event(name: &str, params: Value) -> Said {
        Said::Event {
            name: name.into(),
            params,
        }
    }

    fn answer(id: u64, result: Value) -> Said {
        Said::Answer {
            id,
            result: Ok(result),
        }
    }

    fn ids(talk: &Talk) -> Vec<&str> {
        talk.devices.iter().map(|device| &*device.id).collect()
    }

    #[test]
    fn a_question_is_asked_once_until_it_is_answered() {
        let mut talk = Talk::default();
        assert!(talk.ask(Question::Devices).is_some());
        assert!(talk.ask(Question::Devices).is_none());
        assert!(talk.ask(Question::Launch("a".into())).is_some());
        assert!(talk.ask(Question::Launch("b".into())).is_some());
        talk.hear(answer(1, json!([])));
        assert!(talk.ask(Question::Devices).is_some());
        for n in 0..100 {
            let _ = talk.ask(Question::Launch(n.to_string()));
        }
        assert_eq!(talk.asked.len(), MAX_ASKED);
    }

    #[test]
    fn the_lists_are_whole_once_both_were_told_or_refused() {
        let mut talk = Talk::default();
        talk.ask(Question::Devices);
        talk.ask(Question::Emulators);
        assert_eq!(
            talk.hear(answer(1, json!([{"id": "macos"}]))),
            Heard::Listed
        );
        assert!(!talk.whole());
        let refused = Said::Answer {
            id: 2,
            result: Err("no Android SDK".into()),
        };
        assert_eq!(talk.hear(refused), Heard::Listed);
        assert!(talk.whole());
        // The same list again changes nothing, nor does an answer to nothing.
        talk.ask(Question::Devices);
        assert_eq!(
            talk.hear(answer(3, json!([{"id": "macos"}]))),
            Heard::Nothing
        );
        assert_eq!(talk.hear(answer(3, json!([]))), Heard::Nothing);
        assert_eq!(talk.hear(answer(99, json!([]))), Heard::Nothing);
        assert_eq!(ids(&talk), ["macos"]);
    }

    #[test]
    fn devices_come_and_go() {
        let mut talk = Talk::default();
        let added = |id: &str| event("device.added", json!({"id": id, "name": id}));
        assert_eq!(talk.hear(added("a")), Heard::Listed);
        assert_eq!(talk.hear(added("a")), Heard::Nothing);
        assert_eq!(talk.hear(added("b")), Heard::Listed);
        let removed = event("device.removed", json!({"id": "a"}));
        assert_eq!(talk.hear(removed.clone()), Heard::Listed);
        assert_eq!(talk.hear(removed), Heard::Nothing);
        let other = event("daemon.logMessage", json!({"id": "c", "message": "x"}));
        assert_eq!(talk.hear(other), Heard::Nothing);
        assert_eq!(ids(&talk), ["b"]);
        for n in 0..=MAX_LISTED {
            talk.hear(added(&format!("d{n}")));
        }
        assert_eq!(talk.devices.len(), MAX_LISTED);
    }

    #[test]
    fn a_launch_that_fails_says_which_and_why() {
        let mut talk = Talk::default();
        talk.ask(Question::Launch("Pixel".into()));
        let refused = Said::Answer {
            id: 1,
            result: Err("no such one".into()),
        };
        assert_eq!(
            talk.hear(refused),
            Heard::NotLaunched("Pixel".into(), "no such one".into())
        );
    }
}
