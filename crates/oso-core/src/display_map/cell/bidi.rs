//! The bidirectional controls that make text read in another order than it runs, for the
//! modeline's warning (ADR 0063).
//!
//! Must not depend on: the display map, fonts or editor state; it reads characters.

/// Whether `c` is one of the controls that make text read in another order than it
/// runs (Trojan Source, CVE-2021-42574). The marks LRM, RLM and ALM are left out: they
/// can only tip a neutral character, and right-to-left prose has them everywhere.
/// All of these are boxed too, as [`is_invisible`](super::is_invisible) says.
#[cfg(test)]
pub(crate) fn is_bidi_control(c: char) -> bool {
    matches!(u32::from(c), 0x202a..=0x202e | 0x2066..=0x2069)
}

/// Whether `text` holds a bidi control, by the three bytes each is in UTF-8, with no need
/// to decode anything else. Many chunks have no byte 0xE2 at all, and those cost one search.
pub(crate) fn holds_bidi_control(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.contains(&0xe2)
        && bytes.windows(3).any(|window| {
            matches!(
                window,
                [0xe2, 0x80, 0xaa..=0xae] | [0xe2, 0x81, 0xa6..=0xa9]
            )
        })
}
