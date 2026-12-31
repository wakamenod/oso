//! Tests of what `[flutter]` says besides its SDK (ADR 0343).
//!
//! Must not depend on: `app`, `dispatch` or the file system.

use super::{Fixture, messages};

#[test]
fn flutter_s_device_is_an_id_or_a_name() {
    let f = Fixture::new();
    let device = |text: &str| {
        let loaded = f.parse(text);
        let said = messages(&loaded).len();
        (loaded.settings.flutter.device, said)
    };
    let given = device("[flutter]\ndevice = \"iPhone 16\"\n");
    assert_eq!(given, (Some("iPhone 16".to_owned()), 0));
    assert_eq!(device("[flutter]\ndevice = \" \"\n"), (None, 1));
    assert_eq!(device("[flutter]\ndevice = 3\n"), (None, 1));
}

#[test]
fn a_save_reloads_the_app_unless_the_file_says_not() {
    let f = Fixture::new();
    let on = |text: &str| {
        let loaded = f.parse(text);
        let said = messages(&loaded).len();
        (loaded.settings.flutter.reloads_on_save(), said)
    };
    assert_eq!(on(""), (true, 0));
    assert_eq!(on("[flutter]\nreload-on-save = false\n"), (false, 0));
    assert_eq!(on("[flutter]\nreload-on-save = true\n"), (true, 0));
    assert_eq!(on("[flutter]\nreload-on-save = \"no\"\n"), (true, 1));
}

/// `[flutter] env` names variables, never values, and is Flutter's tool's alone.
#[test]
fn flutter_s_env_is_names() {
    let f = Fixture::new();
    let env = |text: &str| {
        let loaded = f.parse(text);
        let said = messages(&loaded).len();
        (loaded.settings.flutter.env, said)
    };
    let given = env("[flutter]\nenv = [\"HTTPS_PROXY\"]\n");
    assert_eq!(given, (vec!["HTTPS_PROXY".to_owned()], 0));
    assert_eq!(env("[flutter]\nenv = [\"A=b\"]\n"), (Vec::new(), 1));
}
