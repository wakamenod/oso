//! The rows of a table in another order, or some of them, as a text of their own (ADR 0384, step 7), and where each is in the
//! text it came from.
//!
//! Must not depend on: `buffer`, `editor` or threads: whoever asks runs it off the UI thread, and says when to
//! stop.
//!
//! - The text is read as one piece, its rows found once, and the new text made whole, so that a caller takes in a
//!   finished rope.
//! - What is before the first row that is one of values, the names and a line that names the separator, stays as it is.
//! - A row goes with all its bytes, and its line break, or the text's for a last one with none.
//! - A row's place follows the edits made since, and holds only while the row is the same bytes.

use std::cmp::Ordering;
use std::ops::Range;

use super::order::{Amounts, Column, Direction, Item, Seen, sort_unless, text_of};
use super::{Cells, Form, Separator, Words, value};
use crate::rope::Rope;

/// The longest text listed, in bytes, and so that places fit in 32 bits.
pub const MAX_LISTED: usize = 64 << 20;

/// The most rows that are sorted, as a sort holds some 50 bytes a row while it works. The words of a filter are
/// taken first, so that fewer may be left.
pub const MAX_SORTED: usize = 4_000_000;

/// Why there is no list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotListed {
    /// It was told to stop.
    Stopped,
    /// The text is over [`MAX_LISTED`].
    TooLong,
    /// So many rows, over [`MAX_SORTED`], are to be sorted.
    TooManyRows(usize),
}

impl std::fmt::Display for NotListed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Stopped => f.write_str("Stopped"),
            Self::TooLong => write!(f, "A table of over {} MiB is not listed", MAX_LISTED >> 20),
            Self::TooManyRows(rows) => {
                let (rows, most) = (Grouped(*rows), Grouped(MAX_SORTED));
                write!(
                    f,
                    "{rows} rows are too many to sort; the most is {most}. Filter them first"
                )
            }
        }
    }
}

/// A count with a comma between each three digits.
pub(crate) struct Grouped(pub(crate) usize);

impl std::fmt::Display for Grouped {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            count @ 0..1000 => write!(f, "{count}"),
            count => write!(f, "{},{:03}", Self(count / 1000), count % 1000),
        }
    }
}

/// How many rows are read or written between two looks at whether to stop.
const STRIDE: usize = 1 << 13;

/// What to list.
#[derive(Clone)]
pub struct Wanted {
    pub text: Rope,
    pub form: Form,
    /// Where the first row starts, past blank lines and one that names the separator.
    pub first: usize,
    /// By which columns, from 0, and which way, the one that counts most last; the text's order without.
    pub order: Vec<(usize, Direction)>,
    /// The words that rows are to have, as typed.
    pub words: String,
    /// A place in the text to find again in the list.
    pub at: Option<usize>,
}

/// A row: where it starts in the list and in the text it is from.
type Place = (u32, u32);

/// A table's rows in a text of their own.
pub struct Listed {
    pub text: Rope,
    /// How many rows the table has, those that are not listed too.
    pub of: usize,
    /// Where the place to find is, or the same column in the first row if its row is not listed.
    pub at: Option<usize>,
    rows: Vec<Place>,
    /// Where the last one ends in the list.
    end: u32,
}

impl std::fmt::Debug for Listed {
    /// Leaves out the text and the places.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Listed")
            .field("of", &self.of)
            .finish_non_exhaustive()
    }
}

/// A row of the text, its break left out.
#[derive(Clone, Copy)]
struct Row {
    start: u32,
    end: u32,
}

impl Row {
    fn of(self, text: &str) -> &str {
        &text[self.start as usize..self.end as usize]
    }
}

/// The fields of `row`, each in the row, into `out`.
fn fields_of(row: &str, separator: Separator, out: &mut Vec<Range<usize>>) {
    out.clear();
    out.extend(Cells::new(row.bytes(), 0, separator).map(|cell| cell.range));
}

/// Where the line break at `at` in `text` ends.
fn past_break(text: &str, at: usize) -> usize {
    let rest = &text.as_bytes()[at..];
    at + match rest {
        [b'\r', b'\n', ..] => 2,
        [b'\n', ..] => 1,
        _ => 0,
    }
}

