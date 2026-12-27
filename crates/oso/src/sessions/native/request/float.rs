//! The text of a call's questions float (ADR 0310): each question, then a row per option, its
//! `Other…` row, a blank row before the next question (ADR 0353), and the `Send` row, which a call
//! of one single-choice question has none of. Its title and keys are the float's first and last rows,
//! which do not scroll, never in this text.
//!
//! Must not depend on: the app or the UI; plain functions over the picks, what the float says
//! and its width.
//!
//! - Column 0 holds `›` on the row the mark is on, and nothing else. Oso's marks come next: a
//!   question's rows start with a blank, an option's with its box (`☑`/`☐` where several may be
//!   taken, `●`/`○` where one), two blanks and its number, if it is one of the first nine, `Other`'s with `✎` and `Send`'s with
//!   `↵`. A view draws the boxes as images, into the first blank (ADR 0310, as amended), and `›` as
//!   an arrow, into the blank after it (ADR 0353).
//! - Claude's text is only after them, wrapped in line with its first column, whole: what would
//!   break or turn a row escaped, and a line's start that would join oso's mark or read as one on
//!   `◌`, as is a row's that would join the spaces before it. A header and a description are dim.
//! - An option's description stands beside its label, the question's labels lined up, where
//!   they are short and the row has room; under the label otherwise.
//! - Every other field a question gives, or an option of it, is under it, and the request's under the last
//!   question, each after oso's `also`: they are sent with the answers, so they are among the rows that
//!   are read before.
//! - The person's own words stand on their `Other` row, escaped as Claude's are.

#[cfg(test)]
mod fuzz_tests;
#[cfg(test)]
mod tests;

use std::borrow::Cow;
use std::fmt::Write as _;
use std::ops::Range;

use oso_core::display_map::text_clusters;
use oso_core::minibuffer::cells_of;

use super::body::{self, BASE, joins};
use super::picks::{Picks, Spot};
use super::title::cut;
use crate::sessions::driver::event::ask::{Choices, Of, Part, Shown};
use crate::sessions::native::render::{Face, Rendered};

/// What stands before the row the mark is on, in the accent.
pub const MARK: &str = "›";
/// What says that several of a question's options may be taken.
const SEVERAL: &str = "(several may be taken)";
/// What the `Other` row says while it holds no words.
const OTHER: &str = "Other…";
/// What the same row says in a question that offers no options.
const WRITE: &str = "Write your answer…";
/// The most options with a number: a digit picks the one it numbers, and the others are taken by the
/// mark alone. What is to pick them otherwise goes here, and in the float's keys.
const NUMBERED: usize = 9;
/// What stands before a field a request gives beside what it asks, in oso's face.
const ALSO: &str = "also ";
/// What is over the request's own fields.
const REQUESTS: &str = "Its request also gives, beside the questions:";
/// The cells between a label and its description, and before oso's words at a row's right.
const GAP: usize = 2;
/// The widest label a description stands beside.
const LABEL_MOST: usize = 24;
/// The fewest cells a description beside its label has.
const DESCRIPTION_LEAST: usize = 20;
/// The marks oso puts in front of a row, which Claude's text may not start as.
const OSOS: &[char] = &['›', '☑', '☐', '●', '○', '✎', '↵'];

/// What the float says beside the picks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Says {
    /// Some question's rows have not been in view yet: the float scrolls.
    pub unread: bool,
}

/// What a row of the float is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The header and text of this question.
    Question(usize),
    /// A spot the mark goes to.
    Spot(Spot),
    /// The blank row between two questions, of neither: point never stays on it (ADR 0353).
    Blank,
}

/// The float's text and faces, its rows apart by a line break, and what each row is of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Float {
    pub shown: Rendered,
    pub rows: Vec<Row>,
    /// The bytes where `›` and each option's box start, in order: a view draws these as images
    /// (ADR 0310, as amended; ADR 0353).
    pub boxes: Vec<usize>,
    /// The rows of the spot the mark is on: a view draws a list's selected colour behind them
    /// (ADR 0353).
    pub marked: Range<usize>,
}

