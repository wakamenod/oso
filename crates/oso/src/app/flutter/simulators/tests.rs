//! The rows of devices, simulators and emulators, each told apart, and the simulator meant by an
//! id or a name.
//!
//! Must not depend on: the daemon, `simctl` or the window.

use super::*;

fn simulator(id: &str, name: &str, system: &str, on: bool) -> Simulator {
    Simulator {
        id: id.into(),
        name: name.into(),
        system: system.into(),
        on,
        android: false,
    }
}

fn pixel(on: bool) -> Simulator {
    Simulator {
        android: true,
        ..simulator("Pixel_9", "Pixel 9", "Android 16", on)
    }
}

/// What Flutter lists of an emulator that is on.
fn serial(id: &str, avd: &str) -> Device {
    Device {
        id: id.into(),
        name: "sdk gphone64 arm64".into(),
        platform: "android-arm64".into(),
        emulator: Some(avd.into()),
    }
}

fn androids(id: &str, name: &str) -> Emulator {
    Emulator {
        id: id.into(),
        name: name.into(),
        platform: "android".into(),
    }
}

fn known(list: Vec<Simulator>, look: Look) -> Simulators {
    Simulators {
        list,
        look,
        ..Simulators::default()
    }
}

fn device(id: &str, name: &str) -> Device {
    Device {
        id: id.into(),
        name: name.into(),
        platform: "ios".into(),
        emulator: Some(EMULATOR.into()),
    }
}

fn flutters() -> [Emulator; 1] {
    [Emulator {
        id: EMULATOR.into(),
        name: "iOS Simulator".into(),
        platform: "ios".into(),
    }]
}

fn texts(rows: &[Row]) -> Vec<(&str, &str)> {
    rows.iter().map(|row| (&*row.text, &*row.note)).collect()
}

#[test]
fn simulators_that_are_off_stand_for_flutters_one_row() {
    let list = vec![
        simulator("a", "iPhone 17", "iOS 26.5", true),
        simulator("b", "iPhone 17", "iOS 26.2", false),
        simulator("c", "iPad mini", "iOS 26.5", false),
    ];
    let rows = rows(
        &[device("a", "iPhone 17")],
        &flutters(),
        &known(list, Look::Told),
    );
    assert_eq!(
        texts(&rows),
        [
            ("iPhone 17  [iOS 26.5]", "ios"),
            ("iPhone 17  [iOS 26.2]", "iOS 26.2 simulator, off"),
            ("iPad mini", "iOS 26.5 simulator, off"),
        ]
    );
}

#[test]
fn one_that_went_off_a_moment_ago_is_off_though_flutter_lists_it() {
    let phone = device("a", "iPhone 17");
    let list = vec![simulator("a", "iPhone 17", "iOS 26.5", false)];
    let off = known(list.clone(), Look::Told);
    assert!(!off.is_on(&phone));
    let rows = rows(std::slice::from_ref(&phone), &flutters(), &off);
    assert_eq!(texts(&rows), [("iPhone 17", "iOS 26.5 simulator, off")]);
    // Nothing is run on one before `simctl` said how it is; another device waits for nothing.
    assert!(!known(list, Look::Asked).is_on(&phone));
    assert!(known(Vec::new(), Look::Told).is_on(&phone));
    let mac = Device {
        emulator: None,
        ..device("macos", "macOS")
    };
    assert!(known(Vec::new(), Look::Unasked).is_on(&mac));
}

#[test]
fn flutters_row_shows_only_when_no_simulator_is_known_and_none_is_on_its_way() {
    let shown = |look| texts(&rows(&[], &flutters(), &known(Vec::new(), look))).len();
    assert_eq!(shown(Look::Unasked), 1);
    assert_eq!(shown(Look::Asked), 0, "it would go again at once");
    assert_eq!(shown(Look::Told), 1, "simctl failed, or there is none");
}

#[test]
fn two_of_one_name_and_system_say_their_ids() {
    let list = vec![
        simulator("a", "Mine", "iOS 26.5", false),
        simulator("b", "Mine", "iOS 26.5", false),
    ];
    let rows = rows(&[], &[], &known(list, Look::Told));
    let texts: Vec<&str> = rows.iter().map(|row| &*row.text).collect();
    assert_eq!(texts, ["Mine  [iOS 26.5]  [a]", "Mine  [iOS 26.5]  [b]"]);
}

