//! A native session's finished turns, each folded to one line (ADR 0200): once a turn ends,
//! what it did after the person's message, its tool calls and thinking, shows as
//! `▸ Worked 2 min 14 s · 7 tools (Bash 3, …)`, which `TAB` opens, and its replies under it.
//!
//! Must not depend on: threads, files or the UI; methods of [`Rows`] over its own state.
//!
//! - A turn folds when it ends: with its result, an interrupted or failed one too, and an
//!   earlier one read from its transcript once the next starts, or the last once all are read.
//!   One whose process ended before its result stays open, so what happened shows.
//! - No row is added or moved: the rows folded show nothing, and the line is drawn at the end
//!   of the row before them, the turn's message or what started it, or the last turn's result.
//!   A reply is never that row, so a reply's lines are where its Markdown's runs say.
//! - The person's messages and the turn's replies of its own never fold, each where it came
//!   (ADR 0200, "Every reply stays"); what came after the last does, as calls an interrupt left
//!   unfinished. A turn with nothing else does not fold, nor one where a call waits for the
//!   person.
//! - A message from another session starts a turn as the person's does, also one that came
//!   while a turn ran: the turn is split there, each part folding to its own line with the
//!   turn's result. The result says how long the whole took, so a line says it only where one
//!   part alone folds.
//! - What the line counts is the turn's own calls, a subagent's being in its call's, by their
//!   tool, at most [`MAX_NAMES`] of them named.
//! - The pictures its own calls brought show under its line while it is folded, at most
//!   [`TURN_SHOWN`], as the person would see what the agent showed them (ADR 0200, as amended);
//!   a subagent's stay in its call's. They are labels, never bytes, and kept again when a late
//!   result brings more. The files its `SendUserFile` calls sent come first (ADR 0318).

use std::ops::Range;

use super::{Kind, Row, RowChange, Rows, Tool, ToolState, close, ends};
use crate::sessions::driver::claude::wire::peer::Peer;
use crate::sessions::driver::event::call::{self, Server};
use crate::sessions::driver::event::images::{AtPoint, Image};
use crate::sessions::native::when::When;

/// The most tools a turn's line names; the calls of others are counted in all only.
pub const MAX_NAMES: usize = 32;

/// The most pictures a folded turn shows under its line, then `… N more images`.
pub const TURN_SHOWN: usize = 12;

/// A finished turn folded to one line, or opened again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Worked {
    /// Its rows after the row it ends, which it folds but `replies`.
    pub rows: Range<usize>,
    /// Its replies of the session's own, in their order, which always show.
    pub replies: Vec<usize>,
    /// The person opened it: its rows show as they are.
    pub open: bool,
    /// How long the turn took, and when it ended.
    pub millis: Option<u64>,
    pub when: Option<When>,
    /// Its own calls, in all.
    pub calls: usize,
    /// Its own calls by their tool's name, the most first, of as many the first called first.
    pub tools: Vec<(String, usize)>,
    /// The pictures its own calls brought, which show under its line while it is folded.
    pub pictures: TurnPictures,
}

/// The pictures a folded turn's own calls brought, in the order they came (ADR 0200, as
/// amended), the files its `SendUserFile` calls sent first (ADR 0318).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnPictures {
    /// The first [`TURN_SHOWN`], without their bytes, each with the path a `Read` named when
    /// its call brought it alone.
    pub shown: Vec<(Image, Option<String>)>,
    /// How many more came, read or not.
    pub more: usize,
    /// Which of those shown are at point, each in its grid (ADR 0325).
    pub at_point: AtPoint,
}

impl TurnPictures {
    /// The pictures of the calls of `rows` of the session's own: the files its `SendUserFile`
    /// calls sent first, then the others' (ADR 0318).
    fn of(rows: &[Row]) -> Self {
        let mut pictures = Self::default();
        let calls = || {
            (rows.iter().filter(|row| row.depth == 0)).flat_map(|row| match &row.kind {
                Kind::Tools(tools) => tools.as_slice(),
                _ => &[],
            })
        };
        let sent = |tool: &&Tool| tool.input.sent.is_some();
        calls().filter(sent).for_each(|tool| pictures.add(tool));
        calls()
            .filter(|tool| !sent(tool))
            .for_each(|tool| pictures.add(tool));
        pictures
    }