impl Float {
    /// The first row of `spot`.
    pub fn row_of(&self, spot: Spot) -> Option<usize> {
        self.rows.iter().position(|&row| row == Row::Spot(spot))
    }

    /// The spot of `row`, or of the spot it is a row of: none on a question's text.
    pub fn spot_at(&self, row: usize) -> Option<Spot> {
        match self.rows.get(row)? {
            Row::Spot(spot) => Some(*spot),
            Row::Question(_) | Row::Blank => None,
        }
    }

    /// Where point goes from `row`, if that is a blank one: the row after it if that is in `view`, the
    /// rows in view, or if neither beside it is; else the one before. Every blank row has both.
    pub fn off_blank(&self, row: usize, view: &Range<usize>) -> Option<usize> {
        (self.rows.get(row) == Some(&Row::Blank)).then(|| match view.contains(&(row + 1)) {
            false if view.contains(&(row - 1)) => row - 1,
            _ => row + 1,
        })
    }

    /// The rows of `question`: its text, its options and its `Other` row.
    pub fn rows_of(&self, question: usize) -> Range<usize> {
        let of = |row: &Row| match row {
            Row::Question(at) => *at == question,
            Row::Spot(spot) => spot.question() == Some(question),
            Row::Blank => false,
        };
        let start = self.rows.iter().position(of).unwrap_or(0);
        let end = self.rows.iter().rposition(of).map_or(start, |at| at + 1);
        start..end
    }
}

/// A run of text and its face, and whether it is Claude's or the person's, which is escaped.
#[derive(Clone, Copy)]
struct Run<'a> {
    text: &'a str,
    face: Option<Face>,
    theirs: bool,
}

impl<'a> Run<'a> {
    fn theirs(text: &'a str, face: Option<Face>) -> Self {
        Self {
            text,
            face,
            theirs: true,
        }
    }

    fn osos(text: &'a str) -> Self {
        Self {
            text,
            face: Some(Face::Prompt),
            theirs: false,
        }
    }
}

/// A cluster as a row shows it: its text, its face, its cells and whether it is a space.
#[derive(Clone)]
struct Piece {
    text: String,
    face: Option<Face>,
    cells: usize,
    space: bool,
}

