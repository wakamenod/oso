//! Shift_JIS and EUC-JP (ADR 0022, as amended; ADR 0384, step 8): telling from a file's bytes that it is in one of
//! them, and reading it.
//!
//! Must not depend on: `rope`, `display_map` or file I/O.
//!
//! - **The guess** is asked for bytes that are no UTF-8. It counts characters and keeps none: ordinary ones are kana,
//!   the kanji of JIS's first level, and full-width signs, where two or more stand together.
//! - Text of other encodings is often valid here, and is told apart so: `don’t` in Windows' Latin encoding has a
//!   lone kanji in Shift_JIS, a Russian word leaves half a character over, and Korean is kanji without kana in
//!   EUC-JP. What is not surely Japanese is not taken for it.
//! - EUC-JP read as Shift_JIS is half-width katakana, which count little.
//! - Shift_JIS is read as Windows writes it, with NEC's and IBM's characters.
//! - A byte that is in no character is invalid, as in UTF-8.

use encoding_rs::{DecoderResult, EUC_JP, SHIFT_JIS};

use super::{Decoded, Encoding};

/// What a file's bytes are in one of the encodings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Counts {
    /// Kana and the other ordinary characters, those that stand alone left out.
    kana: usize,
    ordinary: usize,
    /// Half-width katakana.
    half: usize,
    /// Characters seldom used, and ordinary ones that stand alone.
    rare: usize,
    /// Bytes that are in no character.
    errors: usize,
}

/// A character's kind.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Kana,
    Ordinary,
    Half,
    Rare,
}

/// The encoding `bytes` are in, which are no UTF-8 and the start of a file from its first byte that is not ASCII on, or
/// the `whole` of it. UTF-8, with bytes that are wrong in it, where none is likely.
pub(super) fn guess(bytes: &[u8], whole: bool) -> Encoding {
    if is_broken_utf8(bytes) {
        return Encoding::Utf8;
    }
    let score = |encoding: Encoding| {
        let counts = count(bytes, encoding, whole);
        counts.score(encoding).map(|score| (score, encoding))
    };
    match (score(Encoding::ShiftJis), score(Encoding::EucJp)) {
        (Some(one), Some(other)) if other.0 > one.0 => other.1,
        (Some((_, likely)), _) | (None, Some((_, likely))) => likely,
        (None, None) => Encoding::Utf8,
    }
}

/// Whether more characters of `bytes` are right in UTF-8 than bytes are wrong: a file in it with a fault.
fn is_broken_utf8(bytes: &[u8]) -> bool {
    let (mut right, mut wrong) = (0, 0);
    for chunk in bytes.utf8_chunks() {
        right += chunk.valid().chars().filter(|c| !c.is_ascii()).count();
        wrong += chunk.invalid().len();
    }
    right > wrong
}

impl Counts {
    /// How much of it, in percent, is ordinary Japanese, if it is likely to be in `encoding`.
    fn score(self, encoding: Encoding) -> Option<usize> {
        let ordinary = self.kana + self.ordinary;
        let all = ordinary + self.rare + self.half / 4;
        // Korean, and Chinese, in their own encodings have every character of EUC-JP but the kana.
        let others = encoding == Encoding::EucJp && self.kana * 200 < ordinary;
        let likely =
            ordinary > 0 && !others && self.errors * 100 <= all && ordinary * 100 >= all * 60;
        likely.then(|| ordinary * 100 / all)
    }

    fn add(&mut self, kind: Kind, alone: bool) {
        match kind {
            Kind::Half => self.half += 1,
            Kind::Rare => self.rare += 1,
            _ if alone => self.rare += 1,
            Kind::Kana => self.kana += 1,
            Kind::Ordinary => self.ordinary += 1,
        }
    }
}

/// Counts the characters of `bytes` in `encoding`. One cut off at the end is an error if they are the `whole`.
fn count(bytes: &[u8], encoding: Encoding, whole: bool) -> Counts {
    let mut counts = Counts::default();
    let mut at = 0;
    // The character before, if nothing is between, and whether it has company already.
    let mut before: Option<(Kind, bool)> = None;
    while let Some(&byte) = bytes.get(at) {
        let rest = &bytes[at..];
        let read = match encoding {
            _ if byte.is_ascii() => None,
            Encoding::EucJp => Some(euc_jp(rest)),
            _ => Some(shift_jis(rest)),
        };
        let (kind, len) = match read {
            None => (None, 1),
            Some(Ok((kind, len))) => (Some(kind), len),
            Some(Err(Wrong::Cut)) if !whole => break,
            Some(Err(_)) => {
                counts.errors += 1;
                (None, 1)
            }
        };
        if let Some((one, company)) = before.take() {
            counts.add(one, !company && kind.is_none());
            before = kind.map(|kind| (kind, true));
        } else {
            before = kind.map(|kind| (kind, false));
        }
        at += len;
    }
    if let Some((last, company)) = before {
        counts.add(last, !company);
    }
    counts
}

