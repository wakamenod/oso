//! Which device an agent's ask means (ADR 0382), and what the question about it says.
//!
//! Must not depend on: the app, a loan or a program; it is given the devices that are free.
//!
//! - A name that no device has and one of a device lent to another agent get the same words, as only the
//!   free ones are given here.
//! - A simulator and an emulator of one name are two devices of that name.

use super::super::which::{Device, DeviceId, Power};

/// The one answer for a name or an ID that no free device has.
pub(super) const NONE_FREE: &str = "No free device has that name";
/// Two free ones have the name.
const TWO: &str = "Give the system or the ID too: more than one free device has that name";
/// None was named, and there is none to propose.
const NAME_ONE: &str = "Name a device, a simulator as Xcode lists it or an Android emulator by its name, or give its ID: oso has none to propose";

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
    // An emulator's ID may be another device's name.
    let by_id = |device: &Device| match &device.id {
        DeviceId::Simulator(udid) => udid.as_str().eq_ignore_ascii_case(wanted),
        DeviceId::Emulator(avd) => avd.as_str() == wanted,
    };
    // The system beside the name, with one blank or the two that oso's own rows have.
    let spaced: Vec<&str> = wanted.split_whitespace().collect();
    let spaced = spaced.join(" ");
    let mut named = free.iter().filter(|device| {
        let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        by_id(device) || plain(&device.name) == spaced || plain(&with_system(device)) == spaced
    });
    match (named.next(), named.next()) {
        (Some(found), None) => Ok(found.clone()),
        (Some(_), Some(_)) => Err(TWO),
        (None, _) => Err(NONE_FREE),
    }
}

/// What the answer calls the ID of such a device.
pub(super) fn id_called(id: &DeviceId) -> &'static str {
    match id {
        DeviceId::Simulator(_) => "udid",
        DeviceId::Emulator(_) => "avd",
    }
}

/// What the agent is told of the loan of a device that is `shown` to the person or not, and how it gets its app
/// there by itself.
pub(super) fn note(shown: bool, id: &DeviceId) -> String {
    let lent = if shown {
        "The person can end the loan at any time. Look with device_look."
    } else {
        "Your session is not in front of the person, so they do not see the device yet. Look with device_look; device_act works once they go there."
    };
    let installs = match id {
        DeviceId::Simulator(_) => "Install and start your app from your own shell, by the udid.",
        DeviceId::Emulator(_) => {
            "Install and start your app from your own shell, with the SDK's adb: `adb devices` lists the serials, and `adb -s SERIAL emu avd name` says whose each is."
        }
    };
    format!("{lent} {installs}")
}

/// The question whether to lend `device`, of `system`, an `android` one or not and as `power` says, to the
/// session `name` that asks for it (the author, 2026-12-31 and, of an Android one, 2027-01-01). No word of the
/// agent's is in it.
pub(super) fn question(
    name: &str,
    (device, system): (&str, &str),
    (android, power): (bool, Power),
) -> String {
    let asks = match power {
        Power::On => "is on. Show it and lend it?",
        Power::Booting => "is turning on. Show it and lend it?",
        Power::Off => "is off. Turn it on, show it and lend it?",
    };
    let memory = match power {
        Power::Off if android => " On, it takes about 5 GB of memory.",
        _ => "",
    };
    let acts = if android {
        "presses Home, Back and Recents and scrolls there as you"
    } else {
        "taps and types there as you, in password fields too"
    };
    format!(
        "{name} asks for {device} ({system}), which {asks}{memory} Until you end the loan, it \
         sees all the device shows: accounts signed in there and what you type there, also while its window \
         is not shown. With A it also {acts}, while its window is shown, and oso does not ask before each act."
    )
}

#[cfg(test)]
mod tests {
    use super::super::super::which::{AvdId, DeviceId, Power, Udid};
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
            let says = question("fix-login", ("iPhone 17", "iOS 26.5"), (false, power));
            let wanted = format!("fix-login asks for iPhone 17 (iOS 26.5), which {asks}");
            assert!(says.starts_with(&wanted), "{says}");
        }
    }

    /// The author's words (2027-01-01).
    #[test]
    fn the_question_about_an_emulator_promises_what_there_is_and_says_what_it_takes() {
        let says = |power| question("fix-login", ("Pixel 9", "Android 16"), (true, power));
        let rest = " Until you end the loan, it sees all the device shows: accounts signed in there and \
                    what you type there, also while its window is not shown. With A it also presses Home, Back \
                    and Recents and scrolls there as you, while its window is shown, and oso does not ask before \
                    each act.";
        for (power, asks) in [
            (
                Power::Off,
                "is off. Turn it on, show it and lend it? On, it takes about 5 GB of memory.",
            ),
            (Power::Booting, "is turning on. Show it and lend it?"),
            (Power::On, "is on. Show it and lend it?"),
        ] {
            let wanted = format!("fix-login asks for Pixel 9 (Android 16), which {asks}{rest}");
            assert_eq!(says(power), wanted);
        }
    }

    #[test]
    fn an_emulator_is_named_as_a_simulator_is_and_one_of_each_kind_are_two() {
        let pixel = |id: &str, name: &str| Device {
            id: DeviceId::Emulator(AvdId::parse(id).unwrap()),
            ..device('F', name, "Android 16")
        };
        let free = [
            device('A', "Mine", "iOS 26.5"),
            pixel("Pixel_9", "Pixel 9"),
            pixel("Mine", "Mine"),
        ];
        let id = |wanted: &str| pick(Some(wanted), &free, &[]).map(|found| found.id);
        for named in ["Pixel 9", "Pixel 9 [Android 16]", "Pixel_9"] {
            assert_eq!(id(named), Ok(free[1].id.clone()), "{named}");
        }
        assert_eq!(id("Mine"), Err(TWO), "an ID beside a name");
        assert_eq!(id("Mine [iOS 26.5]"), Ok(free[0].id.clone()));
        assert_eq!(id("Mine [Android 16]"), Ok(free[2].id.clone()));
        let proposed = ["Pixel_9".to_owned()];
        assert_eq!(pick(None, &free, &proposed), Ok(free[1].clone()));
        assert_eq!(id_called(&free[0].id), "udid");
        assert_eq!(id_called(&free[1].id), "avd");
    }
}
