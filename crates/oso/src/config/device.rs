//! `[device]`: the Android SDK whose emulators the device pane shows (ADR 0380). Only the person's own
//! configuration says this; nothing is looked at on disk here.
//!
//! Must not depend on: `app` or the file system.

use toml::Spanned;
use toml::de::DeValue;

use super::paths::user_path;
use super::problems::Found;
use super::{table, unknown};

/// The longest path `android-sdk` takes, in bytes.
const MAX_PATH: usize = 4096;

/// `[device]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Device {
    /// `android-sdk`: the SDK's directory, absolute or `~/…`, as written; else oso finds one.
    pub android_sdk: Option<String>,
}

/// `[device]`.
pub(super) fn device(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Device {
    const TABLE: &str = "[device]";
    let mut device = Device::default();
    let Some(entries) = table(value, TABLE, found) else {
        return device;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "android-sdk" => {
                let label = "[device] android-sdk";
                device.android_sdk = user_path(value, label, "a directory's", MAX_PATH, found);
            }
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    device
}
