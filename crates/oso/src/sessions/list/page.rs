//! How `*Spaces*` lays out its rows (ADR 0140, "A calm pane, as amended"): a row's mark, its
//! name, what else it says, quiet, and at the right edge its state's word and its age; a blank
//! row between groups; and a second line only under a session that waits for the person, or did
//! not resume.
//!
//! Must not depend on: `app`, `dispatch` or `config`; plain data in, text out, as the list.
//!
//! A native session at work keeps a place of fixed width for what it does (ADR 0306), so that
//! its name and what follows it never move as that changes.
//!
//! A narrow row gives up, in turn, the words at its right edge, what it says after its name,
//! and its age. A warning goes after all of these: the name is shortened for it first.

use std::borrow::Cow;
use std::time::Instant;

use oso_core::syntax::Highlight;

use super::marks::{LIT_CELLS, lit_bytes, lit_cells, loud, rolled};
use super::push::edge_faces;
use super::{
    Entry, Fold, Group, Key, LEAD, Line, List, Rendered, SPINNER, age, cells, cut, cut_middle,
    mark, rank, unmarked,
};
use crate::sessions::native::doing::word as doing;
use crate::sessions::recap::clean;
use crate::sessions::state::{Reason, State};

const QUIET: Highlight = Highlight::SessionQuiet;

/// What comes before the name of a session that may be connected to claude.ai (ADR 0181): never
/// cut. No name, label or reason begins with it.
pub(super) const REMOTE: &str = "⇄ ";

/// The cells of [`REMOTE`].
const REMOTE_CELLS: usize = 2;

/// What begins the row of a worktree that no session marks: it draws as nothing, and the keys
/// read it as a mark, so that they stop there.
pub(super) use crate::commands::agent_sessions::NO_MARK;

/// The fewest cells a longer tag is shown in: with less room it is left out.
const TAG_FROM: usize = 12;

/// The cells of a name that a tag, or the words at the right edge, leave it.
const NAME_KEPT: usize = 12;

/// The cells of a name that a warning leaves it.
const NAME_KEPT_WARNED: usize = 8;

/// The blanks between a session's mark, drawn wider than a cell, and its name.
pub(super) const AFTER_MARK: usize = 2;

/// How far a nested session is in from the one that started it: under its name.
pub(super) const NESTED: usize = 1 + AFTER_MARK;

/// Something a row says after its name, quiet.
pub(super) struct Tag<'a> {
    text: Cow<'a, str>,
    weight: Weight,
}

/// What a narrow row gives up before a tag.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Weight {
    /// Nothing: its state's word stays, and the tag goes.
    Light,
    /// Its state's word, as its mark says the state, and nothing else what the tag says.
    Tells,
    /// The word, and cells of its name.
    Warns,
}

impl<'a> Tag<'a> {
    pub(super) fn new(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            text: text.into(),
            weight: Weight::Light,
        }
    }

    /// One that outlasts the word of the row's state.
    pub(super) fn telling(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            weight: Weight::Tells,
            ..Self::new(text)
        }
    }

    pub(super) fn warning(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            weight: Weight::Warns,
            ..Self::new(text)
        }
    }

    /// The fewest cells it is shown in, with the blanks before it.
    fn least(&self) -> usize {
        2 + cells(&self.text).min(TAG_FROM)
    }
}

/// A heading's right edge.
pub(super) enum Edge {
    Nothing,
    /// How many it hides, faint.
    Says(String),
    /// Each busy state of what it hides, the most urgent first, and the beat the first blinks on,
    /// if it does.
    Rolls(Vec<Rolled>, Option<bool>),
}

/// A state of what a heading hides: its mark, how many are in it, and its face, if it has one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Rolled {
    mark: char,
    count: usize,
    face: Option<Highlight>,
}

/// What parts two states at a heading's right edge.
const APART: &str = "   ";

impl Rolled {
    fn text(self) -> String {
        format!("{}  {}", self.mark, self.count)
    }
}

/// What a right edge of `rolled` may say, the longest first: the least urgent go first.
fn rolls(rolled: &[Rolled]) -> Vec<String> {
    let words: Vec<String> = rolled.iter().map(|state| state.text()).collect();
    (1..=words.len())
        .rev()
        .map(|n| words[..n].join(APART))
        .collect()
}

/// A heading: a space's row, a repository's, a worktree's of several sessions, or a group's.
pub(super) struct Heading<'a> {
    pub(super) line: Line,
    pub(super) depth: usize,
    pub(super) folded: bool,
    pub(super) name: &'a str,
    pub(super) tags: &'a [Tag<'a>],
    pub(super) edge: Edge,
    /// It is quiet: folded with nothing busy, or only a count of what it hides.
    pub(super) quiet: bool,
}

