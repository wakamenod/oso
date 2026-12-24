//! A plan's card, as tall as its text needs (ADR 0180): every row of it, and the page of them that
//! fits the room there is. Questions are asked in the conversation (ADR 0182).
//!
//! Must not depend on: the app or the UI; the caller gives the width and the rows there are.

use std::ops::Range;

use oso_core::minibuffer::cells_of;

use super::MAX_WHOLE;
use super::frame::{ACROSS, BOTTOM, FENCE, Key, Pieces, Shown, TOP, cells_in, chips, room_in};
use super::rows::{Row, rows_of};
use crate::sessions::native::render::Face;
use crate::sessions::native::request::reading::Reading;

/// The fewest of Claude's rows a page shows. A window that gives fewer cuts the card, which then
/// takes no answer.
const LEAST: usize = 3;
/// The keys of a page with more below, and above.
const NEXT: Key = ("SPC", "next", "next");
const BACK: Key = ("DEL", "back", "back");

/// The rows a card says, for a width, each in its face.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct Body {
    width: usize,
    title: String,
    rows: Vec<(Row, Face)>,
}

impl Body {
    /// `plan`'s, cut by its request if `cut`, and under it its `others`, the fields its request gives
    /// beside it, whose bytes follow the plan's and a line break.
    pub(super) fn plan(plan: &str, cut: bool, others: Option<&str>, width: usize) -> Self {
        let mut body = Self::new("Claude's plan, as its request gives it", width);
        body.text(plan, Face::Target, &[]);
        if cut {
            body.say("(the request cut it)");
        }
        if let Some(others) = others {
            body.others(others, plan.len() + 1);
        }
        body
    }

    fn new(title: &str, width: usize) -> Self {
        Self {
            width,
            title: title.to_owned(),
            rows: Vec::new(),
        }
    }

    /// Claude's `text` in `face`, after `lead` on its first row and its cells blank on the rest.
    fn text(&mut self, text: &str, face: Face, lead: &[(String, Face)]) {
        let indent = super::frame::cells_in(lead);
        let room = room_in(self.width).saturating_sub(indent);
        let left = MAX_WHOLE.saturating_sub(self.rows.len()).max(1);
        let (rows, more) = rows_of(text, room, left);
        for (at, mut row) in rows.into_iter().enumerate() {
            if at == 0 {
                row.lead = lead.to_vec();
            } else if indent > 0 {
                row.lead = vec![(" ".repeat(indent), Face::Dim)];
            }
            self.rows.push((row, face));
        }
        if more {
            self.say("(the rest is cut)");
        }
    }

    /// The `others` of a plan's request, under a row of oso's in the title's face, which no text of
    /// Claude's takes: at most [`MAX_WHOLE`] rows whatever the plan has, and the one that says how many
    /// lines are not shown. Their bytes start at `from`.
    fn others(&mut self, others: &str, from: usize) {
        let room = room_in(self.width);
        let heading = Row::said("Its request also gives, beside the plan:", room);
        self.rows.push((heading, Face::CardTitle));
        let (rows, more) = rows_of(others, room, MAX_WHOLE + 1);
        self.rows.extend(rows.into_iter().map(|mut row| {
            row.bytes = from + row.bytes.start..from + row.bytes.end;
            (row, Face::Target)
        }));
        if more {
            self.say("(the rest is cut)");
        }
    }

    /// A row of oso's among Claude's.
    fn say(&mut self, text: &str) {
        let row = Row::said(text, room_in(self.width));
        self.rows.push((row, Face::Dim));
    }
}

/// Where a card's page is, and which of its lines hold which rows.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Page {
    body: Option<Body>,
    /// The first row shown, and the rows shown last, from the card's line `first` on.
    top: usize,
    on: Range<usize>,
    first: usize,
}

/// A card's keys once all that its page does not show was read, and before: as many rows of both.
pub(super) struct Keys {
    pub(super) read: Vec<Pieces>,
    pub(super) unread: Vec<Pieces>,
}

impl Page {
    /// The rows there are, from `body`, made once for a width.
    fn body(&mut self, width: usize, body: impl FnOnce() -> Body) -> Body {
        let kept = self.body.take().filter(|body| body.width == width);
        kept.unwrap_or_else(body)
    }

    /// The bytes of Claude's text that the rows shown last hold.
    fn bytes(&self, body: &Body) -> Range<usize> {
        let mut rows = (body.rows[self.on.clone()].iter()).map(|(row, _)| &row.bytes);
        let start = rows.clone().next().map_or(0, |bytes| bytes.start);
        start
            ..rows
                .rfind(|bytes| !bytes.is_empty())
                .map_or(start, |bytes| bytes.end)
    }

