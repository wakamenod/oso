//! Prompts: reading an answer, or asking a question, in a float at the top center of
//! the frame, and the histories of answers (ADR 0072).
//!
//! Must not depend on: `editor`, `command` or `keymap`, or the host's window.
//!
//! A prompt is a window of its own, over the tiled ones, showing an internal buffer that
//! takes typing. The [`Editor`](crate::editor::Editor) keeps a stack of them, and only the
//! innermost shows and takes keys. A command never waits for an answer: the dispatcher
//! reads a command's arguments before running it, and a command that has to ask leaves a
//! question whose answer runs a command of its own. What a prompt ends with is an
//! [`Outcome`], which the dispatcher takes.
//!
//! What is typed here may be a passphrase, so nothing here prints it through `Debug`, and
//! a passphrase enters no history.

use std::fmt;
use std::ops::Range;

pub use candidates::{BINDING_CLOSE, BINDING_OPEN, CandidateRow, annotation_column, candidate_row};
#[cfg(test)]
pub(crate) use completion::CALENDAR_ROWS;
pub(crate) use completion::{completion_layout, date_layout};
use cut::rows_of;
pub use cut::{cells_of, cut_middle, cut_to, fit_message};
pub(crate) use read::{DateRead, Offer, OfferedBy};

use crate::buffer::BufferId;
use crate::complete::Candidates;
use crate::date::Date;
use crate::frame::{CellRect, FloatRegions, float_regions, float_regions_for};
use crate::rope::Rope;
use crate::window::WindowId;

mod candidates;
mod completion;
pub(crate) mod cut;
mod draft;
pub(crate) mod echo_row;
mod history;
mod read;
mod redacted;

pub(crate) use draft::{MAX_DRAFT_ROWS, draft_layout, draft_rows, label_columns};
pub(crate) use history::Histories;

/// The most prompts open at once. One more is refused.
pub const MAX_DEPTH: usize = 8;

/// The most answers a history keeps, as Emacs's `history-length`.
pub const HISTORY_LENGTH: usize = 100;

/// The longest answer a history keeps, in bytes, as long as a message may be. A longer one
/// is not recorded.
pub const MAX_ENTRY_BYTES: usize = 4096;

/// The most rows the text of a prompt that reads an answer takes. The rest is cut, and ended
/// by `…`. A question's takes the rows it needs, up to `question_rows`.
pub const MAX_LABEL_ROWS: usize = 3;

/// The most rows a question's text takes in `area`, its float's anchor: as many as it needs, so that the person
/// reads every word before answering (the author, 2026-12-05), but never more than half the
/// anchor, and never fewer than [`MAX_LABEL_ROWS`]; past them it is cut, and ended by `…`.
/// A frame too short for them gives up rows as ADR 0075 says.
fn question_rows(area: CellRect) -> usize {
    (area.rows / 2).max(MAX_LABEL_ROWS)
}

/// The columns a prompt that reads an answer leaves for it, past the end of its text.
const INPUT_COLUMNS: usize = 20;

/// The columns a message leaves for the answer, as it takes the end of the answer's row.
const MIN_INPUT_COLUMNS: usize = 8;

/// What a question's keys say when it names nothing else.
pub const VERBS: [&str; 2] = ["yes", "no"];

/// What a key's chip shows: the key, with a cell on each side. `w` is the third answer, which
/// only some questions have (ADR 0133).
pub const KEYS: [&str; 3] = [" y ", " n ", " w "];

/// The cells between one key's verb and the next key.
pub const KEY_GAP: usize = 2;

/// What ends a message cut to fit.
pub const CUT: &str = "…";

/// What a prompt reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A whole number, kept in the history named, if any.
    Number { history: Option<&'static str> },
    /// Any text, kept in the history named, if any (ADR 0085).
    Text { history: Option<&'static str> },
    /// A passphrase. It shows as one `*` per character, keeps no undo record and enters no
    /// history. Its buffer may hold secrets, so every rule for such a buffer applies.
    Passphrase,
    /// One of a list of candidates, matched as typed and kept in the history named
    /// (ADR 0076). `RET` gives the selected candidate.
    Complete { history: &'static str },
    /// A question answered by `y` or `n`. `yes` names the command `y` runs, confirmed,
    /// which checks again what was true when it was asked. `n` runs `no` if given, as `y`
    /// runs `yes`, else nothing; `C-g` runs nothing either way (ADR 0191, E5). `verbs` say
    /// what `y` and `n` do, after their keys (ADR 0075). `third`, if any, is what `w` does
    /// (ADR 0133).
    Question {
        yes: &'static str,
        verbs: [&'static str; 2],
        third: Option<Third>,
        no: Option<&'static str>,
    },
    /// A review comment's draft (ADR 0122): any text, over several rows that wrap, in no
    /// history. `RET` breaks a line; its own key keeps it.
    Draft,
    /// A date, as `YYYY-MM-DD`, typed as [`crate::date::parse`] reads it or picked on a month's
    /// calendar under the answer, in no history (ADR 0193). Nothing typed gives `default`;
    /// `today` is the host's day when it opened, which it keeps.
    Date { default: Date, today: Date },
}

/// A question's third answer: the command it runs, confirmed, as `y`'s, and what it does,
/// after its key. Its key is always `w` ([`KEYS`]), which the question keymap binds to
/// `answer-third`; a question has one third answer at most.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Third {
    pub command: &'static str,
    pub verb: &'static str,
}

impl Kind {
    /// The history its answers go to, if any.
    pub fn history(self) -> Option<&'static str> {
        match self {
            Self::Number { history } | Self::Text { history } => history,
            Self::Complete { history } => Some(history),
            Self::Passphrase | Self::Question { .. } | Self::Draft | Self::Date { .. } => None,
        }
    }

    /// Whether `y` and `n` answer it, and nothing is typed.
    pub fn is_question(self) -> bool {
        matches!(self, Self::Question { .. })
    }
}

/// Why a prompt did not open, or did not take an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptError {
    /// [`MAX_DEPTH`] prompts are open already.
    TooDeep,
    /// No prompt of this kind is open.
    NoPrompt,
    /// The prompt keeps no history to walk.
    NoHistory,
    /// The answer is not what the prompt reads, or a history walk is at its end. The prompt
    /// stays open.
    Invalid,
}