/// A row to lay out.
pub(super) struct Row<'a> {
    pub(super) line: Line,
    /// The column of its mark.
    pub(super) at: usize,
    pub(super) mark: char,
    pub(super) mark_face: Option<Highlight>,
    /// Blanks between its mark and its name.
    pub(super) gap: usize,
    pub(super) remote: bool,
    pub(super) name: &'a str,
    pub(super) name_face: Option<Highlight>,
    pub(super) tags: &'a [Tag<'a>],
    /// What its right edge may say, the longest first.
    pub(super) right: &'a [String],
    /// The cells the first of `right` is given, if it takes fewer: what it says may change, and
    /// moves nothing to its left (ADR 0306).
    pub(super) place: usize,
    /// What its right edge ends with that is only looked up, an age or a count: faint, where the
    /// rest of it is quiet (ADR 0354).
    pub(super) looked_up: &'a str,
    /// The states its right edge says, if it says any, in place of `right`'s faces.
    pub(super) rolled: &'a [Rolled],
    /// The blink's lit beat: the mark of its right edge, if that has one, else its own, is drawn
    /// inverse.
    pub(super) lit: bool,
}

/// The list as it is drawn, row by row.
pub(super) struct Page<'l> {
    pub(super) list: &'l List,
    pub(super) out: Rendered,
    pub(super) now: Instant,
    /// Drawing what a space holds, where a session's row says its state and whether it runs
    /// outside oso: elsewhere its heading says it.
    pub(super) in_space: bool,
    width: usize,
    /// The last group drawn is open, so that a blank row parts the next from it.
    open: bool,
}

/// Where a session runs, for one whose heading does not say: its space, which nothing else on
/// the row tells, its branch where its name does not say it, and whether it is pinned.
pub(super) fn placed(entry: &Entry) -> Vec<Tag<'_>> {
    let mut tags = vec![Tag::telling(entry.space.as_str())];
    let branch = entry.branch.as_deref();
    tags.extend(
        branch
            .and_then(|branch| says_more(branch, &[&entry.name], ""))
            .map(Tag::new),
    );
    tags.extend(entry.pinned.then(|| Tag::new("pinned")));
    tags
}

/// `said`, cleaned, when it says something none of `names` does: not past `slug` and a `/`, nor
/// `worktree-`, before it, nor in how words are parted.
pub(super) fn says_more(said: &str, names: &[&str], slug: &str) -> Option<String> {
    let plain = |text: &str| text.replace(['/', '_', ' '], "-").to_lowercase();
    let said = said.strip_prefix("refs/heads/").unwrap_or(said);
    let own = (said.strip_prefix(slug))
        .filter(|_| !slug.is_empty())
        .and_then(|rest| rest.strip_prefix('/'))
        .unwrap_or(said);
    let own = plain(own.strip_prefix("worktree-").unwrap_or(own));
    let known = own.is_empty() || names.iter().any(|name| plain(name) == own);
    (!known).then(|| clean(said))
}

/// Whether `entry` is busy: one of oso's that is more than idle, which the person may wait for
/// or has not seen the end of.
pub(super) fn busy(entry: &Entry) -> bool {
    matches!(entry.key, Key::Hosted(_)) && !matches!(entry.state, State::Idle | State::Stopped)
}

/// Whether `entry`, busy, asks for the person: it waits for an answer, or failed. Its space opens
/// by itself for it.
pub(super) fn asks(entry: &Entry) -> bool {
    busy(entry) && entry.state.calls()
}

/// The column of the marks of what is under a heading at `depth`.
pub(super) const fn under(depth: usize) -> usize {
    LEAD.len() + 2 * (depth + 1)
}

/// What a session that needs the person needs, in oso's own word.
fn need(reason: Reason) -> &'static str {
    match reason {
        Reason::Permission => "approval",
        Reason::Question => "question",
        Reason::Plan => "plan",
        Reason::Elicitation => "input",
        Reason::Dialog => "dialog",
        Reason::Startup => "start",
    }
}

impl<'l> Page<'l> {
    /// An empty page `width` cells wide, ages as of `now`.
    pub(super) fn new(list: &'l List, width: usize, now: Instant) -> Self {
        Self {
            list,
            out: Rendered::default(),
            now,
            in_space: false,
            width,
            open: true,
        }
    }

