//! The prompt's rows: devices, then the emulators not running, each told apart.
//!
//! Must not depend on: the daemon or the window.

use super::*;

fn device(id: &str, name: &str, emulator: Option<&str>) -> Device {
    Device {
        id: id.into(),
        name: name.into(),
        platform: "android-arm64".into(),
        emulator: emulator.map(str::to_owned),
    }
}

fn emulator(id: &str, name: &str) -> Emulator {
    Emulator {
        id: id.into(),
        name: name.into(),
        platform: "android".into(),
    }
}

fn texts(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter().map(|row| (&*row.text, &*row.note)).collect()
}

#[test]
fn an_emulator_that_runs_is_its_device_alone() {
    let devices = [device("emulator-5554", "sdk gphone", Some("Pixel_8"))];
    let emulators = [emulator("Pixel_8", "Pixel 8"), emulator("Tablet", "Tablet")];
    let rows = rows(&devices, &emulators, &Simulators::default());
    assert_eq!(
        texts(&rows),
        [
            ("sdk gphone", "android-arm64"),
            ("Tablet", "android emulator, not running")
        ]
    );
    assert_eq!(
        rows[1].pick,
        Pick::Emulator {
            id: "Tablet".into(),
            name: "Tablet".into()
        }
    );
}

#[test]
fn rows_with_the_same_name_say_their_ids() {
    let devices = [
        device("a", "iPhone 16", None),
        device("b", "iPhone 16", None),
        device("c", "macOS", None),
        // One that names itself as another reads.
        device("d", "iPhone 16  [a]", None),
    ];
    let rows = rows(&devices, &[], &Simulators::default());
    let texts: Vec<&str> = rows.iter().map(|row| &*row.text).collect();
    assert_eq!(texts, ["iPhone 16  [a]", "iPhone 16  [b]", "macOS"]);
    let Pick::Device(first) = &rows[0].pick else {
        panic!("a device");
    };
    assert_eq!((&*first.id, &*first.name), ("a", "iPhone 16"));
}