impl fmt::Display for PromptError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooDeep => "Too many prompts open",
            Self::NoPrompt => "No prompt is open",
            Self::NoHistory => "No history here",
            Self::Invalid => "Not a valid answer",
        })
    }
}

impl std::error::Error for PromptError {}

/// Names one prompt, so that what waits for its answer finds it whatever opens and closes
/// meanwhile. No two prompts of one editor share one, and a later one's is greater.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PromptId(pub(crate) u64);

/// The whole number `text` holds, as a prompt for a number reads it, with spaces around it.
pub fn parse_number(text: &str) -> Option<i64> {
    text.trim().parse().ok()
}

/// How many `*` a passphrase of `text` shows in `columns` cells with its cursor at `cursor`,
/// and the cursor's column among them: one per character, with the cursor in view, at the
/// last column at most. O(log n), from the rope's summaries.
pub fn mask(text: &Rope, cursor: usize, columns: usize) -> (usize, usize) {
    let shown = columns.max(1);
    let typed = text.char_count();
    let before = text.slice(0..cursor).char_count();
    let start = before.saturating_sub(shown - 1);
    (typed.saturating_sub(start).min(shown), before - start)
}

/// One open prompt.
pub struct Prompt {
    pub(crate) id: PromptId,
    /// What it says before the answer, with its depth first when it is not the outermost.
    pub(crate) label: String,
    pub(crate) kind: Kind,
    /// The buffer that holds the answer, dropped with the prompt.
    pub(crate) buffer: BufferId,
    /// The window it came from, which commands act on once it closes.
    pub(crate) beneath: WindowId,
    /// What a key typed in it said, until the next key.
    pub(crate) message: Option<String>,
    /// That message was said by a command that got a passphrase, so the control socket
    /// leaves it out.
    pub(crate) message_withheld: bool,
    /// It opened while a buffer that may hold secrets was shown, or one was shown beneath it
    /// since, so its answer enters no history.
    pub(crate) around_secret: bool,
    /// What a control socket request opened: its answer is not the person's, so it enters no
    /// history (ADR 0076).
    pub(crate) from_socket: bool,
    /// Where `M-p` and `M-n` have got to: the entry shown, 0 the newest.
    pub(crate) walk: Option<usize>,
    /// What was typed before the walk began, for `M-n` past the newest.
    pub(crate) typed: Option<String>,
    /// Its default, which the host offered, filled or said (ADR 0138, step 14; ADR 0315).
    pub(crate) default: Option<Offer>,
    /// The agent channel caused it, and its label says so (ADR 0085).
    pub(crate) from_agent: bool,
    /// For a question the agent channel caused, what it asks, before its label's depth, asker
    /// and keys: it waits for the person and opens as they go to it, at any depth (ADR 0315).
    pub(crate) asked: Option<Box<str>>,
    /// Its label quotes what no agent may read, so the agent channel's state leaves it out
    /// (ADR 0248).
    pub(crate) label_withheld: bool,
    /// Its candidates, for a prompt that completes, and the revision of its buffer they
    /// were last matched against.
    pub(crate) completion: Option<(Candidates, u64)>,
    /// The rows its list last took, which it keeps while the next list is on its way.
    pub(crate) list_rows: usize,
    /// Its answer must be a regexp that compiles, or the prompt stays open saying why
    /// (ADR 0113).
    pub(crate) regexp: bool,
    /// The history its answers go to in place of its kind's, as one for each project of a
    /// history its kind names (ADR 0114).
    pub(crate) history_key: Option<String>,
    /// For a date prompt, what its answer was last read as (ADR 0193).
    pub(crate) date: Option<DateRead>,
    /// It floats at the tiled area's bottom, as its owner asked (ADR 0241, as amended).
    pub(crate) low: bool,
}

