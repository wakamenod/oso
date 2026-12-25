//! The text of a request's line (ADR 0182, ADR 0353), the row right above the composer's float while its
//! call waits: what asks, the keys that answer it, the first on a chip,
//! and at the right what of it was read.
//!
//! Must not depend on: the app or the UI; plain functions over a block and what it was read.
//!
//! - Oso's words and the tool's name only, never a target, a path or a reason of Claude's.
//! - What it shows is what a key does now: the keys are dim while an answer would be refused, `y` and
//!   `C-u y` while what they need was not read, and every key but the one that goes to the line while
//!   point is neither there nor in the composer, whose chords answer too. Whether one answers is not
//!   read from here: the gate asks [`Reading::allows`] and [`Reading::may_ask`], as this does.
//! - Where they do not fit a row they take fewer words, then more rows: none is left out. A line has as
//!   many rows at a width whatever it says, so that what it says never moves what it is said of.
//! - It names what asks where the block's title is out of view. With the title in view its keys start
//!   in the name's place, but where the line has more rows than one: the name's row would be blank.
//! - A refusal takes the place of what was read, where it fits with every key and in as many rows; the
//!   caller says it elsewhere where it does not ([`Line::refused`]).
//! - What was read is never left out, but for a refusal, as `y` allows nothing before all of it was: where it does not fit
//!   beside the tool's name it takes fewer words, then cells of the name.

use oso_core::minibuffer::cells_of;

use super::body::Hidden;
use super::reading::Reading;
use super::title::{GAP, MARK, cut, said};
use super::{Block, Kind, Other};
use crate::sessions::native::render::{Face, Rendered};

/// The narrowest window a line takes an answer in, in cells.
pub const NARROWEST: usize = 20;
/// The cells before a line's words, the cursor's among them: they are in line with a block's text.
const BEFORE: usize = 2;
/// The cells after them.
const AFTER: usize = 1;
/// The most cells of the tool's name at the right.
const MAX_NAME: usize = 24;

/// What a line says, beside its block and what of it was read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Says {
    pub point: Point,
    /// An answer would be taken now, but for what was not read: the wait is over, no macro runs,
    /// and oso's window is in front.
    pub answers: bool,
    /// The block's title is in view, above what lies over its window.
    pub titled: bool,
    /// Why the last key did not answer, in few words.
    pub refused: Option<&'static str>,
}

/// Where point is, as a line's keys go by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Point {
    /// On the line, whose letters answer.
    Line,
    /// In the session's composer, whose chords answer a call or a plan.
    Composer,
    Elsewhere,
}

/// Which keys a line shows, by what they do now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Keys {
    /// Going to the line, as point is not there.
    Go,
    /// All of it was read, or will be once it was in view long enough: `y` allows.
    Allow,
    /// All of it was read, and its end is out of view: `SPC` goes on to it.
    ToEnd,
    /// Some of it was not read, and is out of view.
    ReadOn,
    /// What was not read is not shown.
    Unread,
    /// The composer's chords: `C-c y` allows, or shows what was not read.
    Chords,
    /// The composer's chords, of a call not all shown, which the line alone allows.
    ChordsUnread,
    /// None that answers: the window is too narrow.
    Narrow,
}

/// A line as text and faces, its rows apart by a line break, and which keys it shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub shown: Rendered,
    pub rows: usize,
    pub keys: Keys,
    /// It says why the last key did not answer.
    pub refused: bool,
}

/// A key, what it does, and that in fewer words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    Allow,
    Unread,
    ReadOn,
    Deny,
    Why,
    /// The composer's three.
    AllowChord,
    DenyChord,
    WhyChord,
    /// `C-c C-j`, to the line.
    Go,
    /// `C-c C-j`, to a question's float, or several questions' (ADR 0310).
    GoIt,
    GoThem,
    /// A plan's: approved, with accept edits or auto after it, or unread; edited, or shown the other way.
    Approve,
    Edits,
    Auto,
    ApproveUnread,
    Edit,
    Written,
    Drawn,
    Keep,
    KeepWhy,
    /// The composer's of a plan, and `C-c C-j` to the keys that are its line's alone.
    ApproveChord,
    KeepChord,
    KeepWhyChord,
    More,
}

