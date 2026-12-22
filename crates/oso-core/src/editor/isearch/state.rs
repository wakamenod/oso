//! What an isearch holds (ADR 0082, ADR 0116): the string, literal, a regexp or romaji that
//! migemo searches for, where it has got to, the count, the steps `DEL` goes back through,
//! and the echo line it says.
//!
//! Must not depend on: `command` or `keymap`, or the host's window or threads.
//!
//! `Debug` prints none of the string, which can say something of a buffer that may hold
//! secrets (ADR 0044).

use std::collections::VecDeque;
use std::fmt::{self, Write};
use std::ops::Range;
use std::time::Instant;

use crate::buffer::BufferId;
use crate::search::{self, CompileError, Find, MAX_QUERY_CHARS, Needle, On, Prepared};
use crate::window::Place;

use crate::editor::Preedit;
use crate::editor::migemo::{Cache, Migemo, Sought};
use crate::editor::status::{keep_end_from, keep_start_from};
use crate::minibuffer::{cells_of, cut_to};

/// What the echo line starts with while migemo searches (ADR 0116).
const MIGEMO: &str = "[migemo] ";

/// The first word of a failing search's label.
const FAILING: &str = "Failing";

/// The fewest cells the search card keeps for the string, as a prompt keeps for its answer.
const STRING_LEAST: usize = 8;

/// The fewest cells what comes after the string is cut to on the search card: in fewer it would
/// say nothing.
const TAIL_LEAST: usize = 5;

/// The most steps `DEL` can go back. The oldest go first.
const MAX_STEPS: usize = 4096;

/// What isearch knows of the count of matches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::editor) enum Tally {
    /// A worker is counting. `moves` says how many matches the current one has moved by
    /// since the match it counts for.
    Counting { moves: isize },
    /// The current match is the `index`th of `total`, from 1, or 0 with none.
    Known { index: usize, total: usize },
}

/// How a search was asked for, which says how the count follows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    /// The string, the case or the text changed: the count starts again.
    Typed,
    /// A repeat, to the next match or, wrapping, round to the first.
    Repeat { wrapped: bool },
}

/// What the string looks for.
#[derive(Clone, Debug)]
pub(super) enum Pattern {
    /// Nothing: the string is empty.
    Empty,
    /// A literal query, or a compiled regexp, the key's or the worker's.
    Ready(Needle),
    /// Migemo's needle for a romaji string (ADR 0116), which a worker takes as it is.
    Migemo(Needle),
    /// A regexp too large or heavy for a key to compile, which the worker compiles.
    Compiling,
    /// A regexp that does not compile, and why, which the line says after the string.
    Bad(Bad),
}

/// Why a regexp does not compile.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Bad {
    /// It is not complete yet, as a `[` being typed: `incomplete input`.
    Incomplete,
    /// What is wrong with it, on one line.
    Invalid(String),
}

/// What `DEL` goes back to.
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub(super) len: usize,
    /// The whole string, when the step replaced it rather than added to it.
    pub(super) replaced: Option<String>,
    pub(super) backward: bool,
    pub(super) flipped: bool,
    pub(super) regexp: bool,
    pub(super) use_migemo: bool,
    pub(super) current: Option<Range<usize>>,
    pub(super) failing: bool,
    /// The regexp did not compile, so `C-g` goes back past it as past a failing step.
    pub(super) invalid: bool,
    pub(super) too_long: Option<usize>,
    pub(super) wrapped: bool,
    pub(super) cursor: usize,
    pub(super) tally: Option<Tally>,
}

