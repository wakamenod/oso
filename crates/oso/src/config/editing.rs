//! The file's `[editing]` table: `auto-pair`, whether typed brackets and quotes go in pairs at
//! start (`electric-pair-mode`, ADR 0218).
//!
//! Must not depend on: `app` or `dispatch`; applying a setting, and when, is the caller's.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::Found;
use super::settings::switch;
use super::{table, unknown};

/// `[editing]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Editing {
    /// `auto-pair`: whether typed brackets and quotes go in pairs, at start.
    pub auto_pair: Option<bool>,
}

/// `[editing]`.
pub(super) fn editing(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Editing {
    let mut editing = Editing::default();
    let Some(entries) = table(value, "[editing]", found) else {
        return editing;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "auto-pair" => editing.auto_pair = switch(value, "[editing]", "auto-pair", found),
            other => unknown(found, name.span().start, other, "[editing]"),
        }
    }
    editing
}