    /// Parts what comes from what is above it, as after an open group.
    pub(super) fn part(&mut self) {
        self.open = true;
    }

    pub(super) fn heading(&mut self, heading: Heading<'_>) {
        let Heading { depth, folded, .. } = heading;
        if depth == 0 {
            if self.open || !folded {
                self.out.push_drawn("", Line::Blank, &[]);
            }
            self.open = !folded;
        }
        let counts = matches!(heading.line, Line::Header(_)) && depth > 0;
        let name_face = match &heading.line {
            // The space in front, open or folded; and no other is bold.
            Line::Space(id) if self.list.tree.front_space.as_ref() == Some(id) => {
                Some(Highlight::SessionFront)
            }
            _ if heading.quiet => Some(QUIET),
            Line::Header(Group::State(_)) => Some(Highlight::SessionHeading),
            _ => None,
        };
        let (right, rolled, blink) = match heading.edge {
            Edge::Nothing => (Vec::new(), Vec::new(), None),
            Edge::Says(count) => (vec![count], Vec::new(), None),
            Edge::Rolls(rolled, blink) => (rolls(&rolled), rolled, blink),
        };
        if blink.is_some() {
            self.out.blinking.push(self.out.lines.len());
        }
        self.row(&Row {
            line: heading.line,
            at: LEAD.len() + 2 * depth,
            mark: if folded { '▸' } else { '▾' },
            mark_face: Some(QUIET),
            // A count among sessions has its words under their names.
            gap: if counts { AFTER_MARK } else { 1 },
            remote: false,
            name: heading.name,
            name_face,
            tags: heading.tags,
            right: &right,
            place: 0,
            looked_up: right.first().map_or("", String::as_str),
            rolled: &rolled,
            lit: blink == Some(true),
        });
    }

    /// The right edge of a heading that hides `sessions`: each state of those that are busy, the
    /// most urgent first, in its colour with how many are in it; else how many there are.
    pub(super) fn roll(&self, sessions: &[&Entry]) -> Edge {
        let mut states: Vec<State> = (sessions.iter().filter(|e| busy(e)))
            .map(|e| e.state)
            .collect();
        states.sort_by_key(|state| rank(*state));
        let rolled: Vec<Rolled> = (states.chunk_by(|a, b| rank(*a) == rank(*b)))
            .map(|alike| Rolled {
                mark: mark(alike[0]),
                count: alike.len(),
                face: rolled(alike[0]),
            })
            .collect();
        match (rolled.is_empty(), sessions.len()) {
            (true, 0) => Edge::Nothing,
            (true, n) => Edge::Says(n.to_string()),
            (false, _) => {
                let blink = sessions.iter().find_map(|e| self.list.beat.blinks(e));
                Edge::Rolls(rolled, blink)
            }
        }
    }

    /// The row of session `top` with its mark at column `at`, then those of the sessions
    /// `nested` under it, unless it is folded; `called` says what each is called, if not its
    /// name, and what it says after that.
    pub(super) fn family<'e>(
        &mut self,
        top: &'e Entry,
        nested: &[&'e Entry],
        at: usize,
        mut called: impl FnMut(&'e Entry) -> (Option<String>, Vec<Tag<'e>>),
    ) {
        let folded = !nested.is_empty() && self.list.folds.folded(&Fold::Nested(top.key));
        let (label, mut tags) = called(top);
        if folded {
            let waits = |e: &&&Entry| matches!(e.state, State::NeedsInput(_));
            let first = match nested.iter().filter(waits).count() {
                0 => Tag::telling(format!("{} nested", nested.len())),
                1 => Tag::warning("1 nested waits"),
                n => Tag::warning(format!("{n} nested wait")),
            };
            tags.insert(0, first);
        }
        self.session(top, at, label.as_deref(), tags);
        if !folded {
            for entry in nested {
                let (label, tags) = called(entry);
                self.session(entry, at + NESTED, label.as_deref(), tags);
            }
        }
    }

