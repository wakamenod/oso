//! What `je test` writes, as `*jejeje*` shows it (ADR 0191): read as it comes, cut into whole
//! lines, cleaned and painted, and summed up for the echo area.
//!
//! Must not depend on: processes, the editor or the UI thread; plain functions over the bytes a
//! run gave.
//!
//! - `je` colours its verdicts whatever `NO_COLOR` says, so its SGR sequences (`ESC [` digits
//!   and `;` then `m`) are taken out; every other control, invisible or bidi character is
//!   written out as `\u{…}` ([`printable`]), so nothing it writes changes how the text around
//!   it looks.
//! - At most [`MAX_SHOWN`] bytes of a run are shown, counted as shown, escapes written out
//!   included, and shared by the compile and the test; then a line says so, and what comes
//!   after is still read for the summary, never kept.
//! - The runs are highlights already, so the UI thread lays them over the text as they are.
//! - A line is at most [`MAX_LINE`] characters shown; the rest of it is dropped as it comes.

use std::borrow::Cow;

use oso_core::syntax::Highlight;

use crate::git::printable;

/// The most bytes of a run's output shown.
pub(super) const MAX_SHOWN: usize = 1024 * 1024;
/// The most characters of a line shown.
const MAX_LINE: usize = 2000;
/// The most bytes of a line held while its end has not come: past it, the rest of the line
/// is dropped as it comes.
const MAX_HELD: usize = 16 * 1024;

/// What a run of `*jejeje*`'s text is: one of the `Jejeje*` highlights.
pub(super) type Paint = Highlight;

/// Text to add at the end of `*jejeje*`, with its runs: lengths in bytes that cover it, each
/// with its highlight or none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Chunk {
    pub(super) text: String,
    pub(super) runs: Vec<(usize, Option<Paint>)>,
}

impl Chunk {
    /// Adds `line` and a line break, `paint` over the line's words if it has one.
    pub(super) fn line(&mut self, line: &str, paint: Option<Paint>) {
        self.push(line, paint);
        self.push("\n", None);
    }

    /// Takes the start of the text, at most `max` bytes and ending at a line break if one is in
    /// them, with its runs; the rest stays.
    pub(super) fn split_front(&mut self, max: usize) -> Self {
        if self.text.len() <= max {
            return std::mem::take(self);
        }
        let room = &self.text[..self.text.floor_char_boundary(max)];
        let at = room.rfind('\n').map_or(room.len(), |at| at + 1);
        let rest = self.text.split_off(at);
        let front = std::mem::replace(&mut self.text, rest);
        let (mut runs, mut left) = (Vec::new(), at);
        let mut kept = self.runs.drain(..).peekable();
        while left > 0 {
            let Some((len, paint)) = kept.next() else {
                break;
            };
            if len <= left {
                runs.push((len, paint));
                left -= len;
            } else {
                runs.push((left, paint));
                let rest: Vec<_> = std::iter::once((len - left, paint)).chain(kept).collect();
                self.runs = rest;
                return Self { text: front, runs };
            }
        }
        self.runs = kept.collect();
        Self { text: front, runs }
    }

    /// Adds `text` with `paint`, joining it to the last run if that has the same.
    fn push(&mut self, text: &str, paint: Option<Paint>) {
        if text.is_empty() {
            return;
        }
        self.text.push_str(text);
        match self.runs.last_mut() {
            Some((len, last)) if *last == paint => *len += text.len(),
            _ => self.runs.push((text.len(), paint)),
        }
    }

    /// Adds `other` at the end.
    pub(super) fn extend(&mut self, other: Self) {
        if self.is_empty() {
            *self = other;
            return;
        }
        let mut at = 0;
        for (len, paint) in other.runs {
            self.push(&other.text[at..at + len], paint);
            at += len;
        }
    }

    /// Whether it holds nothing.
    pub(super) fn is_empty(&self) -> bool {
        self.text.is_empty()
    }
}

/// How the samples went, as the lines told.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Tally {
    pub(super) accepted: usize,
    pub(super) failed: usize,
    pub(super) skipped: usize,
    /// "All N tests passed!" or "N / M passed", as `je` said them.
    pub(super) said: Option<(usize, usize)>,
}