/// The rows of `runs`, each a row's pieces: the first row after `first` cells, the others after
/// `rest`, none past `width`. Rows break after a space where one is, else before any cluster, and
/// at each line break; the space a row breaks at goes. A row has room for a cluster at least.
fn wrap(runs: &[Run<'_>], first: usize, rest: usize, width: usize) -> Vec<Vec<Piece>> {
    let mut rows: Vec<Vec<Piece>> = vec![Vec::new()];
    let mut lead = first;
    for run in runs {
        for (at, line) in run.text.split('\n').enumerate() {
            if at > 0 {
                rows.push(Vec::new());
                lead = rest;
            }
            for piece in pieces(line, *run) {
                place(&mut rows, &mut lead, rest, width, piece);
            }
        }
    }
    rows
}

/// Puts `piece` on the last of `rows`, or breaks it first where it has no room.
fn place(
    rows: &mut Vec<Vec<Piece>>,
    lead: &mut usize,
    rest: usize,
    width: usize,
    mut piece: Piece,
) {
    loop {
        let row = rows.last_mut().expect("a row at least");
        let room = width.saturating_sub(*lead).max(1);
        // It would join the spaces before the row, and take other cells than it was measured at.
        if row.is_empty() && joins(&piece.text) {
            piece.text.insert_str(0, BASE);
            piece.cells = cells_of(&piece.text);
        }
        if row.is_empty() || cells(row) + piece.cells <= room {
            row.push(piece);
            return;
        }
        *lead = rest;
        if piece.space {
            rows.push(Vec::new());
            return;
        }
        // What is after the row's last space goes on, and has none: it breaks before the piece
        // next.
        let tail = match row.iter().rposition(|piece| piece.space) {
            Some(space) if space > 0 => row.split_off(space + 1),
            _ => Vec::new(),
        };
        while row.last().is_some_and(|piece| piece.space) {
            row.pop();
        }
        rows.push(tail);
    }
}

/// `line`'s clusters as pieces: escaped where `run` is someone else's and a cluster would break or
/// turn the row, and on `◌` where its start would join oso's mark or read as one.
fn pieces(line: &str, run: Run<'_>) -> Vec<Piece> {
    let mut out = Vec::new();
    // On its base, measured with it, as marks join it on screen.
    let line = match run.theirs && (joins(line) || osos(line) || line.starts_with(OSOS)) {
        true => Cow::Owned(format!("{BASE}{line}")),
        false => Cow::Borrowed(line),
    };
    // The cluster before was an escape, whose letters are oso's.
    let mut after_escape = false;
    for cluster in text_clusters(&line, 0) {
        let escapes = run.theirs && cluster.text.chars().any(escaped);
        let text = match escapes {
            true => {
                let mut text = String::new();
                cluster.text.chars().for_each(|c| escape(&mut text, c));
                text
            }
            // Marks on their own base, as they would join the escape's letters.
            false if after_escape && joins(cluster.text) => format!("{BASE}{}", cluster.text),
            false => cluster.text.to_owned(),
        };
        after_escape = escapes;
        let cells = match escapes || text.len() != cluster.text.len() {
            true => cells_of(&text),
            false => cluster.cells,
        };
        out.push(Piece {
            space: cluster.text == " ",
            text,
            face: run.face,
            cells,
        });
    }
    out
}

/// The cells of `row`.
fn cells(row: &[Piece]) -> usize {
    row.iter().map(|piece| piece.cells).sum()
}

/// The float as it is put together.
struct Writer {
    shown: Rendered,
    rows: Vec<Row>,
    boxes: Vec<usize>,
    width: usize,
    mark: Spot,
}

impl Writer {
    /// A new row of `of`, `›` before it if the mark is on it.
    fn row(&mut self, of: Row) {
        if !self.rows.is_empty() {
            self.shown.put("\n", None);
        }
        let marked = self.rows.last() != Some(&of) && of == Row::Spot(self.mark);
        if marked {
            self.boxes.push(self.shown.text.len());
        }
        let (mark, face) = match marked {
            true => (MARK, Face::RequestKey),
            false => (" ", Face::Prompt),
        };
        self.shown.put(mark, Some(face));
        self.rows.push(of);
    }

    /// Oso's `marks` of a row, a blank and then the others, after its first column. The blank is in
    /// `›`'s face after it, as the arrow drawn there goes into it.
    fn lead(&mut self, marks: &str) {
        let marks = match self.shown.text.ends_with(MARK) {
            true => {
                self.shown.put(" ", Some(Face::RequestKey));
                marks.strip_prefix(' ').unwrap_or(marks)
            }
            false => marks,
        };
        self.shown.put(marks, Some(Face::Prompt));
    }

    /// The blank row before another question.
    fn blank(&mut self) {
        self.shown.put("\n", None);
        self.rows.push(Row::Blank);
    }

    fn put(&mut self, pieces: &[Piece]) {
        for piece in pieces {
            self.shown.put(&piece.text, piece.face);
        }
    }

    /// `rows` after a lead already put on the first and `lead` spaces on each other, of `of`.
    fn rows(&mut self, rows: &[Vec<Piece>], lead: usize, of: Row) {
        for (at, pieces) in rows.iter().enumerate() {
            if at > 0 {
                self.row(of);
                self.shown.put(&" ".repeat(lead - 1), None);
            }
            self.put(pieces);
        }
    }

    fn question(&mut self, picks: &Picks, question: usize) {
        let asked = &picks.asked()[question];
        let of = Row::Question(question);
        self.row(of);
        let mut runs = Vec::new();
        if !asked.header.is_empty() {
            runs.push(Run::theirs(&asked.header, Some(Face::Dim)));
            runs.push(Run::osos("  "));
        }
        runs.push(Run::theirs(&asked.question, None));
        let mut rows = wrap(&runs, 1, 1, self.width);
        if asked.multi {
            let last = rows.last().map_or(0, |row| cells(row)) + 1;
            let note = cells_of(SEVERAL);
            match last + GAP + note <= self.width {
                true => {
                    let gap = self.width - last - note;
                    let row = rows.last_mut().expect("a row at least");
                    row.push(spaces(gap));
                    row.extend(pieces(SEVERAL, Run::osos(SEVERAL)));
                }
                false => rows.extend(wrap(&[Run::osos(SEVERAL)], 1, 1, self.width)),
            }
        }
        self.rows(&rows, 1, of);
        self.others(asked, Of::Question, 3, of);
    }

    /// The fields beside `asked` that are `whose`, each from a row of its own of `of`, after `lead` cells:
    /// its name, then its value, further in where it goes on, and on the next row where it is of several
    /// lines.
    fn others(&mut self, asked: &Choices, whose: Of, lead: usize, of: Row) {
        for (_, other) in asked.others.iter().filter(|(whom, _)| *whom == whose) {
            let Part::Field(name, Shown::Text(value) | Shown::Json(value)) = other else {
                continue;
            };
            let name = body::named(name);
            let apart = if value.contains('\n') { "\n" } else { " " };
            let runs = [
                Run::osos(ALSO),
                Run::theirs(&name, Some(Face::Dim)),
                Run::osos(apart),
                Run::theirs(value, Some(Face::Dim)),
            ];
            self.row(of);
            self.shown.put(&" ".repeat(lead - 1), None);
            let further = lead + 2;
            let rows = wrap(&runs, lead, further, self.width);
            self.rows(&rows, further, of);
        }
    }

    fn options(&mut self, picks: &Picks, question: usize) {
        let asked = &picks.asked()[question];
        // Oso's lead: the mark's column, the box and the number, two blanks between them, as the
        // box drawn as an image takes the first (ADR 0310, as amended).
        let lead = 1 + cells_of(" ☑  1 ");
        let labels: Vec<usize> = (asked.options.iter())
            .map(|(label, _)| one_row(label).unwrap_or(usize::MAX))
            .collect();
        let widest = labels.iter().copied().max().unwrap_or(0);
        let beside = widest <= LABEL_MOST
            && lead + widest + GAP + DESCRIPTION_LEAST <= self.width
            && asked
                .options
                .iter()
                .any(|(_, description)| !description.is_empty());
        for (option, (label, description)) in asked.options.iter().enumerate() {
            let of = Row::Spot(Spot::Option { question, option });
            self.row(of);
            let mark = match (asked.multi, picks.picked(question, option)) {
                (true, true) => '☑',
                (true, false) => '☐',
                (false, true) => '●',
                (false, false) => '○',
            };
            self.boxes.push(self.shown.text.len() + ' '.len_utf8());
            self.lead(&format!(" {mark}  {} ", number(option)));
            let rows = wrap(&[Run::theirs(label, None)], lead, lead, self.width);
            self.rows(&rows, lead, of);
            let described = !description.is_empty();
            let description = [Run::theirs(description, Some(Face::Dim))];
            match beside {
                _ if !described => {}
                true => {
                    let column = lead + widest + GAP;
                    self.shown
                        .put(&" ".repeat(column - lead - labels[option]), None);
                    let rows = wrap(&description, column, column, self.width);
                    self.rows(&rows, column, of);
                }
                false => {
                    self.row(of);
                    self.shown.put(&" ".repeat(lead - 1), None);
                    let rows = wrap(&description, lead, lead, self.width);
                    self.rows(&rows, lead, of);
                }
            }
            self.others(asked, Of::Option(option), lead, of);
        }
        let of = Row::Spot(Spot::Other(question));
        self.row(of);
        self.lead(" ✎    ");
        match picks.own(question) {
            Some(own) => {
                let rows = wrap(&[Run::theirs(own, None)], lead, lead, self.width);
                self.rows(&rows, lead, of);
            }
            None => {
                let says = match asked.options.is_empty() {
                    true => WRITE,
                    false => OTHER,
                };
                let rows = wrap(
                    &[Run::theirs(says, Some(Face::Dim))],
                    lead,
                    lead,
                    self.width,
                );
                self.rows(&rows, lead, of);
            }
        }
        if asked.others.iter().any(|(of, _)| *of == Of::Request) {
            let of = Row::Question(question);
            self.row(of);
            let rows = wrap(&[Run::osos(REQUESTS)], 1, 1, self.width);
            self.rows(&rows, 1, of);
            self.others(asked, Of::Request, 3, of);
        }
    }

    fn send(&mut self, picks: &Picks, says: Says) {
        self.row(Row::Spot(Spot::Send));
        let count = picks.asked().len();
        let answered = picks.answered_count();
        let words = match (says.unread, answered == count) {
            (true, _) => "Send · scroll to read all".to_owned(),
            (false, true) if count == 1 => "Send 1 answer".to_owned(),
            (false, true) => format!("Send {count} answers"),
            (false, false) => format!("Send · {answered} of {count} answered"),
        };
        self.lead(" ↵ ");
        let lead = 1 + cells_of(" ↵ ");
        let rows = wrap(&[Run::osos(&words)], lead, lead, self.width);
        self.rows(&rows, lead, Row::Spot(Spot::Send));
    }
}

/// What stands before the option `option`, from 0, for the digit that picks it: a blank for one that
/// none does.
fn number(option: usize) -> Cow<'static, str> {
    match option < NUMBERED {
        true => Cow::Owned((option + 1).to_string()),
        false => Cow::Borrowed(" "),
    }
}

