//! What a line is shaped with, for the CoreText text system: the font of its style, and for the
//! few characters oso gives two cells that a font also has narrow forms of, a copy of that font
//! without them, so that each fills its cells (ADR 0344).
//!
//! Must not depend on: `control`, `oso-core` or the GPU. Its `unsafe` makes an attributed string
//! and sets a range's font; what is shaped with it is tested here and in the parent.

use objc2_core_foundation::{
    CFAttributedString, CFDictionary, CFIndex, CFMutableAttributedString, CFRange, CFRetained,
    CFString, CFType,
};
use objc2_core_text::CTFont;
use unicode_segmentation::UnicodeSegmentation;

use super::{font_attribute, font_attributes, ligatures};

/// The characters of two cells by their East Asian Width that the font measured has narrow forms
/// of (`NWID`, ADR 0344). `oso-core` decides cells, and shaping does not know them, so they are
/// listed.
const FULL: [char; 11] = [
    '⌚', '⌛', '⏩', '⏪', '⏫', '⏬', '⏰', '⏳', '◽', '◾', '❌',
];

/// The font of one style, as text is shaped in it.
pub(super) struct LineFont {
    font: CFRetained<CTFont>,
    attributes: CFRetained<CFDictionary<CFString, CFType>>,
    /// The copy without narrow forms, made when a character of [`FULL`] is first shaped.
    full: Option<CFRetained<CTFont>>,
}

impl LineFont {
    pub(super) fn new(font: CFRetained<CTFont>) -> Self {
        Self {
            attributes: font_attributes(&font),
            font,
            full: None,
        }
    }

    /// `text` in this font, and each grapheme of [`FULL`] in the copy without narrow forms.
    pub(super) fn line(
        &mut self,
        text: &str,
        ligatures: bool,
    ) -> Option<CFRetained<CFAttributedString>> {
        let string = CFString::from_str(text);
        let attributes = self.attributes.as_ref();
        // SAFETY: the default allocator, a valid string, and attributes that
        // map the font attribute name to a font, as CoreText expects.
        let line = unsafe { CFAttributedString::new(None, Some(&string), Some(attributes)) }?;
        if text.is_ascii() || !text.contains(FULL) {
            return Some(line);
        }
        let full = (self.full).get_or_insert_with(|| ligatures::full(&self.font, ligatures));
        let full: &CFType = full;
        let line = CFMutableAttributedString::new_copy(None, 0, Some(&line))?;
        for range in full_ranges(text) {
            // SAFETY: a valid string, a range of whole graphemes within it, in UTF-16 units as
            // it counts, and a font as the value of the font attribute.
            unsafe {
                CFMutableAttributedString::set_attribute(
                    Some(&line),
                    range,
                    Some(font_attribute()),
                    Some(full),
                );
            }
        }
        Some(CFRetained::from(&*line))
    }
}

/// Where the graphemes that start with a character of [`FULL`] are in `text`, in UTF-16 units. A
/// whole grapheme, as a font change inside one would keep `⏩` and U+FE0F from being an emoji.
fn full_ranges(text: &str) -> impl Iterator<Item = CFRange> {
    let mut location = 0;
    text.graphemes(true).filter_map(move |grapheme| {
        // At most the text's length in bytes, which fits.
        let length = CFIndex::try_from(grapheme.encode_utf16().count()).ok()?;
        let range = CFRange { location, length };
        location += length;
        grapheme.starts_with(FULL).then_some(range)
    })
}

#[cfg(test)]
mod tests {
    use std::ptr;

    use super::*;

    fn ranges(text: &str) -> Vec<(CFIndex, CFIndex)> {
        full_ranges(text)
            .map(|range| (range.location, range.length))
            .collect()
    }

    #[test]
    fn a_listed_character_is_a_range_with_its_whole_grapheme_in_utf_16() {
        assert_eq!(ranges("a→b 漢"), []);
        assert_eq!(ranges("a⌛b"), [(1, 1)]);
        assert_eq!(ranges("⏩\u{fe0f}a❌\u{301}"), [(0, 2), (3, 2)]);
        assert_eq!(
            ranges("🍣⌚⌚"),
            [(2, 1), (3, 1)],
            "a surrogate pair is two"
        );
    }

    fn named(family: &'static str) -> CFRetained<CTFont> {
        let name = CFString::from_static_str(family);
        // SAFETY: a null matrix is documented to mean the identity.
        unsafe { CTFont::with_name(&name, 26.0, ptr::null()) }
    }

    /// Which UTF-16 units of `text`, which starts with a letter, have the font its line has
    /// first. Another family stands in for the copy, as a font without narrow forms equals it.
    fn in_first_font(text: &str) -> Vec<bool> {
        let mut font = LineFont::new(named("Menlo"));
        font.full = Some(named("Helvetica"));
        let line = font.line(text, false).unwrap();
        let font_at = |at| {
            // SAFETY: `at` is within the string, and a null range is allowed.
            unsafe { line.attribute(at, Some(font_attribute()), ptr::null_mut()) }.unwrap()
        };
        let first = font_at(0);
        (0..line.length()).map(|at| font_at(at) == first).collect()
    }

    #[test]
    fn only_the_listed_characters_are_in_the_font_without_narrow_forms() {
        assert_eq!(in_first_font("a→漢"), [true; 3]);
        assert_eq!(
            in_first_font("a⌛→⏩\u{fe0f}b"),
            [true, false, true, false, false, true]
        );
    }
}