    /// Adds the pictures `tool`'s result brought.
    fn add(&mut self, tool: &Tool) {
        let Some(images) = tool.result.as_ref().map(|result| &result.images) else {
            return;
        };
        let read = (tool.kind == call::Kind::Read && images.read.len() == 1)
            .then(|| tool.input.path.clone())
            .flatten();
        for image in &images.read {
            if self.shown.len() < TURN_SHOWN {
                let label = Image {
                    source: image.source.clone(),
                    name: image.name.clone(),
                    bytes: None,
                    sent: image.sent.clone(),
                };
                self.shown.push((label, read.clone()));
            } else {
                self.more += 1;
            }
        }
        self.more += images.unread;
    }
}

impl Worked {
    /// Whether its rows show nothing.
    pub fn folded(&self) -> bool {
        !self.open
    }

    /// Whether row `row` is one of its replies, which show folded or not. O(log its replies).
    pub fn keeps(&self, row: usize) -> bool {
        self.replies.binary_search(&row).is_ok()
    }
}

impl Rows {
    /// The rows of the turn under way.
    pub fn under_way(&self) -> &[Row] {
        self.rows.get(self.turn_from..).unwrap_or_default()
    }

    /// Adds the row of `peer`, a message from another session, which starts a turn: if one runs,
    /// a part of it of its own (ADR 0200).
    pub(super) fn peer(&mut self, peer: Peer) -> RowChange {
        let at = self.rows.len();
        if at > self.turn_from {
            self.splits.push(at);
        }
        let kind = Kind::Peer {
            from: peer.from,
            body: peer.body,
        };
        self.push(kind, 0, true)
    }

    /// Folds the turn whose rows are `from..to`, which took `millis` and ended at `at`, each part
    /// that a message from another session started on its own, and says which rows changed, and
    /// whether a line says when it ended: that of a part does only when no other part folds.
    pub(super) fn fold_split_turn(
        &mut self,
        from: usize,
        to: usize,
        (millis, at): (Option<u64>, Option<i64>),
    ) -> (Vec<RowChange>, bool) {
        let splits = std::mem::take(&mut self.splits);
        let mut starts = std::iter::once(from)
            .chain(splits.into_iter().filter(|at| (from + 1..to).contains(at)))
            .peekable();
        let (mut changes, folded) = (Vec::new(), self.anchors.len());
        while let Some(start) = starts.next() {
            let end = starts.peek().copied().unwrap_or(to);
            changes.extend(self.fold_turn(start, end, (None, None)));
        }
        let [anchor] = self.anchors[folded..] else {
            return (changes, false);
        };
        if let Some(worked) = self.rows[anchor].worked.as_mut() {
            (worked.millis, worked.when) = (millis, self.ends.days.show(at));
        }
        (changes, true)
    }

    /// Folds the turn whose rows are `from..to`, which took `millis` and ended at `at`, in seconds
    /// since the epoch, and says which rows changed: none if it does not fold.
    pub(super) fn fold_turn(
        &mut self,
        from: usize,
        to: usize,
        (millis, at): (Option<u64>, Option<i64>),
    ) -> Vec<RowChange> {
        let to = to.min(self.rows.len());
        if from >= to {
            return Vec::new();
        }
        // What starts the turn: the person's message or another session's, then what the CLI
        // said of it, or with none, what came from elsewhere, and a compaction, which `/compact`
        // is.
        let said = (self.rows[from..to].iter()).rposition(|row| {
            matches!(
                row.kind,
                Kind::Prompt(_) | Kind::Brief { .. } | Kind::Peer { .. } | Kind::Wake { .. }
            )
        });
        let mut start = from + said.map_or(0, |at| at + 1);
        while start < to
            && matches!(
                self.rows[start].kind,
                Kind::Note(_) | Kind::Compacted { .. } | Kind::Pictures(_)
            )
        {
            start += 1;
        }
        let replies: Vec<usize> = (start..to)
            .filter(|at| is_kept_reply(&self.rows[*at]))
            .collect();
        let folds = to - start - replies.len();
        let Some(anchor) = start.checked_sub(1).filter(|_| folds > 0) else {
            return Vec::new();
        };
        if !may_end(&self.rows[anchor]) || self.rows[start..to].iter().any(waits) {
            return Vec::new();
        }
        let (calls, tools) = count(&self.rows[start..to]);
        let worked = Worked {
            rows: start..to,
            replies,
            open: true,
            millis,
            when: at.and_then(|at| self.ends.days.show(Some(at))),
            calls,
            tools,
            pictures: TurnPictures::of(&self.rows[start..to]),
        };
        self.rows[anchor].worked = Some(Box::new(worked));
        self.anchors.push(anchor);
        self.set_open(anchor, false)
    }