/// An isearch under way in the selected window. It ends when that window shows another
/// buffer or a prompt opens over it.
pub struct Isearch {
    pub(super) string: String,
    pub(super) backward: bool,
    /// `M-c` turned smart case around.
    pub(super) flipped: bool,
    /// The string is a regexp, as `C-M-s` and `M-r` make it (ADR 0116).
    pub(super) regexp: bool,
    /// Migemo searches for a romaji string, unless `M-m` turned it off (ADR 0116).
    pub(super) use_migemo: bool,
    pub(super) pattern: Pattern,
    /// A line too long to match a regexp in stopped the search, at this row from 1, which the
    /// line says.
    pub(super) too_long: Option<usize>,
    /// The match the cursor is at. While failing, the last that matched, of a shorter string.
    pub(super) current: Option<Range<usize>>,
    pub(super) failing: bool,
    pub(super) wrapped: bool,
    /// A worker goes on with the search, which was asked as this and began as this find, so
    /// that a change to the text can ask it again.
    pub(super) searching: Option<(Asked, Find)>,
    pub(super) tally: Option<Tally>,
    /// The buffer it searches, and the cursors, marks and view before it began, for `C-g`.
    pub(super) buffer: BufferId,
    pub(super) begin: Place,
    /// The buffer's revision when it last searched.
    pub(super) revision: u64,
    pub(super) steps: VecDeque<Step>,
    /// It began, or went on, while a buffer that may hold secrets was shown.
    pub(super) around_secret: bool,
    /// Where `M-p` and `M-n` are in the history: 0 the newest.
    pub(super) history: Option<usize>,
    /// The kill the last `C-y` or `M-y` added, and how many steps the search had then, for
    /// `M-y` right after it (ADR 0091).
    pub(super) yanked: Option<(u64, usize)>,
}

impl fmt::Debug for Isearch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // The string stays out of it (ADR 0044).
        f.debug_struct("Isearch")
            .field("regexp", &self.regexp)
            .field("use_migemo", &self.use_migemo)
            .field("backward", &self.backward)
            .field("failing", &self.failing)
            .field("wrapped", &self.wrapped)
            .finish_non_exhaustive()
    }
}

impl Isearch {
    /// A search of `buffer` from the place `begin` keeps, forward or `backward`, of a
    /// `regexp` or not, with migemo on or off as `use_migemo` says.
    pub(super) fn new(
        buffer: BufferId,
        begin: Place,
        revision: u64,
        (backward, regexp, use_migemo): (bool, bool, bool),
        around_secret: bool,
    ) -> Self {
        Self {
            string: String::new(),
            backward,
            flipped: false,
            regexp,
            use_migemo,
            pattern: Pattern::Empty,
            too_long: None,
            current: None,
            failing: false,
            wrapped: false,
            searching: None,
            tally: None,
            buffer,
            begin,
            revision,
            steps: VecDeque::new(),
            around_secret,
            history: None,
            yanked: None,
        }
    }

    /// The search string.
    pub fn string(&self) -> &str {
        &self.string
    }

    /// Whether it searches backward.
    pub fn backward(&self) -> bool {
        self.backward
    }

    /// Whether the string is a regexp (ADR 0116).
    pub fn regexp(&self) -> bool {
        self.regexp
    }

    /// Whether it searches for migemo's pattern: the string is romaji that gives kana, in a
    /// search that is not a regexp's, with migemo on (ADR 0116).
    pub fn migemo(&self) -> bool {
        matches!(self.pattern, Pattern::Migemo(_))
    }

    /// Whether the string has no match where it searched.
    pub fn failing(&self) -> bool {
        self.failing
    }

    /// Whether it went round the buffer's end.
    pub fn wrapped(&self) -> bool {
        self.wrapped
    }

    /// Whether case matters: smart case, turned around by `M-c`.
    pub fn case_sensitive(&self) -> bool {
        self.case_sensitive_as(self.regexp)
    }

    /// Whether case matters with the string taken as a regexp, or as a literal string.
    pub(in crate::editor) fn case_sensitive_as(&self, regexp: bool) -> bool {
        let smart = if regexp {
            search::regexp_smart_case(&self.string)
        } else {
            search::smart_case(&self.string)
        };
        smart != self.flipped
    }

    /// Whether a worker goes on with the search.
    pub fn searching(&self) -> bool {
        self.searching.is_some()
    }

    /// Where the current match is among them and how many matches there are, once a worker
    /// has counted them: from 1, or 0 with no current match.
    pub fn count(&self) -> Option<(usize, usize)> {
        match self.tally {
            Some(Tally::Known { index, total }) => Some((index, total)),
            _ => None,
        }
    }

    /// What is known of the count, `None` with no string.
    #[cfg(test)]
    pub(in crate::editor) fn tally(&self) -> Option<Tally> {
        self.tally
    }

