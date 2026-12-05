//! A tangled target's text in the coding Emacs 32 writes it in: UTF-8, UTF-8 with a
//! signature, Latin-1, EUC-JP, Shift_JIS, CP932 or ISO-2022-JP, with LF, CRLF or CR line
//! breaks.
//!
//! Must not depend on: `buffer`, `syntax` or `display_map`.
//!
//! The Japanese codings use `encoding_rs`'s WHATWG encoders, whose tables differ from Emacs's.
//! A character Emacs would write as other bytes, or would ask about as it cannot write it, is
//! refused, never written another way:
//!
//! - in EUC-JP, Shift_JIS and ISO-2022-JP, the NEC and IBM characters WHATWG adds in JIS rows
//!   13 and 89 to 92, and the characters WHATWG maps where Emacs maps their look-alikes
//!   (U+2015, U+2225, U+FF0D, U+FF5E, U+FFE0 to U+FFE2);
//! - U+00A5 and U+203E, which Emacs writes in EUC-JP and Shift_JIS through other means, and
//!   in ISO-2022-JP returns from differently;
//! - U+0080 in Shift_JIS and CP932, and U+2212 in CP932;
//! - in ISO-2022-JP, the halfwidth katakana, which WHATWG writes full width.
//!
//! What Emacs writes and WHATWG does not is refused too: JIS X 0212 in EUC-JP, CP932's
//! user-defined area, and the controls ISO-2022-JP leaves out. `differential_tests` checks
//! this against every code point Emacs writes, from tables made with `emacs -Q`.

use std::borrow::Cow;

use encoding_rs::{EUC_JP, EncoderResult, Encoding, ISO_2022_JP, SHIFT_JIS};

use super::{Charset, Coding, Eol};

/// The characters WHATWG maps where Emacs maps their look-alikes, or does not map.
const LOOK_ALIKES: [char; 7] = [
    '\u{2015}', '\u{2225}', '\u{ff0d}', '\u{ff5e}', '\u{ffe0}', '\u{ffe1}', '\u{ffe2}',
];

/// The bytes of `text` in `coding`, or `None` if a character cannot be written as Emacs
/// writes it.
pub(in crate::org::tangle) fn encode(text: &str, coding: Coding) -> Option<Vec<u8>> {
    let text = match coding.eol {
        Eol::Lf => Cow::Borrowed(text),
        Eol::CrLf => Cow::Owned(text.replace('\n', "\r\n")),
        Eol::Cr => Cow::Owned(text.replace('\n', "\r")),
    };
    match coding.charset {
        Charset::Utf8 => Some(text.as_bytes().to_vec()),
        Charset::Utf8Signature => {
            let mut bytes = "\u{feff}".as_bytes().to_vec();
            bytes.extend_from_slice(text.as_bytes());
            Some(bytes)
        }
        Charset::Latin1 => text.chars().map(|c| u8::try_from(c).ok()).collect(),
        Charset::EucJp => japanese(&text, EUC_JP, |c| {
            LOOK_ALIKES.contains(&c) || is_yen_or_overline(c)
        })
        .filter(|bytes| !euc_jp_in_extension_rows(bytes)),
        Charset::ShiftJis => japanese(&text, SHIFT_JIS, |c| {
            LOOK_ALIKES.contains(&c) || is_yen_or_overline(c) || c == '\u{80}'
        })
        .filter(|bytes| !shift_jis_in_extension_rows(bytes)),
        Charset::Cp932 => japanese(&text, SHIFT_JIS, |c| {
            matches!(c, '\u{80}' | '\u{a5}' | '\u{203e}' | '\u{2212}')
        }),
        Charset::Iso2022Jp => japanese(&text, ISO_2022_JP, |c| {
            LOOK_ALIKES.contains(&c)
                || is_yen_or_overline(c)
                || ('\u{ff61}'..='\u{ff9f}').contains(&c)
        })
        .filter(|bytes| !iso_2022_jp_in_extension_rows(bytes)),
    }
}

fn is_yen_or_overline(c: char) -> bool {
    c == '\u{a5}' || c == '\u{203e}'
}

/// `text` through `encoding`'s encoder, unless a character is `refused` or unmappable.
fn japanese(
    text: &str,
    encoding: &'static Encoding,
    refused: impl Fn(char) -> bool,
) -> Option<Vec<u8>> {
    if text.chars().any(refused) {
        return None;
    }
    let mut encoder = encoding.new_encoder();
    let mut out = Vec::with_capacity(text.len() + 8);
    let mut rest = text;
    loop {
        let (result, read) =
            encoder.encode_from_utf8_to_vec_without_replacement(rest, &mut out, true);
        rest = &rest[read..];
        match result {
            EncoderResult::InputEmpty => return Some(out),
            EncoderResult::OutputFull => out.reserve(rest.len() + 8),
            EncoderResult::Unmappable(_) => return None,
        }
    }
}

/// Whether EUC-JP `bytes` hold a character in JIS row 13 or 89 to 92.
fn euc_jp_in_extension_rows(bytes: &[u8]) -> bool {
    let mut at = 0;
    while let Some(&lead) = bytes.get(at) {
        at += match lead {
            0x00..=0x7f => 1,
            0x8e => 2,
            0x8f | 0xad | 0xf9..=0xfc => return true,
            _ => 2,
        };
    }
    false
}

/// Whether Shift_JIS `bytes` hold a character in JIS row 13 or 89 to 92, or NEC's selection
/// of IBM's.
fn shift_jis_in_extension_rows(bytes: &[u8]) -> bool {
    let mut at = 0;
    while let Some(&lead) = bytes.get(at) {
        at += match lead {
            0x00..=0x80 | 0xa0..=0xdf => 1,
            0x87 | 0xed | 0xee | 0xfa..=0xfc => return true,
            _ => 2,
        };
    }
    false
}

/// Whether ISO-2022-JP `bytes` hold a JIS X 0208 character in row 13 or 89 to 92.
fn iso_2022_jp_in_extension_rows(bytes: &[u8]) -> bool {
    let mut jis = false;
    let mut at = 0;
    while let Some(&byte) = bytes.get(at) {
        if byte == 0x1b {
            jis = bytes.get(at + 1..at + 3) == Some(b"$B");
            at += 3;
        } else if jis && byte != b'\n' && byte != b'\r' {
            if byte == 0x2d || (0x79..=0x7c).contains(&byte) {
                return true;
            }
            at += 2;
        } else {
            at += 1;
        }
    }
    false
}