impl Tally {
    /// What the echo area says once the run ended.
    pub(super) fn summary(&self) -> String {
        match self.said {
            Some((passed, total)) if passed == total => format!("✓ All {total} tests passed!"),
            Some((passed, total)) => format!("{passed} / {total} passed"),
            None if self.accepted + self.failed + self.skipped > 0 => format!(
                "{} AC, {} failed, {} skipped",
                self.accepted, self.failed, self.skipped
            ),
            None => "je test complete".to_owned(),
        }
    }
}

/// The lines of one run, read as its bytes come.
#[derive(Debug)]
pub(super) struct Lines {
    /// The start of a line whose end has not come.
    held: Vec<u8>,
    /// Whether the held line went past [`MAX_HELD`]: the rest of it is dropped.
    overlong: bool,
    /// The bytes it may show in all, and still.
    max: usize,
    room: usize,
    /// Whether the output was cut, and said so.
    cut: bool,
    tally: Tally,
}

impl Default for Lines {
    fn default() -> Self {
        Self::new(MAX_SHOWN)
    }
}

impl Lines {
    /// Lines that may show `room` bytes: what is left of a run's [`MAX_SHOWN`].
    pub(super) fn new(room: usize) -> Self {
        Self {
            held: Vec::new(),
            overlong: false,
            max: room,
            room,
            cut: false,
            tally: Tally::default(),
        }
    }

    /// Lines that may show what this may still show, a run's next stream's.
    pub(super) fn rest(&self) -> Self {
        Self {
            max: self.max,
            ..Self::new(self.room)
        }
    }

    /// The bytes it may still show.
    #[cfg(test)]
    pub(super) fn room(&self) -> usize {
        self.room
    }

    /// Takes `bytes`, the next ones the run wrote, and gives the whole lines among them that
    /// are shown.
    pub(super) fn feed(&mut self, bytes: &[u8]) -> Chunk {
        let mut chunk = Chunk::default();
        let mut rest = bytes;
        while let Some(end) = rest.iter().position(|&b| b == b'\n') {
            self.hold(&rest[..end]);
            self.end_line(&mut chunk);
            rest = &rest[end + 1..];
        }
        self.hold(rest);
        chunk
    }

    /// Gives the line whose end never came, once the run ended.
    pub(super) fn finish(&mut self) -> Chunk {
        let mut chunk = Chunk::default();
        if !self.held.is_empty() || self.overlong {
            self.end_line(&mut chunk);
        }
        chunk
    }

    /// How the samples went, as far as the lines told.
    pub(super) fn tally(&self) -> Tally {
        self.tally
    }

    /// Whether the output was cut.
    #[cfg(test)]
    pub(super) fn was_cut(&self) -> bool {
        self.cut
    }