    /// Whether it began, or went on, while a buffer that may hold secrets was shown, so
    /// that the control socket leaves it out and its string enters no history.
    pub fn around_secret(&self) -> bool {
        self.around_secret
    }

    /// Marks it as around a buffer that may hold secrets.
    pub(in crate::editor) fn note_secret(&mut self) {
        self.around_secret = true;
    }

    /// The echo line up to the string's end: `I-search: foo`, with Emacs's words before it,
    /// and `[migemo]` before them while migemo searches (ADR 0116).
    pub(super) fn write_head(&self, out: &mut String) {
        if self.migemo() {
            out.push_str(MIGEMO);
        }
        self.write_label(out);
        out.push_str(&self.string);
    }

    /// The search card's line in `columns` cells: the echo line where that fits, and otherwise
    /// cut as a page's ask line is (ADR 0323), so that what was typed shows, with `preedit`
    /// after it. The label gives way first, `[migemo]` and then its end, until the string has
    /// [`STRING_LEAST`]; then the string's start, and what comes after it last of all shows in
    /// the cells left. A failing search says so in any width: by its label's first word, or by
    /// `✕` where that has no room. Returns where text is composed, empty while none is.
    pub(super) fn write_on_card(
        &self,
        columns: usize,
        preedit: Option<&Preedit>,
        out: &mut String,
    ) -> Range<usize> {
        let room = columns.saturating_sub(STRING_LEAST);
        let mut label = String::new();
        self.write_label(&mut label);
        if self.migemo() && cells_of(&label) + cells_of(MIGEMO) <= room {
            out.push_str(MIGEMO);
        }
        if cells_of(&label) <= room {
            out.push_str(&label);
        } else {
            // A blank after the `…`, which the label's own end no longer gives.
            let (shown, cut) = cut_to(&label, room.saturating_sub(1));
            if self.failing && !shown.starts_with(FAILING) {
                out.push_str("✕ ");
            } else if !shown.is_empty() {
                out.extend([shown, cut, " "]);
            }
        }
        let composing = preedit.map_or(0, Preedit::cells);
        let left = columns.saturating_sub(cells_of(out));
        let start = out.len();
        out.push_str(&self.string);
        keep_end_from(out, start, left.saturating_sub(composing));
        let at = out.len();
        out.push_str(preedit.map_or("", Preedit::text));
        let composed = at..out.len();
        let left = columns.saturating_sub(cells_of(out));
        let tail = out.len();
        self.write_tail(out);
        if cells_of(&out[tail..]) > left && left < TAIL_LEAST {
            out.truncate(tail);
        } else {
            keep_start_from(out, tail, left);
        }
        composed
    }

    /// What the echo line says before the string: `Failing regexp I-search: `.
    fn write_label(&self, out: &mut String) {
        let start = out.len();
        let mut word = |word: &str| {
            if out.len() > start {
                out.push(' ');
            }
            out.push_str(word);
        };
        if self.failing {
            word("failing");
        }
        if self.wrapped {
            word("wrapped");
        }
        if self.flipped {
            word(if self.case_sensitive() {
                "case-sensitive"
            } else {
                "case-insensitive"
            });
        }
        if self.regexp {
            word("regexp");
        }
        word("I-search");
        if self.backward {
            word("backward");
        }
        // Every word is ASCII.
        out[start..=start].make_ascii_uppercase();
        out.push_str(": ");
    }

    /// The echo line after the string: ` [3/17]`.
    pub(super) fn write_tail(&self, out: &mut String) {
        // Why a regexp cannot search, in place of where it got to.
        match (&self.pattern, self.too_long) {
            (Pattern::Bad(Bad::Incomplete), _) => {
                out.push_str(" [incomplete input]");
                return;
            }
            (Pattern::Bad(Bad::Invalid(why)), _) => {
                let _ = write!(out, " [{why}]");
                return;
            }
            (_, Some(row)) => {
                let limit = search::MAX_LINE / (1024 * 1024);
                let _ = write!(
                    out,
                    " [Regexp search stops at line {row}: it is longer than {limit} MiB]"
                );
                return;
            }
            _ => {}
        }
        if self.searching.is_some() {
            out.push_str(" [searching…]");
            return;
        }
        let _ = match self.tally {
            None => Ok(()),
            Some(Tally::Counting { .. }) => write!(out, " [?/…]"),
            Some(Tally::Known { index, total }) => write!(out, " [{index}/{total}]"),
        };
    }

