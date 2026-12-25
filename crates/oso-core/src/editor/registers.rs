//! Registers (ADR 0288), as Emacs's: text or a place kept under one character, until oso
//! exits.
//!
//! Must not depend on: `command` or `keymap`, or the host's window.
//!
//! - Text is kept as pieces, one per cursor, as rope slices of what it was copied from, as a
//!   kill is (ADR 0074): copying costs O(log n) per cursor whatever the size, and inserting
//!   follows a yank's rules for several cursors.
//! - Text never comes from a buffer that may hold secrets, nor from the agent channel's from
//!   a buffer withheld from it: the copy is refused. So a register holds no secret, and
//!   inserting one never makes a buffer secret.
//! - A place is a buffer and an offset, the primary cursor's. It follows its buffer's edits,
//!   undos and reloads as a marker does, as the global mark ring's places do (ADR 0190). A
//!   killed buffer's id is never used again, so a place in it stays, and a jump to it says the
//!   buffer is gone.
//! - At most [`MAX_REGISTERS`] registers, and [`kill::MAX_BYTES`] of text in all of them.
//! - `Debug` gives only how many registers there are: text or an offset tells of a buffer.

use std::collections::BTreeMap;
use std::fmt;
use std::ops::Range;

use super::Editor;
use super::kill::yank_texts;
use crate::buffer::{BufferId, EditError, Replacement, WhyWithheld};
use crate::kill::{self, Direction, Piece};
use crate::selection::{MarkActive, OffsetEdit, follow_sorted};
use crate::sum_tree::Bias;

/// The most registers kept at once.
const MAX_REGISTERS: usize = 256;

/// The most characters of a text register's first line the list shows.
const LISTED_CHARS: usize = 60;

/// What a register holds.
#[derive(Clone)]
enum Held {
    /// Text, a piece for each cursor it was copied at.
    Text(Vec<Piece>),
    /// A place in a buffer.
    Place { buffer: BufferId, offset: usize },
}

/// The registers, by name, and the buffer that lists them.
#[derive(Clone, Default)]
pub(super) struct Registers {
    held: BTreeMap<char, Held>,
    /// `*Registers*`, once it was asked for.
    listing: Option<BufferId>,
}

impl fmt::Debug for Registers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Registers")
            .field("held", &self.held.len())
            .finish_non_exhaustive()
    }
}

impl Registers {
    /// The bytes of text all registers hold but `except`'s.
    fn text_bytes(&self, except: char) -> usize {
        self.held
            .iter()
            .filter(|(name, _)| **name != except)
            .map(|(_, held)| match held {
                Held::Text(pieces) => pieces.iter().map(Piece::len).sum(),
                Held::Place { .. } => 0,
            })
            .sum()
    }

    /// Keeps `held` under `name`, unless that would make one register too many.
    fn put(&mut self, name: char, held: Held) -> Result<(), RegisterError> {
        if !self.held.contains_key(&name) && self.held.len() >= MAX_REGISTERS {
            return Err(RegisterError::Full);
        }
        self.held.insert(name, held);
        Ok(())
    }

    /// Moves the places in `buffer` through `steps`, each a step's edits, as an Emacs marker:
    /// a place at an insertion stays before it. O(edits + registers), and nothing to allocate
    /// unless a place is in `buffer`.
    pub(super) fn follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        self.map_sorted(buffer, |offsets| {
            for edits in steps {
                follow_sorted(offsets, edits, Bias::Left);
            }
        });
    }

    /// Moves each place in `buffer` through `map`, as a reload moves a cursor.
    pub(super) fn map(&mut self, buffer: BufferId, mut map: impl FnMut(usize) -> usize) {
        self.map_sorted(buffer, |offsets| {
            for offset in offsets {
                *offset = map(*offset);
            }
        });
    }

    /// Gives `change` the offsets of the places in `buffer`, ascending, and puts back what it
    /// made of them.
    fn map_sorted(&mut self, buffer: BufferId, change: impl FnOnce(&mut [usize])) {
        let mut places: Vec<&mut usize> = self
            .held
            .values_mut()
            .filter_map(|held| match held {
                Held::Place {
                    buffer: kept,
                    offset,
                } if *kept == buffer => Some(offset),
                _ => None,
            })
            .collect();
        if places.is_empty() {
            return;
        }
        places.sort_unstable_by_key(|offset| **offset);
        let mut offsets: Vec<usize> = places.iter().map(|offset| **offset).collect();
        change(&mut offsets);
        for (place, offset) in places.into_iter().zip(offsets) {
            *place = offset;
        }
    }
}

