//! `[ui]`: how oso's own marks look: as images, the default, or as their characters (ADR
//! 0231); how translucent the background is while the window is unfocused (ADR 0257); and
//! whether windows are cards, and how far a window not in use is dimmed (ADR 0298).
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::settings::switch;
use super::{table, type_name, unknown};

/// The most `unfocused_translucency` takes, in hundredths: the text stays readable.
pub(crate) const MAX_TRANSLUCENCY: u8 = 90;

/// The most `inactive_dim` takes, in hundredths, as far as the themes' floors are tested
/// (ADR 0298).
pub(crate) const MAX_INACTIVE_DIM: u8 = 30;

/// `[ui]`: how oso's own marks look (ADR 0231), and the background while unfocused (ADR 0257).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ui {
    /// `marks`: `Some(true)` for `"images"`, the default, which draws `*Spaces*`' marks and
    /// spinner and a fold's `▼` as images; `Some(false)` for `"text"`, which draws their
    /// characters.
    pub marks: Option<bool>,
    /// `unfocused_translucency`: how translucent the background is while the window is
    /// unfocused, in hundredths from 0, off, to [`MAX_TRANSLUCENCY`]. Kept whole, so that the
    /// settings compare as equal.
    pub unfocused_translucency: Option<u8>,
    /// `inactive_dim`: how far a window not in use goes toward its background, in hundredths
    /// from 0, off, to [`MAX_INACTIVE_DIM`].
    pub inactive_dim: Option<u8>,
    /// `pane_cards`: whether each tiled window is a card with an edge, the default, or windows
    /// are parted by a divider as before (ADR 0298).
    pub pane_cards: Option<bool>,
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
            "unfocused_translucency" => {
                let most = ("unfocused_translucency", MAX_TRANSLUCENCY);
                ui.unfocused_translucency =
                    hundredths(value, most, found).or(ui.unfocused_translucency);
            }
            "inactive_dim" => {
                let most = ("inactive_dim", MAX_INACTIVE_DIM);
                ui.inactive_dim = hundredths(value, most, found).or(ui.inactive_dim);
            }
            "pane_cards" => {
                ui.pane_cards = switch(value, "[ui]", "pane_cards", found).or(ui.pane_cards);
            }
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

/// `[ui] name`'s value: a number from 0 to `most` hundredths, in hundredths, as
/// `unfocused_translucency` and `inactive_dim` take. A number out of range is reported and
/// clamped; anything else is reported and ignored.
fn hundredths(
    value: &Spanned<DeValue<'_>>,
    (name, most): (&str, u8),
    found: &mut Found,
) -> Option<u8> {
    let number = match value.get_ref() {
        DeValue::Float(number) => number.as_str().parse::<f64>().ok(),
        DeValue::Integer(number) => i64::from_str_radix(number.as_str(), number.radix())
            .ok()
            .map(|n| n as f64),
        _ => None,
    }
    .filter(|number| number.is_finite());
    let max = f64::from(most);
    let range = format!("a number from 0 to {}", max / 100.0);
    let hundredths = number.map(|number| (number * 100.0).round());
    let what = match value.get_ref() {
        DeValue::Float(n) => cut(n.as_str()).to_string(),
        DeValue::Integer(n) => cut(n.as_str()).to_string(),
        other => type_name(other).to_owned(),
    };
    match hundredths {
        Some(hundredths) if (0.0..=max).contains(&hundredths) => Some(hundredths as u8),
        Some(hundredths) => {
            found.at(
                value.span().start,
                format_args!("[ui] {name} takes {range}, not {what}; clamped"),
            );
            // Clamped, so it fits.
            Some(hundredths.clamp(0.0, max) as u8)
        }
        None => {
            found.at(
                value.span().start,
                format_args!("[ui] {name} takes {range}, not {what}"),
            );
            None
        }
    }
}
