//! `[sessions] pane_width`, the columns of `*Spaces*`' pane (ADR 0131, Q7), and `text_width`, the
//! most cells a row of a native session's transcript holds (ADR 0327).
//!
//! Must not depend on: `app` or the file system; a plain reading of each value.

use toml::Spanned;
use toml::de::DeValue;

use super::problems::Found;
use super::settings::Sessions;
use super::whole_in;
use crate::sessions::width;

impl Sessions {
    /// The most cells a row of a transcript holds, if there is a limit.
    pub fn text_width(&self) -> Option<usize> {
        Some(self.text_width.unwrap_or(width::TEXT)).filter(|&width| width > 0)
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
pub(super) fn text(value: &Spanned<DeValue<'_>>, found: &mut Found) -> Option<usize> {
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