    /// The card's line `line`, as drawn last: the bytes of Claude's text it holds, and the cells up to
    /// where that ends, the frame's side among them.
    pub(super) fn line(&self, line: usize) -> Option<(Range<usize>, usize)> {
        let at = self.on.start + line.checked_sub(self.first)?;
        let (row, _) = self
            .body
            .as_ref()?
            .rows
            .get(at)
            .filter(|_| at < self.on.end)?;
        let cells = cells_of(FENCE) + cells_in(&row.lead) + row.cells;
        (!row.bytes.is_empty()).then(|| (row.bytes.clone(), cells))
    }

    /// The next page drawn holds the row with byte `at` of Claude's text, first if enough follow it.
    /// Whether there is such a row.
    pub(super) fn go(&mut self, at: usize) -> bool {
        let rows = self.body.as_ref().map(|body| &body.rows);
        let row = rows.and_then(|rows| rows.iter().position(|(row, _)| row.bytes.contains(&at)));
        self.top = row.unwrap_or(self.top);
        row.is_some()
    }

    /// The next page drawn is the last one.
    pub(super) fn go_to_end(&mut self) -> bool {
        self.top = self.body.as_ref().map_or(0, |body| body.rows.len());
        true
    }

    /// The card shown whole, as `RET` asks, `keys` its keys on the title's rows, as those below may be
    /// many, then each row of `body`, scrolled as any buffer is, and the frame's bottom.
    pub(super) fn whole(
        &mut self,
        width: usize,
        keys: &[Pieces],
        body: impl FnOnce() -> Body,
    ) -> Shown {
        let body = self.body(width, body);
        let mut shown = Shown::default();
        shown.top(keys, width);
        (self.first, self.on) = (shown.rows, 0..body.rows.len());
        for (row, face) in &body.rows {
            shown.fenced_row(row, *face, width);
        }
        shown.edge(BOTTOM, &[], width);
        self.body = Some(body);
        shown
    }

    /// The card, with one of `keys`, as `reading` says of what it does not show, as text `width`
    /// cells wide and at most `room` rows tall, from `body`, made once for a width: all of it, or the
    /// page there is, which says so on a row of oso's own above the keys.
    pub(super) fn shown(
        &mut self,
        (width, room): (usize, usize),
        (keys, reading): (&Keys, &Reading),
        body: impl FnOnce() -> Body,
    ) -> Shown {
        let body = self.body(width, body);
        let count = body.rows.len();
        let mut shown = Shown::default();
        let title = [(body.title.clone(), Face::CardTitle)];
        shown.edge(TOP, &title, width);
        let fits = room.saturating_sub(1 + keys.read.len());
        let page = if count <= fits {
            count
        } else {
            fits.saturating_sub(1).max(LEAST.min(count))
        };
        self.top = self.top.min(count - page);
        (self.first, self.on) = (1, self.top..self.top + page);
        let keys = match reading.read_but(self.bytes(&body)) {
            true => &keys.read,
            false => &keys.unread,
        };
        for (row, face) in &body.rows[self.on.clone()] {
            shown.fenced_row(row, *face, width);
        }
        if page < count {
            let mark = if self.on.end < count { "▼" } else { "▲" };
            let said = format!(
                "{mark} rows {}-{} of {count}",
                self.on.start + 1,
                self.on.end
            );
            let turns: Vec<Key> = [(self.on.end < count, NEXT), (self.on.start > 0, BACK)]
                .into_iter()
                .filter_map(|(there, key)| there.then_some(key))
                .collect();
            // One row, whatever it must leave out: the keys before where the page is.
            let said = chips(&said, &turns, width);
            let row = match said.len() {
                1 => said,
                _ => chips("", &turns, width),
            };
            shown.edge(ACROSS, row.first().map_or(&[], Vec::as_slice), width);
        }
        shown.bottom(keys, width);
        self.body = Some(body);
        shown
    }

    /// `pages` pages on, back if negative, with a row of the one before. Whether the page
    /// changed.
    pub(super) fn turn(&mut self, pages: isize) -> bool {
        let count = self.body.as_ref().map_or(0, |body| body.rows.len());
        let page = self.on.len();
        let step = page
            .saturating_sub(1)
            .max(1)
            .saturating_mul(pages.unsigned_abs());
        let top = match pages < 0 {
            true => self.top.saturating_sub(step),
            false => self.top.saturating_add(step),
        };
        let top = top.min(count.saturating_sub(page));
        std::mem::replace(&mut self.top, top) != top
    }
}
