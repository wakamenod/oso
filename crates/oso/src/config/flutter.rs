//! `[flutter]`: the SDK that Dart's language server comes from (ADR 0343, Which SDK). Only the
//! person's own configuration says this; nothing is looked at on disk here.
//!
//! Must not depend on: `app` or the file system.

use toml::Spanned;
use toml::de::DeValue;

use super::paths::user_path;
use super::problems::Found;
use super::{table, unknown};

/// The longest path `sdk` takes, in bytes.
const MAX_PATH: usize = 4096;

/// `[flutter]`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Flutter {
    /// `sdk`: the Flutter SDK's directory, absolute or `~/…`, as written; else oso finds one.
    pub sdk: Option<String>,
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
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    flutter
}