    /// The row of `entry` with its mark at column `at`, called `label`, or else its name, and
    /// the second line of one that waits for the person or did not resume.
    pub(super) fn session(
        &mut self,
        entry: &Entry,
        at: usize,
        label: Option<&str>,
        mut tags: Vec<Tag<'_>>,
    ) {
        let beat = self.list.beat;
        let ours = matches!(entry.key, Key::Hosted(_));
        let spin = (beat.spin).filter(|_| ours && !entry.archived && entry.state == State::Working);
        let blink = beat.blinks(entry);
        // What oso can list but not show.
        if !ours && self.in_space {
            tags.insert(0, Tag::warning("outside"));
        }
        let (right, place) = self.says(entry);
        let first = self.out.lines.len();
        if spin.is_some() {
            self.out.spinning.push(first);
        }
        if blink.is_some() {
            self.out.blinking.push(first);
        }
        self.row(&Row {
            line: Line::Session(entry.key),
            at,
            mark: spin.map_or_else(|| mark(entry.state), |frame| SPINNER[frame]),
            mark_face: if ours { loud(entry.state) } else { Some(QUIET) },
            gap: AFTER_MARK,
            remote: entry.remote,
            name: label.unwrap_or(&entry.name),
            name_face: (!busy(entry)).then_some(QUIET),
            tags: &tags,
            right: &right,
            place,
            looked_up: right.last().map_or("", String::as_str),
            rolled: &[],
            lit: blink == Some(true),
        });
        self.second(entry, at + NESTED);
        if beat.shown == Some(entry.key) {
            self.out.bands.shown.extend(first..self.out.lines.len());
        }
    }

    /// What the right edge of `entry`'s row may say, the longest first: its age, after a word
    /// for a state that its mark alone may not tell, or for what it does; and the cells the first
    /// of them keeps, whatever it says.
    fn says(&self, entry: &Entry) -> (Vec<String>, usize) {
        let ago = age(entry.since, self.now);
        let word = match (entry.state, &entry.doing) {
            _ if entry.stale_screen => "may be old",
            (State::Working, Some(doing)) => return at_work(doing, ago),
            (State::Failed | State::TurnFailed, _) if self.in_space => "failed",
            (State::Done, _) if self.in_space => "done",
            (State::ReadyForReview, _) if self.in_space => "to review",
            (State::Stopped, _) if self.in_space => "stopped",
            _ => return (vec![ago], 0),
        };
        let mut says = vec![format!("{word} · {ago}")];
        if entry.stale_screen {
            says.extend([format!("old? · {ago}"), "old?".to_owned()]);
        }
        says.push(ago);
        (says, 0)
    }

    /// What a session that waits for the person waits for, under its name; or why a stopped one
    /// did not resume.
    fn second(&mut self, entry: &Entry, at: usize) {
        let (need, then) = match (entry.state, &entry.not_resumed) {
            (State::NeedsInput(reason), _) => (need(reason), entry.recap.as_str()),
            (State::Stopped, Some(why)) => ("", why.as_str()),
            _ => return,
        };
        let then = unmarked(then);
        let part = if need.is_empty() || then.is_empty() {
            ""
        } else {
            " · "
        };
        let text = format!("{}{need}{part}{then}", " ".repeat(at));
        let spans = [
            (at..at + need.len(), Highlight::SessionAlert),
            (at + need.len()..text.len(), QUIET),
        ];
        let text = cut(&text, self.width.saturating_sub(1));
        self.out.push_drawn(&text, Line::Session(entry.key), &spans);
    }

