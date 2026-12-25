//! `[ui]`: how oso's own marks look: as images, the default, or as their characters (ADR
//! 0231); how translucent the background is while the window is unfocused (ADR 0257); and
//! whether windows are cards, the gap between them, and how far a window not in use is dimmed
//! (ADR 0298); the text's font (ADR 0337), its ligatures (ADR 0339), size and line height
//! (ADR 0324); where each window's status row goes (ADR 0300); and whether messages show on the
//! echo row or as toasts (ADR 0301).
//!
//! Must not depend on: `app` or the file system; nothing is looked at here.

use oso_core::editor::TEXT_SIZES;
use oso_core::frame::WindowLine;
use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::settings::switch;
use super::{table, type_name, unknown, whole_in};

/// The most `unfocused_translucency` takes, in hundredths: the text stays readable.
pub(crate) const MAX_TRANSLUCENCY: u8 = 90;

/// The most `inactive_dim` takes, in hundredths, as far as the themes' floors are tested
/// (ADR 0298).
pub(crate) const MAX_INACTIVE_DIM: u8 = 30;

/// The points `pane_gap` takes: the gap between cards and the frame's margin (ADR 0298).
pub(crate) const PANE_GAPS: std::ops::RangeInclusive<u8> = 0..=16;

/// What `line_height` takes, in hundredths: a multiple of the text's size (ADR 0324).
pub(crate) const LINE_HEIGHTS: std::ops::RangeInclusive<u16> = 100..=200;

/// The most families `[ui] font` names: the rest are reported and left out.
pub(crate) const MOST_FAMILIES: usize = 16;

/// `[ui]`: how oso's own marks look (ADR 0231), and the background while unfocused (ADR 0257).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Ui {
    /// `marks`: `Some(true)` for `"images"`, the default, which draws `*Spaces*`' marks and
    /// spinner and a fold's `▼` as images; `Some(false)` for `"text"`, which draws their
    /// characters.
    pub marks: Option<bool>,
    /// `unfocused_translucency`: how translucent the background is while the window is
    /// unfocused, in hundredths from 0, off, to [`MAX_TRANSLUCENCY`]. Kept whole, so that the
    /// settings compare as equal.
    pub unfocused_translucency: Option<u8>,
    /// `motion`: whether floats open and toasts go with a short motion (ADR 0299).
    pub motion: Option<bool>,
    /// `inactive_dim`: how far a window not in use goes toward its background, in hundredths
    /// from 0, off, to [`MAX_INACTIVE_DIM`].
    pub inactive_dim: Option<u8>,
    /// `pane_cards`: whether each tiled window is a card with an edge, the default, or windows
    /// are parted by a divider as before (ADR 0298).
    pub pane_cards: Option<bool>,
    /// `pane_gap`: the gap between cards and around them, in points, within [`PANE_GAPS`].
    pub pane_gap: Option<u8>,
    /// `font`: the families the frame's text is drawn in, tried in order before the default
    /// ones (ADR 0337). A name or a list of names, each a family's, never a file's.
    pub font: Option<Vec<String>>,
    /// `font_size`: the size of the frame's text, in tenths of a point, within [`TEXT_SIZES`].
    pub font_size: Option<u16>,
    /// `line_height`: a row's height as a multiple of the text's size, in hundredths, within
    /// [`LINE_HEIGHTS`]. Left out, a row is the font's own line.
    pub line_height: Option<u16>,
    /// `ligatures`: whether the font joins characters by its own rules, as some draw `=>` as an
    /// arrow (ADR 0339).
    pub ligatures: Option<bool>,
    /// `window_line`: `"header"` puts each window's status row at its top, and `"modeline"`
    /// at its bottom (ADR 0300).
    pub window_line: Option<WindowLine>,
    /// `messages`: `Some(false)` for `"echo"`, the default, which shows messages on the echo
    /// row; `Some(true)` for `"toast"`, which shows them as a toast (ADR 0301).
    pub toasts: Option<bool>,
}

