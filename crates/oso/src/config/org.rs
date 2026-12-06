//! The file's `[org]` table: `startup-indented`, whether an Org buffer opens with its lines
//! drawn after line prefixes (`org-startup-indented`, ADR 0237), off unless set, as in Org, a
//! file's `#+STARTUP: indent` or `noindent` winning; and `modern`, whether it opens with its
//! stars and bullets drawn as glyphs (`global-org-modern-mode`, ADR 0240), off unless set, as
//! in Emacs without org-modern; and `src-content-indentation`, the columns a src block's code
//! is indented past the block (`org-src-content-indentation`, ADR 0242), 2 unless set, as in
//! Org; and what an Org buffer hides of its markup (ADR 0244): `hide-emphasis-markers`
//! (`org-hide-emphasis-markers`), off unless set, and `link-descriptive`
//! (`org-link-descriptive`), on unless set, as in Org.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting, and when, is the caller's.

use toml::Spanned;
use toml::de::DeValue;

use super::indentation::shown;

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
    /// `src-content-indentation`: the columns a src block's code is indented past the block.
    pub src_content_indentation: Option<usize>,
    /// `hide-emphasis-markers`: whether emphasis's markers are hidden.
    pub hide_emphasis_markers: Option<bool>,
    /// `link-descriptive`: whether a link shows its description, or its target, in its place.
    pub link_descriptive: Option<bool>,
}

/// The most columns `src-content-indentation` takes.
const MOST_CONTENT_INDENTATION: usize = 8;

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
            "src-content-indentation" => {
                org.src_content_indentation = content_indentation(value, found);
            }
            "hide-emphasis-markers" => {
                org.hide_emphasis_markers = switch(value, "[org]", "hide-emphasis-markers", found);
            }
            "link-descriptive" => {
                org.link_descriptive = switch(value, "[org]", "link-descriptive", found);
            }
            other => unknown(found, name.span().start, other, "[org]"),
        }
    }
    org
}

/// `src-content-indentation`: a whole number of columns from 0 to 8.
fn content_indentation(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<usize> {
    let parsed = match value.get_ref() {
        DeValue::Integer(integer) if integer.radix() == 10 => {
            integer.as_str().replace('_', "").parse::<usize>().ok()
        }
        _ => None,
    };
    let valid = parsed.filter(|&columns| columns <= MOST_CONTENT_INDENTATION);
    if valid.is_none() {
        found.at(
            value.span().start,
            format_args!(
                "[org] src-content-indentation takes a number from 0 to \
                 {MOST_CONTENT_INDENTATION}, not {}",
                shown(value.get_ref())
            ),
        );
    }
    valid
}