impl Prompt {
    /// The history its answers go to and `M-p` walks, if any.
    pub(crate) fn history_name(&self) -> Option<&str> {
        self.history_key.as_deref().or(self.kind.history())
    }

    /// What it says before the answer.
    pub fn label(&self) -> &str {
        &self.label
    }

    /// What it reads.
    pub fn kind(&self) -> Kind {
        self.kind
    }

    /// Its name, which its [`Outcome`] carries.
    pub fn id(&self) -> PromptId {
        self.id
    }

    /// The buffer that holds the answer.
    pub fn buffer(&self) -> BufferId {
        self.buffer
    }

    /// The default it shows dim at its answer's right while the answer is empty, if any
    /// (ADR 0315): one offered or said, in a prompt with no list, whose selected row is its
    /// default.
    pub fn shown_default(&self) -> Option<&str> {
        let offer = self.default.as_ref()?;
        (offer.by != OfferedBy::Fill && self.completion.is_none()).then_some(&*offer.text)
    }

    /// What a key typed in it said, until the next key.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// Whether its message was said by a command that got a passphrase, which the control
    /// socket leaves out (ADR 0072).
    pub fn message_withheld(&self) -> bool {
        self.message_withheld
    }

    /// Its candidates, for a prompt that completes (ADR 0076).
    pub fn candidates(&self) -> Option<&Candidates> {
        self.completion.as_ref().map(|(candidates, _)| candidates)
    }

    /// Whether it opened while a buffer that may hold secrets was shown, or one was shown
    /// beneath it since. Its answer then enters no history, and the control socket leaves
    /// out what it holds.
    pub fn around_secret(&self) -> bool {
        self.around_secret
    }

    /// For a date prompt, the day its calendar selects: the last date its answer named, or
    /// the one a key moved to (ADR 0193).
    pub fn date(&self) -> Option<Date> {
        self.date.map(|read| read.selected)
    }

    /// Whether its label is withheld from agents: it quotes what no agent may read, such as
    /// the person's text in a terminal, so the agent channel's state says only that it is
    /// withheld (ADR 0248).
    pub fn label_withheld_from_agents(&self) -> bool {
        self.label_withheld
    }

    /// Whether the agent channel caused it: its label starts with `Agent: `, after its
    /// depth, and only the person answers it (ADR 0085).
    pub fn from_agent(&self) -> bool {
        self.from_agent
    }
}

/// How a prompt ended, for the dispatcher.
pub enum Outcome {
    /// The prompt `prompt` was answered with `text`; `secret` when the prompt's buffer may
    /// hold secrets, as a yank of a secret kill turns it (ADR 0044), and `around_secret` when
    /// a buffer that may hold secrets was shown at any time while the prompt was open, as
    /// [`Prompt::around_secret`] says, or as it was answered (ADR 0191).
    Answered {
        prompt: PromptId,
        text: String,
        secret: bool,
        around_secret: bool,
    },
    /// A question was answered: run the command named.
    Run(&'static str),
}

/// Where the parts of a prompt go inside its float (ADR 0075).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PromptLayout {
    /// The rectangle it is placed in (ADR 0315): its panel's pane, which its shadow is cut to.
    pub anchor: CellRect,
    pub regions: FloatRegions,
    /// The rows of the label it shows, each a range of it. A float too short for all of them
    /// keeps the first, the last of them cut.
    pub label: Vec<Range<usize>>,
    /// Whether the label was cut, and its last row ends with `…`.
    pub label_cut: bool,
    /// Where those rows go: from the top of the inner cells, or before the answer where the
    /// float has one row.
    pub label_cells: CellRect,
    /// Where the answer is typed, on the last row of the inner cells. Empty for a question.
    pub input: CellRect,
    /// The answer's row as the field around it is drawn, with the message. Empty for a
    /// question, and where the float has one row.
    pub field: CellRect,
    /// The cells the field may reach into past its own: the padding beside it, the gap above
    /// and the padding below, where the float has them (ADR 0075). Empty with no field.
    pub field_room: CellRect,
    /// Where a message goes: at the end of the answer's row, or at the start of a question's
    /// keys. Empty with none.
    pub message: CellRect,
    /// A question's keys, `y`, `n` and `w` if it has a third answer, on chips of [`KEYS`]'s
    /// cells, at the end of its last row, which the label never takes. Cut only at the edge of
    /// a float narrower than them. A key the question does not have is empty.
    pub keys: [CellRect; 3],
    /// Each key's verb after it, a cell on: empty where the row is too narrow for them.
    pub verbs: [CellRect; 3],
    /// A list's count, such as `3/57`, at the end of the answer's row. Empty with no list
    /// (ADR 0076).
    pub count: CellRect,
}

/// The cells of a row the label may take where it shares the row with the answer: all of
/// it less the keys for a question, and what leaves room for an answer otherwise.
fn label_width(kind: Kind, inner_columns: usize) -> usize {
    if let Kind::Question { third, .. } = kind {
        inner_columns.saturating_sub(keys_cells(None, third.is_some()) + 1)
    } else {
        inner_columns
            .saturating_sub(INPUT_COLUMNS)
            .max(inner_columns / 2)
    }
}