    fn hold(&mut self, bytes: &[u8]) {
        let room = MAX_HELD.saturating_sub(self.held.len());
        if bytes.len() > room {
            self.overlong = true;
        }
        self.held.extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    /// Ends the held line: counted, and shown while the run has room.
    fn end_line(&mut self, chunk: &mut Chunk) {
        let overlong = std::mem::take(&mut self.overlong);
        let mut held = std::mem::take(&mut self.held);
        let raw = String::from_utf8_lossy(&held);
        let raw = raw.strip_suffix('\r').unwrap_or(&raw);
        let plain = without_colours(raw);
        self.count(&plain);
        if !self.cut {
            let mut shown = printable(&plain, MAX_LINE);
            if overlong && !shown.ends_with('…') {
                shown.push('…');
            }
            if shown.len() < self.room {
                self.room -= shown.len() + 1;
                painted(chunk, &shown);
            } else {
                self.cut = true;
                self.room = 0;
                chunk.line(
                    &format!("[output cut at {}]", size(self.max)),
                    Some(Paint::JejejeDetail),
                );
            }
        }
        // Its room is kept for the next line.
        drop(plain);
        held.clear();
        self.held = held;
    }

    fn count(&mut self, line: &str) {
        match verdict(line).map(|(_, paint)| paint) {
            Some(Paint::JejejeAc) => self.tally.accepted += 1,
            Some(Paint::JejejeSkip) => self.tally.skipped += 1,
            Some(_) => self.tally.failed += 1,
            None => {
                if let Some(said) = all_passed(line).or_else(|| some_passed(line)) {
                    self.tally.said = Some(said);
                }
            }
        }
    }
}

/// `bytes` as a person reads a size: `1 MiB`, `64 KiB`.
fn size(bytes: usize) -> String {
    if bytes >= 1 << 20 && bytes.is_multiple_of(1 << 20) {
        format!("{} MiB", bytes >> 20)
    } else if bytes >= 1 << 10 && bytes.is_multiple_of(1 << 10) {
        format!("{} KiB", bytes >> 10)
    } else {
        format!("{bytes} bytes")
    }
}

/// `text` without its SGR sequences: `ESC [`, digits, `;` and `:`, then `m`. Any other escape
/// stays, for [`printable`] to write out.
pub(super) fn without_colours(text: &str) -> Cow<'_, str> {
    if !text.contains('\u{1b}') {
        return Cow::Borrowed(text);
    }
    let mut kept = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('\u{1b}') {
        kept.push_str(&rest[..at]);
        let tail = &rest[at..];
        let params = tail[1..].strip_prefix('[').map(|after| {
            after
                .bytes()
                .take_while(|b| b.is_ascii_digit() || *b == b';' || *b == b':')
        });
        match params.map(Iterator::count) {
            Some(n) if tail.as_bytes().get(2 + n) == Some(&b'm') => rest = &tail[3 + n..],
            _ => {
                kept.push('\u{1b}');
                rest = &tail[1..];
            }
        }
    }
    kept.push_str(rest);
    Cow::Owned(kept)
}

/// Adds `line`, cleaned, with its verdict, its label or its summary painted.
fn painted(chunk: &mut Chunk, line: &str) {
    if let Some((range, paint)) = verdict(line) {
        chunk.push(&line[..range.start], None);
        chunk.push(&line[range.clone()], Some(paint));
        chunk.line(&line[range.end..], None);
    } else if let Some(label) = label(line) {
        chunk.push(&line[..2], None);
        chunk.push(&line[2..label], Some(Paint::JejejeDetail));
        chunk.line(&line[label..], None);
    } else if all_passed(line).is_some() {
        chunk.line(line, Some(Paint::JejejeAc));
    } else if some_passed(line).is_some() {
        chunk.line(line, Some(Paint::JejejeWa));
    } else {
        chunk.line(line, None);
    }
}

/// The verdict of a sample's line, `LABEL: AC (12ms)`, and where its word is: the first `: `
/// after a label with no `:`, as jejeje.el reads it.
fn verdict(line: &str) -> Option<(std::ops::Range<usize>, Paint)> {
    let start = line.find(": ")? + 2;
    let word = &line[start..];
    let (name, paint) = [
        ("AC", Paint::JejejeAc),
        ("WA", Paint::JejejeWa),
        ("TLE", Paint::JejejeTle),
        ("RE", Paint::JejejeRe),
        ("SKIP", Paint::JejejeSkip),
    ]
    .into_iter()
    .find(|(name, _)| {
        word.strip_prefix(name)
            .is_some_and(|after| after.is_empty() || after.starts_with(' '))
    })?;
    Some((start..start + name.len(), paint))
}

/// The end of a wrong answer's label, `  Input :`, `  Expected :` or `  Actual :`.
fn label(line: &str) -> Option<usize> {
    ["  Input :", "  Expected :", "  Actual :"]
        .into_iter()
        .find(|label| line.starts_with(label))
        .map(str::len)
}

/// "All N tests passed!", as N of N.
fn all_passed(line: &str) -> Option<(usize, usize)> {
    let total = line
        .strip_prefix("All ")?
        .strip_suffix(" tests passed!")?
        .parse()
        .ok()?;
    Some((total, total))
}

/// "N / M passed".
fn some_passed(line: &str) -> Option<(usize, usize)> {
    let (passed, rest) = line.trim().split_once(" / ")?;
    let total = rest.strip_suffix(" passed")?;
    Some((passed.parse().ok()?, total.parse().ok()?))
}

#[cfg(test)]
#[path = "results_tests.rs"]
mod tests;
