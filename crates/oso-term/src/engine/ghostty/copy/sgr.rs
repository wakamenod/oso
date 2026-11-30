//! The formatter's VT text of copy mode's rows read back (ADR 0203, step 3): its characters,
//! and where the foreground color its SGR sequences set changes. Every other escape sequence is
//! dropped. The text is the library's own output for the screen, not a program's.
//!
//! Must not depend on: the library; this is plain parsing of bytes.

use std::ops::Range;

/// A foreground color as SGR sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Ink {
    #[default]
    Default,
    /// One of the 256 colors of the palette.
    Palette(u8),
    Rgb(u8, u8, u8),
}

/// The text with its escapes dropped, and the runs of a color other than the default in it.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Inked {
    pub text: Vec<u8>,
    pub runs: Vec<(Range<usize>, Ink)>,
}

/// Reads `bytes` of the formatter's VT text.
pub(super) fn read(bytes: &[u8]) -> Inked {
    let mut inked = Inked::default();
    let mut ink = Ink::Default;
    let mut run_start = 0;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != 0x1b {
            inked.text.push(bytes[at]);
            at += 1;
            continue;
        }
        let (next, sgr) = escape(bytes, at);
        at = next;
        if let Some(params) = sgr {
            let inked_now = apply(ink, params);
            if inked_now != ink {
                close(&mut inked, ink, run_start);
                run_start = inked.text.len();
                ink = inked_now;
            }
        }
    }
    close(&mut inked, ink, run_start);
    inked
}

/// Ends the run of `ink` from `start` to the text's end, if it is colored and holds a byte.
fn close(inked: &mut Inked, ink: Ink, start: usize) {
    let end = inked.text.len();
    if ink != Ink::Default && end > start {
        inked.runs.push((start..end, ink));
    }
}

/// Where the escape sequence at `at` ends, and an SGR's parameters if it is one. An OSC or
/// another string sequence ends at BEL or ST; a CSI at its final byte; any other escape takes
/// the byte after it.
fn escape(bytes: &[u8], at: usize) -> (usize, Option<&[u8]>) {
    match bytes.get(at + 1) {
        Some(b'[') => {
            let start = at + 2;
            let end = (start..bytes.len())
                .find(|&i| (0x40..=0x7e).contains(&bytes[i]))
                .unwrap_or(bytes.len());
            let sgr = (bytes.get(end) == Some(&b'm')).then(|| &bytes[start..end]);
            (end + 1, sgr)
        }
        Some(b']' | b'P' | b'_' | b'^' | b'X') => {
            let mut i = at + 2;
            while i < bytes.len() {
                if bytes[i] == 0x07 {
                    return (i + 1, None);
                }
                if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'\\') {
                    return (i + 2, None);
                }
                i += 1;
            }
            (bytes.len(), None)
        }
        Some(_) => (at + 2, None),
        None => (at + 1, None),
    }
}

/// The foreground color after the SGR `params` from `ink`: their reset, the 16 colors' codes,
/// `39`, and `38` with `5;N` or `2;R;G;B`, in their `;` and `:` forms.
fn apply(mut ink: Ink, params: &[u8]) -> Ink {
    // Each parameter, its sub-parameters (`:`) kept together.
    let groups: Vec<Vec<Option<u16>>> = params
        .split(|&byte| byte == b';')
        .map(|group| group.split(|&byte| byte == b':').map(number).collect())
        .collect();
    let mut i = 0;
    while i < groups.len() {
        let group = &groups[i];
        let code = group.first().copied().flatten().unwrap_or(0);
        match code {
            0 | 39 => ink = Ink::Default,
            30..=37 => ink = Ink::Palette(u8::try_from(code - 30).unwrap_or(0)),
            90..=97 => ink = Ink::Palette(u8::try_from(code - 90 + 8).unwrap_or(0)),
            38 if group.len() > 1 => {
                // `38:5:N` or `38:2:[space]:R:G:B`.
                let rest: Vec<u16> = group[1..].iter().map(|n| n.unwrap_or(0)).collect();
                if let Some(set) = extended(&rest, true) {
                    ink = set;
                }
            }
            38 => {
                // `38;5;N` or `38;2;R;G;B`, from the parameters after it.
                let rest: Vec<u16> = (groups[i + 1..].iter())
                    .map(|group| group.first().copied().flatten().unwrap_or(0))
                    .collect();
                let taken = match rest.first() {
                    Some(5) => 2,
                    Some(2) => 4,
                    _ => 0,
                };
                if let Some(set) = extended(&rest, false) {
                    ink = set;
                }
                i += taken;
            }
            _ => {}
        }
        i += 1;
    }
    ink
}

/// `5, N` or `2, R, G, B` (with a color space before R in the `:` form when given there).
fn extended(rest: &[u16], colon: bool) -> Option<Ink> {
    let byte = |n: u16| u8::try_from(n).ok();
    match rest {
        [5, n, ..] => byte(*n).map(Ink::Palette),
        [2, _, r, g, b, ..] if colon => Some(Ink::Rgb(byte(*r)?, byte(*g)?, byte(*b)?)),
        [2, r, g, b, ..] => Some(Ink::Rgb(byte(*r)?, byte(*g)?, byte(*b)?)),
        _ => None,
    }
}

/// A parameter's number, `None` for an empty one.
fn number(bytes: &[u8]) -> Option<u16> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{Ink, Inked, read};

    fn inked(bytes: &[u8]) -> (String, Vec<(std::ops::Range<usize>, Ink)>) {
        let Inked { text, runs } = read(bytes);
        (String::from_utf8(text).unwrap(), runs)
    }

    #[test]
    fn colors_are_read_and_other_escapes_dropped() {
        let (text, runs) = inked(
            b"\x1b]4;0;rgb:1d/1f/21\x1b\\a\x1b[0m\x1b[38;5;1mred\x1b[0m b\x1b[1m\x1b[38;5;200mx\
              \x1b[38;2;1;2;3my\x1b[0m\r\nplain \x1b[91mz\x1b[39m.",
        );
        assert_eq!(text, "ared bxy\r\nplain z.");
        assert_eq!(
            runs,
            [
                (1..4, Ink::Palette(1)),
                (6..7, Ink::Palette(200)),
                (7..8, Ink::Rgb(1, 2, 3)),
                (16..17, Ink::Palette(9)),
            ]
        );
    }

    #[test]
    fn colon_forms_and_odd_parameters_are_read_or_left() {
        let (_, runs) = inked(b"\x1b[38:5:3ma\x1b[38:2::9:8:7mb\x1b[38;9mc\x1b[;31md");
        assert_eq!(
            runs,
            [
                (0..1, Ink::Palette(3)),
                (1..3, Ink::Rgb(9, 8, 7)),
                (3..4, Ink::Palette(1)),
            ]
        );
        // An escape cut short ends the text.
        assert_eq!(inked(b"x\x1b[31").0, "x");
        assert_eq!(inked(b"x\x1b]4;1").0, "x");
    }
}