/// The cells `text` takes as one row, if it has no line break.
fn one_row(text: &str) -> Option<usize> {
    if text.contains('\n') {
        return None;
    }
    Some(
        pieces(text, Run::theirs(text, None))
            .iter()
            .map(|p| p.cells)
            .sum(),
    )
}

fn spaces(count: usize) -> Piece {
    Piece {
        text: " ".repeat(count),
        face: None,
        cells: count,
        space: false,
    }
}

/// The float of `picks`, `width` cells wide.
pub fn float(picks: &Picks, says: Says, width: usize) -> Float {
    let mut writer = Writer {
        shown: Rendered::default(),
        rows: Vec::new(),
        boxes: Vec::new(),
        width,
        mark: picks.spot(),
    };
    for question in 0..picks.asked().len() {
        if question > 0 {
            writer.blank();
        }
        writer.question(picks, question);
        writer.options(picks, question);
    }
    if !picks.sends_on_pick() {
        writer.send(picks, says);
    }
    let mark = Row::Spot(picks.spot());
    let first = writer.rows.iter().position(|&row| row == mark).unwrap_or(0);
    let count = writer.rows.iter().filter(|&&row| row == mark).count();
    Float {
        marked: first..first + count,
        shown: writer.shown,
        rows: writer.rows,
        boxes: writer.boxes,
    }
}

