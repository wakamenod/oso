//! Tests of the calls in a set of oso's own, against a script that only notes them.
//!
//! Must not depend on: Xcode or a real simulator.

use std::fs;

use super::super::tests::{LONG as TEST_LONG, Scratch, phone};
use super::*;

/// As `simctl list -j runtimes available` gives them, cut to what is read.
const RUNTIMES: &str = r#"{"runtimes":[
 {"platform":"iOS","name":"iOS 26.5","identifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-5","isAvailable":true,"supportedDeviceTypes":[
  {"name":"iPhone 18 Pro","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-18-Pro"},
  {"name":"iPhone 17e","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17e"},
  {"name":"iPhone 9","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-9"},
  {"name":"iPhone 17","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17"},
  {"name":"iPad (A16)","identifier":"com.apple.CoreSimulator.SimDeviceType.iPad-A16"}]},
 {"platform":"iOS","name":"iOS 26.10","identifier":"com.apple.CoreSimulator.SimRuntime.iOS-26-10","isAvailable":true,"supportedDeviceTypes":[
  {"name":"iPhone 17","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17"},
  {"name":"iPhone 99","identifier":"--set"}]},
 {"platform":"iOS","name":"iOS 27.0","identifier":"com.apple.CoreSimulator.SimRuntime.iOS-27-0","isAvailable":false,"supportedDeviceTypes":[
  {"name":"iPhone 18","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-18"}]},
 {"platform":"watchOS","name":"watchOS 28.0","identifier":"com.apple.CoreSimulator.SimRuntime.watchOS-28-0","isAvailable":true,"supportedDeviceTypes":[
  {"name":"iPhone 18","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-18"}]}]}"#;

#[test]
fn the_newest_is_the_plain_iphone_of_the_newest_ios_that_can_be_used() {
    let newest = |list: &str| models(list.as_bytes()).into_iter().max_by_key(Model::plain);
    let model = newest(RUNTIMES).unwrap();
    assert_eq!(
        (model.name.as_str(), model.system.as_str()),
        ("iPhone 17", "iOS 26.10")
    );
    assert!(model.kind.ends_with(".iPhone-17"), "{}", model.kind);
    assert!(model.runtime.ends_with(".iOS-26-10"), "{}", model.runtime);
    for none in ["", "{}", r#"{"runtimes":[]}"#] {
        assert_eq!(newest(none), None, "{none}");
    }
}

/// iPhones by the number in their name, those with none last, and then the iPads as they come. A second one that has
/// more memory, and what is no plain word, are not offered.
#[test]
fn the_iphones_of_the_newest_ios_are_listed_by_number_and_then_the_ipads() {
    let list = r#"{"runtimes":[{"platform":"iOS","name":"iOS 26.5","identifier":"R","supportedDeviceTypes":[
        {"name":"iPhone SE (3rd generation)","identifier":"SE"},{"name":"iPhone 9","identifier":"A"},
        {"name":"iPad Pro 11-inch (M5) (16GB)","identifier":"T"},{"name":"iPad Pro 11-inch (M5)","identifier":"P"},
        {"name":"iPhone 17 Pro","identifier":"B"},{"name":"iPad (A16)","identifier":"C"},
        {"name":"iPhone 17","identifier":"D"},{"name":"iPhone 99","identifier":"-x"}]}]}"#;
    let names: Vec<_> = (models(list.as_bytes()).into_iter())
        .map(|model| model.name)
        .collect();
    assert_eq!(
        names,
        [
            "iPhone 17 Pro",
            "iPhone 17",
            "iPhone 9",
            "iPhone SE (3rd generation)",
            "iPad Pro 11-inch (M5)",
            "iPad (A16)"
        ]
    );
}

#[test]
fn a_device_in_the_set_is_known_by_its_kind() {
    let list = r#"{"devices":{"R":[{"udid":"0A1B2C3D-0000-4000-8000-00000000000A","name":"one","state":"Shutdown",
        "deviceTypeIdentifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17"}]}}"#;
    let all = made(list.as_bytes()).unwrap();
    let is_a = |name: &str| {
        let known = r#"{"runtimes":[{"platform":"iOS","name":"iOS 26.5","identifier":"R","supportedDeviceTypes":[
            {"name":"iPhone 17","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17"},
            {"name":"iPhone 17e","identifier":"com.apple.CoreSimulator.SimDeviceType.iPhone-17e"}]}]}"#;
        let models = models(known.as_bytes());
        let model = models.iter().find(|model| model.name == name).unwrap();
        all[0].is_a(model)
    };
    assert!(is_a("iPhone 17"));
    assert!(!is_a("iPhone 17e"), "its name begins the same");
}

