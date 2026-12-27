//! `[lsp.inlay-hints]` (ADR 0369): whether inlay hints show when oso starts, and in which modes.
//!
//! Must not depend on: `app`, `dispatch` or the file system, as `[lsp]`'s parsing.

use oso_core::editor::HintSettings;
use toml::Spanned;
use toml::de::DeValue;

use super::super::problems::Found;
use super::super::settings::switch;
use super::super::{table, unknown};

const TABLE: &str = "[lsp.inlay-hints]";

/// The table: `show`, off unless set, and `modes`, every mode unless set.
pub(super) fn inlay_hints(value: &Spanned<DeValue<'_>>, found: &mut Found) -> HintSettings {
    let mut hints = HintSettings::default();
    let Some(entries) = table(value, TABLE, found) else {
        return hints;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "show" => hints.show = switch(value, TABLE, "show", found).unwrap_or_default(),
            "modes" => hints.modes = super::modes(value, TABLE, found),
            other => unknown(found, name.span().start, other, TABLE),
        }
    }
    hints
}
