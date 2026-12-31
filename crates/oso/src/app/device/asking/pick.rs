//! Which device an agent's ask means (ADR 0382), and what the question about it says.
//!
//! Must not depend on: the app, a loan or a program; it is given the devices that are free.
//!
//! - A name that no device has and one of a device lent to another agent get the same words, as only the
//!   free ones are given here.
//! - Simulators alone, no Android emulator.

use super::super::which::{Device, Power};

/// The one answer for a name or an ID that no free simulator has.
pub(super) const NONE_FREE: &str = "No free simulator has that name";
/// Two free ones have the name.
const TWO: &str = "Give the system or the UDID too: more than one free simulator has that name";
/// None was named, and there is none to propose.
const NAME_ONE: &str = "Name a device, as Xcode lists it, or its UDID: oso has none to propose";

/// `device`'s name with its system, as an agent may give it.
fn with_system(device: &Device) -> String {
    format!("{} [{}]", device.name, device.system)
}

/// The one of `free` that `wanted` names, or with none given the first of those whose IDs are `proposed`.
pub(super) fn pick(
    wanted: Option<&str>,
    free: &[Device],
    proposed: &[String],
) -> Result<Device, &'static str> {
    let Some(wanted) = wanted.map(str::trim) else {
        let found = (proposed.iter())
            .find_map(|id| free.iter().find(|device| device.id.text() == id.as_str()));
        return found.cloned().ok_or(NAME_ONE);
    };
    if let Some(found) = (free.iter()).find(|device| device.id.text().eq_ignore_ascii_case(wanted))
    {
        return Ok(found.clone());
    }
    // The system beside the name, with one blank or the two that oso's own rows have.
    let spaced: Vec<&str> = wanted.split_whitespace().collect();
    let spaced = spaced.join(" ");
    let mut named = free.iter().filter(|device| {
        let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        plain(&device.name) == spaced || plain(&with_system(device)) == spaced
    });
    match (named.next(), named.next()) {
        (Some(found), None) => Ok(found.clone()),
        (Some(_), Some(_)) => Err(TWO),
        (None, _) => Err(NONE_FREE),
    }
}

/// The question whether to lend `device`, of `system` and as `power` says, to the session `name` that asks for
/// it (the author, 2026-12-31). No word of the agent's is in it.
pub(super) fn question(name: &str, (device, system): (&str, &str), power: Power) -> String {
    let asks = match power {
        Power::On => "is on. Show it and lend it?",
        Power::Booting => "is turning on. Show it and lend it?",
        Power::Off => "is off. Turn it on, show it and lend it?",
    };
    format!(
        "{name} asks for {device} ({system}), which {asks} Until you end the loan, it \
         sees all the device shows: accounts signed in there and what you type there, also while its window \
         is not shown. With A it also taps and types there as you, in password fields too, while its window \
         is shown, and oso does not ask before each act."
    )
}

#[cfg(test)]
mod tests {
    use super::super::super::which::{DeviceId, Power, Udid};
    use super::*;

    fn device(last: char, name: &str, system: &str) -> Device {
        Device {
            id: DeviceId::Simulator(
                Udid::parse(&format!("0A1B2C3D-0000-4000-8000-00000000000{last}")).unwrap(),
            ),
            name: name.into(),
            system: system.into(),
            power: Power::On,
            size: None,
        }
    }

    #[test]
    fn a_device_is_named_by_its_name_its_system_or_its_udid() {
        let free = [
            device('A', "iPhone 17", "iOS 26.5"),
            device('B', "iPhone 17", "iOS 26.2"),
            device('C', "iPad mini", "iOS 26.5"),
        ];
        let id = |wanted: &str| pick(Some(wanted), &free, &[]).map(|found| found.id);
        assert_eq!(id("iPad mini"), Ok(free[2].id.clone()));
        for named in ["iPhone 17 [iOS 26.2]", " iPhone 17  [iOS 26.2] "] {
            assert_eq!(id(named), Ok(free[1].id.clone()), "{named}");
        }
        let udid = "0a1b2c3d-0000-4000-8000-00000000000a";
        assert_eq!(id(udid), Ok(free[0].id.clone()));
        assert_eq!(id("iPhone 17"), Err(TWO));
        for none in ["", "iPhone", "iphone 17", "iPhone 17 [iOS 27.0]", "booted"] {
            assert_eq!(id(none), Err(NONE_FREE), "{none:?}");
        }
    }

    #[test]
    fn with_none_named_it_is_the_first_proposed_that_is_free() {
        let free = [
            device('A', "iPhone 17", "iOS 26.5"),
            device('C', "iPad mini", "iOS 26.5"),
        ];
        let id = |at: usize| free[at].id.text().to_owned();
        assert_eq!(pick(None, &free, &[id(1), id(0)]), Ok(free[1].clone()));
        assert_eq!(pick(None, &free, &[]), Err(NAME_ONE));
        // The first is lent, so it is not among the free, and the second comes in its place.
        let proposed = [id(1), id(0)];
        assert_eq!(pick(None, &free[..1], &proposed), Ok(free[0].clone()));
        assert_eq!(pick(None, &free[..1], &proposed[..1]), Err(NAME_ONE));
    }

    #[test]
    fn the_question_names_the_session_and_the_device_first_and_how_it_is() {
        for (power, asks) in [
            (Power::On, "is on. Show it and lend it? Until"),
            (Power::Booting, "is turning on. Show it and lend it? Until"),
            (Power::Off, "is off. Turn it on, show it and lend it? Until"),
        ] {
            let says = question("fix-login", ("iPhone 17", "iOS 26.5"), power);
            let wanted = format!("fix-login asks for iPhone 17 (iOS 26.5), which {asks}");
            assert!(says.starts_with(&wanted), "{says}");
        }
    }
}