    /// Remembers where it is now, with the primary cursor at `cursor`, for `DEL`.
    pub(super) fn push_step(&mut self, cursor: usize) {
        self.push(cursor, None);
    }

    /// As [`Isearch::push_step`], before the string is replaced, so `DEL` brings it back.
    pub(super) fn push_replacing_step(&mut self, cursor: usize) {
        self.push(cursor, Some(self.string.clone()));
    }

    fn push(&mut self, cursor: usize, replaced: Option<String>) {
        if self.steps.len() == MAX_STEPS {
            self.steps.pop_front();
        }
        self.steps.push_back(Step {
            replaced,
            len: self.string.len(),
            backward: self.backward,
            flipped: self.flipped,
            regexp: self.regexp,
            use_migemo: self.use_migemo,
            current: self.current.clone(),
            failing: self.failing,
            invalid: matches!(self.pattern, Pattern::Bad(_)),
            too_long: self.too_long,
            wrapped: self.wrapped,
            cursor,
            tally: self.tally,
        });
    }

    /// Makes what the string looks for anew: migemo's pattern for romaji, from `migemo`'s
    /// cache, a literal query, or a regexp a key compiles, one larger or heavier left for
    /// the worker to compile, or why it cannot. Returns when it began, which the key's time
    /// to search counts from.
    pub(super) fn rebuild_query(&mut self, migemo: &mut Migemo) -> Instant {
        let started = Instant::now();
        self.pattern = if self.string.is_empty() {
            Pattern::Empty
        } else if !self.regexp {
            let cache = Cache::unless(self.around_secret);
            let case_sensitive = self.case_sensitive();
            match migemo.string_needle(&self.string, case_sensitive, self.use_migemo, cache) {
                Some(Sought::Migemo(needle)) => Pattern::Migemo(needle),
                Some(Sought::Literal(needle)) => Pattern::Ready(needle),
                None => Pattern::Empty,
            }
        } else {
            let insensitive = !self.case_sensitive();
            match search::compile_isearch(&self.string, insensitive, On::Key) {
                Ok(regexp) => Pattern::Ready(Needle::Regexp(regexp)),
                Err(CompileError::ForWorker) => Pattern::Compiling,
                Err(CompileError::Incomplete) => Pattern::Bad(Bad::Incomplete),
                Err(CompileError::Invalid(why)) => Pattern::Bad(Bad::Invalid(why)),
            }
        };
        started
    }

    /// The needle it searches with, once there is one.
    pub(super) fn needle(&self) -> Option<&Needle> {
        match &self.pattern {
            Pattern::Ready(needle) | Pattern::Migemo(needle) => Some(needle),
            _ => None,
        }
    }

    /// Whether the string has something to search for: a needle, or a regexp the worker
    /// compiles.
    pub(super) fn has_needle(&self) -> bool {
        matches!(
            self.pattern,
            Pattern::Ready(_) | Pattern::Migemo(_) | Pattern::Compiling
        )
    }

    /// What a worker's job looks for: the needle, or the pattern it is to compile.
    pub(super) fn prepared(&self) -> Option<Prepared> {
        match &self.pattern {
            Pattern::Ready(needle) | Pattern::Migemo(needle) => {
                Some(Prepared::Ready(needle.clone()))
            }
            Pattern::Compiling => Some(Prepared::Compile {
                pattern: self.string.clone(),
                insensitive: !self.case_sensitive(),
            }),
            Pattern::Empty | Pattern::Bad(_) => None,
        }
    }

    /// How many characters the string still has room for.
    pub(super) fn room(&self) -> usize {
        MAX_QUERY_CHARS.saturating_sub(self.string.chars().count())
    }

    /// Adds `text` up to [`MAX_QUERY_CHARS`]. Returns whether any went in.
    pub(super) fn add(&mut self, text: &str) -> bool {
        let end = text
            .char_indices()
            .nth(self.room())
            .map_or(text.len(), |(at, _)| at);
        self.string.push_str(&text[..end]);
        end > 0
    }
}