impl Key {
    fn words(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Allow => ("y", "allow", "allow"),
            Self::Unread => ("C-u y", "allow unread", "unread"),
            Self::ReadOn => ("SPC", "read on", "read on"),
            Self::Deny => ("n", "deny", "deny"),
            Self::Why => ("N", "deny, saying why", "why"),
            Self::AllowChord => ("C-c y", "allow", "allow"),
            Self::DenyChord => ("C-c d", "deny", "deny"),
            Self::WhyChord => ("C-c D", "deny, saying why", "why"),
            Self::Go => ("C-c C-j", "then", "then"),
            Self::GoIt => ("C-c C-j", "answers it", "answers"),
            Self::GoThem => ("C-c C-j", "answers them", "answers"),
            Self::Approve => ("y", "approve", "approve"),
            Self::Edits => ("a", "+edits", "+edits"),
            Self::Auto => ("A", "+auto", "+auto"),
            Self::ApproveUnread => ("C-u y", "approve unread", "unread"),
            Self::Edit => ("e", "edit", "edit"),
            Self::Written => ("RET", "as written", "written"),
            Self::Drawn => ("RET", "as drawn", "drawn"),
            Self::Keep => ("n", "keep planning", "no"),
            Self::KeepWhy => ("N", "say why", "why"),
            Self::ApproveChord => ("C-c y", "approve", "approve"),
            Self::KeepChord => ("C-c d", "keep planning", "no"),
            Self::KeepWhyChord => ("C-c D", "say why", "why"),
            Self::More => ("C-c C-j", "more", "more"),
        }
    }
}

/// The states a call's line can be in.
const STATES: [Keys; 7] = [
    Keys::Go,
    Keys::Allow,
    Keys::ToEnd,
    Keys::ReadOn,
    Keys::Unread,
    Keys::Chords,
    Keys::ChordsUnread,
];

impl Keys {
    /// The keys shown of a request read as `reading` says.
    fn of(block: &Block, says: Says, reading: &Reading, width: usize) -> Self {
        if width < NARROWEST {
            return Self::Narrow;
        }
        // Questions are answered in their float (ADR 0310).
        match (says.point, reading.hidden()) {
            _ if block.questions_asked().is_some() => return Self::Go,
            (Point::Elsewhere, _) => return Self::Go,
            (Point::Composer, Hidden::Nothing) => return Self::Chords,
            (Point::Composer, _) => return Self::ChordsUnread,
            (Point::Line, _) => {}
        }
        let soon = reading.shown_read() || reading.unread_in_view();
        match (reading.hidden(), soon) {
            (_, false) => Self::ReadOn,
            (Hidden::Nothing, true) if reading.last_in_view() => Self::Allow,
            (Hidden::Nothing, true) => Self::ToEnd,
            (Hidden::Lines(_) | Hidden::All | Hidden::Ungiven, true) => Self::Unread,
        }
    }

    /// The keys it shows of `block`, the first the main one.
    fn keys(self, block: &Block) -> Vec<Key> {
        let call = match block.kind {
            Kind::Plan(other) => return self.plans_keys(other),
            Kind::Call { .. } | Kind::Questions(_) => self.calls_keys(block),
        };
        call.to_vec()
    }

    /// Those of a plan, which `RET` shows as `other`: what approves with a mode after it, edits it or
    /// shows it the other way is its line's alone (ADR 0308).
    fn plans_keys(self, other: Option<Other>) -> Vec<Key> {
        let mut keys = match self {
            Self::Narrow => Vec::new(),
            Self::Go => vec![Key::Go, Key::Approve, Key::Keep, Key::KeepWhy],
            Self::Allow => vec![
                Key::Approve,
                Key::Edits,
                Key::Auto,
                Key::Edit,
                Key::Keep,
                Key::KeepWhy,
            ],
            Self::ToEnd => vec![Key::ReadOn, Key::Edit, Key::Keep, Key::KeepWhy],
            Self::ReadOn => vec![
                Key::ReadOn,
                Key::Edit,
                Key::Keep,
                Key::KeepWhy,
                Key::ApproveUnread,
            ],
            Self::Unread => vec![Key::ApproveUnread, Key::Edit, Key::Keep, Key::KeepWhy],
            Self::Chords => vec![
                Key::ApproveChord,
                Key::KeepChord,
                Key::KeepWhyChord,
                Key::More,
            ],
            Self::ChordsUnread => vec![Key::GoIt, Key::KeepChord, Key::KeepWhyChord],
        };
        if !matches!(
            self,
            Self::Narrow | Self::Go | Self::Chords | Self::ChordsUnread
        ) {
            keys.extend(other.map(|other| match other {
                Other::Written => Key::Written,
                Other::Drawn => Key::Drawn,
            }));
        }
        keys
    }