/// Why a register command did nothing, or did only part of its work.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegisterError {
    /// The register holds nothing.
    Empty(char),
    /// The register holds a place, where text is needed.
    NotText(char),
    /// The register holds text, where a place is needed.
    NotPlace(char),
    /// The register's place is in a buffer that was killed.
    BufferGone,
    /// The text is in a buffer that may hold secrets, or one withheld from the agent channel
    /// that runs the command.
    Secret,
    /// The text's file is still loading, and is not judged yet.
    Loading,
    /// No other register can be kept.
    Full,
    /// The registers would hold more than [`kill::MAX_BYTES`] of text.
    TooLarge,
    /// The text, times the cursors it goes to, is over [`kill::MAX_YANK`].
    TooMuch,
    /// The place's buffer is not for the agent channel (ADR 0094).
    NotForAgent,
    /// The buffer refused the edit. With a copy that deletes, the text was copied first.
    Edit(EditError),
}

impl fmt::Display for RegisterError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty(name) => write!(f, "Register {name} is empty"),
            Self::NotText(name) => write!(f, "Register {name} does not contain text"),
            Self::NotPlace(name) => write!(f, "Register {name} does not hold a place"),
            Self::BufferGone => f.write_str("That register's buffer no longer exists"),
            Self::Secret => f.write_str("Not copied to a register: this buffer may hold secrets"),
            Self::Loading => f.write_str(WhyWithheld::Loading.says("")),
            Self::Full => write!(f, "No room for another register: {MAX_REGISTERS} are kept"),
            Self::TooLarge => f.write_str("Too much text for registers"),
            Self::TooMuch => f.write_str("Too much text to insert"),
            Self::NotForAgent => f.write_str("That register's buffer is not for the agent"),
            Self::Edit(error) => error.fmt(f),
        }
    }
}

impl std::error::Error for RegisterError {}

impl From<EditError> for RegisterError {
    fn from(error: EditError) -> Self {
        Self::Edit(error)
    }
}

impl Editor {
    /// `copy-to-register`, or with `add` `append-to-register` (forward) and
    /// `prepend-to-register` (backward): keeps the text in `ranges` of the selected window's
    /// buffer, one range for each cursor, merged as a kill merges them, under `name`, and
    /// deletes it if `delete`, in one edit and one undo step. Added to a text register with as
    /// many pieces, each piece goes to its own; otherwise both are joined with line breaks
    /// first. Added to an empty register, it is kept as it is. The region hides. Nothing goes
    /// to the kill ring.
    ///
    /// # Errors
    ///
    /// [`RegisterError::Secret`] for a buffer that may hold secrets,
    /// [`RegisterError::Loading`] for one not judged yet, and the bounds, with
    /// nothing changed; [`RegisterError::NotText`] for a place added to;
    /// [`RegisterError::Edit`] for a read-only buffer, after the text was kept, as a kill
    /// copies what it cannot delete.
    pub fn copy_to_register(
        &mut self,
        name: char,
        ranges: impl IntoIterator<Item = Range<usize>>,
        add: Option<Direction>,
        delete: bool,
    ) -> Result<(), RegisterError> {
        let id = self.current().0.buffer();
        let buffer = self.buffer(id).ok_or(EditError::NoSuchBuffer)?;
        if buffer.why_withheld() == Some(WhyWithheld::Loading) {
            return Err(RegisterError::Loading);
        }
        if self.kill_is_secret(id) || !buffer.verdict().may_be_killed() {
            return Err(RegisterError::Secret);
        }
        let merged = kill::kill_ranges(ranges, delete);
        let text = buffer.text();
        let mut pieces: Vec<Piece> = merged
            .iter()
            .map(|range| Piece::from(text.slice(range.clone())))
            .collect();
        let read_only = buffer.read_only();
        if let Some(direction) = add {
            match self.registers.held.get(&name) {
                None => {}
                Some(Held::Place { .. }) => return Err(RegisterError::NotText(name)),
                Some(Held::Text(kept)) => {
                    // Clones of rope slices: the register stays as it was if a bound refuses.
                    let mut kept = kept.clone();
                    if kept.len() != pieces.len() {
                        kept = vec![Piece::joined(kept)];
                        pieces = vec![Piece::joined(pieces)];
                    }
                    for (piece, more) in kept.iter_mut().zip(pieces) {
                        piece.add(more, direction);
                    }
                    pieces = kept;
                }
            }
        }
        let bytes: usize = pieces.iter().map(Piece::len).sum();
        if self.registers.text_bytes(name).saturating_add(bytes) > kill::MAX_BYTES {
            return Err(RegisterError::TooLarge);
        }
        self.registers.put(name, Held::Text(pieces))?;
        self.windows[self.selected]
            .selections
            .set_mark_active(MarkActive::Inactive);
        if !delete {
            return Ok(());
        }
        if let Some(reason) = read_only {
            return Err(EditError::ReadOnly(reason).into());
        }
        let edits: Vec<Replacement<'_>> = merged
            .into_iter()
            .filter(|range| !range.is_empty())
            .map(|range| Replacement { range, text: "" })
            .collect();
        if edits.is_empty() {
            return Ok(());
        }
        Ok(self.apply_edits(id, &edits)?)
    }

