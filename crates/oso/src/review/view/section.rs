//! One file's section of a review buffer (ADR 0122, "The views"): its header, its notes and its
//! hunks as text, the rows that say what each line is, and the highlights each line takes.
//!
//! Must not depend on: `app`, `dispatch`, git or the file system; this lays out a reading it is
//! given, on the review's view thread.
//!
//! - Every line ends in `\n`, which this writes itself: a file's own line ending, `\r\n` or
//!   none, is taken off and said in a note, so that a row is always one buffer line.
//! - A path's newline is shown as `␤`, so that no path can make a line of its own. Its other
//!   bytes, and a line's, go in as they are: invalid UTF-8 shows as `\xNN` and controls as the
//!   display map shows them.
//! - What a line is goes in its [`Section`], never read back from its text.
//! - Highlights are counted in the decoded text's bytes, where each invalid byte is a U+FFFD
//!   of three, as the loader decodes it.
//! - Each hunk has the unchanged lines around it ([`context`](super::context)) before its
//!   header and after its lines; its header stays where hunks join, as it holds the hunk's
//!   decision and is where the keys on a hunk act.
//! - Comments go in as cards ([`cards`](super::cards)) among the lines; a file that may hold
//!   secrets shows only how many it has.

use std::fmt::Write as _;
use std::ops::Range;
use std::sync::Arc;

use oso_core::review::{Anchor, CommentId, Hunk, RowKind, Section, Shape, Side};
use oso_core::syntax::Highlight;

use super::cards::{self, Cards, Placing, Plan};
use super::context::{self, Around};
pub(crate) use super::title::title;
use crate::review::list::Status;
use crate::review::refine::Refined;
use crate::review::{Content, Entry, Reading, hunk_header};

/// What a newline in a path shows as.
const PATH_NEWLINE: &str = "\u{2424}";

/// A file's section: its text, its rows, and its highlights as runs of the decoded text.
pub(crate) struct Rendered {
    pub(crate) bytes: Vec<u8>,
    pub(crate) section: Arc<Section>,
    pub(crate) runs: Vec<(usize, Option<Highlight>)>,
    /// Whether its bytes are all UTF-8, so that its text holds no invalid byte.
    pub(crate) valid: bool,
    /// Whether a card showed its label alone, as the section was past its room.
    pub(crate) cut: bool,
    /// Whether it holds a card's row: one with none is laid out the same in any room but none.
    pub(crate) cards: bool,
    /// Where each line of a side shows its text, in order, for a side's highlights (step 9).
    pub(crate) slots: Vec<Slot>,
    /// How many bytes it holds once decoded, which its runs cover.
    pub(crate) decoded: usize,
    /// How many spans refinement marks in it.
    pub(crate) marks: usize,
}

impl Rendered {
    /// What it costs the review's text limit: its bytes, and the spans refinement marks.
    pub(crate) fn held(&self) -> usize {
        self.bytes.len() + self.marks * MARK_COST
    }
}

/// Where a line of a side shows its text in a section: its side and number, and its text's
/// span in the decoded section, from `at`, `len` bytes, after its sign.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Slot {
    pub(crate) side: Side,
    pub(crate) number: u32,
    pub(crate) at: usize,
    pub(crate) len: usize,
}

/// A file's comments and how to show them beside its reading.
pub(crate) struct Shown<'a> {
    pub(crate) cards: &'a Cards,
    /// Where the last carry to the reading shown placed the comments.
    pub(crate) placed: Option<&'a [(CommentId, Option<Anchor>)]>,
    /// Whether that carry ran out of time.
    pub(crate) cut_short: bool,
    /// Whether agent cards fold to their first line.
    pub(crate) folded: bool,
    /// The unchanged lines to show around the hunks (step 13); none shows none.
    pub(crate) context: Option<Around<'a>>,
}