    /// Those of a call, or of questions.
    fn calls_keys(self, block: &Block) -> &'static [Key] {
        match (self, block.questions_asked()) {
            (Self::Narrow, _) => &[],
            (_, Some(1)) => &[Key::GoIt],
            (_, Some(_)) => &[Key::GoThem],
            (Self::Go, None) if block.hidden == Hidden::Ungiven => &[Key::Go, Key::Deny, Key::Why],
            (Self::Chords | Self::ChordsUnread, None) if block.hidden == Hidden::Ungiven => {
                &[Key::DenyChord, Key::WhyChord]
            }
            (_, None) if block.hidden == Hidden::Ungiven => &[Key::Deny, Key::Why],
            (Self::Go, None) => &[Key::Go, Key::Allow, Key::Deny, Key::Why],
            (Self::Allow, None) => &[Key::Allow, Key::Deny, Key::Why],
            (Self::ToEnd, None) => &[Key::ReadOn, Key::Deny, Key::Why],
            (Self::ReadOn, None) => &[Key::ReadOn, Key::Deny, Key::Why, Key::Unread],
            (Self::Unread, None) => &[Key::Unread, Key::Deny, Key::Why],
            (Self::Chords, None) => &[Key::AllowChord, Key::DenyChord, Key::WhyChord],
            (Self::ChordsUnread, None) => &[Key::GoIt, Key::DenyChord, Key::WhyChord],
        }
    }
}

/// `block`'s line, `width` cells wide, of which `reading` was read.
pub fn line(block: &Block, reading: &Reading, says: Says, width: usize) -> Line {
    let keys = Keys::of(block, says, reading, width);
    let mut shown = Rendered::default();
    if keys == Keys::Narrow {
        narrow(&mut shown, block, says, width);
        return Line {
            shown,
            rows: 1,
            keys,
            refused: false,
        };
    }
    let room = width.saturating_sub(BEFORE + AFTER);
    // What a key needs: point where it answers, but for going there, an answer taken now, and what its
    // answer needs to have been read.
    let lit = |key| match key {
        Key::Go | Key::GoIt | Key::GoThem | Key::More => true,
        _ if keys == Keys::Go || !says.answers => false,
        Key::Allow | Key::AllowChord => reading.allows(),
        Key::Approve | Key::Edits | Key::Auto | Key::ApproveChord => reading.allows(),
        Key::Unread | Key::ApproveUnread => reading.may_ask(),
        _ => true,
    };
    let of = reading.count();
    let short = cells_of(&few(block)) + GAP + widest(block, of, false) > room;
    let widest = widest(block, of, short).min(room);
    // As many as with the name, whether or not it is said.
    let most = STATES.map(|keys| rows(block, keys, (widest, &|_| true), (room, 1), true).len());
    let most = most.into_iter().max().unwrap_or(1);
    let rows_beside = |right| rows(block, keys, (right, &lit), (room, most), !says.titled);
    let refused = says.refused.and_then(|why| {
        let rows = rows_beside(widest.max(cells_of(why)));
        let beside_name = cells_of(&few(block)) + GAP + cells_of(why) <= room;
        (rows.len() <= most && (most == 1 || beside_name)).then_some((why, rows))
    });
    let said = refused.is_some();
    let (right, face, mut rows) = match refused {
        Some((why, rows)) => (why.to_owned(), Face::RequestTitle, rows),
        None => {
            let right = cut(&right(block, reading, short), widest);
            (right, Face::Dim, rows_beside(widest))
        }
    };
    rows.resize(rows.len().max(most), Pieces::new());
    // In the first row, where its room was kept.
    if let Some(first) = rows.first_mut() {
        let before = room.saturating_sub(cells(first) + cells_of(&right));
        if !right.is_empty() {
            first.push((format!("{}{right}", " ".repeat(before)), face));
        }
    }
    for (at, row) in rows.iter().enumerate() {
        if at > 0 {
            shown.put("\n", Some(Face::RequestBody));
        }
        // A row kept blank holds no space, which would be marked as one at a line's end.
        if !row.is_empty() {
            shown.put(&" ".repeat(BEFORE), Some(Face::RequestBody));
        }
        for (text, face) in row {
            shown.put(text, Some(*face));
        }
    }
    Line {
        rows: rows.len(),
        keys,
        refused: said,
        shown,
    }
}

