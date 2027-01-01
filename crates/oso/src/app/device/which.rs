//! Which device is meant, and what oso knows of one, of whatever kind it is (ADR 0380, step 2).
//!
//! Must not depend on: processes, or the program that lists or starts a device.
//!
//! - The pane goes by [`DeviceId`] alone. Only who starts, lists or carries a device asks for its
//!   kind, with no arm for the rest: another kind does not build until each has its answer.

use oso_core::editor::DeviceFolded;

/// Which device it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum DeviceId {
    /// One of Apple's simulators.
    Simulator(Udid),
    /// An Android device that the person made for the emulator.
    Emulator(AvdId),
}

impl DeviceId {
    /// As a row says it where the names and the systems of two devices are the same.
    pub(super) fn text(&self) -> &str {
        match self {
            Self::Simulator(udid) => udid.as_str(),
            Self::Emulator(id) => id.as_str(),
        }
    }

    /// Whether it is an Android emulator, which has no still and, until step 4, takes no touch.
    pub(super) fn is_emulator(&self) -> bool {
        match self {
            Self::Simulator(_) => false,
            Self::Emulator(_) => true,
        }
    }
}

/// The ID of an Android device, as the emulator lists it: letters, digits, `_`, `.` and `-`, and never
/// what a program could take for an option.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::app) struct AvdId(String);

impl AvdId {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let fits = |byte: u8| byte.is_ascii_alphanumeric() || b"_.-".contains(&byte);
        let is =
            (1..=128).contains(&text.len()) && !text.starts_with('-') && text.bytes().all(fits);
        is.then(|| Self(text.to_owned()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// A simulator's UDID: a UUID as `simctl` writes one, and nothing else.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(in crate::app) struct Udid(String);

impl Udid {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let digit = |(at, byte): (usize, u8)| match at {
            8 | 13 | 18 | 23 => byte == b'-',
            _ => byte.is_ascii_hexdigit(),
        };
        (text.len() == 36 && text.bytes().enumerate().all(digit)).then(|| Self(text.to_owned()))
    }

    pub(super) fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether a device is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Power {
    On,
    Booting,
    Off,
}

/// A device of the list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(in crate::app) struct Device {
    pub(super) id: DeviceId,
    /// Its name and its system, `iOS 26.5`, cleaned.
    pub(super) name: String,
    pub(super) system: String,
    pub(super) power: Power,
    /// The width and height of its screen, if its own settings say them. For its frame alone.
    pub(super) size: Option<(u32, u32)>,
}

/// How a device is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Upright,
    /// Turned a quarter, with its top to the left.
    Sideways,
}

/// How far a device that folds is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::app) enum Folded {
    Closed,
    Half,
    Open,
}

impl Folded {
    /// As the header says it.
    pub(super) fn said(self) -> Option<DeviceFolded> {
        match self {
            Self::Closed => Some(DeviceFolded::Closed),
            Self::Half => Some(DeviceFolded::Half),
            Self::Open => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_simulator_is_told_by_its_udid() {
        let udid = "0A1B2C3D-0000-4000-8000-00000000000A";
        let id = DeviceId::Simulator(Udid::parse(udid).unwrap());
        assert_eq!(id.text(), udid);
    }

    #[test]
    fn an_emulators_id_is_no_option_no_path_and_no_line_of_a_log() {
        for id in ["Pixel_9", "a.b-c", "9", &"x".repeat(128)] {
            assert_eq!(AvdId::parse(id).unwrap().as_str(), id);
        }
        for no in [
            "",
            "-wipe-data",
            "a/b",
            "a b",
            "INFO | x",
            "é",
            &"x".repeat(129),
        ] {
            assert_eq!(AvdId::parse(no), None, "{no}");
        }
    }
}
