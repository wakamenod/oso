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
