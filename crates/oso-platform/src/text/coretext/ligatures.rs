//! The family's font as text is shaped in it, for the CoreText text system: its own rules join
//! characters or do not (ADR 0339), and each style's font is found with the same.
//!
//! Must not depend on: `control`, `oso-core` or the GPU. Its `unsafe` copies a font with
//! feature settings or a style's traits; what is shaped with it is tested in the parent.

use std::ptr;

use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType, Type};
use objc2_core_text::{
    CTFont, CTFontDescriptor, CTFontSymbolicTraits, kCTFontFeatureSettingsAttribute,
    kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue,
};

/// The OpenType features turned off: contextual alternates, which coding fonts draw `=>` and
/// `!=` with, and standard, contextual and discretionary ligatures. What a script needs to be
/// read (`ccmp`, `rlig`, `locl`, marks) stays on.
const FEATURES: [&str; 4] = ["calt", "liga", "clig", "dlig"];

/// `font` itself with `ligatures`, or a copy that joins no characters by its own rules.
pub(super) fn joining(font: &CTFont, ligatures: bool) -> CFRetained<CTFont> {
    if ligatures {
        font.retain()
    } else {
        without(font)
    }
}

/// The font of `font`'s family with `style`, its one trait of bold and italic, or `font` if the
/// family has none. A copy by traits kept the feature settings when tried, but nothing documents
/// it, so they are set again without `ligatures`.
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

/// `font` with [`FEATURES`] off. The fonts CoreText falls back to from it keep theirs.
/// `kCTLigatureAttributeName` would not do: it leaves `calt` on.
fn without(font: &CTFont) -> CFRetained<CTFont> {
    let off = CFNumber::new_i32(0);
    // SAFETY: immutable constants CoreText exports.
    let (keys, attribute) = unsafe {
        (
            [kCTFontOpenTypeFeatureTag, kCTFontOpenTypeFeatureValue],
            kCTFontFeatureSettingsAttribute,
        )
    };
    let settings = FEATURES.map(|tag| {
        let tag = CFString::from_static_str(tag);
        CFDictionary::<CFString, CFType>::from_slices(&keys, &[&tag, &off])
    });
    let settings = CFArray::from_retained_objects(&settings);
    let settings: &CFType = settings.as_ref();
    let attributes = CFDictionary::<CFString, CFType>::from_slices(&[attribute], &[settings]);
    // SAFETY: the attribute maps to an array of dictionaries, each of a tag and a value, as
    // CoreText documents for OpenType feature settings.
    let descriptor = unsafe { CTFontDescriptor::with_attributes(attributes.as_ref()) };
    // SAFETY: a size of 0 is documented to keep the font's, and a null matrix its own.
    unsafe { font.copy_with_attributes(0.0, ptr::null(), Some(&descriptor)) }
}
