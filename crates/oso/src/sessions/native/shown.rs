//! A reply's Markdown as it is drawn (ADR 0165, "The look: Markdown"): its lines with their
//! marks hidden, a line at a time, so that a reply that streams is drawn as each of its lines
//! ends.
//!
//! Must not depend on: the syntax threads, the editor or the theme; a pure walk over a reply's
//! text, for a width, whose pieces say where in the text they come from, but a table's.
//!
//! - Hidden: a heading's `#`s, `*` around emphasis, the backticks of inline code, a fence's two
//!   lines, a link's brackets, and its target when [`inline`] says so. `- ` and `* ` are drawn
//!   `• `, a quote's `> ` as `│ `, a rule as a line. What is hidden leaves a style on what it
//!   was around. A table is drawn between box rules, at most `width` cells wide ([`table`]).
//! - Drawn as written: HTML, a block's indented code, `+ ` items, `_` and `~` emphasis,
//!   images, reference links, backslash escapes, a setext heading's underline, a fence in a
//!   quote or after a bullet, and a fence whose info string is not one short word. A mark that
//!   could be something else (a wildcard, arithmetic) stays.
//! - Code is never read for marks, and its lines keep their spaces.
//! - What Claude writes cannot pass for a row of oso's: a line that starts with a character
//!   that could be a row's mark ([`signs`]) is drawn as written, or in a fence behind a bar; and
//!   no [`Style`] has a highlight oso's own quiet, alert, prompt and diff rows have.
//! - A plan is drawn with every word of it ([`walk_every`], ADR 0353): each link's target and a fence's
//!   language too, and each mark that its hiding would leave no trace of, as a heading's `#`s.
//! - A line that has not ended is drawn as written, as is a table more lines of may come.
//!   Drawing a reply from any [`LineStart`] gives the same lines as drawing it whole, if from
//!   where [`again`] says once its text grew.
//! - O(text): a line's marks are matched with no search that repeats. Past [`MAX_MARKED`] bytes
//!   of a line, [`MAX_TEXT`] of a reply, [`MAX_RULES`] rules, [`MAX_QUOTES`] quote marks,
//!   [`place::MAX_TABLES`] tables or what [`table::Budget`] gives them, text is drawn as written, so that a crafted reply draws little more than it holds.

mod blocks;
mod every;
mod inline;
mod place;
mod signs;
mod table;

use std::ops::Range;

use blocks::{closes, heading, hidden_info, html, is_rule, item, opens};
pub use every::{Of, walk_every};
pub use inline::link_target;
use place::{Fence, Open, State};
pub use place::{LineStart, again};
use signs::{could_be_mark, past_spaces, stands};
pub use table::table_width;
use table::{Found, Whole};

/// What a rule draws.
const RULE: &str = "────────────────────────────────";
/// What stands for a quote's `> `, and before a code line that could pass for a row.
const BAR: &str = "│ ";
/// What stands for a bullet's `- `.
const BULLET: &str = "• ";
/// The longest line read for marks, in bytes, as the syntax threads' (ADR 0111): a longer one
/// is drawn as written.
const MAX_MARKED: usize = 16 << 10;
/// How much of a reply is read for marks, in bytes: what starts past it is drawn as written.
const MAX_TEXT: usize = 256 << 10;
/// The most rules drawn, and the most of a line's quote marks: past them, as written, so that
/// a reply draws no more than a small part over what it holds.
const MAX_RULES: u8 = 64;
const MAX_QUOTES: usize = 8;
/// What blank lines and a line's ends are made of: no other space is dropped.
const BLANK: [char; 2] = [' ', '\t'];

/// What a stretch of a reply is, by the marks hidden around it or drawn for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Heading,
    Strong,
    /// Emphasis a font can slant: in the text's colour, as Markdown's (ADR 0351).
    PlainEmphasis,
    /// Emphasis with a letter no font slants, which its colour tells.
    Emphasis,
    Code,
    /// Code in strong text or a heading.
    StrongCode,
    /// A link's words.
    Link,
    /// A link's target where it shows, words that are it among them: no line is under it.
    Target,
    /// What stands for a bullet, a number of a list, a quote or a rule.
    Mark,
    /// The rules of a table.
    Rule,
}