    /// `insert-register`: inserts the text kept under `name` at every cursor of the selected
    /// window, as a yank inserts a kill's pieces, replacing a shown region: the mark goes
    /// before it and the cursor after, or the other way round if `cursor_at_start`.
    ///
    /// # Errors
    ///
    /// An empty register or one holding a place, a read-only buffer, or more than
    /// [`kill::MAX_YANK`] to insert. Nothing changes.
    pub fn insert_register(
        &mut self,
        name: char,
        cursor_at_start: bool,
    ) -> Result<(), RegisterError> {
        let pieces = match self.registers.held.get(&name) {
            None => return Err(RegisterError::Empty(name)),
            Some(Held::Place { .. }) => return Err(RegisterError::NotText(name)),
            Some(Held::Text(pieces)) => pieces,
        };
        let (window, buffer) = self.current();
        if let Some(reason) = buffer.read_only() {
            return Err(EditError::ReadOnly(reason).into());
        }
        let texts =
            yank_texts(pieces, window.selections.len()).map_err(|_| RegisterError::TooMuch)?;
        Ok(self.insert_at_cursors(&texts, cursor_at_start)?)
    }

    /// `point-to-register`: keeps the selected window's buffer and its primary cursor under
    /// `name`.
    ///
    /// # Errors
    ///
    /// [`RegisterError::Full`]. Nothing changes.
    pub fn point_to_register(&mut self, name: char) -> Result<(), RegisterError> {
        let window = self.current().0;
        let place = Held::Place {
            buffer: window.buffer(),
            offset: window.selections.primary().cursor,
        };
        self.registers.put(name, place)
    }

    /// `jump-to-register`: shows the buffer of the place kept under `name` in the selected
    /// window, with one cursor, from the primary, at the place, clipped to the text and to a
    /// display cluster's start. Unless the cursor is there already, its mark is pushed where
    /// it was first, as Emacs's does, and the region hides. The agent goes to no buffer it may
    /// not be shown (ADR 0094).
    ///
    /// # Errors
    ///
    /// An empty register, one holding text, a killed buffer, or one not for the agent.
    /// Nothing changes.
    pub fn jump_to_register(&mut self, name: char) -> Result<(), RegisterError> {
        let (buffer, offset) = match self.registers.held.get(&name) {
            None => return Err(RegisterError::Empty(name)),
            Some(Held::Text(_)) => return Err(RegisterError::NotPlace(name)),
            Some(Held::Place { buffer, offset }) => (*buffer, *offset),
        };
        let shown = self.buffer(buffer).ok_or(RegisterError::BufferGone)?;
        if self.runs_for_agent()
            && (shown.is_secret()
                || shown.withheld_from_agents()
                || shown.agent_pending()
                || shown.loading().is_some())
        {
            return Err(RegisterError::NotForAgent);
        }
        let clipped = shown.text().clip_offset(offset, Bias::Left);
        let target = crate::motion::cluster_start(&shown.display(), clipped);
        let index = self.selected;
        let fresh = self.windows[index].buffer() != buffer;
        if fresh {
            self.show(buffer);
            if self.windows[index].buffer() != buffer {
                return Err(RegisterError::BufferGone);
            }
        }
        let selections = &mut self.windows[index].selections;
        selections.keep_primary();
        let cursor = selections.primary().cursor;
        if cursor != target {
            selections.set_mark_active(MarkActive::Inactive);
            selections.push_primary_mark(cursor);
            selections.move_primary(target);
        }
        // As a jump lands, centered if out of view (ADR 0317).
        self.follow_jump_at(index, fresh);
        Ok(())
    }

