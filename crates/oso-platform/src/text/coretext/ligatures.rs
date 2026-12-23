//! The family's font as text is shaped in it, for the CoreText text system: its own rules join
//! characters or do not (ADR 0339), its one-cell forms are drawn where it has them (ADR 0344),
//! and each style's font is found with the same.
//!
//! Must not depend on: `control`, `oso-core` or the GPU. Its `unsafe` copies a font with
//! feature settings or a style's traits; what is shaped with it is tested in the parent.

use std::ptr;

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, Type};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontSymbolicTraits, kCTFontFeatureSettingsAttribute,
    kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue,
};

/// What draws a symbol the font makes two cells wide, such as `→` or `…`, in the one cell oso
/// gives it: the font's narrow forms (`NWID`), if it has any (ADR 0344). Always on; a font
/// without the feature ignores it.
const NARROW: (&str, i32) = ("NWID", 1);
/// The same off, for the characters that have two cells.
const FULL: (&str, i32) = ("NWID", 0);

/// The OpenType features turned off without ligatures: contextual alternates, which coding
/// fonts draw `=>` and `!=` with, and standard, contextual and discretionary ligatures. What a
/// script needs to be read (`ccmp`, `rlig`, `locl`, marks) stays on.
const JOINING: [(&str, i32); 4] = [("calt", 0), ("liga", 0), ("clig", 0), ("dlig", 0)];

/// A copy of `font` that draws its narrow forms, and without `ligatures` joins no characters by
/// its own rules.
pub(super) fn joining(font: &CTFont, ligatures: bool) -> CFRetained<CTFont> {
    with_features(font, &features(NARROW, ligatures))
}

/// A copy of `font`, one of [`joining`]'s or [`styled`]'s, without its narrow forms.
pub(super) fn full(font: &CTFont, ligatures: bool) -> CFRetained<CTFont> {
    with_features(font, &features(FULL, ligatures))
}

/// The OpenType features set, each with its value, with `width` for the narrow forms.
fn features(width: (&'static str, i32), ligatures: bool) -> Vec<(&'static str, i32)> {
    let mut features = vec![width];
    if !ligatures {
        features.extend(JOINING);
    }
    features
}

/// The font of `font`'s family with `style`, its one trait of bold and italic, or `font` if the
/// family has none. A copy by traits kept the feature settings when tried, but nothing documents
/// it, so they are set again.
pub(super) fn styled(
    font: &CTFont,
    style: CTFontSymbolicTraits,
    ligatures: bool,
) -> CFRetained<CTFont> {
    let both = CTFontSymbolicTraits::TraitBold | CTFontSymbolicTraits::TraitItalic;
    // SAFETY: a size of 0 is documented to keep the font's, and a null matrix its own.
    let found = unsafe { font.copy_with_symbolic_traits(0.0, ptr::null(), style, both) };
    match found {
        Some(found) => joining(&found, ligatures),
        None => font.retain(),
    }
}

/// A copy of `font` with each OpenType feature of `features` at its value, 0 for off. The fonts
/// CoreText falls back to from it keep theirs. `kCTLigatureAttributeName` would not do for
/// [`JOINING`]: it leaves `calt` on.
pub(super) fn with_features(font: &CTFont, features: &[(&'static str, i32)]) -> CFRetained<CTFont> {
    // SAFETY: immutable constants CoreText exports.
    let (keys, attribute) = unsafe {
        (
            [kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue],
            kCTFontFeatureSettingsAttribute,
        )
    };
    let settings: Vec<_> = features
        .iter()
        .map(|&(tag, value)| {
            let (tag, value) = (CFString::from_static_str(tag), CFNumber::new_i32(value));
            CFDictionary::<CFString, CFType>::from_slices(&keys, &[&tag, &value])
        })
        .collect();
    let settings = CFArray::from_retained_objects(&settings);
    let settings: &CFType = settings.as_ref();
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&[attribute], &[settings]);
    // SAFETY: the attribute maps to an array of dictionaries, each of a tag and a value, as
    // CoreText documents for OpenType feature settings.
    let descriptor = unsafe { CTFontDescriptor::with_attributes(attributes.as_ref()) };
    // SAFETY: a size of 0 is documented to keep the font's, and a null matrix its own.
    unsafe { font.copy_with_attributes(0.0, ptr::null(), Some(&descriptor)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn narrow_forms_are_asked_for_with_and_without_ligatures_and_not_for_two_cells() {
        for width in [NARROW, FULL] {
            assert_eq!(features(width, true), [width]);
            let off = ["calt", "liga", "clig", "dlig"].map(|tag| (tag, 0));
            assert_eq!(features(width, false), [&[width][..], &off].concat());
        }
        assert_eq!([NARROW, FULL], [("NWID", 1), ("NWID", 0)]);
    }
}