impl Wanted {
    /// The rows as they are wanted.
    ///
    /// # Errors
    ///
    /// There is no list, and why.
    pub fn list(&self, stop: &dyn Fn() -> bool) -> Result<Listed, NotListed> {
        if self.text.len() > MAX_LISTED {
            return Err(NotListed::TooLong);
        }
        let mut text = String::with_capacity(self.text.len());
        self.text.chunks().for_each(|chunk| text.push_str(chunk));
        let separator = self.form.separator;
        let (mut rows, mut names) = (Vec::new(), None);
        let mut row: Option<Row> = None;
        let mut head = self.first;
        for cell in Cells::new(text[self.first..].bytes(), self.first, separator) {
            let (start, end) = (cell.row as u32, cell.range.end as u32);
            match &mut row {
                Some(row) if row.start == start => row.end = end,
                _ => {
                    self.ends(
                        row.replace(Row { start, end }),
                        (&text, &mut names, &mut head),
                        &mut rows,
                    );
                    if rows.len() % STRIDE == 0 && stop() {
                        return Err(NotListed::Stopped);
                    }
                }
            }
        }
        self.ends(row, (&text, &mut names, &mut head), &mut rows);
        let of = rows.len();
        let at = self
            .at
            .and_then(|at| held_by(&text, &rows, (at, separator)));
        let words = Words::read(&self.words, &names.unwrap_or_default());
        if !words.is_empty() {
            rows = filtered(&text, rows, (&words, separator), stop).ok_or(NotListed::Stopped)?;
        }
        if !self.order.is_empty() && rows.len() > MAX_SORTED {
            return Err(NotListed::TooManyRows(rows.len()));
        }
        // Each keeps the order of those before where its values are equal.
        for &(column, direction) in &self.order {
            let by = (column, direction, separator);
            rows = ordered(&text, &rows, by, stop).ok_or(NotListed::Stopped)?;
        }
        let mut listed = written(&text, head, (&rows, of), stop).ok_or(NotListed::Stopped)?;
        listed.at = match (at, self.at) {
            (Some(Held { row, past, column }), _) => match listed.row_of(row as usize) {
                Some(start) => Some(start + past),
                None => listed.field_of_first(column, separator),
            },
            // Among what is before the rows, which is the same there.
            (None, at) => at.filter(|&at| at < head),
        };
        Ok(listed)
    }

    /// Takes in `row`, which is whole: the names of the columns, if it is the first and they are in it, and past
    /// which the rows start at `head`; or one of `rows`.
    fn ends(
        &self,
        row: Option<Row>,
        (text, names, head): (&str, &mut Option<Vec<String>>, &mut usize),
        rows: &mut Vec<Row>,
    ) {
        let Some(row) = row else {
            return;
        };
        if !self.form.header || names.is_some() {
            rows.push(row);
            return;
        }
        let mut fields = Vec::new();
        fields_of(row.of(text), self.form.separator, &mut fields);
        let name = |field: &Range<usize>| value(&row.of(text)[field.clone()]).trim().to_owned();
        *names = Some(fields.iter().map(name).collect());
        *head = past_break(text, row.end as usize);
    }
}

/// A place in a row: where that starts, how far past it the place is, and in which field.
struct Held {
    row: u32,
    past: usize,
    column: usize,
}

/// Which of `rows`, all of them in the text's order, holds `at`.
fn held_by(text: &str, rows: &[Row], (at, separator): (usize, Separator)) -> Option<Held> {
    let after = rows.partition_point(|row| row.start as usize <= at);
    let row = rows[after.checked_sub(1)?];
    let past = at - row.start as usize;
    let fields = Cells::new(row.of(text).bytes(), 0, separator);
    (at <= row.end as usize).then(|| Held {
        row: row.start,
        past,
        column: fields.take_while(|cell| cell.range.end < past).count(),
    })
}