#[test]
fn every_call_names_the_set_first() {
    let udid = phone().as_str().to_owned();
    let script = format!(
        "echo \"$*\" >> \"$0.log\"\ncase \"$*\" in\n*runtimes*) cat \"$0.runtimes\";;\n\
         *devices*) echo '{{\"devices\":{{}}}}';;\n*create*) echo 'A warning'; echo {udid};;\nesac\n"
    );
    let scratch = Scratch::new("own-set", &script);
    fs::write(scratch.0.join("fake.runtimes"), RUNTIMES).unwrap();
    let set = OwnSet::at(scratch.simctl(TEST_LONG), "/its own/set".into());
    let handle = Handle::default();
    let model = set.newest(&handle).unwrap().unwrap();
    assert_eq!(set.devices(&handle), Ok(Vec::new()));
    let made = set.create("oso previews", &model, &handle).unwrap();
    assert_eq!(made, phone());
    set.start(&made, &handle).unwrap();
    set.wait(&made, &handle).unwrap();
    set.set_text_size(&made, true, &handle).unwrap();
    set.set_text_size(&made, false, &handle).unwrap();
    set.shut_down(&made, &handle).unwrap();
    set.delete(&made, &handle).unwrap();
    let log = fs::read_to_string(scratch.0.join("fake.log")).unwrap();
    let said: Vec<_> = (log.lines())
        .map(|line| line.strip_prefix("--set /its own/set ").expect(line))
        .collect();
    let create = "create oso previews com.apple.CoreSimulator.SimDeviceType.iPhone-17 \
                  com.apple.CoreSimulator.SimRuntime.iOS-26-10";
    assert_eq!(
        said,
        [
            "list -j runtimes available".to_owned(),
            "list -j devices".to_owned(),
            create.to_owned(),
            format!("boot {udid}"),
            format!("bootstatus {udid}"),
            format!("ui {udid} content_size accessibility-extra-extra-extra-large"),
            format!("ui {udid} content_size large"),
            format!("shutdown {udid}"),
            format!("delete {udid}"),
        ]
    );
}

#[test]
fn a_making_that_fails_or_names_no_device_says_so() {
    for (name, script, said) in [
        (
            "own-refused",
            "echo 'Invalid runtime' >&2\nexit 1\n",
            "Invalid runtime",
        ),
        (
            "own-silent",
            "echo done\n",
            "simctl did not say which simulator it made",
        ),
    ] {
        let scratch = Scratch::new(name, script);
        let set = OwnSet::at(scratch.simctl(TEST_LONG), "/set".into());
        let model = models(RUNTIMES.as_bytes()).remove(0);
        let made = set.create("one", &model, &Handle::default());
        assert_eq!(made, Err(Failed::Said(said.into())));
    }
}

/// One whose system is gone still takes room: the set tells of it, the person's list does not.
#[test]
fn a_device_whose_system_is_gone_is_in_the_sets_list() {
    let list = r#"{"devices":{"com.apple.CoreSimulator.SimRuntime.iOS-26-5":[
        {"udid":"0A1B2C3D-0000-4000-8000-00000000000A","name":"one","state":"Shutdown","isAvailable":false}]}}"#;
    let scratch = Scratch::new("own-gone", "cat \"$0.list\"\n");
    fs::write(scratch.0.join("fake.list"), list).unwrap();
    let handle = Handle::default();
    assert_eq!(scratch.simctl(TEST_LONG).list(&handle), Ok(Vec::new()));
    let set = OwnSet::at(scratch.simctl(TEST_LONG), "/set".into());
    let devices = set.devices(&handle).unwrap();
    let said: Vec<_> = (devices.iter())
        .map(|made| (&made.device.udid, made.usable))
        .collect();
    assert_eq!(said, [(&phone(), false)]);
}
