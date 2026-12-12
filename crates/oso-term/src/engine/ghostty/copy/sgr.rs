//! The formatter's VT text of copy mode's rows read back (ADR 0203, step 3; ADR 0268, step 2):
//! its characters, where the look its SGR sequences set changes (the colors, the underline and
//! the attributes, as a cell holds them), and the runs its OSC 8 sequences mark as a link, with
//! each target as `links` takes one (ADR 0120, "OSC 52 writes and links, as amended"). Every
//! other escape sequence is dropped. The text is the library's own output for the screen, not a
//! program's, but a link's target is the program's, so it is judged as a snapshot's is.
//!
//! Must not depend on: the library; this is plain parsing of bytes.

use std::ops::Range;
use std::sync::Arc;

use crate::snapshot::links::Targets;
use crate::snapshot::{Attrs, Color, Look, Rgb, Underline};

/// The text with its escapes dropped, the runs of a look other than the default in it, and the
/// runs of a link.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Inked {
    pub text: Vec<u8>,
    pub runs: Vec<(Range<usize>, Look)>,
    pub links: Vec<(Range<usize>, Arc<str>)>,
}

/// An escape sequence, as `read` takes it.
enum Escape<'a> {
    /// An SGR, with its parameters.
    Sgr(&'a [u8]),
    /// An OSC, with what is between `ESC ]` and its end.
    Osc(&'a [u8]),
    Other,
}

/// Reads `bytes` of the formatter's VT text.
pub(super) fn read(bytes: &[u8]) -> Inked {
    let mut inked = Inked::default();
    let mut look = Look::default();
    let mut run_start = 0;
    let mut targets = Targets::default();
    let mut link: Option<(Arc<str>, usize)> = None;
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] != 0x1b {
            inked.text.push(bytes[at]);
            at += 1;
            continue;
        }
        let (next, escape) = escape(bytes, at);
        at = next;
        match escape {
            Escape::Sgr(params) => {
                let now = apply(look, params);
                if now != look {
                    close(&mut inked, look, run_start);
                    run_start = inked.text.len();
                    look = now;
                }
            }
            // `8 ; params ; target`: a target starts a link, and an empty one ends it.
            Escape::Osc(body) => {
                if let Some(rest) = body.strip_prefix(b"8;") {
                    let target = rest.splitn(2, |&b| b == b';').nth(1).unwrap_or_default();
                    end_link(&mut inked, link.take());
                    let start = inked.text.len();
                    link = (!target.is_empty())
                        .then(|| targets.get(target))
                        .flatten()
                        .map(|target| (target, start));
                }
            }
            Escape::Other => {}
        }
    }
    close(&mut inked, look, run_start);
    end_link(&mut inked, link);
    inked
}

/// Ends the run of the link `link` started, at the text's end, if it holds a byte.
fn end_link(inked: &mut Inked, link: Option<(Arc<str>, usize)>) {
    let end = inked.text.len();
    if let Some((target, start)) = link
        && end > start
    {
        inked.links.push((start..end, target));
    }
}

/// Ends the run of `look` from `start` to the text's end, if it is not the default and holds a
/// byte.
fn close(inked: &mut Inked, look: Look, start: usize) {
    let end = inked.text.len();
    if look != Look::default() && end > start {
        inked.runs.push((start..end, look));
    }
}

/// Where the escape sequence at `at` ends, and what it is. An OSC or another string sequence
/// ends at BEL or ST; a CSI at its final byte; any other escape takes the byte after it. An
/// OSC cut short by the text's end is no OSC.
fn escape(bytes: &[u8], at: usize) -> (usize, Escape<'_>) {
    match bytes.get(at + 1) {
        Some(b'[') => {
            let start = at + 2;
            let end = (start..bytes.len())
                .find(|&i| (0x40..=0x7e).contains(&bytes[i]))
                .unwrap_or(bytes.len());
            let sgr = (bytes.get(end) == Some(&b'm')).then(|| &bytes[start..end]);
            (end + 1, sgr.map_or(Escape::Other, Escape::Sgr))
        }
        Some(&kind @ (b']' | b'P' | b'_' | b'^' | b'X')) => {
            let start = at + 2;
            let mut i = start;
            let ended = |end: usize| {
                if kind == b']' {
                    Escape::Osc(&bytes[start..end])
                } else {
                    Escape::Other
                }
            };
            while i < bytes.len() {
                if bytes[i] == 0x07 {
                    return (i + 1, ended(i));
                }
                if bytes[i] == 0x1b && bytes.get(i + 1) == Some(&b'\\') {
                    return (i + 2, ended(i));
                }
                i += 1;
            }
            (bytes.len(), Escape::Other)
        }
        Some(_) => (at + 2, Escape::Other),
        None => (at + 1, Escape::Other),
    }
}

