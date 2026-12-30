//! The installed font families a person may choose from, for the CoreText text system
//! (ADR 0338): every family CoreText lists, kept when its font is monospaced throughout.
//!
//! Must not depend on: `control`, `oso-core` or the GPU. Its one `unsafe` block lists the
//! families; each font is read through the parent's `font_named` and `advance_of`.

use objc2_core_foundation::{CFArray, CFRetained, CFString, CFType};
use objc2_core_text::CTFontManagerCopyAvailableFontFamilyNames;

use super::{font_named, monospace};

/// The size each family's font is read at, in pixels: any size gives the same proportions.
const SIZE: f64 = 13.0;

/// The installed families whose font has every printable ASCII character, each as wide as its
/// `M`, in CoreText's order for a list a person reads. Reads each family's font, tens of
/// milliseconds for a few hundred families, so it is called off the UI thread.
pub(in crate::text) fn monospaced_families() -> Vec<String> {
    installed()
        .into_iter()
        .filter(|family| font_named(family, SIZE).is_some_and(|font| monospace::throughout(&font)))
        .collect()
}

/// Whether a font of the family named `family` is installed.
pub(in crate::text) fn is_installed(family: &str) -> bool {
    font_named(family, SIZE).is_some()
}

/// Every installed family's name that CoreText shows a person, hidden ones left out.
fn installed() -> Vec<String> {
    // SAFETY: it takes nothing and returns a new array, documented to hold CFStrings; each is
    // checked to be a string before use.
    let names: CFRetained<CFArray<CFType>> =
        unsafe { CFRetained::cast_unchecked(CTFontManagerCopyAvailableFontFamilyNames()) };
    names
        .iter()
        .filter_map(|name| name.downcast::<CFString>().ok())
        .map(|name| name.to_string())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{installed, is_installed, monospaced_families};

    #[test]
    fn a_family_is_installed_by_its_name_whatever_its_case() {
        assert!(is_installed("Menlo") && is_installed("menlo"));
        assert!(!is_installed("No Such Font oso"));
    }

    /// Menlo and Monaco ship with every macOS; Helvetica is not monospaced, and Zapf Dingbats
    /// has no `M`, which ADR 0337's check lets pass.
    #[test]
    fn coding_fonts_are_listed_and_others_not() {
        let all = installed();
        for family in ["Menlo", "Monaco", "Helvetica", "Zapf Dingbats"] {
            assert!(all.iter().any(|name| name == family), "{family} installed");
        }
        let listed = monospaced_families();
        for family in ["Menlo", "Monaco"] {
            assert!(listed.iter().any(|name| name == family), "{family}");
        }
        for family in ["Helvetica", "Zapf Dingbats"] {
            assert!(!listed.iter().any(|name| name == family), "{family}");
        }
        assert!(listed.len() < all.len());
    }

    #[test]
    fn no_hidden_family_is_listed() {
        assert!(installed().iter().all(|name| !name.starts_with('.')));
    }
}