/// The cells a question's keys take, with `verbs` after them or none, and a third answer's
/// or not.
fn keys_cells(verbs: Option<[&str; 3]>, third: bool) -> usize {
    // Where the last key or its verb ends, from column 0.
    let [keys, verbs] = keys_at(0, verbs, third);
    keys.iter()
        .chain(&verbs)
        .map(|(column, cells)| column + cells)
        .max()
        .unwrap_or(0)
}

/// The columns and widths of a question's keys from column `at`, and of `verbs` after them,
/// or none: `y` and `n`, and `w` if it has a `third` answer, else a third of no cells.
fn keys_at(at: usize, verbs: Option<[&str; 3]>, third: bool) -> [[(usize, usize); 3]; 2] {
    let [y, n, w] = KEYS.map(cells_of);
    let [yes, no, other] = verbs.map_or([0; 3], |verbs| verbs.map(|verb| cells_of(verb) + 1));
    let gap = if verbs.is_some() { KEY_GAP } else { 1 };
    let second = at + y + yes + gap;
    let (last, w, other) = if third {
        (second + n + no + gap, w, other)
    } else {
        (second + n + no, 0, 0)
    };
    [
        [(at, y), (second, n), (last, w)],
        [(at + y, yes), (second + n, no), (last + w, other)],
    ]
}

/// A prompt's label cut into rows, and the float that holds them.
struct Label {
    regions: FloatRegions,
    /// The rows shown.
    rows: Vec<Range<usize>>,
    cut: bool,
    cells: CellRect,
    /// Whether the label shares the float's one row with the answer.
    one_row: bool,
}

/// Cuts `body` into the rows a float in `area` shows of it, and places them: on rows of
/// their own, or first on a float of one row.
fn place_label(area: CellRect, body: &str, kind: Kind, place: (usize, bool)) -> Label {
    // The width does not depend on the rows, nor whether there is one.
    let probe = float_regions(area, 1);
    let one_row = probe.inner.rows <= 1;
    let (width, most) = if one_row {
        (label_width(kind, probe.inner.columns), 1)
    } else if kind.is_question() {
        (probe.inner.columns, question_rows(area))
    } else {
        (probe.inner.columns, MAX_LABEL_ROWS)
    };
    // A row the keys leave no room on shows none of the label.
    let (mut rows, mut cut) = if width == 0 {
        (Vec::new(), false)
    } else {
        rows_of(body, width, most)
    };
    let regions = float_regions_for(area, rows.len(), place);
    let inner = regions.inner;
    let shown = if one_row {
        inner.rows
    } else {
        inner.rows - 1 - usize::from(regions.gap)
    };
    // A float too short for every row of the label keeps the first, cut with `…`, so that the
    // question's opening and its depth always show.
    if rows.len() > shown.max(1) {
        (rows, cut) = rows_of(body, width, shown.max(1));
    }
    let columns = if one_row {
        // Never past the keys, even for a cluster wider than the row.
        let last = rows.last().map_or(0, |row| cells_of(&body[row.clone()]));
        (last + usize::from(cut)).min(width).min(inner.columns)
    } else {
        inner.columns
    };
    let cells = CellRect {
        row: inner.row,
        column: inner.column,
        rows: shown.min(rows.len()),
        columns,
    };
    Label {
        regions,
        rows,
        cut,
        cells,
        one_row,
    }
}

/// Where a prompt with `label` floats in `area`, its anchor (ADR 0315), and where its label,
/// its answer, a message and a question's keys go in it (ADR 0075). The label takes rows of
/// its own, cut into them once, and the float is as tall as they are. The answer's row comes
/// below, with a message at its end that leaves the answer at least 8 columns. A question
/// has its keys there instead. A float of one row puts the label first on it, as ADR 0072
/// did.
pub fn layout(area: CellRect, label: &str, kind: Kind, message: Option<&str>) -> PromptLayout {
    layout_for(area, label, kind, message, (0, false))
}

/// What of `label` its rows show: a question's without the keys that end it, on chips.
fn label_body(label: &str, kind: Kind) -> &str {
    let Kind::Question { third, .. } = kind else {
        return label;
    };
    label
        .strip_suffix(question_end(third.is_some()))
        .unwrap_or(label)
}