    /// The session's process ended. What it still streamed or ran is closed, as no result says so,
    /// and is not the next turn's: the rows that changed, once each, in their order. Its turn stays
    /// open, and a stream taken over that says a call again runs it again ([`Rows::run_again`]).
    pub fn process_ended(&mut self) -> Vec<RowChange> {
        let mut changes = self.close_turn();
        changes.sort_by_key(|change| (change.row(), change.rank()));
        changes.dedup_by_key(|change| change.row());
        changes
    }

    /// Closes what still streams or runs, as its turn or its process ended: the rows that changed.
    pub(super) fn close_turn(&mut self) -> Vec<RowChange> {
        let mut changes = Vec::new();
        for open in std::mem::take(&mut self.open) {
            let kind = &mut self.rows[open.row].kind;
            if let Kind::Reply {
                text, streaming, ..
            } = kind
            {
                *streaming = false;
                changes.extend(ends(&open, text));
            } else if close(kind) {
                changes.push(RowChange::Changed(open.row));
            }
        }
        changes.extend(self.unfinish_turn());
        changes
    }

    /// The calls of the turn that still stream or run are unfinished now: their rows changed.
    pub(super) fn unfinish_turn(&mut self) -> Vec<RowChange> {
        let mut changes = Vec::new();
        for id in std::mem::take(&mut self.turn) {
            let Some(&(row, slot)) = self.calls.get(&id) else {
                continue;
            };
            if let Kind::Tools(tools) = &mut self.rows[row].kind
                && let Some(tool) = tools.get_mut(slot)
                && matches!(tool.state, ToolState::Streaming | ToolState::Running)
            {
                tool.state = ToolState::Unfinished;
                changes.push(RowChange::Changed(row));
            }
        }
        changes
    }

    /// Row `row`'s call brought pictures after its turn folded: the turn keeps them too, and its
    /// line's row changed while it is folded. O(the turn's rows).
    pub(super) fn turn_pictures_of(&mut self, row: usize) -> Option<RowChange> {
        let anchor = self.turn_of(row)?;
        let rows = self.rows[anchor].worked.as_ref()?.rows.clone();
        let mut pictures = TurnPictures::of(&self.rows[rows]);
        let worked = self.rows[anchor].worked.as_mut()?;
        if worked.pictures.shown == pictures.shown {
            pictures.at_point = worked.pictures.at_point.clone();
        }
        let changed = worked.pictures != pictures;
        worked.pictures = pictures;
        (changed && worked.folded()).then_some(RowChange::Changed(anchor))
    }

    /// The row whose folded turn row `row` is in, if any.
    pub fn turn_of(&self, row: usize) -> Option<usize> {
        let before = self.anchors.partition_point(|anchor| *anchor < row);
        let anchor = *self.anchors.get(before.checked_sub(1)?)?;
        let worked = self.rows.get(anchor)?.worked.as_ref()?;
        (worked.rows.contains(&row) && !worked.keeps(row)).then_some(anchor)
    }

    /// Opens the turn that row `anchor` ends, or folds it again; none if it ends none.
    pub fn toggle_turn(&mut self, anchor: usize) -> Vec<RowChange> {
        let Some(open) = self.rows.get(anchor).and_then(|row| row.worked.as_ref()) else {
            return Vec::new();
        };
        let open = !open.open;
        self.set_open(anchor, open)
    }

