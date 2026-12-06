//! The file's `[org]` table: `startup-indented`, whether an Org buffer opens with its lines
//! drawn after line prefixes (`org-startup-indented`, ADR 0237). Off unless set, as in Org; a
//! file's `#+STARTUP: indent` or `noindent` wins.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting, and when, is the caller's.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::Found;
use super::settings::switch;
use super::{table, unknown};

/// `[org]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Org {
    /// `startup-indented`: whether an Org buffer opens with `org-indent-mode` on.
    pub startup_indented: Option<bool>,
}

/// `[org]`.
pub(super) fn org(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Org {
    let mut org = Org::default();
    let Some(entries) = table(value, "[org]", found) else {
        return org;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "startup-indented" => {
                org.startup_indented = switch(value, "[org]", "startup-indented", found);
            }
            other => unknown(found, name.span().start, other, "[org]"),
        }
    }
    org
}