/// Builds a section line by line, keeping its rows and runs with its text.
pub(super) struct Writer {
    bytes: Vec<u8>,
    section: Section,
    runs: Vec<(usize, Option<Highlight>)>,
    /// The kind of the lines written last and not in the section yet, and how many: a run of
    /// lines of one kind is one run of rows, so that each line's offset counts in it.
    pending: Option<(RowKind, usize)>,
    /// Whether a card showed its label alone.
    pub(super) cut: bool,
    /// Whether a card's row was written.
    cards: bool,
    /// How many bytes it holds once decoded.
    decoded: usize,
    slots: Vec<Slot>,
    /// How many spans refinement marks in it.
    marks: usize,
}

/// What one span refinement marks costs a section to hold, counted with its text against the
/// review's text limit.
pub(super) const MARK_COST: usize = 12;

impl Writer {
    pub(super) fn new(path: &[u8]) -> Writer {
        Writer {
            bytes: Vec::new(),
            section: Section::new(path.into()),
            runs: Vec::new(),
            pending: None,
            cut: false,
            cards: false,
            decoded: 0,
            slots: Vec::new(),
            marks: 0,
        }
    }

    /// How many bytes it holds.
    pub(super) fn len(&self) -> usize {
        self.bytes.len()
    }

    /// How many lines it holds.
    pub(super) fn rows(&self) -> usize {
        self.section.lines() + self.pending.map_or(0, |(_, lines)| lines)
    }

    pub(super) fn done(mut self) -> Rendered {
        if let Some((kind, lines)) = self.pending.take() {
            self.section.push(kind, lines);
        }
        let valid = std::str::from_utf8(&self.bytes).is_ok();
        Rendered {
            bytes: self.bytes,
            section: Arc::new(self.section),
            runs: self.runs,
            valid,
            cut: self.cut,
            cards: self.cards,
            slots: self.slots,
            decoded: self.decoded,
            marks: self.marks,
        }
    }

    /// Writes one line, made of `parts` each with its highlight, as a row of `kind`.
    pub(super) fn line(&mut self, kind: RowKind, parts: &[(&[u8], Option<Highlight>)]) {
        for (bytes, highlight) in parts {
            self.bytes.extend_from_slice(bytes);
            self.run(decoded_len(bytes), *highlight);
        }
        self.bytes.push(b'\n');
        self.run(1, None);
        self.cards |= matches!(kind, RowKind::Label { .. } | RowKind::Card { .. });
        match &mut self.pending {
            Some((pending, lines)) if *pending == kind => *lines += 1,
            pending => {
                if let Some((kind, lines)) = pending.replace((kind, 1)) {
                    self.section.push(kind, lines);
                }
            }
        }
    }

    /// Writes line `number` of `side`, its sign then its text, as a row of `kind`, keeping where
    /// its text is for the side's highlights, and marking `refined`, spans of bytes of `text`,
    /// as refinement marks them.
    pub(super) fn side_line(
        &mut self,
        kind: RowKind,
        (side, number): (Side, u32),
        (sign, text): (&[u8], &[u8]),
        highlight: Option<Highlight>,
        refined: &[Range<u32>],
    ) {
        let row = self.rows();
        let signed = decoded_len(sign);
        // By the text's decoded bytes, as the buffer holds it, decoding each byte once: the spans
        // are in order, and each edge is beside an ASCII byte, so the text splits there whole.
        let valid = std::str::from_utf8(text).is_ok();
        let (mut byte, mut decoded) = (0, signed);
        let mut at = |edge: u32| {
            let edge = (edge as usize).clamp(byte, text.len());
            decoded += if valid {
                edge - byte
            } else {
                decoded_len(&text[byte..edge])
            };
            byte = edge;
            u32::try_from(decoded).unwrap_or(u32::MAX)
        };
        for span in refined {
            let start = at(span.start);
            let end = at(span.end);
            self.section.refine(row, start..end);
        }
        self.marks += refined.len();
        let at = self.decoded + signed;
        let len = decoded_len(text);
        self.slots.push(Slot {
            side,
            number,
            at,
            len,
        });
        self.line(kind, &[(sign, highlight), (text, highlight)]);
    }

    fn run(&mut self, len: usize, highlight: Option<Highlight>) {
        if len == 0 {
            return;
        }
        self.decoded += len;
        match self.runs.last_mut() {
            Some((last, kept)) if *kept == highlight => *last += len,
            _ => self.runs.push((len, highlight)),
        }
    }

