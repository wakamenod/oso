//! Which device is meant, and what oso knows of one, of whatever kind it is (ADR 0380, step 2).
//!
//! Must not depend on: processes, or the program that lists or starts a device.
//!
//! - The pane goes by [`DeviceId`] alone. Only who starts, lists or carries a device asks for its
//!   kind, with no arm for the rest: another kind does not build until each has its answer.

/// Which device it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(in crate::app) enum DeviceId {
    /// One of Apple's simulators.
    Simulator(Udid),
}

impl DeviceId {
    /// As a row says it where the names and the systems of two devices are the same.
    pub(super) fn text(&self) -> &str {
        match self {
            Self::Simulator(udid) => udid.as_str(),
        }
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
}

/// How a device is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    Upright,
    /// Turned a quarter, with its top to the left.
    Sideways,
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
}