#[test]
fn a_simulator_is_meant_by_its_id_or_by_a_name_that_one_alone_has() {
    let list = [
        simulator("a", "iPhone 17", "iOS 26.5", false),
        simulator("b", "iPhone 17", "iOS 26.2", false),
        simulator("c", "iPad mini", "iOS 26.5", false),
    ];
    let id = |wanted: Wanted<'_>| meant(wanted, &list).map(|of| of.id.as_str());
    let kept = |id: &str, name: &str| Chosen {
        id: id.into(),
        name: name.into(),
    };
    let (there, gone) = (kept("b", "iPhone 17"), kept("gone", "iPad mini"));
    assert_eq!(id(Wanted::Kept(&there)), Some("b"));
    assert_eq!(id(Wanted::Kept(&gone)), None);
    assert_eq!(id(Wanted::Named("a")), Some("a"));
    assert_eq!(id(Wanted::Named("iPad mini")), Some("c"));
    assert_eq!(id(Wanted::Named("iPhone 17")), None, "which one?");
    assert_eq!(id(Wanted::Pane(&list[2])), Some("c"));
    assert_eq!(id(Wanted::Only), None);
}

#[test]
fn the_device_kept_comes_before_the_one_named_and_the_panes() {
    let kept = Chosen {
        id: "a".into(),
        name: "A".into(),
    };
    let pane = simulator("b", "B", "iOS 26.5", true);
    let all = (Some(&kept), Some("macos"), Some(&pane));
    assert_eq!(wanted(all.0, all.1, all.2), Wanted::Kept(&kept));
    assert_eq!(wanted(None, all.1, all.2), Wanted::Named("macos"));
    assert_eq!(wanted(None, None, all.2), Wanted::Pane(&pane));
    assert_eq!(wanted(None, None, None), Wanted::Only);
}

#[test]
fn an_android_emulator_has_one_row_by_its_name_whether_it_is_on_or_off() {
    let flutters = [androids("Pixel_9", "Pixel 9"), androids("Old", "Old one")];
    let row = |rows: &[Row], at: usize| (rows[at].text.clone(), rows[at].note.clone());
    let off = rows(&[], &flutters, &known(vec![pixel(false)], Look::Told));
    assert_eq!(
        texts(&off),
        [
            ("Pixel 9", "Android 16 emulator, off"),
            // One that oso does not know is Flutter's to start.
            ("Old one", "android emulator, not running"),
        ]
    );
    assert_eq!(off[0].pick, Pick::Simulator(pixel(false)));
    // While it is on, it goes by its own ID and not by the serial, also if oso cannot reach it.
    let its = serial("emulator-5554", "Pixel_9");
    for on in [true, false] {
        let list = known(vec![pixel(on)], Look::Told);
        assert!(list.is_on(&its));
        let on = rows(std::slice::from_ref(&its), &flutters, &list);
        assert_eq!(
            row(&on, 0),
            ("Pixel 9".into(), "Android 16 emulator, on".into())
        );
        let kept = Chosen {
            id: "Pixel_9".into(),
            name: "Pixel 9".into(),
        };
        assert_eq!(on[0].pick, Pick::Device(kept));
        assert_eq!(on.len(), 2);
    }
    // On, and not listed yet: it is waited for.
    let soon = rows(&[], &flutters, &known(vec![pixel(true)], Look::Told));
    assert_eq!(soon[0].note, "Android 16 emulator, on");
    assert_eq!(soon[0].pick, Pick::Simulator(pixel(true)));
}

#[test]
fn flutters_row_of_an_emulator_waits_until_oso_said_which_it_knows() {
    let flutters = [androids("Pixel_9", "Pixel 9")];
    let shown = |look| texts(&rows(&[], &flutters, &known(Vec::new(), look))).len();
    assert_eq!(shown(Look::Asked), 0, "chosen, it would open a window");
    assert_eq!(shown(Look::Told), 1, "there is no SDK that oso finds");
}

#[test]
fn a_simulator_and_an_emulator_of_one_id_are_two() {
    let phone = simulator("Pixel_9", "iPhone", "iOS 26.5", true);
    let its = serial("emulator-5554", "Pixel_9");
    assert!(pixel(true).is(&its));
    assert!(!phone.is(&its));
    assert!(phone.is(&device("Pixel_9", "iPhone")));
    assert!(!pixel(true).is(&device("Pixel_9", "iPhone")));
}

#[test]
fn an_emulator_that_was_on_and_went_off_is_off_though_flutter_lists_it() {
    let its = serial("emulator-5554", "Pixel_9");
    let mut simulators = known(vec![pixel(false)], Look::Told);
    assert!(simulators.is_on(&its), "oso may not reach it");
    simulators.note_on(&pixel(true));
    assert!(!simulators.is_on(&its));
    let shown = rows(std::slice::from_ref(&its), &[], &simulators);
    assert_eq!(texts(&shown), [("Pixel 9", "Android 16 emulator, off")]);
    simulators.list = vec![pixel(true)];
    assert!(simulators.is_on(&its));
    simulators.ask_again();
    assert!(!simulators.is_on(&its), "nothing is run before oso looked");
}