/// A stretch of a drawn line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Piece<'a> {
    pub text: &'a str,
    /// Where in the reply's text it is; `None` for what oso puts, and in a table's lines, which
    /// are the same whatever a parse says.
    pub from: Option<usize>,
    pub style: Option<Style>,
    /// A fence's code, which takes its language's highlights: the byte its fence starts at. The
    /// one piece that may be empty is an empty line's of it.
    pub code: Option<usize>,
    /// A name, as `__init__`, which a parse reads as emphasis and is drawn as written.
    pub name: bool,
    /// Of a heading, whatever its style, as code in one has another.
    pub heading: Option<Heading>,
}

/// What a heading's line is drawn as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Heading {
    /// Of level 1, outside a quote: larger than the text (ADR 0354, step 9).
    Title,
    /// Another, at the text's size.
    Section,
}

/// Draws `text` from `at` on, its tables at most `width` cells wide: gives `line` each line drawn,
/// in order, as its pieces, with nothing at its end, and for a table's, where the table starts
/// in the text. `streams` if more text may come, so that a last line with no break is drawn as
/// written. Returns the mark the line that has not ended starts at, or the text's end.
pub fn walk(
    text: &str,
    at: LineStart,
    streams: bool,
    width: usize,
    mut line: impl FnMut(&[Piece<'_>], Option<usize>),
) -> LineStart {
    let mut line = |pieces: &[Piece<'_>], of: Of| line(pieces, of.table);
    let out = Line::default();
    read(text, at, (streams, width), usize::MAX, out, Some(&mut line))
}

/// The mark [`walk`] returns, with nothing drawn.
pub fn mark(text: &str, at: LineStart, streams: bool, width: usize) -> LineStart {
    let out = Line::default();
    read(text, at, (streams, width), usize::MAX, out, None)
}

/// [`walk`] from the start, as far as tables are drawn.
pub fn walk_tables(
    text: &str,
    at: LineStart,
    streams: bool,
    width: usize,
    mut line: impl FnMut(&[Piece<'_>], Option<usize>),
) -> LineStart {
    let mut line = |pieces: &[Piece<'_>], of: Of| line(pieces, of.table);
    let out = Line::default();
    read(text, at, (streams, width), MAX_TEXT, out, Some(&mut line))
}

/// Takes each line drawn.
type Give<'g> = Option<&'g mut dyn FnMut(&[Piece<'_>], Of)>;

/// [`walk`] up to the line that starts at byte `end` or past it, each line read into `out`.
fn read<'a>(
    text: &'a str,
    at: LineStart,
    (streams, width): (bool, usize),
    end: usize,
    mut out: Line<'a>,
    mut line: Give<'_>,
) -> LineStart {
    let mut mark = at;
    mark.from = text.floor_char_boundary(mark.from.min(text.len()));
    while mark.from < end
        && let Some(whole) = text[mark.from..].split_inclusive('\n').next()
    {
        // As `str::lines`: a line's break, and a `\r` just before it, are not its text.
        let ended = whole.ends_with('\n');
        let shown = trimmed(whole);
        // A line that may go on changes nothing for what is drawn after it.
        let goes_on = streams && !ended;
        if !goes_on && mark.heads_table(shown) {
            match table::find(text, mark.from, streams) {
                Found::Whole(whole) => {
                    mark = out.table(text, mark, whole, width, &mut line);
                    continue;
                }
                Found::Open => {
                    mark.table = Some(Open {
                        from: mark.from,
                        lines: mark.lines,
                        state: mark.state,
                        sized: false,
                    });
                }
                Found::No => {}
            }
        } else if let Some(open) = mark.table.filter(|_| !goes_on) {
            // Its end is drawn from its start: `again` says so.
            mark.table = table::piped(shown).map(|_| Open {
                sized: true,
                ..open
            });
        }
        let mut state = mark.state;
        let draws = out.read(shown, mark.from, &mut state, goes_on);
        let lines = draws.give(
            &out.pieces,
            (None, mark.from..mark.from + whole.len()),
            &mut line,
        );
        if goes_on {
            return mark;
        }
        mark = LineStart {
            from: mark.from + whole.len(),
            lines: mark.lines + lines,
            state,
            table: mark.table,
        };
    }
    mark
}

/// A line without its break.
fn trimmed(whole: &str) -> &str {
    whole
        .strip_suffix('\n')
        .map_or(whole, |line| line.strip_suffix('\r').unwrap_or(line))
}

/// Whether `c`, next to a mark that is hidden, could join what is past it.
fn joins(c: Option<char>) -> bool {
    c.is_some_and(|c| !stands(c))
}

/// What a line of the text draws: an empty line, then itself.
#[derive(Clone, Copy)]
struct Draws {
    gap: bool,
    line: bool,
}

impl Draws {
    /// Gives `line` what it draws, `pieces` in `table` if any, for `bytes` of the text; returns how many
    /// lines.
    fn give(
        self,
        pieces: &[Piece<'_>],
        (table, bytes): (Option<usize>, Range<usize>),
        line: &mut Give<'_>,
    ) -> usize {
        if let Some(line) = line {
            if self.gap {
                line(&[], Of::default());
            }
            if self.line {
                line(pieces, Of { table, bytes });
            }
        }
        usize::from(self.gap) + usize::from(self.line)
    }
}

/// The pieces of the line being read, kept from line to line.
#[derive(Default)]
struct Line<'a> {
    pieces: Vec<Piece<'a>>,
    inline: inline::Marks<'a>,
    /// Every word of the text is drawn ([`walk_every`]).
    every: bool,
}

impl<'a> Line<'a> {
    fn put(
        &mut self,
        text: &'a str,
        from: Option<usize>,
        style: Option<Style>,
        code: Option<usize>,
    ) {
        if !text.is_empty() {
            self.pieces.push(Piece {
                text,
                from,
                style,
                code,
                name: false,
                heading: None,
            });
        }
    }

    /// The whole line as written.
    fn raw(&mut self, line: &'a str, from: usize) {
        self.pieces.clear();
        self.put(line, Some(from), None, None);
    }

    /// Draws the table `whole` of `text`, which starts at `mark`, in its box or as written;
    /// returns the mark past it.
    fn table(
        &mut self,
        text: &'a str,
        mark: LineStart,
        whole: Whole,
        width: usize,
        line: &mut Give<'_>,
    ) -> LineStart {
        let LineStart {
            mut from,
            mut lines,
            mut state,
            ..
        } = mark;
        let written = &text[from..whole.end];
        let boxed = table::lay(written, whole, width, &mut state.budget, self.every);
        for whole in written.split_inclusive('\n') {
            let mut draws = self.read(trimmed(whole), from, &mut state, false);
            draws.line &= boxed.is_none();
            let bytes = from..from + whole.len();
            lines += draws.give(&self.pieces, (Some(mark.from), bytes), line);
            from += whole.len();
        }
        if let Some(boxed) = boxed {
            lines += boxed.lines;
            if let Some(line) = line {
                let mut pieces = Vec::new();
                boxed.draw().each(|stretches| {
                    pieces.clear();
                    pieces.extend(stretches.iter().map(|(text, style)| Piece {
                        text,
                        from: None,
                        style: *style,
                        code: None,
                        name: false,
                        heading: None,
                    }));
                    let (table, bytes) = (Some(mark.from), mark.from..from);
                    line(&pieces, Of { table, bytes });
                });
            }
        }
        state.tables += 1;
        LineStart {
            from,
            lines,
            state,
            table: None,
        }
    }

    /// Reads a line of the text into its pieces.
    fn read(&mut self, line: &'a str, from: usize, state: &mut State, goes_on: bool) -> Draws {
        self.pieces.clear();
        let blank = is_blank(line);
        // A hidden fence ended: an empty line sets the code apart from what follows.
        let gap = std::mem::take(&mut state.ended) && !blank;
        state.piped = table::piped(line).is_some();
        let quoted = line.trim_start().starts_with('>');
        if state.fence.is_some_and(|fence| fence.quoted && !quoted) {
            state.fence = None;
        }
        if let Some(fence) = state.fence {
            return self.in_fence(line, from, fence, state, goes_on);
        }
        if goes_on || line.len() > MAX_MARKED || from >= MAX_TEXT {
            self.raw(line, from);
            state.text = !blank;
            return Draws { gap, line: true };
        }
        let indent = line.len() - line.trim_start_matches(BLANK).len();
        let body = &line[indent..];
        let deep = deep(&line[..indent]) && !state.list;
        if let Some((fence, info)) = opens(body, indent).filter(|_| !deep) {
            let hidden = hidden_info(info);
            state.fence = Some(Fence {
                drawn: !hidden,
                start: from,
                ..fence
            });
            if hidden {
                // An empty line in its place, where none is, and in a plan the language it names.
                let named = self.every && !info.is_empty();
                if named {
                    let start = line.rfind(info).unwrap_or(0);
                    self.put(info, Some(from + start), Some(Style::Mark), None);
                }
                return Draws {
                    gap: gap || state.text,
                    line: named,
                };
            }
            self.raw(line, from);
            return Draws { gap, line: true };
        }
        self.prose(line, from, indent, deep, state);
        state.text = !blank;
        state.code &= blank || deep;
        Draws { gap, line: true }
    }

    /// Reads a line inside `fence`.
    fn in_fence(
        &mut self,
        line: &'a str,
        from: usize,
        fence: Fence,
        state: &mut State,
        goes_on: bool,
    ) -> Draws {
        let body = if fence.quoted {
            line.trim_start().trim_start_matches(['>', ' '])
        } else {
            line
        };
        let closes = !goes_on && closes(body, fence);
        if closes {
            state.fence = None;
            state.text = false;
            state.ended = !fence.drawn;
            if !fence.drawn {
                return Draws {
                    gap: false,
                    line: false,
                };
            }
        }
        if fence.drawn {
            // Its marks show: nothing of it needs a face.
            self.put(line, Some(from), None, None);
            return Draws {
                gap: false,
                line: true,
            };
        }
        // `>` too: it looks like a prompt's.
        if could_be_mark(line) || line.trim_start().starts_with('>') {
            self.put(BAR, None, Some(Style::Mark), None);
        }
        // An empty line's too, though it holds nothing, so that it is known as code.
        self.pieces.push(Piece {
            text: line,
            from: Some(from),
            style: Some(Style::Code),
            code: Some(fence.start),
            name: false,
            heading: None,
        });
        Draws {
            gap: false,
            line: true,
        }
    }

    /// Reads a line that is no fence's.
    fn prose(&mut self, line: &'a str, from: usize, indent: usize, deep: bool, state: &mut State) {
        let body = &line[indent..];
        if is_blank(body) {
            // An empty line is drawn empty, as no row ends in spaces.
            return;
        }
        if deep && (state.code || !state.text) {
            state.code = true;
            if could_be_mark(line) {
                self.put(BAR, None, Some(Style::Mark), None);
            }
            return self.put(line, Some(from), Some(Style::Code), None);
        }
        if indent == 0 && !state.text {
            state.list = false;
        }
        // A setext heading's underline, below text, is drawn as written.
        if !state.text && state.rules < MAX_RULES && is_rule(body) {
            state.rules += 1;
            self.put(&line[..indent], Some(from), None, None);
            return self.put(RULE, None, Some(Style::Mark), None);
        }
        self.put(&line[..indent], Some(from), None, None);
        let at = self.quote(line, indent);
        if is_blank(&line[at..]) {
            // A quote's empty line.
            return;
        }
        let quoted = at > indent;
        if let Some(level) = heading(&line[at..]) {
            let title = !quoted && !line[at..].starts_with("##");
            let of = if title {
                Heading::Title
            } else {
                Heading::Section
            };
            if self.every {
                // Its level, which no face tells.
                let mark = &line[at..at + level];
                self.put(mark, Some(from + at), Some(Style::Mark), None);
            }
            self.inline
                .read(line, at + level, Some(Style::Heading), true);
            return self.inline_pieces(line, from, Some(of));
        }
        let text = self.item(line, at, from);
        state.list |= text > at;
        let body = line[text..].trim_start_matches(' ');
        if let Some((fence, _)) = opens(body, indent).filter(|_| text > at || quoted) {
            // A fence in a quote, or after a bullet, is drawn.
            state.fence = Some(Fence {
                drawn: true,
                quoted,
                ..fence
            });
            return self.raw(line, from);
        }
        if body.starts_with('|') || html(body) {
            return self.put(&line[text..], Some(from + text), None, None);
        }
        self.inline.read(line, text, None, true);
        self.inline_pieces(line, from, None);
    }

    /// Draws a quote's marks from byte `at` of the line; returns where what it quotes starts.
    fn quote(&mut self, line: &'a str, mut at: usize) -> usize {
        // Where the line's text ends: spaces are looked through once.
        let end = line.trim_end_matches(BLANK).len();
        for _ in 0..MAX_QUOTES {
            let Some(rest) = line[at..].strip_prefix('>') else {
                break;
            };
            let bar = if at + 1 >= end { BAR.trim_end() } else { BAR };
            self.put(bar, None, Some(Style::Mark), None);
            at += 1 + usize::from(rest.starts_with(' '));
        }
        at
    }

    /// Draws a list item's mark at byte `at` of the line, if one is there, and the spaces
    /// around it; returns where its text starts, `at` if none is.
    fn item(&mut self, line: &'a str, at: usize, from: usize) -> usize {
        let body = line[at..].trim_start_matches(' ');
        let len = item(body);
        if len == 0 {
            return at;
        }
        let mark = line.len() - body.len();
        self.put(&line[at..mark], Some(from + at), None, None);
        let text = mark + len;
        if body.starts_with(['-', '*']) {
            // Its spaces past the first are drawn.
            self.put(BULLET, None, Some(Style::Mark), None);
            self.put(&line[mark + 2..text], Some(from + mark + 2), None, None);
        } else {
            self.put(
                &line[mark..text],
                Some(from + mark),
                Some(Style::Mark),
                None,
            );
        }
        text
    }

    /// Draws what the inline marks left of a line, of `heading` if of any; as written, a line that
    /// would start as a row does.
    fn inline_pieces(&mut self, line: &'a str, from: usize, heading: Option<Heading>) {
        for drawn in self.inline.pieces() {
            let start = drawn.range.start;
            let piece = Piece {
                text: drawn.put.unwrap_or(&line[drawn.range]),
                from: drawn.put.is_none().then_some(from + start),
                style: drawn.style,
                code: None,
                name: drawn.name,
                heading,
            };
            if !piece.text.is_empty() {
                self.pieces.push(piece);
            }
        }
        // What oso put there, a bullet or a quote's bar, is no row's mark.
        let start = (self.pieces.iter())
            .find(|piece| piece.from.is_none() || !past_spaces(piece.text).is_empty());
        let passes = start.is_none_or(|piece| piece.from.is_some() && could_be_mark(piece.text));
        // As is one whose hidden marks would join what they were between.
        let joined = (self.pieces.windows(2)).any(|pair| {
            joins(pair[0].text.chars().next_back()) || joins(pair[1].text.chars().next())
        });
        if joined || passes {
            self.raw(line, from);
        }
    }
}

/// Whether `text` has nothing but spaces and tabs.
fn is_blank(text: &str) -> bool {
    text.trim_start_matches(BLANK).is_empty()
}

/// Whether `spaces`, a line's indent, makes it indented code outside a list.
fn deep(spaces: &str) -> bool {
    spaces.contains('\t') || spaces.len() >= 4
}

#[cfg(test)]
mod tests;