/// What `block`'s line says where it takes no answer, `width` cells wide: what asks, or, while the
/// title right above it says that, the key that goes to the request, if it has the room.
fn narrow(shown: &mut Rendered, block: &Block, says: Says, width: usize) {
    if !says.titled {
        shown.put(&said(block, "", width), Some(Face::RequestTitle));
        return;
    }
    // On a call's or a plan's line, the key goes nowhere.
    let goes = says.point != Point::Line || block.questions_asked().is_some();
    let (key, ..) = Key::Go.words();
    if goes && BEFORE + cells_of(key) + AFTER <= width {
        shown.put(&" ".repeat(BEFORE), Some(Face::RequestBody));
        // With no cell beside it on its chip: one at a line's end would be marked as a space there.
        shown.put(key, Some(Face::CardKey));
    }
}

/// The cells of the widest of what the line of `block`, of `of` lines, says at its right: none of
/// questions, which are read in their float. In fewer words if `short`.
fn widest(block: &Block, of: usize, short: bool) -> usize {
    if block.questions_asked().is_some() {
        return 0;
    }
    cells_of(&rows_read((of, of), short)).max(cells_of(not_shown(short)))
}

/// What a line says at its right of a call its block shows nothing of, in fewer words if `short`.
fn not_shown(short: bool) -> &'static str {
    if short {
        "not shown"
    } else {
        "not shown at all"
    }
}

/// How many rows of how many were read, in fewer words if `short`.
fn rows_read((read, of): (usize, usize), short: bool) -> String {
    if short {
        format!("{read}/{of} read")
    } else {
        format!("{read} of {of} rows read")
    }
}

/// What asks, in the fewest words: the tool's name, or how many questions.
fn few(block: &Block) -> String {
    match block.kind {
        Kind::Questions(1) => format!("{MARK}1 question"),
        Kind::Questions(of) => format!("{MARK}{of} questions"),
        Kind::Plan(_) => format!("{MARK}A plan"),
        Kind::Call { .. } => format!("{MARK}{}", cut(&block.tool, MAX_NAME)),
    }
}

