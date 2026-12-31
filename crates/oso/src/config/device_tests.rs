//! Tests of `[device]`.
//!
//! Must not depend on: `app` or the file system.

use super::tests::{Fixture, messages};

#[test]
fn the_android_sdk_is_an_absolute_path_or_one_under_home() {
    let f = Fixture::new();
    let read = |value: &str| {
        let loaded = f.parse(&format!("[device]\nandroid-sdk = {value}\n"));
        let said = messages(&loaded).len();
        (loaded.settings.device.android_sdk, said)
    };
    assert_eq!(read("\"~/sdk\""), (Some("~/sdk".into()), 0));
    assert_eq!(read("\"sdk\""), (None, 1));
    assert_eq!(read("3"), (None, 1));
}