/// Why no character starts at a byte.
enum Wrong {
    /// The bytes end in it.
    Cut,
    Byte,
}

/// The kind and length of the character `bytes` start with in Shift_JIS, which is not ASCII.
fn shift_jis(bytes: &[u8]) -> Result<(Kind, usize), Wrong> {
    let lead = bytes[0];
    match lead {
        0xa1..=0xdf => return Ok((Kind::Half, 1)),
        0x81..=0x9f | 0xe0..=0xfc => {}
        _ => return Err(Wrong::Byte),
    }
    let trail = *bytes.get(1).ok_or(Wrong::Cut)?;
    if !matches!(trail, 0x40..=0x7e | 0x80..=0xfc) {
        return Err(Wrong::Byte);
    }
    let kind = match (lead, trail) {
        (0x82, 0x9f..) | (0x83, ..=0x96) => Kind::Kana,
        (0x81 | 0x82, _) | (0x88, 0x9f..) | (0x89..=0x97, _) | (0x98, ..=0x72) => Kind::Ordinary,
        _ => Kind::Rare,
    };
    Ok((kind, 2))
}

/// As [`shift_jis`], in EUC-JP.
fn euc_jp(bytes: &[u8]) -> Result<(Kind, usize), Wrong> {
    let next = |at: usize| match bytes.get(at) {
        None => Err(Wrong::Cut),
        Some(byte @ 0xa1..=0xfe) => Ok(*byte),
        Some(_) => Err(Wrong::Byte),
    };
    let kind = match bytes[0] {
        0x8e => return next(1).map(|_| (Kind::Half, 2)),
        0x8f => return next(1).and(next(2)).map(|_| (Kind::Rare, 3)),
        0xa4 | 0xa5 => Kind::Kana,
        0xa1 | 0xa3 | 0xb0..=0xcf => Kind::Ordinary,
        0xa2 | 0xa6..=0xaf | 0xd0..=0xfe => Kind::Rare,
        _ => return Err(Wrong::Byte),
    };
    next(1).map(|_| (kind, 2))
}

/// Reads one of the two, piece by piece.
pub(super) struct Reader {
    decoder: encoding_rs::Decoder,
    /// The last bytes of the pieces before: a character that is wrong may have started there.
    last: [u8; 3],
}

impl std::fmt::Debug for Reader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Reader").finish_non_exhaustive()
    }
}

impl Reader {
    /// A reader of `encoding`, or none for UTF-8.
    pub(super) fn of(encoding: Encoding) -> Option<Self> {
        let encoding = match encoding {
            Encoding::Utf8 => return None,
            Encoding::ShiftJis => SHIFT_JIS,
            Encoding::EucJp => EUC_JP,
        };
        Some(Self {
            decoder: encoding.new_decoder_without_bom_handling(),
            last: [0; 3],
        })
    }

    /// Reads the next piece, the file's `end` if nothing follows, and appends its text to `out`.
    pub(super) fn read(&mut self, input: &[u8], end: bool, out: &mut Decoded) {
        let mut at = 0;
        loop {
            let rest = &input[at..];
            let most = self
                .decoder
                .max_utf8_buffer_length_without_replacement(rest.len());
            out.text.reserve(most.unwrap_or(rest.len()).max(8));
            let (result, read) =
                (self.decoder).decode_to_string_without_replacement(rest, &mut out.text, end);
            at += read;
            match result {
                DecoderResult::InputEmpty => break,
                DecoderResult::OutputFull => {}
                DecoderResult::Malformed(len, after) => {
                    let (len, after) = (usize::from(len), usize::from(after));
                    for back in (after + 1..=after + len).rev() {
                        out.push_invalid(&[self.byte_before(&input[..at], back)]);
                    }
                }
            }
        }
        for &byte in &input[input.len().saturating_sub(self.last.len())..] {
            self.last.rotate_left(1);
            self.last[2] = byte;
        }
    }

    /// The byte `back` bytes before the end of `read`, what was read of this piece, or of those before it.
    fn byte_before(&self, read: &[u8], back: usize) -> u8 {
        match read.len().checked_sub(back) {
            Some(at) => read[at],
            None => self.last[self.last.len() + read.len() - back],
        }
    }
}

#[cfg(test)]
mod tests;