/// [`layout`] for an answer that will take `extra` rows more than one, as a review draft's does
/// (ADR 0122): the float is placed as high as that height needs (ADR 0241); or with `low`, at
/// the anchor's bottom (ADR 0241, as amended).
pub(crate) fn layout_for(
    area: CellRect,
    label: &str,
    kind: Kind,
    message: Option<&str>,
    place: (usize, bool),
) -> PromptLayout {
    let body = label_body(label, kind);
    let Label {
        regions,
        rows,
        cut: label_cut,
        cells: label_cells,
        one_row,
    } = place_label(area, body, kind, place);
    let inner = regions.inner;
    let row = inner.row + inner.rows.saturating_sub(1);
    let label_columns = label_cells.columns;
    // Where what follows the label on the last row starts: after it on a row it shares.
    let start = if one_row {
        label_columns + usize::from(kind.is_question() && label_columns > 0)
    } else {
        0
    };
    let left = inner.columns.saturating_sub(start);
    let rect = |column: usize, columns: usize| {
        // A float of no rows holds nothing.
        let columns = if inner.rows == 0 {
            0
        } else {
            columns.min(inner.columns.saturating_sub(column))
        };
        CellRect {
            row,
            column: inner.column + column.min(inner.columns),
            rows: usize::from(columns > 0 && inner.rows > 0),
            columns,
        }
    };
    let message_cells =
        |room: usize| message.map_or(0, |message| (cells_of(message) + 3).min(room));
    if let Kind::Question { verbs, third, .. } = kind {
        let [yes, no] = verbs;
        let verbs = [yes, no, third.map_or("", |third| third.verb)];
        let third = third.is_some();
        // The verbs go before the keys do, and the keys stay whole while the row holds them.
        let verbs = Some(verbs).filter(|verbs| !one_row && keys_cells(Some(*verbs), third) <= left);
        let [keys, verbs] = keys_at(
            start.max(inner.columns.saturating_sub(keys_cells(verbs, third))),
            verbs,
            third,
        );
        let message_columns = message_cells(keys[0].0.saturating_sub(start + 1));
        return PromptLayout {
            anchor: area,
            regions,
            label: rows,
            label_cut,
            label_cells,
            input: rect(0, 0),
            field: rect(0, 0),
            field_room: rect(0, 0),
            message: rect(start, message_columns),
            keys: keys.map(|(column, columns)| rect(column, columns)),
            verbs: verbs.map(|(column, columns)| rect(column, columns)),
            count: rect(0, 0),
        };
    }
    let message_columns = message_cells(left.saturating_sub(MIN_INPUT_COLUMNS));
    PromptLayout {
        anchor: area,
        regions,
        label: rows,
        label_cut,
        label_cells,
        input: rect(start, left - message_columns),
        field: rect(0, if one_row { 0 } else { inner.columns }),
        field_room: if one_row {
            rect(0, 0)
        } else {
            regions.field_room()
        },
        message: rect(inner.columns - message_columns, message_columns),
        keys: [rect(0, 0); 3],
        verbs: [rect(0, 0); 3],
        count: rect(0, 0),
    }
}

/// What ends a question's label: what the keys that answer it are.
pub const QUESTION_END: &str = " (y or n)";

/// What ends the label of a question with a third answer.
pub(crate) const QUESTION_END_THIRD: &str = " (y, n or w)";