    /// Opens every folded turn, or with none folded folds them all again, and says which rows
    /// changed, in their order. O(the rows).
    pub fn toggle_turns(&mut self) -> Vec<RowChange> {
        let folded = |anchor: &usize| {
            (self.rows.get(*anchor))
                .and_then(|row| row.worked.as_ref())
                .is_some_and(|worked| worked.folded())
        };
        let open = self.anchors.iter().any(folded);
        let mut changes = Vec::new();
        for at in 0..self.anchors.len() {
            let anchor = self.anchors[at];
            let shown = (self.rows[anchor].worked.as_ref()).is_some_and(|worked| worked.open);
            if shown != open {
                changes.extend(self.set_open(anchor, open));
            }
        }
        changes
    }

    /// Opens the folded turn row `row` is in, as the person is asked about a call of it.
    pub(super) fn open_turn_of(&mut self, row: usize) -> Vec<RowChange> {
        match self.turn_of(row) {
            Some(anchor) => self.set_open(anchor, true),
            None => Vec::new(),
        }
    }

    /// Opens the turn row `anchor` ends, or folds it, and says which rows changed, in their order.
    fn set_open(&mut self, anchor: usize, open: bool) -> Vec<RowChange> {
        let Some(worked) = self
            .rows
            .get_mut(anchor)
            .and_then(|row| row.worked.as_mut())
        else {
            return Vec::new();
        };
        worked.open = open;
        let folded: Vec<usize> = (worked.rows.clone())
            .filter(|row| !worked.keeps(*row))
            .collect();
        for &row in &folded {
            self.rows[row].hidden = !open;
        }
        std::iter::once(anchor)
            .chain(folded)
            .map(RowChange::Changed)
            .collect()
    }
}

/// Whether `row` is a reply a folded turn keeps in sight: the session's own, with something said.
fn is_kept_reply(row: &Row) -> bool {
    row.depth == 0
        && !row.hidden
        && matches!(&row.kind, Kind::Reply { text, .. } if !text.trim().is_empty())
}

/// Whether a turn's line may end `row`: a row of one line or of the person's, never a reply,
/// thinking or calls, whose lines have places of their own.
fn may_end(row: &Row) -> bool {
    !row.hidden
        && row.worked.is_none()
        && matches!(
            row.kind,
            Kind::Prompt(_)
                | Kind::Brief { .. }
                | Kind::Peer { .. }
                | Kind::Wake { .. }
                | Kind::Note(_)
                | Kind::Pictures(_)
                | Kind::Result(_)
                | Kind::Compacted { .. }
                | Kind::Unreadable(_)
        )
}

/// Whether a call of `row` waits for the person.
fn waits(row: &Row) -> bool {
    matches!(&row.kind, Kind::Tools(tools) if tools.iter().any(|tool| tool.waiting))
}

/// The calls of `rows` of the session's own, in all and by their tool's short name, the most
/// first, at most [`MAX_NAMES`] names.
fn count(rows: &[Row]) -> (usize, Vec<(String, usize)>) {
    let mut calls = 0;
    let mut tools: Vec<(String, usize)> = Vec::new();
    for row in rows.iter().filter(|row| row.depth == 0) {
        let Kind::Tools(called) = &row.kind else {
            continue;
        };
        for tool in called {
            calls += 1;
            let name = short_name(&tool.name, tool.server.as_ref());
            if let Some((_, count)) = tools.iter_mut().find(|(known, _)| known == name) {
                *count += 1;
            } else if tools.len() < MAX_NAMES {
                tools.push((name.to_owned(), 1));
            }
        }
    }
    // Stable: of as many, the first called stays first.
    tools.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    (calls, tools)
}

/// A tool's `name` without its MCP `server`'s before it.
fn short_name<'a>(name: &'a str, server: Option<&'a Server>) -> &'a str {
    server
        .map(|server| server.tool.as_str())
        .filter(|tool| !tool.is_empty())
        .unwrap_or(name)
}

#[cfg(test)]
pub(super) mod tests;
