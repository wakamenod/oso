//! The file's `[org]` table: `startup-indented`, whether an Org buffer opens with its lines
//! drawn after line prefixes (`org-startup-indented`, ADR 0237), off unless set, as in Org, a
//! file's `#+STARTUP: indent` or `noindent` winning; and `modern`, whether it opens with its
//! stars and bullets drawn as glyphs (`global-org-modern-mode`, ADR 0240), off unless set, as
//! in Emacs without org-modern.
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
    /// `modern`: whether an Org buffer opens with `org-modern-mode` on.
    pub modern: Option<bool>,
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
            "modern" => org.modern = switch(value, "[org]", "modern", found),
            other => unknown(found, name.span().start, other, "[org]"),
        }
    }
    org
}
