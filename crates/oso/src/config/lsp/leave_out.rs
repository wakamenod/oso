//! `[lsp.servers.<name>.leave-out]` (ADR 0372): the codes of the server's diagnostics that oso leaves
//! out, by mode. A mode's list takes the place of oso's own, and an empty one leaves nothing out.
//!
//! Must not depend on: `app`, `dispatch` or the file system, as `[lsp]`'s parsing.

use oso_core::buffer::Mode;
use toml::Spanned;
use toml::de::DeValue;

use super::super::modes::{MODES, server_mode_names};
use super::super::problems::Found;
use super::super::table;

/// The most codes a mode takes, and the longest, in bytes.
pub(in crate::config) const MAX_CODES: usize = 32;
pub(in crate::config) const MAX_CODE: usize = 128;

/// The table: a mode's name and its codes. An entry that does not read is reported and skipped.
pub(super) fn leave_out(
    value: &Spanned<DeValue<'_>>,
    label: &str,
    found: &mut Found,
) -> Vec<(Mode, Vec<String>)> {
    let label = format!("{label} leave-out");
    let mut kept = Vec::new();
    for (name, value) in table(value, &label, found).into_iter().flatten() {
        let mode = (MODES.iter())
            .find(|(known, mode)| *known == name.get_ref().as_ref() && *mode != Mode::Fundamental);
        match (mode, codes(value.get_ref())) {
            (Some((_, mode)), Some(codes)) => kept.push((*mode, codes)),
            (None, _) => found.at(
                name.span().start,
                format_args!("{label} takes {}, skipped", server_mode_names()),
            ),
            (Some((name, _)), None) => found.at(
                value.span().start,
                format_args!(
                    "{label} {name} takes a list of at most {MAX_CODES} codes, each of 1 to \
                     {MAX_CODE} bytes, skipped"
                ),
            ),
        }
    }
    kept
}

fn codes(value: &DeValue<'_>) -> Option<Vec<String>> {
    let DeValue::Array(codes) = value else {
        return None;
    };
    if codes.len() > MAX_CODES {
        return None;
    }
    (codes.iter())
        .map(|code| match code.get_ref() {
            DeValue::String(code) if (1..=MAX_CODE).contains(&code.len()) => Some(code.to_string()),
            _ => None,
        })
        .collect()
}
