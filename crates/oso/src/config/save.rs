//! `[save]`: what a save does besides writing, whitespace cleanup (ADR 0113), reindenting
//! (ADR 0216) and formatting (ADR 0343). Each is `None` where the file leaves it out or gives a bad value, so the caller
//! keeps its own.
//!
//! Must not depend on: `app` or `dispatch`; applying a setting, and when, is the caller's
//! (ADR 0108's "Settings and run-time choices").

use oso_core::buffer::Mode;
use oso_core::editor::{IndentOnSave, TrimOnSave};
use toml::Spanned;
use toml::de::DeValue;

use super::modes::{MODES, server_mode_names};
use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

/// `[save]`: what a save does besides writing (ADR 0113, ADR 0216, ADR 0343).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Save {
    /// `trim-whitespace`: `true` cleans the lines edited since the file was read or saved,
    /// `"all"` the whole buffer.
    pub trim_whitespace: Option<TrimOnSave>,
    /// `indent`: `true` reindents the lines edited since the file was read or saved, `"all"`
    /// every line, by the mode's rules.
    pub indent: Option<IndentOnSave>,
    /// `format`: the modes whose language server formats a buffer before it is written.
    pub format: Option<Vec<Mode>>,
}

/// `[save]`.
pub(super) fn save(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Save {
    let mut save = Save::default();
    let Some(entries) = table(value, "[save]", found) else {
        return save;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "trim-whitespace" => {
                let values = [TrimOnSave::Off, TrimOnSave::Edited, TrimOnSave::All];
                save.trim_whitespace = on_save(value, found, "trim-whitespace", values);
            }
            "indent" => {
                let values = [IndentOnSave::Off, IndentOnSave::Edited, IndentOnSave::All];
                save.indent = on_save(value, found, "indent", values);
            }
            "format" => save.format = format(value, found),
            other => unknown(found, name.span().start, other, "[save]"),
        }
    }
    save
}

/// `[save] trim-whitespace` (ADR 0113) and `[save] indent` (ADR 0216), named `key`: `false`,
/// `true` for the lines edited, or `"all"` for every line, which `values` give in that order.
fn on_save<T>(
    value: &Spanned<DeValue<'_>>,
    found: &mut Found,
    key: &str,
    [off, edited, all]: [T; 3],
) -> Option<T> {
    let not = match value.get_ref() {
        DeValue::Boolean(true) => return Some(edited),
        DeValue::Boolean(false) => return Some(off),
        DeValue::String(text) if text.as_ref() == "all" => return Some(all),
        DeValue::String(text) => quoted(&cut(text.as_ref())).to_string(),
        other => type_name(other).to_owned(),
    };
    let takes = format!("[save] {key} takes true, false or \"all\"");
    found.at(value.span().start, format_args!("{takes}, not {not}"));
    None
}

/// `[save] format` (ADR 0343): names of [`MODES`] but `fundamental`, none to format nothing. A
/// name that is no such mode is skipped.
fn format(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Vec<Mode>> {
    let DeValue::Array(names) = value.get_ref() else {
        let not = type_name(value.get_ref());
        found.at(
            value.span().start,
            format_args!("[save] format takes a list of modes, such as [\"dart\"], not {not}"),
        );
        return None;
    };
    let mut modes = Vec::new();
    for name in names {
        let mode = match name.get_ref() {
            DeValue::String(text) => (MODES.iter())
                .find(|(known, mode)| *known == text.as_ref() && *mode != Mode::Fundamental)
                .map(|(_, mode)| *mode),
            _ => None,
        };
        match mode {
            Some(mode) if !modes.contains(&mode) => modes.push(mode),
            Some(_) => {}
            None => found.at(
                name.span().start,
                format_args!("[save] format takes {}, skipped", server_mode_names()),
            ),
        }
    }
    Some(modes)
}
