//! `[ui]`: how oso's own marks look: as images, the default, or as their characters (ADR
//! 0231).
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::{table, type_name, unknown};

/// `[ui]`: how oso's own marks look (ADR 0231).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ui {
    /// `marks`: `Some(true)` for `"images"`, the default, which draws `*Spaces*`' marks and
    /// spinner and a fold's `▼` as images; `Some(false)` for `"text"`, which draws their
    /// characters.
    pub marks: Option<bool>,
}

/// `[ui]`.
pub(super) fn ui(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Ui {
    let mut ui = Ui::default();
    let Some(entries) = table(value, "[ui]", found) else {
        return ui;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "marks" => ui.marks = marks(value, found).or(ui.marks),
            other => unknown(found, name.span().start, other, "[ui]"),
        }
    }
    ui
}

/// `[ui] marks`' value: `"images"` or `"text"`.
fn marks(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<bool> {
    match value.get_ref() {
        DeValue::String(text) if text == "images" => Some(true),
        DeValue::String(text) if text == "text" => Some(false),
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[ui] marks takes \"images\" or \"text\", not {what}"),
            );
            None
        }
    }
}