/// The look after the SGR `params` from `look`, in their `;` and `:` forms: the reset, the
/// attributes and their ends, the underline's styles, and the foreground's, background's and
/// underline's colors.
fn apply(mut look: Look, params: &[u8]) -> Look {
    // Each parameter, its sub-parameters (`:`) kept together.
    let groups: Vec<Vec<Option<u16>>> = params
        .split(|&byte| byte == b';')
        .map(|group| group.split(|&byte| byte == b':').map(number).collect())
        .collect();
    let mut i = 0;
    while i < groups.len() {
        let group = &groups[i];
        let code = group.first().copied().flatten().unwrap_or(0);
        let attrs = look.attrs;
        match code {
            0 => look = Look::default(),
            1 => look.attrs = attrs.with(Attrs::BOLD),
            2 => look.attrs = attrs.with(Attrs::DIM),
            3 => look.attrs = attrs.with(Attrs::ITALIC),
            4 => look.underline = underline(group.get(1).copied().flatten()),
            5 | 6 => look.attrs = attrs.with(Attrs::BLINK),
            7 => look.attrs = attrs.with(Attrs::INVERSE),
            8 => look.attrs = attrs.with(Attrs::HIDDEN),
            9 => look.attrs = attrs.with(Attrs::STRIKE),
            21 => look.underline = Underline::Double,
            22 => look.attrs = attrs.without(Attrs::BOLD).without(Attrs::DIM),
            23 => look.attrs = attrs.without(Attrs::ITALIC),
            24 => look.underline = Underline::None,
            25 => look.attrs = attrs.without(Attrs::BLINK),
            27 => look.attrs = attrs.without(Attrs::INVERSE),
            28 => look.attrs = attrs.without(Attrs::HIDDEN),
            29 => look.attrs = attrs.without(Attrs::STRIKE),
            53 => look.attrs = attrs.with(Attrs::OVERLINE),
            55 => look.attrs = attrs.without(Attrs::OVERLINE),
            30..=37 => look.fg = palette(code - 30),
            39 => look.fg = Color::Default,
            40..=47 => look.bg = palette(code - 40),
            49 => look.bg = Color::Default,
            59 => look.underline_color = Color::Default,
            90..=97 => look.fg = palette(code - 90 + 8),
            100..=107 => look.bg = palette(code - 100 + 8),
            38 | 48 | 58 => {
                let (color, taken) = if group.len() > 1 {
                    // `38:5:N` or `38:2:[space]:R:G:B`.
                    let rest: Vec<u16> = group[1..].iter().map(|n| n.unwrap_or(0)).collect();
                    (extended(&rest, true), 0)
                } else {
                    // `38;5;N` or `38;2;R;G;B`, from the parameters after it.
                    let rest: Vec<u16> = (groups[i + 1..].iter())
                        .map(|group| group.first().copied().flatten().unwrap_or(0))
                        .collect();
                    let taken = match rest.first() {
                        Some(5) => 2,
                        Some(2) => 4,
                        _ => 0,
                    };
                    (extended(&rest, false), taken)
                };
                if let Some(color) = color {
                    match code {
                        38 => look.fg = color,
                        48 => look.bg = color,
                        _ => look.underline_color = color,
                    }
                }
                i += taken;
            }
            _ => {}
        }
        i += 1;
    }
    look
}

/// One of the 16 colors, `n` below 16.
fn palette(n: u16) -> Color {
    Color::Indexed(u8::try_from(n).unwrap_or(0))
}

/// The underline `4:N` sets; a bare `4` is a single one.
fn underline(style: Option<u16>) -> Underline {
    match style {
        None | Some(1) => Underline::Single,
        Some(2) => Underline::Double,
        Some(3) => Underline::Curly,
        Some(4) => Underline::Dotted,
        Some(5) => Underline::Dashed,
        Some(_) => Underline::None,
    }
}

/// `5, N` or `2, R, G, B` (with a color space before R in the `:` form when given there).
fn extended(rest: &[u16], colon: bool) -> Option<Color> {
    let byte = |n: u16| u8::try_from(n).ok();
    let rgb = |r, g, b| {
        Some(Color::Rgb(Rgb {
            r: byte(r)?,
            g: byte(g)?,
            b: byte(b)?,
        }))
    };
    match rest {
        [5, n, ..] => byte(*n).map(Color::Indexed),
        [2, _, r, g, b, ..] if colon => rgb(*r, *g, *b),
        [2, r, g, b, ..] => rgb(*r, *g, *b),
        _ => None,
    }
}