/// What `block`'s line says but for its right, in rows at most `width` cells wide, the first with room
/// at its right for `right` cells, each key dim unless it is `lit`: what asks and `keys` in a row, in
/// fewer words if they need it, else what asks in a row and its keys under it. It fills `least` rows
/// as far as its words go. In a row it says what asks only if `named`.
fn rows(
    block: &Block,
    keys: Keys,
    (right, lit): (usize, &dyn Fn(Key) -> bool),
    (width, least): (usize, usize),
    named: bool,
) -> Vec<Pieces> {
    let keys = keys.keys(block);
    let asks = said(block, MARK, width);
    let few = few(block);
    let right = match right {
        0 => 0,
        right if cells_of(&few) + GAP + right <= width => right + GAP,
        right => right + 1,
    };
    let its = |short| {
        let keys = keys.iter().enumerate();
        keys.map(|(at, &key)| said_key(key, (at == 0, lit(key)), short, width))
            .collect::<Vec<_>>()
    };
    for (asks, short) in [(&asks, false), (&asks, true), (&few, true)] {
        let mut row = its(short);
        if named {
            row.insert(0, vec![(asks.clone(), Face::RequestTitle)]);
        }
        let row = wrapped(&row, usize::MAX, GAP).concat();
        if least == 1 && cells(&row) + right <= width {
            return vec![row];
        }
    }
    // What was read before the tool's name, which is cut where both do not fit.
    let of_asks = width.saturating_sub(right);
    // What asks in full, if it has the room, else the tool's name alone.
    let whole = said(block, MARK, usize::MAX);
    let asks = if cells_of(&whole) <= of_asks {
        whole
    } else {
        few
    };
    let mut rows = vec![vec![(cut(&asks, of_asks), Face::RequestTitle)]];
    let keys = its(true);
    // Closer together, where that takes fewer rows.
    let rows_at = |gap| wrapped(&keys, width, gap);
    let gap = if rows_at(1).len() < rows_at(GAP).len() {
        1
    } else {
        GAP
    };
    let greedy = rows_at(gap);
    // The main key in a row of its own, where that takes no row more.
    let mut apart = wrapped(keys.get(..1).unwrap_or_default(), width, gap);
    apart.extend(wrapped(keys.get(1..).unwrap_or_default(), width, gap));
    let most = greedy.len().max(least.saturating_sub(1));
    let takes = greedy.len() > 1 || least > 2;
    rows.extend(if takes && apart.len() <= most {
        apart
    } else {
        greedy
    });
    rows
}

/// `parts`, `gap` cells apart, in rows at most `width` cells wide: none cut, one wider has a row to
/// itself.
fn wrapped(parts: &[Pieces], width: usize, gap: usize) -> Vec<Pieces> {
    let mut rows: Vec<Pieces> = Vec::new();
    for part in parts {
        match rows.last_mut() {
            Some(row) if cells(row).saturating_add(gap + cells(part)) <= width => {
                row.push((" ".repeat(gap), Face::RequestBody));
                row.extend(part.iter().cloned());
            }
            _ => rows.push(part.clone()),
        }
    }
    rows
}

/// `key` and what it does, in fewer words if `short`, cut to `width` cells: on a chip if it is the
/// main one, else in the accent, and dim unless it is lit.
fn said_key(key: Key, (main, lit): (bool, bool), short: bool, width: usize) -> Pieces {
    let (key, does, shortly) = key.words();
    let (on, words) = match (lit, main) {
        (false, _) => (Face::Dim, Face::Dim),
        (true, true) => (Face::CardKey, Face::RequestBody),
        (true, false) => (Face::RequestKey, Face::Dim),
    };
    // The main one keeps its chip's cells while dim, so that nothing moves as it lights up.
    let key = if main {
        format!(" {key} ")
    } else {
        key.to_owned()
    };
    let does = format!(" {}", if short { shortly } else { does });
    let does = cut(&does, width.saturating_sub(cells_of(&key)));
    vec![(key, on), (does, words)]
}

/// A row of a line, in pieces each in its face.
pub(super) type Pieces = Vec<(String, Face)>;

pub(super) fn cells(row: &[(String, Face)]) -> usize {
    row.iter().map(|(text, _)| cells_of(text)).sum()
}

/// What the line says at its right: what of its call was read, in fewer words if `short`.
fn right(block: &Block, reading: &Reading, short: bool) -> String {
    if block.questions_asked().is_some() {
        return String::new();
    }
    match reading.hidden() {
        Hidden::All | Hidden::Ungiven => not_shown(short).to_owned(),
        _ if reading.all_read() => "all read".to_owned(),
        // A plan its request cut: how much of it is not known.
        Hidden::Lines(0) if reading.shown_read() => {
            (if short { "not all" } else { "not all shown" }).to_owned()
        }
        Hidden::Lines(lines) if reading.shown_read() && short => format!("{lines} not shown"),
        Hidden::Lines(lines) if reading.shown_read() => {
            format!("{} not shown", super::body::lines(lines))
        }
        // What is in view is about to be read.
        Hidden::Nothing if reading.unread_in_view() => String::new(),
        Hidden::Nothing | Hidden::Lines(_) => rows_read(reading.lines(), short),
    }
}

#[cfg(test)]
mod tests;