    /// The text of `*Registers*`: a line for each register, in the order of their names. Text
    /// shows its first line, cut at [`LISTED_CHARS`] characters; a place its buffer and line,
    /// or only its buffer if that may hold secrets. O(registers × log n).
    pub fn registers_listing(&self) -> String {
        if self.registers.held.is_empty() {
            return "No registers are set.\n".to_owned();
        }
        let mut listing = String::new();
        for (name, held) in &self.registers.held {
            let line = match held {
                Held::Text(pieces) => format!("text: {}", first_line(pieces)),
                Held::Place { buffer, offset } => match self.buffer(*buffer) {
                    None => "a place in a buffer that no longer exists".to_owned(),
                    Some(shown) if shown.is_secret() => format!(
                        "a place in {} (not shown: it may hold secrets)",
                        shown.name()
                    ),
                    Some(shown) => {
                        let clipped = shown.text().clip_offset(*offset, Bias::Left);
                        let row = shown.text().offset_to_point(clipped).row;
                        format!("a place in {}:{}", shown.name(), row + 1)
                    }
                },
            };
            listing.push_str(&format!("{} {line}\n", shown_name(*name)));
        }
        listing
    }

    /// `*Registers*`, if it was made and is still there.
    pub fn registers_buffer(&self) -> Option<BufferId> {
        self.registers
            .listing
            .filter(|id| self.buffer(*id).is_some())
    }

    /// Keeps `id` as `*Registers*`, for the next list to reuse.
    pub fn keep_registers_buffer(&mut self, id: Option<BufferId>) {
        self.registers.listing = id;
    }

    /// The places kept in `buffer` follow an edit's `steps`.
    pub(super) fn registers_follow(&mut self, buffer: BufferId, steps: &[Vec<OffsetEdit>]) {
        self.registers.follow(buffer, steps);
    }

    /// The places kept in `buffer` move through `map`, as it was read again.
    pub(super) fn registers_reloaded(&mut self, buffer: BufferId, map: impl FnMut(usize) -> usize) {
        self.registers.map(buffer, map);
    }
}

/// A register's name as the list shows it: the character, or `SPC`, `TAB` or `RET` for those
/// that show nothing.
fn shown_name(name: char) -> String {
    match name {
        ' ' => "SPC:".to_owned(),
        '\t' => "TAB:".to_owned(),
        '\n' | '\r' => "RET:".to_owned(),
        name if name.is_control() => format!("U+{:04X}:", u32::from(name)),
        name => format!("{name}:"),
    }
}

/// The first line of `pieces`, at most [`LISTED_CHARS`] characters, with `…` if there is
/// more. It reads no further than that.
fn first_line(pieces: &[Piece]) -> String {
    let mut line = String::new();
    let mut more = pieces.len() > 1;
    let chars = pieces
        .first()
        .into_iter()
        .flat_map(Piece::chunks)
        .flat_map(str::chars);
    for (count, c) in chars.enumerate() {
        if c == '\n' || count == LISTED_CHARS {
            more = true;
            break;
        }
        line.push(if c.is_control() { ' ' } else { c });
    }
    if more {
        line.push('\u{2026}');
    }
    line
}

#[cfg(test)]
mod tests;