/// A parameter's number, `None` for an empty one.
fn number(bytes: &[u8]) -> Option<u16> {
    std::str::from_utf8(bytes).ok()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{Inked, read};
    use crate::snapshot::{Attrs, Color, Look, Rgb, Underline};

    fn inked(bytes: &[u8]) -> (String, Vec<(std::ops::Range<usize>, Look)>) {
        let Inked { text, runs, .. } = read(bytes);
        (String::from_utf8(text).unwrap(), runs)
    }

    #[test]
    fn osc_8_marks_its_runs_and_a_target_that_may_not_be_one_none() {
        let read = read(
            b"a\x1b]8;id=1;https://x/;y\x07bc\x1b]8;;\x1b\\d\x1b]8;;https://y\x1b\\e\
              \x1b]8;;https://z\x1b\\f\x1b]8;;https://\xe2\x80\xaex\x1b\\g\x1b]8;;https://cut",
        );
        let links: Vec<(std::ops::Range<usize>, &str)> = (read.links.iter())
            .map(|(range, target)| (range.clone(), &**target))
            .collect();
        assert_eq!(String::from_utf8(read.text).unwrap(), "abcdefg");
        assert_eq!(
            links,
            [
                (1..3, "https://x/;y"),
                (4..5, "https://y"),
                (5..6, "https://z")
            ],
            "one link starting another ends it; a bidi target and an unended OSC are none"
        );
    }

    fn fg(color: Color) -> Look {
        Look {
            fg: color,
            ..Look::default()
        }
    }

    #[test]
    fn colors_are_read_and_other_escapes_dropped() {
        let (text, runs) = inked(
            b"\x1b]4;0;rgb:1d/1f/21\x1b\\a\x1b[0m\x1b[38;5;1mred\x1b[0m b\x1b[38;5;200mx\
              \x1b[38;2;1;2;3my\x1b[0m\r\nplain \x1b[91mz\x1b[39m.",
        );
        assert_eq!(text, "ared bxy\r\nplain z.");
        assert_eq!(
            runs,
            [
                (1..4, fg(Color::Indexed(1))),
                (6..7, fg(Color::Indexed(200))),
                (7..8, fg(Color::Rgb(Rgb { r: 1, g: 2, b: 3 }))),
                (16..17, fg(Color::Indexed(9))),
            ]
        );
    }

    #[test]
    fn colon_forms_and_odd_parameters_are_read_or_left() {
        // `38;9` sets no color and leaves `9`, a strike; `;31` resets, then sets red.
        let (_, runs) = inked(b"\x1b[38:5:3ma\x1b[38:2::9:8:7mb\x1b[38;9mc\x1b[;31md");
        let rgb = fg(Color::Rgb(Rgb { r: 9, g: 8, b: 7 }));
        let struck = Look {
            attrs: Attrs::STRIKE,
            ..rgb
        };
        assert_eq!(
            runs,
            [
                (0..1, fg(Color::Indexed(3))),
                (1..2, rgb),
                (2..3, struck),
                (3..4, fg(Color::Indexed(1))),
            ]
        );
        // An escape cut short ends the text.
        assert_eq!(inked(b"x\x1b[31").0, "x");
        assert_eq!(inked(b"x\x1b]4;1").0, "x");
    }

    /// The background, the underline with its style and color, and the attributes are read,
    /// and each ends at its own code.
    #[test]
    fn the_whole_look_is_read_and_each_part_ends_on_its_own() {
        let (text, runs) = inked(
            b"\x1b[1;2;7;9;44;4:3;58;2;9;8;7ma\x1b[22;27mb\x1b[24;29;49;103mc\x1b[0;21;8;100md",
        );
        assert_eq!(text, "abcd");
        let curly = Look {
            bg: Color::Indexed(4),
            underline: Underline::Curly,
            underline_color: Color::Rgb(Rgb { r: 9, g: 8, b: 7 }),
            attrs: Attrs::BOLD
                .with(Attrs::DIM)
                .with(Attrs::INVERSE)
                .with(Attrs::STRIKE),
            ..Look::default()
        };
        let plain_b = Look {
            attrs: Attrs::STRIKE,
            ..curly
        };
        let c = Look {
            bg: Color::Indexed(11),
            underline_color: curly.underline_color,
            ..Look::default()
        };
        let d = Look {
            bg: Color::Indexed(8),
            underline: Underline::Double,
            attrs: Attrs::HIDDEN,
            ..Look::default()
        };
        assert_eq!(runs, [(0..1, curly), (1..2, plain_b), (2..3, c), (3..4, d)]);
    }
}