/// Those of `rows` that have all of `words`.
fn filtered(
    text: &str,
    rows: Vec<Row>,
    (words, separator): (&Words, Separator),
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Row>> {
    let mut amounts = Amounts::default();
    let mut fields = Vec::new();
    let mut each = |row: Row, take: &mut dyn FnMut(&[&str])| {
        let row = row.of(text);
        fields_of(row, separator, &mut fields);
        if row.contains('"') {
            let values: Vec<String> = fields
                .iter()
                .map(|field| value(&row[field.clone()]))
                .collect();
            let values: Vec<&str> = values.iter().map(String::as_str).collect();
            take(&values);
        } else {
            let values: Vec<&str> = fields.iter().map(|field| &row[field.clone()]).collect();
            take(&values);
        }
    };
    if words.asks_amounts() {
        for (at, row) in rows.iter().enumerate() {
            if at % STRIDE == 0 && stop() {
                return None;
            }
            each(*row, &mut |values| amounts.take(values, separator));
        }
        amounts.settle(separator);
    }
    let mut kept = Vec::new();
    for (at, row) in rows.into_iter().enumerate() {
        if at % STRIDE == 0 && stop() {
            return None;
        }
        each(row, &mut |values| {
            if words.take(values, &amounts) {
                kept.push(row);
            }
        });
    }
    Some(kept)
}

/// `rows` by the values of a column, those with none last, as they were.
fn ordered(
    text: &str,
    rows: &[Row],
    (column, direction, separator): (usize, Direction, Separator),
    stop: &dyn Fn() -> bool,
) -> Option<Vec<Row>> {
    // Where the column's field is in each row's text.
    let mut fields: Vec<Range<u32>> = Vec::with_capacity(rows.len());
    let (mut seen, mut room) = (Seen::default(), String::new());
    for (at, row) in rows.iter().enumerate() {
        if at % STRIDE == 0 && stop() {
            return None;
        }
        let line = row.of(text);
        let field = Cells::new(line.bytes(), 0, separator).nth(column);
        let field = field.map_or(0..0, |cell| cell.range);
        seen.take(text_of(&line[field.clone()], &mut room), separator);
        fields.push(row.start + field.start as u32..row.start + field.end as u32);
    }
    let mut values = Column::new(seen.kind(separator), separator);
    let (mut items, mut empty) = (Vec::with_capacity(rows.len()), Vec::new());
    for (at, field) in fields.iter().enumerate() {
        if at % STRIDE == 0 && stop() {
            return None;
        }
        let field = &text[field.start as usize..field.end as usize];
        match values.item(at as u32, text_of(field, &mut room)) {
            Some(item) => items.push(item),
            None => empty.push(rows[at]),
        }
    }
    drop(fields);
    let compare = |a: &Item, b: &Item| -> Ordering {
        match direction {
            Direction::Up => values.compare(a, b),
            Direction::Down => values.compare(b, a),
        }
    };
    if !sort_unless(&mut items, compare, stop) {
        return None;
    }
    let ordered = items.iter().map(|item| rows[item.row as usize]);
    Some(ordered.chain(empty).collect())
}

/// The text of what is before `head` and of `rows`, and where each is.
fn written(
    text: &str,
    head: usize,
    (rows, of): (&[Row], usize),
    stop: &dyn Fn() -> bool,
) -> Option<Listed> {
    let ending = match text.split_once('\n') {
        Some((before, _)) if before.ends_with('\r') => "\r\n",
        _ => "\n",
    };
    let bytes: usize = rows
        .iter()
        .map(|row| (row.end - row.start) as usize + 2)
        .sum();
    let mut out = String::with_capacity(head + bytes + 2);
    out.push_str(&text[..head]);
    if head > 0 && !out.ends_with('\n') {
        out.push_str(ending);
    }
    let mut places = Vec::with_capacity(rows.len());
    for (at, row) in rows.iter().enumerate() {
        if at % STRIDE == 0 && stop() {
            return None;
        }
        places.push((u32::try_from(out.len()).ok()?, row.start));
        out.push_str(row.of(text));
        let end = row.end as usize;
        match past_break(text, end) {
            past if past > end => out.push_str(&text[end..past]),
            _ => out.push_str(ending),
        }
    }
    Some(Listed {
        end: u32::try_from(out.len()).ok()?,
        text: Rope::from(out.as_str()),
        of,
        at: None,
        rows: places,
    })
}

impl Listed {
    /// How many rows it has.
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// Where its rows start: what is before, the names among it, is as the text has it.
    pub fn head(&self) -> usize {
        self.rows.first().map_or(self.end, |&(start, _)| start) as usize
    }

    /// The row that holds `offset` of the list: where it is there, its line break left out, and where it starts
    /// in the text it is from. None before the first and past the last.
    pub fn row_at(&self, offset: usize) -> Option<(Range<usize>, usize)> {
        let after = self
            .rows
            .partition_point(|&(start, _)| start as usize <= offset);
        let at = after.checked_sub(1)?;
        let next = self.rows.get(after).map_or(self.end, |&(start, _)| start) as usize;
        if offset >= next {
            return None;
        }
        let (start, from) = self.rows[at];
        let mut end = next;
        for byte in [b'\n', b'\r'] {
            if end > start as usize && self.text.byte_at(end - 1) == Some(byte) {
                end -= 1;
            }
        }
        Some((start as usize..end, from as usize))
    }

    /// Where the field `column` of the first row starts, or that row with fewer.
    fn field_of_first(&self, column: usize, separator: Separator) -> Option<usize> {
        let (row, _) = self.row_at(self.head())?;
        let bytes = self.text.chunks_in_range(row.clone()).flat_map(str::bytes);
        let field = Cells::new(bytes, row.start, separator).nth(column);
        Some(field.map_or(row.start, |cell| cell.range.start))
    }

    /// Where the list has the row that starts at `from` in the text it is from.
    fn row_of(&self, from: usize) -> Option<usize> {
        let found = self
            .rows
            .iter()
            .find(|&&(_, start)| start as usize == from)?;
        Some(found.0 as usize)
    }
}

/// Whether `text` has at `at` a row that is the same bytes as the one at `row` of `list`.
pub fn is_same_row(text: &Rope, at: usize, (list, row): (&Rope, Range<usize>)) -> bool {
    let end = at + row.len();
    let starts = at == 0 || text.byte_at(at - 1) == Some(b'\n');
    let ends = end == text.len() || matches!(text.byte_at(end), Some(b'\n' | b'\r'));
    if end > text.len() || !starts || !ends {
        return false;
    }
    let bytes = |rope: &Rope, range| -> Vec<u8> {
        let chunks = rope.chunks_in_range(range);
        chunks.flat_map(str::bytes).collect()
    };
    bytes(text, at..end) == bytes(list, row)
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