/// `[ui]`.
pub(super) fn ui(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Ui {
    let mut ui = Ui::default();
    let Some(entries) = table(value, "[ui]", found) else {
        return ui;
    };
    for (name, value) in entries {
        match name.get_ref().as_ref() {
            "marks" => ui.marks = choice(value, ("marks", ["images", "text"]), found).or(ui.marks),
            "window_line" => {
                let line = choice(value, ("window_line", ["header", "modeline"]), found);
                let line = line.map(|top| {
                    if top {
                        WindowLine::Header
                    } else {
                        WindowLine::Modeline
                    }
                });
                ui.window_line = line.or(ui.window_line);
            }
            "messages" => {
                let echo = choice(value, ("messages", ["echo", "toast"]), found);
                ui.toasts = echo.map(|echo| !echo).or(ui.toasts);
            }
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
            "motion" => ui.motion = switch(value, "[ui]", "motion", found).or(ui.motion),
            "pane_gap" => {
                let (least, most) = (PANE_GAPS.start(), PANE_GAPS.end());
                let takes =
                    format!("[ui] pane_gap takes a whole number of points from {least} to {most}");
                ui.pane_gap = whole_in(value, found, PANE_GAPS, &takes).or(ui.pane_gap);
            }
            "font" => ui.font = families(value, found).or(ui.font.take()),
            "font_size" => {
                let range = ("font_size", TEXT_SIZES, 10);
                ui.font_size = parts(value, range, found).or(ui.font_size);
            }
            "line_height" => {
                let range = ("line_height", LINE_HEIGHTS, 100);
                ui.line_height = parts(value, range, found).or(ui.line_height);
            }
            "ligatures" => {
                ui.ligatures = switch(value, "[ui]", "ligatures", found).or(ui.ligatures);
            }
            other => unknown(found, name.span().start, other, "[ui]"),
        }
    }
    ui
}

/// `[ui] font`'s value: a family's name, or a list of them, at most [`MOST_FAMILIES`]. What is
/// not a name, an empty one and those past the most are reported and left out; `None` if no
/// name is left.
fn families(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<Vec<String>> {
    const TAKES: &str = "[ui] font takes a font family's name, or a list of them";
    let mut names = Vec::new();
    let mut name = |value: &Spanned<DeValue<'_>>, found: &mut Found| match value.get_ref() {
        DeValue::String(text) if !text.trim().is_empty() => {
            if names.len() == MOST_FAMILIES {
                found.at(
                    value.span().start,
                    format_args!("[ui] font takes at most {MOST_FAMILIES} families; left out"),
                );
            } else {
                names.push(text.trim().to_owned());
            }
        }
        DeValue::String(_) => found.at(value.span().start, format_args!("{TAKES}, not \"\"")),
        other => {
            let what = type_name(other);
            found.at(value.span().start, format_args!("{TAKES}, not {what}"));
        }
    };
    match value.get_ref() {
        DeValue::Array(values) => {
            for value in values {
                name(value, found);
            }
        }
        _ => name(value, found),
    }
    (!names.is_empty()).then_some(names)
}

/// `[ui] name`'s value, one of two words: `Some(true)` for the first, `Some(false)` for the
/// second, as `marks`, `window_line` and `messages` take.
fn choice(
    value: &Spanned<DeValue<'_>>,
    (name, [first, second]): (&str, [&str; 2]),
    found: &mut Found,
) -> Option<bool> {
    match value.get_ref() {
        DeValue::String(text) if text == first => Some(true),
        DeValue::String(text) if text == second => Some(false),
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[ui] {name} takes \"{first}\" or \"{second}\", not {what}"),
            );
            None
        }
    }
}

/// `[ui] name`'s value: a number from 0 to `most` hundredths, in hundredths, as
/// `unfocused_translucency` and `inactive_dim` take.
fn hundredths(
    value: &Spanned<DeValue<'_>>,
    (name, most): (&str, u8),
    found: &mut Found,
) -> Option<u8> {
    let parts = parts(value, (name, 0..=u16::from(most), 100), found)?;
    u8::try_from(parts).ok()
}

/// `[ui] name`'s value: a number within `range`, which counts in parts, `per` to one, kept as
/// the nearest part. A number out of range is reported and clamped; anything else is reported
/// and ignored.
fn parts(
    value: &Spanned<DeValue<'_>>,
    (name, range, per): (&str, std::ops::RangeInclusive<u16>, u16),
    found: &mut Found,
) -> Option<u16> {
    let number = match value.get_ref() {
        DeValue::Float(number) => number.as_str().parse::<f64>().ok(),
        DeValue::Integer(number) => i64::from_str_radix(number.as_str(), number.radix())
            .ok()
            .map(|n| n as f64),
        _ => None,
    }
    .filter(|number| number.is_finite());
    let (least, most) = (f64::from(*range.start()), f64::from(*range.end()));
    let per = f64::from(per);
    let takes = format!("a number from {} to {}", least / per, most / per);
    let parts = number.map(|number| (number * per).round());
    let what = match value.get_ref() {
        DeValue::Float(n) => cut(n.as_str()).to_string(),
        DeValue::Integer(n) => cut(n.as_str()).to_string(),
        other => type_name(other).to_owned(),
    };
    match parts {
        Some(parts) if (least..=most).contains(&parts) => Some(parts as u16),
        Some(parts) => {
            found.at(
                value.span().start,
                format_args!("[ui] {name} takes {takes}, not {what}; clamped"),
            );
            // Clamped, so it fits.
            Some(parts.clamp(least, most) as u16)
        }
        None => {
            found.at(
                value.span().start,
                format_args!("[ui] {name} takes {takes}, not {what}"),
            );
            None
        }
    }
}