    /// A note: one line, whatever its text holds, as a reason may come from git.
    pub(super) fn note(&mut self, text: &str) {
        let text = text.replace(['\n', '\r'], " ");
        self.line(
            RowKind::Note,
            &[(text.as_bytes(), Some(Highlight::Outdated))],
        );
    }
}

/// How many bytes `bytes` take once decoded: each byte of an invalid sequence becomes a
/// U+FFFD, as the loader's decoder makes it.
pub(crate) fn decoded_len(mut bytes: &[u8]) -> usize {
    let mut len = 0;
    loop {
        match std::str::from_utf8(bytes) {
            Ok(text) => return len + text.len(),
            Err(error) => {
                let valid = error.valid_up_to();
                let invalid = error.error_len().unwrap_or(bytes.len() - valid);
                len += valid + invalid * char::REPLACEMENT_CHARACTER.len_utf8();
                bytes = &bytes[valid + invalid..];
            }
        }
    }
}

/// A path as a header shows it: a newline as `␤`, every other byte as it is.
pub(super) fn shown_path(path: &[u8], out: &mut Vec<u8>) {
    for &byte in path {
        if byte == b'\n' {
            out.extend_from_slice(PATH_NEWLINE.as_bytes());
        } else {
            out.push(byte);
        }
    }
}

fn status_word(status: Status) -> &'static str {
    match status {
        Status::Added => "added",
        Status::Copied => "copied",
        Status::Deleted => "deleted",
        Status::Modified => "modified",
        Status::Renamed => "renamed",
        Status::TypeChanged => "type changed",
        Status::Unmerged => "conflicted",
        Status::Unknown => "changed",
    }
}

/// A size as a note says it.
fn size(bytes: u64) -> String {
    const KIB: u64 = 1024;
    match bytes {
        b if b < KIB => format!("{b} B"),
        b if b < KIB * KIB => format!("{:.1} KiB", b as f64 / KIB as f64),
        b => format!("{:.1} MiB", b as f64 / (KIB * KIB) as f64),
    }
}

/// The file's header line: its status, its path (and the one it came from), its counts, how
/// many comments it has, and how many of the hunks of `shape`, its reading, are decided.
pub(super) fn header(
    writer: &mut Writer,
    entry: &Entry,
    counts: Option<(usize, usize)>,
    cards: &Cards,
    shape: Option<&Arc<Shape>>,
) {
    let mut text = Vec::new();
    text.extend_from_slice(status_word(entry.status).as_bytes());
    text.extend_from_slice(b"  ");
    if let Some(old) = &entry.old_path {
        shown_path(old, &mut text);
        text.extend_from_slice(" → ".as_bytes());
    }
    shown_path(&entry.path, &mut text);
    if let Some((added, removed)) = counts {
        let _ = write!(Bytes(&mut text), "  +{added} \u{2212}{removed}");
    }
    if let Some(count) = cards::count(&cards.comments) {
        text.extend_from_slice(count.as_bytes());
    }
    let decided = shape.and_then(|shape| {
        let decided = cards.decided_count(shape).filter(|decided| *decided > 0)?;
        Some(format!(
            "  \u{b7} {decided}/{} decided",
            shape.hunks().len()
        ))
    });
    let highlight = Some(Highlight::DiffFileHeader);
    let decided = decided.unwrap_or_default();
    writer.line(
        RowKind::File,
        &[
            (&text, highlight),
            (decided.as_bytes(), Some(Highlight::Decided)),
        ],
    );
}

/// The note on decisions that dropped as their hunks changed, if any did.
pub(super) fn dropped_note(cards: &Cards) -> Option<String> {
    match cards.marks.dropped {
        0 => None,
        1 => Some("1 decision dropped: its hunk changed".to_owned()),
        n => Some(format!("{n} decisions dropped: their hunks changed")),
    }
}

/// Lets `write!` append to a byte vector.
struct Bytes<'a>(&'a mut Vec<u8>);

impl std::fmt::Write for Bytes<'_> {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        self.0.extend_from_slice(text.as_bytes());
        Ok(())
    }
}

