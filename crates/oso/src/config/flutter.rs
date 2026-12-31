//! `[flutter]`: the SDK that Dart's language server and Flutter's tool come from (ADR 0343, Which
//! SDK), the device an app runs on when none was chosen, whether a save reloads the app, and more
//! variables the tool gets. Only the person's own configuration says this; nothing
//! is looked at on disk here.
//!
//! Must not depend on: `app` or the file system.

use toml::Spanned;
use toml::de::DeValue;

use super::paths::user_path;
use super::problems::Found;
use super::sessions::env_names;
use super::settings::switch;
use super::{table, type_name, unknown};

/// The longest path `sdk` takes, in bytes.
const MAX_PATH: usize = 4096;
/// The longest id or name `device` takes, in bytes.
const MAX_DEVICE: usize = 256;

/// `[flutter]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flutter {
    /// `sdk`: the Flutter SDK's directory, absolute or `~/…`, as written; else oso finds one.
    pub sdk: Option<String>,
    /// `device`: the id or the name of the device for a package that none was chosen for.
    pub device: Option<String>,
    /// `env`: more variables of oso's that Flutter's tool gets, by name.
    pub env: Vec<String>,
    /// `reload-on-save`: whether the person's save reloads the app that runs, if the file says.
    pub reload_on_save: Option<bool>,
}

impl Flutter {
    /// Whether the person's save of a Dart file reloads its package's app: on unless the file says.
    pub fn reloads_on_save(&self) -> bool {
        self.reload_on_save.unwrap_or(true)
    }
}

/// `device`: a device's id or name, of characters a person can read.
fn device(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<String> {
    let at = value.span().start;
    let DeValue::String(device) = value.get_ref() else {
        let given = type_name(value.get_ref());
        found.at(
            at,
            format_args!("[flutter] device takes a device's id or name, not {given}"),
        );
        return None;
    };
    let device = device.trim();
    if device.is_empty() || device.len() > MAX_DEVICE || device.contains(char::is_control) {
        found.at(
            at,
            format_args!("[flutter] device takes a device's id or name of 1 to {MAX_DEVICE} bytes"),
        );
        return None;
    }
    Some(device.to_owned())
}

/// `[flutter]`.
pub(super) fn flutter(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Flutter {
    const TABLE: &str = "[flutter]";
    let mut flutter = Flutter::default();
    let Some(entries) = table(value, TABLE, found) else {
        return flutter;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "sdk" => {
                flutter.sdk = user_path(value, "[flutter] sdk", "a directory's", MAX_PATH, found);
            }
            "device" => flutter.device = device(value, found),
            "env" => flutter.env = env_names(value, TABLE, found),
            "reload-on-save" => {
                flutter.reload_on_save = switch(value, TABLE, "reload-on-save", found);
            }
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    flutter
}
