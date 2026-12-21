//! `[sessions] pane_width`, the columns of `*Spaces*`' pane (ADR 0131, Q7); `text_width`, the
//! most cells a row of a native session's transcript holds (ADR 0327); and `text_align`, whether
//! that text stands in the middle of a wider window or at its left ("The text's place, as
//! amended").
//!
//! Must not depend on: `app` or the file system; a plain reading of each value.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::{Found, cut, quoted};
use super::settings::Sessions;
use super::{type_name, whole_in};
use crate::sessions::width;

impl Sessions {
    /// The most cells a row of a transcript holds, if there is a limit.
    pub fn text_width(&self) -> Option<usize> {
        Some(self.text.width.unwrap_or(width::TEXT)).filter(|&width| width > 0)
    }
}

/// `[sessions] text_width` and `text_align`, as written.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Text {
    /// `text_width`: the most cells a row of a transcript holds, 0 for no limit (ADR 0327).
    pub width: Option<usize>,
    /// `text_align = "left"`: a transcript's text stays at its window's left. Unless set, or
    /// `"centre"`, it stands in the middle of a window wider than it ("The text's place, as
    /// amended"). It applies at once.
    pub left: bool,
}

impl Text {
    /// Reads `key`'s `value`: `text_width`'s or `text_align`'s.
    pub(super) fn read(&mut self, key: &str, value: &Spanned<DeValue<'_>>, found: &mut Found) {
        if key == "text_width" {
            self.width = text(value, found);
        } else {
            self.left = align(value, found);
        }
    }
}

/// `[sessions] pane_width`: a whole number of columns within [`width::WIDTHS`].
pub(super) fn pane(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<usize> {
    let takes = format!(
        "[sessions] pane_width takes a whole number of columns from {} to {}",
        width::WIDTHS.start(),
        width::WIDTHS.end()
    );
    whole_in(value, found, width::WIDTHS, &takes)
}

/// `[sessions] text_width`: 0, or a whole number of cells within [`width::TEXT_WIDTHS`].
fn text(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<usize> {
    if matches!(value.get_ref(), DeValue::Integer(n) if n.as_str() == "0") {
        return Some(0);
    }
    let takes = format!(
        "[sessions] text_width takes 0 or a whole number of cells from {} to {}",
        width::TEXT_WIDTHS.start(),
        width::TEXT_WIDTHS.end()
    );
    whole_in(value, found, width::TEXT_WIDTHS, &takes)
}

/// `[sessions] text_align`: whether the text is at the left, `"left"`, rather than in the middle,
/// `"centre"`, the default. Anything else is said, and the default holds.
fn align(value: &Spanned<DeValue<'_>>, found: &mut Found) -> bool {
    match value.get_ref() {
        DeValue::String(text) if text == "centre" => false,
        DeValue::String(text) if text == "left" => true,
        other => {
            let what = match other {
                DeValue::String(text) => quoted(cut(text.as_ref())).to_string(),
                other => type_name(other).to_owned(),
            };
            found.at(
                value.span().start,
                format_args!("[sessions] text_align takes \"centre\" or \"left\", not {what}"),
            );
            false
        }
    }
}