/// A line's text without its ending, and the ending it had.
pub(super) fn without_ending(line: &[u8]) -> (&[u8], Ending) {
    match line {
        [rest @ .., b'\r', b'\n'] => (rest, Ending::CrLf),
        [rest @ .., b'\n'] => (rest, Ending::Lf),
        rest => (rest, Ending::None),
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    Lf,
    CrLf,
    None,
}

/// What the endings of a side's changed lines were.
#[derive(Default)]
struct Endings {
    crlf: bool,
    none: bool,
}

impl Endings {
    fn add(&mut self, ending: Ending) {
        match ending {
            Ending::Lf => {}
            Ending::CrLf => self.crlf = true,
            Ending::None => self.none = true,
        }
    }
}

/// The notes on line endings a text reading needs: a side whose changed lines end in CR LF
/// where the other side's do not, and a side whose last line has no newline.
pub(super) fn ending_notes(writer: &mut Writer, hunks: &[Hunk]) {
    let (mut old, mut new) = (Endings::default(), Endings::default());
    for hunk in hunks {
        for line in &hunk.removed {
            old.add(without_ending(line).1);
        }
        for line in &hunk.added {
            new.add(without_ending(line).1);
        }
    }
    if old.crlf != new.crlf {
        let side = if old.crlf { "old" } else { "new" };
        writer.note(&format!("line endings differ: CR LF on the {side} side"));
    }
    if old.none {
        writer.note("no newline at the end of the old side");
    }
    if new.none {
        writer.note("no newline at the end of the new side");
    }
}

fn lines(
    writer: &mut Writer,
    plan: &mut Plan,
    (index, hunk): (usize, &Hunk),
    side: Side,
    refined: &Refined,
) {
    let (lines, first, sign, highlight) = match side {
        Side::Old => (&hunk.removed, hunk.old_start, b"-", Highlight::DiffRemoved),
        Side::New => (&hunk.added, hunk.new_start, b"+", Highlight::DiffAdded),
    };
    // A card after a line ends the run of lines, so the next run is numbered from its own
    // first line, as a row's line is its run's first plus how far into the run it is; so does
    // a line paired with the other side's after one that is not, and the other way round
    // (ADR 0199).
    let mut run_first = first;
    let mut paired = vec![false; lines.len()];
    for (old, new) in refined.pairs(index) {
        let nth = match side {
            Side::Old => old,
            Side::New => new,
        };
        if let Some(line) = paired.get_mut(nth) {
            *line = true;
        }
    }
    for (nth, (number, line)) in (first..).zip(lines).enumerate() {
        let (text, _) = without_ending(line);
        if nth > 0 && paired[nth] != paired[nth - 1] {
            run_first = number;
        }
        let kind = RowKind::Lines {
            hunk: index,
            side,
            first: run_first,
            paired: paired[nth],
        };
        let spans = refined.line(index, side, nth);
        writer.side_line(kind, (side, number), (sign, text), Some(highlight), spans);
        let before = writer.rows();
        plan.after_line(writer, side, number);
        if writer.rows() != before {
            run_first = number.saturating_add(1);
        }
    }
}

/// The section of a file listed and not read yet: its header and a note. Its comments wait for
/// its reading.
pub(crate) fn unread(entry: &Entry, cards: &Cards) -> Rendered {
    let mut writer = Writer::new(&entry.path);
    header(&mut writer, entry, None, cards, None);
    writer.note("reading\u{2026}");
    writer.done()
}

/// The section of a file that left the review with comments on it: its header and every card,
/// outdated, or, if `withheld` as it may hold secrets (a reading of it was withheld, or a name
/// it had may hold secrets, read or not), the header alone, with how many it has. `room` is as
/// for [`render`].
pub(crate) fn gone(
    path: &[u8],
    cards: &Cards,
    room: usize,
    folded: bool,
    withheld: bool,
) -> Rendered {
    let mut writer = Writer::new(path);
    let mut text = b"no longer changed  ".to_vec();
    shown_path(path, &mut text);
    if let Some(count) = cards::count(&cards.comments) {
        text.extend_from_slice(count.as_bytes());
    }
    let highlight = Some(Highlight::DiffFileHeader);
    writer.line(RowKind::File, &[(&text, highlight)]);
    if !withheld {
        Plan::new(&cards.comments, None, Placing::Outdated, folded, room).rest(&mut writer);
    }
    writer.done()
}

/// The section of `reading` with its comments, given the bytes the review's text has `room`
/// for: none shows its header and its cards' labels alone, as when the text is past its limit,
/// and cards past it show their labels alone.
pub(crate) fn render(reading: &Reading, room: usize, shown: &Shown) -> Rendered {
    let entry = &reading.entry;
    let cards = shown.cards;
    let mut writer = Writer::new(&entry.path);
    let shape = match &reading.content {
        Content::Text { shape, .. } => Some(shape),
        _ => None,
    };
    header(&mut writer, entry, reading.counts(), cards, shape);
    let placing = Placing::of(shape, cards, shown.placed);
    let shape = shape.map(|shape| &**shape);
    let mut plan = Plan::new(&cards.comments, shape, placing, shown.folded, room);
    if room == 0 {
        writer.note("not shown: the review's text is past its limit");
        if !matches!(reading.content, Content::Withheld) {
            plan.rest(&mut writer);
        }
        return writer.done();
    }
    match &reading.content {
        Content::Text { shape, refined, .. } => {
            ending_notes(&mut writer, shape.hunks());
            if let Some(note) = dropped_note(cards) {
                writer.note(&note);
            }
            if shown.cut_short {
                writer.note("comments not carried in time: some show as outdated");
            }
            plan.outdated(&mut writer);
            let hunks = shape.hunks();
            for (index, hunk) in hunks.iter().enumerate() {
                if let Some(around) = &shown.context {
                    context::write(&mut writer, (hunks, index), around, Side::New);
                }
                let text = hunk_header(hunk);
                let said = cards.decided(shape, index);
                let highlight = Some(Highlight::DiffHunkHeader);
                writer.line(
                    RowKind::Hunk { hunk: index },
                    &[
                        cards.tick(shape, index),
                        (text.as_bytes(), highlight),
                        (said.as_bytes(), Some(Highlight::Decided)),
                    ],
                );
                lines(&mut writer, &mut plan, (index, hunk), Side::Old, refined);
                lines(&mut writer, &mut plan, (index, hunk), Side::New, refined);
                plan.after_hunk(&mut writer, index);
            }
            if let Some(around) = &shown.context {
                context::write(&mut writer, (hunks, hunks.len()), around, Side::New);
            }
            // Every thread has its place by now; this keeps any that did not.
            plan.rest(&mut writer);
        }
        content => {
            if let Some(note) = content_note(entry, content) {
                writer.note(&note);
            }
        }
    }
    // A file that may hold secrets shows only how many comments it has.
    if shape.is_none() && !matches!(reading.content, Content::Withheld) {
        plan.rest(&mut writer);
    }
    writer.done()
}

/// What a reading that is not text shows in its place, as a note: `None` for text.
pub(super) fn content_note(entry: &Entry, content: &Content) -> Option<String> {
    Some(match content {
        Content::Text { .. } => return None,
        Content::Binary { old, new } => {
            format!("binary: {} \u{2192} {}", size(*old), size(*new))
        }
        Content::TooLarge { old, new } => {
            format!("too large to show: {} \u{2192} {}", size(*old), size(*new))
        }
        Content::OutOfTime => "not read in time: g reads it again".to_owned(),
        Content::Withheld => "may hold secrets: not shown".to_owned(),
        Content::Conflicted => "conflicted: not shown".to_owned(),
        Content::Submodule => format!(
            "submodule: {} \u{2192} {}",
            short(entry.old_id.as_str()),
            short(entry.new_id.as_str())
        ),
        Content::Unreadable(why) => format!("cannot be read: {why}"),
    })
}

/// An object id cut to its first 12 digits, or `none` for no object.
fn short(id: &str) -> &str {
    if id.bytes().all(|digit| digit == b'0') {
        "none"
    } else {
        id.get(..12).unwrap_or(id)
    }
}

#[cfg(test)]
#[path = "section_tests.rs"]
pub(super) mod tests;