/// What ends a question's label, with a third answer or not.
pub(crate) fn question_end(third: bool) -> &'static str {
    [QUESTION_END, QUESTION_END_THIRD][usize::from(third)]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{FrameLayout, FrameSize, single as frame_layout};

    /// A frame whose floats are `columns` wide, as 60% of it gives, or, under their least
    /// width, as the frame's edges leave.
    fn frame(columns: usize) -> FrameLayout {
        let frame_columns = if columns >= crate::frame::PROMPT_COLUMNS {
            columns * 10 / 6
        } else {
            columns + 2 * crate::frame::FLOAT_EDGE
        };
        let frame = frame_layout(
            FrameSize {
                rows: 30,
                columns: frame_columns,
            },
            0,
        );
        assert_eq!(float_regions(frame.tiled(), 1).outer.columns, columns);
        frame
    }

    #[test]
    fn a_history_keeps_the_newest_first_and_moves_a_repeat_to_the_front() {
        let mut histories = Histories::default();
        for text in ["1", "2", "3", "2"] {
            histories.record("line", text);
        }
        assert_eq!(
            histories.entries("line").collect::<Vec<_>>(),
            ["2", "3", "1"]
        );
        assert_eq!(histories.get("line", 2), Some("1"));
        assert_eq!(histories.entries("other").count(), 0);
    }

    #[test]
    fn a_history_keeps_a_hundred_and_nothing_empty_or_too_long() {
        let mut histories = Histories::default();
        for n in 0..150 {
            histories.record("line", &n.to_string());
        }
        histories.record("line", "");
        histories.record("line", &"x".repeat(MAX_ENTRY_BYTES + 1));
        let entries: Vec<_> = histories.entries("line").collect();
        assert_eq!(entries.len(), HISTORY_LENGTH);
        assert_eq!((entries[0], entries[99]), ("149", "50"));
    }

    const QUESTION: Kind = Kind::Question {
        yes: "x",
        verbs: ["exit", "stay"],
        third: None,
        no: None,
    };

    #[test]
    fn a_short_prompt_takes_a_row_and_the_answer_the_row_after_the_gap() {
        let kind = Kind::Number { history: None };
        let layout = layout(frame(60).tiled(), "Go to line: ", kind, None);
        let inner = layout.regions.inner;
        assert_eq!(
            (layout.label.len(), layout.label.first()),
            (1, Some(&(0..12)))
        );
        assert_eq!(layout.label_cells, CellRect { rows: 1, ..inner });
        let row = CellRect {
            row: inner.row + 2,
            rows: 1,
            ..inner
        };
        assert_eq!(layout.input, row);
        assert_eq!(layout.field, row);
        let outer = layout.regions.outer;
        assert_eq!(
            layout.field_room,
            CellRect {
                row: inner.row + 1,
                rows: 3,
                ..outer
            },
            "the gap, the answer's row and the padding below"
        );
        assert_eq!(layout.message.columns, 0);
        assert_eq!(layout.keys[0].columns, 0);
    }

    #[test]
    fn a_message_takes_the_end_of_the_answers_row() {
        let kind = Kind::Number { history: None };
        let layout = layout(
            frame(60).tiled(),
            "Go to line: ",
            kind,
            Some("Not a number"),
        );
        let inner = layout.regions.inner;
        assert_eq!(layout.message.columns, 15);
        assert_eq!(layout.message.column + 15, inner.column + inner.columns);
        assert_eq!(layout.message.row, layout.input.row);
        assert_eq!(
            layout.input.column + layout.input.columns,
            layout.message.column
        );
    }

    #[test]
    fn a_long_question_breaks_at_clusters_and_takes_the_rows_it_needs() {
        let frame = frame(40);
        let width = float_regions(frame.tiled(), 1).inner.columns;
        let text = "あ".repeat(width * 2);
        let layout = layout(frame.tiled(), &text, QUESTION, None);
        assert_eq!(
            layout.regions.inner.rows, 6,
            "the label's four rows, the gap and the keys"
        );
        assert_eq!(layout.label.len(), 4);
        assert!(!layout.label_cut);
        for row in &layout.label {
            assert!(cells_of(&text[row.clone()]) <= width);
            assert!(text.is_char_boundary(row.start) && text.is_char_boundary(row.end));
        }
        assert_eq!(
            layout.label.last().unwrap().end,
            text.len(),
            "all of it shows"
        );
        assert_eq!(layout.input.columns, 0, "nothing is typed in a question");
        let short = super::layout(frame.tiled(), "Exit? (y or n)", QUESTION, None);
        assert_eq!(short.label.len(), 1);
        assert_eq!(short.label[0], 0..5, "the keys stand for `(y or n)`");
    }

    #[test]
    fn a_question_is_cut_past_half_the_text_area_and_a_prompt_after_three_rows() {
        let frame = frame(40);
        let most = question_rows(frame.tiled());
        assert_eq!(most, frame.tiled().rows / 2);
        assert!(most > MAX_LABEL_ROWS);
        let width = float_regions(frame.tiled(), 1).inner.columns;
        let text = "あ".repeat(width * most);
        let layout = layout(frame.tiled(), &text, QUESTION, None);
        assert_eq!(layout.label.len(), most);
        assert!(layout.label_cut);
        // The last row leaves a cell for the `…`.
        assert!(cells_of(&text[layout.label[most - 1].clone()]) < width);
        let prompt = super::layout(frame.tiled(), &text, Kind::Number { history: None }, None);
        assert_eq!(prompt.label.len(), MAX_LABEL_ROWS);
        assert!(prompt.label_cut);
        // A frame too short for half gives up rows as ADR 0075 says, but takes three first.
        let short = frame_layout(
            FrameSize {
                rows: 6,
                columns: 40 * 10 / 6,
            },
            0,
        );
        assert_eq!(question_rows(short.tiled()), MAX_LABEL_ROWS);
    }

    #[test]
    fn a_questions_keys_and_verbs_end_its_last_row() {
        let layout = layout(frame(40).tiled(), "Exit? (y or n)", QUESTION, None);
        let inner = layout.regions.inner;
        let end = inner.column + inner.columns;
        let [y, n, _] = layout.keys;
        let [yes, no, _] = layout.verbs;
        assert_eq!(y.row, inner.row + 2);
        assert_eq!(
            (y.columns, yes.columns, n.columns, no.columns),
            (3, 5, 3, 5)
        );
        assert_eq!(yes.column, y.column + 3);
        assert_eq!(n.column, yes.column + 5 + KEY_GAP);
        assert_eq!((no.column, no.column + no.columns), (n.column + 3, end));
        let asked = super::layout(frame(40).tiled(), "Exit?", QUESTION, Some("Answer y or n"));
        assert_eq!(asked.message.column, inner.column);
        assert!(asked.message.column + asked.message.columns < asked.keys[0].column);
    }

    #[test]
    fn a_third_answer_takes_its_key_and_verb_after_n() {
        let third = Kind::Question {
            yes: "x",
            verbs: ["exit", "stay"],
            third: Some(Third {
                command: "w",
                verb: "wait",
            }),
            no: None,
        };
        let label = format!("Exit?{QUESTION_END_THIRD}");
        let layout = layout(frame(40).tiled(), &label, third, None);
        let inner = layout.regions.inner;
        let [y, n, w] = layout.keys;
        let [_, no, wait] = layout.verbs;
        assert_eq!(layout.label[0], 0..5, "the keys stand for `(y, n or w)`");
        assert_eq!((y.row, n.row, w.row), (y.row, y.row, y.row));
        assert_eq!(w.column, no.column + no.columns + KEY_GAP);
        assert_eq!((w.columns, wait.columns), (3, 5));
        assert_eq!(wait.column + wait.columns, inner.column + inner.columns);
        // Without one, the third key and verb take nothing.
        let two = super::layout(frame(40).tiled(), "Exit? (y or n)", QUESTION, None);
        assert_eq!((two.keys[2].columns, two.verbs[2].columns), (0, 0));
        // Where the verbs do not fit, the three keys still do.
        let small = frame_layout(
            FrameSize {
                rows: 30,
                columns: 24,
            },
            0,
        );
        let narrow = super::layout(small.tiled(), &label, third, None);
        assert_eq!(narrow.verbs.map(|verb| verb.columns), [0; 3]);
        assert_eq!(narrow.keys.map(|key| key.columns), [3; 3]);
    }

    #[test]
    fn the_keys_stay_whole_while_they_fit_and_nothing_passes_a_narrow_float() {
        let label = format!("Save over it?{QUESTION_END}");
        for rows in 0..8 {
            for columns in 1..40 {
                let frame = frame_layout(FrameSize { rows, columns }, 0);
                let layout = layout(frame.tiled(), &label, QUESTION, Some("Answer y or n"));
                let inner = layout.regions.inner;
                let end = inner.column + inner.columns;
                let all = layout
                    .keys
                    .iter()
                    .chain(&layout.verbs)
                    .chain([&layout.message, &layout.label_cells]);
                for rect in all {
                    assert!(rect.column + rect.columns <= end, "{rows}x{columns}");
                }
                let [y, n, _] = layout.keys;
                if inner.rows > 0 && inner.columns >= keys_cells(None, false) {
                    assert_eq!((y.columns, n.columns), (3, 3), "{rows}x{columns}");
                    let label = layout.label_cells;
                    if label.row + label.rows > y.row {
                        assert!(label.column + label.columns <= y.column, "{rows}x{columns}");
                    }
                }
                if layout.verbs[0].columns > 0 {
                    assert!(inner.rows > 1, "{rows}x{columns}: no verbs on a shared row");
                }
            }
        }
    }

    #[test]
    fn an_odd_file_name_never_hides_the_keys_or_the_questions_opening() {
        let names = [
            format!("x {}", "x".repeat(36)),
            "全角".repeat(10),
            "\u{202e}".repeat(8),
            "a\nb\u{7}c".to_owned(),
        ];
        for name in &names {
            let label = format!("Save over {name}? It changed on disk since it was read.");
            for rows in 0..8 {
                for columns in 0..80 {
                    let frame = frame_layout(FrameSize { rows, columns }, 0);
                    let layout = layout(frame.tiled(), &label, QUESTION, Some("Answer y or n"));
                    let inner = layout.regions.inner;
                    let [y, n, _] = layout.keys;
                    let at = format!("{rows}x{columns} {name:?}");
                    if inner.rows > 0 && inner.columns >= keys_cells(None, false) {
                        assert_eq!((y.columns, n.columns), (3, 3), "{at}");
                    }
                    for other in [layout.label_cells, layout.message] {
                        let overlap = other.rows > 0
                            && other.row + other.rows > y.row
                            && other.column + other.columns > y.column;
                        assert!(!overlap || y.columns == 0, "{at}: {other:?} over {y:?}");
                    }
                    if let Some(first) = layout.label.first() {
                        assert_eq!(first.start, 0, "{at}: the first words show");
                    }
                }
            }
        }
    }

    #[test]
    fn a_label_of_one_row_keeps_its_opening_and_the_start_of_a_long_name() {
        // Two text rows: the label has one row of 56 columns.
        let frame = frame_layout(
            FrameSize {
                rows: 4,
                columns: 100,
            },
            0,
        );
        let name = "n".repeat(40);
        let label = format!("Save over {name}? It changed on disk since it was read.");
        let layout = layout(frame.tiled(), &label, QUESTION, None);
        assert_eq!(layout.label.len(), 1);
        let row = &label[layout.label[0].clone()];
        assert!(
            row.starts_with(&format!("Save over {}", &name[..20])),
            "{row}"
        );
        assert!(layout.label_cut);
        // A word too long for any row starts where it is, at the narrowest float too.
        let narrow = frame_layout(
            FrameSize {
                rows: 4,
                columns: 40,
            },
            0,
        );
        let layout = super::layout(narrow.tiled(), &label, QUESTION, None);
        let row = &label[layout.label[0].clone()];
        assert!(row.starts_with("Save over nnnn"), "{row}");
    }

    #[test]
    fn a_cluster_wider_than_a_shared_row_leaves_the_keys_whole() {
        // One text row, a float of 11 columns: 3 columns of label before the keys.
        let frame = frame_layout(
            FrameSize {
                rows: 3,
                columns: 15,
            },
            0,
        );
        let layout = layout(frame.tiled(), "\u{202e}", QUESTION, None);
        let [y, n, _] = layout.keys;
        assert_eq!((y.columns, n.columns), (3, 3));
        assert!(layout.label_cells.column + layout.label_cells.columns < y.column);
    }

    #[test]
    fn a_float_of_one_row_puts_the_label_before_the_answer() {
        let frame = frame_layout(
            FrameSize {
                rows: 3,
                columns: 100,
            },
            0,
        );
        let kind = Kind::Number { history: None };
        let layout = layout(frame.tiled(), "Go to line: ", kind, None);
        let inner = layout.regions.inner;
        assert_eq!(inner.rows, 1);
        assert_eq!(layout.label_cells.columns, 12);
        assert_eq!(layout.input.column, inner.column + 12);
        assert_eq!(layout.field.columns, 0, "no field on a shared row");
        let asked = super::layout(frame.tiled(), "Exit? (y or n)", QUESTION, None);
        assert_eq!(asked.keys[0].column, inner.column + inner.columns - 7);
        assert_eq!(asked.verbs[0].columns, 0);
    }

    #[test]
    fn a_short_float_keeps_the_first_row_of_the_label() {
        let frame = frame_layout(
            FrameSize {
                rows: 4,
                columns: 100,
            },
            0,
        );
        let text = "word ".repeat(40);
        let layout = layout(frame.tiled(), &text, Kind::Number { history: None }, None);
        assert_eq!(layout.regions.inner.rows, 2);
        assert_eq!(layout.label.len(), 1);
        assert_eq!(layout.label[0].start, 0, "the first row of three");
        assert!(layout.label_cut);
        // No gap and no padding below: the field keeps to its row but for the sides.
        assert_eq!(layout.field_room.rows, 1);
        assert_eq!(layout.field_room.row, layout.input.row);
        assert_eq!(layout.input.row, layout.regions.inner.row + 1);
    }

    #[test]
    fn a_message_that_does_not_fit_is_cut_with_its_brackets_kept() {
        assert_eq!(fit_message("No match", 11), ("No match", ""));
        assert_eq!(fit_message("Beginning of buffer", 12), ("Beginnin", "…"));
        let (shown, cut) = fit_message("全角の文字", 9);
        assert_eq!((shown, cut), ("全角", "…"));
    }

    #[test]
    fn a_mask_keeps_the_cursor_in_view_and_counts_characters_not_bytes() {
        let text = Rope::from("日本語abc");
        assert_eq!(mask(&text, text.len(), 10), (6, 6));
        assert_eq!(mask(&text, "日本".len(), 10), (6, 2));
        // Four columns: the cursor at the end shows in the last one.
        assert_eq!(mask(&text, text.len(), 4), (3, 3));
        assert_eq!(mask(&text, 0, 4), (4, 0));
    }

    proptest::proptest! {
        /// Every row of a label fits its width, whatever spaces and wide clusters it holds,
        /// and the rows cover the text in order.
        #[test]
        fn prop_label_rows_fit_their_width(
            words in proptest::collection::vec("[a あ]{0,12}", 0..12),
            width in 2usize..30,
        ) {
            let text = words.join(" ");
            let (rows, cut) = rows_of(&text, width, usize::MAX);
            proptest::prop_assert!(!cut);
            let mut at = 0;
            for row in &rows {
                proptest::prop_assert!(cells_of(&text[row.clone()]) <= width);
                proptest::prop_assert_eq!(row.start, at);
                at = row.end;
            }
            proptest::prop_assert_eq!(at, text.len());
        }
    }

    #[test]
    fn a_wide_cluster_after_a_break_at_a_space_starts_a_row() {
        let text = "aaaaaaaaaa aああああああ";
        let (rows, _) = rows_of(text, 10, usize::MAX);
        assert!(
            rows.iter().all(|row| cells_of(&text[row.clone()]) <= 10),
            "{rows:?}"
        );
    }

    #[test]
    fn a_long_name_is_cut_to_its_cells() {
        let name = "x".repeat(255);
        let (shown, cut) = cut_to(&name, 40);
        assert_eq!((cells_of(shown), cut), (39, CUT));
        assert_eq!(cut_to("notes.md", 40), ("notes.md", ""));
    }

    #[test]
    fn a_number_reads_with_spaces_around_it() {
        assert_eq!(parse_number(" 42 "), Some(42));
        assert_eq!(parse_number("-3"), Some(-3));
        assert_eq!(parse_number("4 2"), None);
    }

    #[test]
    fn nothing_prints_what_was_typed() {
        let outcome = Outcome::Answered {
            prompt: PromptId(1),
            text: "hunter2".into(),
            secret: false,
            around_secret: false,
        };
        assert!(!format!("{outcome:?}").contains("hunter2"));
    }
}
