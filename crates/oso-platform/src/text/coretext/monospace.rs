//! Whether a font is monospaced, for the CoreText text system (ADR 0337), and whether it is so
//! throughout, for the families `set-font` lists (ADR 0338).
//!
//! Must not depend on: `control`, `oso-core` or the GPU. No `unsafe` here: the font is read
//! through the parent's `advance_of`. Tested in the parent, through `TextSystem::monospaced`,
//! and in `families`.

use objc2_core_text::CTFont;

use super::advance_of;

/// Whether every printable ASCII character `font` has a glyph for is as wide as its `M`, to a
/// thousandth of that width. A font without an `M` counts as monospaced, as its cells are
/// estimated then.
pub(super) fn monospaced(font: &CTFont) -> bool {
    let Some(m) = advance_of(font, 'M') else {
        return true;
    };
    ('!'..='~').all(|c| advance_of(font, c).is_none_or(|advance| (advance - m).abs() <= m / 1000.0))
}

/// Whether `font` has every printable ASCII character, each as wide as its `M` to a thousandth
/// of that width: unlike [`monospaced`], a font for symbols or another script, which lacks
/// them, is not.
pub(super) fn throughout(font: &CTFont) -> bool {
    let Some(m) = advance_of(font, 'M') else {
        return false;
    };
    ('!'..='~')
        .all(|c| advance_of(font, c).is_some_and(|advance| (advance - m).abs() <= m / 1000.0))
}