/// The most cells of a question's name in oso's words.
const NAME_CELLS: usize = 32;

/// How oso's words name `asked`, as the prompt for its own words does: its header, else the first
/// line of its text, escaped and cut to [`NAME_CELLS`] cells.
pub fn named(asked: &Choices) -> String {
    let text = match asked.header.trim().is_empty() {
        true => &asked.question,
        false => &asked.header,
    };
    let first = text.lines().map(str::trim).find(|line| !line.is_empty());
    let mut line = String::new();
    for c in first.unwrap_or_default().chars() {
        escape(&mut line, c);
    }
    cut(&line, NAME_CELLS)
}

/// Whether Claude's `text` starts as oso's mark or box does on a row: `›`, `[x]`, `[ ]`.
pub(super) fn osos(text: &str) -> bool {
    let mut chars = text.chars();
    match chars.next() {
        Some('›') => true,
        Some('[') => matches!(chars.next(), Some(' ' | 'x' | 'X')) && chars.next() == Some(']'),
        _ => false,
    }
}

/// `c` as a row shows it: escaped if it would break the row or turn it.
pub(super) fn escape(line: &mut String, c: char) {
    match c {
        '\t' => line.push_str("\\t"),
        '\r' => line.push_str("\\r"),
        c if escaped(c) => {
            let _ = write!(line, "\\u{{{:x}}}", u32::from(c));
        }
        c => line.push(c),
    }
}

/// Whether `c` would break a row, or turn what is around it.
pub(super) fn escaped(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{2028}' | '\u{2029}' | '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}