    /// Puts `row` on the page: its name cut in the middle, then as many of its tags as fit, and
    /// its right edge, with one blank cell after it.
    pub(super) fn row(&mut self, row: &Row<'_>) {
        let width = self.width.saturating_sub(1);
        let head = row.at + 1 + row.gap + if row.remote { REMOTE_CELLS } else { 0 };
        let room = width.saturating_sub(head);
        let name = first_line(unmarked(row.name));
        let named = cells(name);
        let (right, edge, name_room) = fit(row, named, room, width);
        let (name, mut used) = cut_to(name, named, name_room);
        let mut left = room.saturating_sub(edge + used + 2);

        let mut text = String::with_capacity(self.width + 16);
        let mut spans = Vec::with_capacity(4 + row.tags.len());
        text.extend(std::iter::repeat_n(' ', row.at));
        text.push(row.mark);
        let marked = row.at..text.len();
        text.extend(std::iter::repeat_n(' ', row.gap));
        let own = 0..text.len();
        let start = text.len();
        if row.remote {
            text.push_str(REMOTE);
        }
        text.push_str(&name);
        let lit_own = row.lit && row.rolled.is_empty() && row.at + LIT_CELLS <= self.width;
        if lit_own {
            spans.push((lit_bytes(marked), Highlight::SessionAlertLit));
        } else {
            spans.extend(row.mark_face.map(|face| (marked, face)));
        }
        spans.extend(row.name_face.map(|face| (start..text.len(), face)));
        for tag in row.tags {
            let tag = first_line(unmarked(&tag.text));
            let wants = cells(tag);
            if tag.is_empty() || left < TAG_FROM.min(wants) {
                continue;
            }
            let (tag, takes) = cut_to(tag, wants, left);
            text.push_str("  ");
            let start = text.len();
            text.push_str(&tag);
            spans.push((start..text.len(), QUIET));
            used += takes + 2;
            left = left.saturating_sub(takes + 2);
        }
        let line = self.out.lines.len();
        if right.is_empty() && head + used > self.width {
            text = cut(&text, self.width);
        }
        if lit_own {
            let lit = lit_cells(&text, row.at + row.mark.len_utf8(), right.is_empty());
            (self.out.bands.lit).push((line, row.at..row.at + lit));
        }
        if right.is_empty() {
            return (self.out).push_marked(&text, row.line.clone(), &spans, &[own]);
        }
        let from = width - cells(right);
        text.extend(std::iter::repeat_n(' ', from.saturating_sub(head + used)));
        let start = text.len();
        text.push_str(right);
        if row.rolled.is_empty() {
            spans.extend(edge_faces(start..text.len(), right, row.looked_up));
            let none = own.end..own.end;
            return (self.out).push_marked(&text, row.line.clone(), &spans, &[own, none]);
        }
        let ours = start..text.len();
        let mut at = start;
        for (n, state) in row.rolled.iter().enumerate() {
            // Those it has no room for come last.
            let end = at + state.text().len();
            if end > text.len() {
                break;
            }
            // The first one's mark and the space after it, on the fill they are drawn over.
            if row.lit && n == 0 {
                let lit = lit_bytes(at..at + state.mark.len_utf8());
                at = lit.end;
                spans.push((lit, Highlight::SessionAlertLit));
                (self.out.bands.lit).push((line, from..from + LIT_CELLS));
            }
            spans.extend(state.face.map(|face| (at..end, face)));
            at = end + APART.len();
        }
        self.out
            .push_marked(&text, row.line.clone(), &spans, &[own, ours]);
    }
}

/// A row is one line, whatever a name read from elsewhere holds.
fn first_line(text: &str) -> &str {
    text.lines().next().unwrap_or_default()
}

/// `text`, one line of `takes` cells, cut in the middle to `room` of them, and the cells it then
/// takes.
fn cut_to(text: &str, takes: usize, room: usize) -> (Cow<'_, str>, usize) {
    if takes <= room {
        return (Cow::Borrowed(text), takes);
    }
    let cut = cut_middle(text, room);
    let takes = cells(&cut);
    (Cow::Owned(cut), takes)
}

/// What the right edge of a native session at work may say, `does` in oso's words, and the cells
/// the first of it keeps: a place for the longest word, full or empty.
fn at_work(does: &str, ago: String) -> (Vec<String>, usize) {
    const DOT: &str = " · ";
    let place = doing::CELLS + cells(DOT) + cells(&ago);
    let says = if does.is_empty() {
        ago.clone()
    } else {
        format!("{does}{DOT}{ago}")
    };
    (vec![says, ago], place)
}

/// What `row`'s right edge says, the cells it is given with the blanks before it, and the cells
/// its name gets, in the `room` past its head in a page of `width`: `named` is what the name
/// would take.
fn fit<'r>(row: &'r Row<'_>, named: usize, room: usize, width: usize) -> (&'r str, usize, usize) {
    let least = |weight: Weight| -> usize {
        let tags = row.tags.iter().filter(|tag| tag.weight == weight);
        tags.map(Tag::least).sum()
    };
    let (warned, told) = (least(Weight::Warns), least(Weight::Tells));
    let find = |wanted: usize| {
        (row.right.iter().enumerate())
            .map(|(at, right)| (right, cells(right).max(if at == 0 { row.place } else { 0 })))
            .map(|(right, takes)| (right.as_str(), takes))
            .find(|(_, takes)| takes + 2 + wanted <= room)
    };
    let wanted = named.min(NAME_KEPT.max(width * 2 / 5));
    let floor = named.min(NAME_KEPT_WARNED) + warned;
    // A warning with no room even beside a short name leaves the row its age.
    let kept = if room >= floor { warned } else { 0 };
    let right = (find(wanted + kept + told))
        .or_else(|| find(wanted + kept))
        .or_else(|| find(floor).filter(|_| kept > 0));
    let (right, takes) = right.unwrap_or_default();
    let edge = if right.is_empty() { 0 } else { takes + 2 };
    (right, edge, room.saturating_sub(edge + kept))
}
