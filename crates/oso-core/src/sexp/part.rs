//! Which part of a file of several languages a place is in, each read with its own language's table: a
//! Vue component's template, script or style (ADR 0367), PHP and the HTML around it (`php`), a piece of
//! a Blade template (`blade`), or the code or the prose of a literate Haskell file (ADR 0375).
//!
//! Must not depend on: `editor`, `window` or `command`; it reads a display snapshot backward.
//!
//! In a component a part starts and ends at a tag at a line's start, as components are written: the nearest such tag
//! before a place says what the place is in. A line that starts with one is the template's, as all is
//! that no script or style holds. One that ends on the line it starts on holds no other line. A tag of the parts that is indented is the template's own.

mod blade;
mod php;

pub(super) use blade::{Mark, marks};

use super::{ScanError, Syntax, Table, charge};
use crate::display_map::{DisplaySnapshot, TabPoint};
use crate::literate;
use crate::motion::WalkBudget;
use crate::sum_tree::Bias;
use crate::vue::{self, Block, NAME_MAX};

/// The furthest back the start of a part is looked for.
const LOOKBACK: usize = 2 << 20;

/// How many bytes looked at cost as one read as expressions, at about 10 ns: a piece with no `<` is
/// passed with one search, at under 0.1 ns a byte, so that many cursors in one long script each find
/// their part.
const SHARE: usize = 64;

/// The tags that start and end the parts of a file, each at a line's start.
#[derive(Clone, Copy)]
struct Tags {
    /// The byte each starts with.
    first: u8,
    /// What a tag starts, by the bytes behind that one, if they are a tag's.
    table_after: fn(&[u8]) -> Option<Table>,
}

const VUE: Tags = Tags {
    first: b'<',
    table_after,
};

const LITERATE: Tags = Tags {
    first: b'\\',
    table_after: |name| {
        let is = |tag: &str| name.starts_with(&tag.as_bytes()[1..]);
        if is(literate::BEGIN) {
            Some(Table::Haskell)
        } else {
            is(literate::END).then_some(Table::Fundamental)
        }
    },
};

/// How many bytes behind a tag's first one tell it.
const NAME: usize = if literate::BEGIN.len() > NAME_MAX {
    literate::BEGIN.len()
} else {
    NAME_MAX
};

/// What a line that starts with `<` and then `name` starts, or ends if it is `/`, if it is a tag of
/// the parts.
fn table_after(name: &[u8]) -> Option<Table> {
    let (block, ends) = vue::tag_at(name)?;
    Some(match block {
        Block::Script if !ends => Table::Script,
        Block::Style if !ends => Table::Css,
        _ => Table::Html,
    })
}

/// The table of the part whose start tag is at `at`, which `table` is by its name: HTML's if it ends on that line, so
/// that what follows is not in it, and SCSS's for a style in that.
fn table_of(display: &DisplaySnapshot, at: usize, table: Table) -> Table {
    let mut tag = String::with_capacity(vue::MOST_LINE);
    for piece in display.text_in(at..display.len()) {
        tag.push_str(piece);
        if tag.len() >= vue::MOST_LINE {
            break;
        }
    }
    if vue::ends_on_its_line(tag.as_bytes()).is_some() {
        Table::Html
    } else if table == Table::Css && vue::starts_scss(&tag) {
        Table::Scss
    } else {
        table
    }
}

/// The nearest tag of the parts at a line's start before `end`, with the table its part is read by:
/// `None` if there is none after `floor`, a line's start.
fn tag_before(
    tags: Tags,
    display: &DisplaySnapshot,
    end: usize,
    floor: usize,
    budget: &mut WalkBudget,
) -> Result<Option<(usize, Table)>, ScanError> {
    // The first bytes of what follows the piece at hand.
    let mut next: Vec<u8> = Vec::with_capacity(2 * NAME);
    // The tag at the start of the piece after this one, if a line starts there.
    let mut edge = None;
    let mut at = end;
    for piece in display.text_before(end) {
        let bytes = piece.as_bytes();
        if bytes.is_empty() {
            continue;
        }
        if let Some(table) = edge.take()
            && bytes.last() == Some(&b'\n')
        {
            return Ok(Some((at, table)));
        }
        if at <= floor {
            return Ok(None);
        }
        if end - at > LOOKBACK {
            // The command stops there, whatever it had left to read.
            charge(budget, usize::MAX)?;
        }
        charge(budget, bytes.len().div_ceil(SHARE))?;
        at -= bytes.len();
        let mut upto = if bytes.contains(&tags.first) {
            bytes.len()
        } else {
            0
        };
        while let Some(found) = bytes[..upto].iter().rposition(|&b| b == tags.first) {
            upto = found;
            let starts_line = found.checked_sub(1).map(|before| bytes[before] == b'\n');
            if starts_line == Some(false) {
                continue;
            }
            let mut name = [0; NAME];
            let mut len = 0;
            for &b in bytes[found + 1..].iter().chain(&next).take(NAME) {
                name[len] = b;
                len += 1;
            }
            let Some(table) = (tags.table_after)(&name[..len]) else {
                continue;
            };
            if starts_line.is_none() {
                edge = Some(table);
                break;
            }
            return Ok(Some((at + found, table)));
        }
        let mut start: Vec<u8> = bytes[..bytes.len().min(NAME)].to_vec();
        start.extend(next.iter().take(NAME - start.len()));
        next = start;
    }
    // The text starts with it.
    Ok(edge.map(|table| (0, table)))
}

/// What a command at many places has read of a file's parts, so that places asked in order
/// read the text once between them, within a budget apart from what the expressions there take.
#[derive(Debug)]
pub(crate) struct Parts {
    /// Up to where the text was read, in a component a line's start, and the nearest tag before it.
    read: Option<(usize, Option<(usize, Table)>)>,
    /// A Blade template's pieces, once read.
    blade: Option<Vec<crate::blade::Piece>>,
    budget: WalkBudget,
}

impl Parts {
    /// For one command.
    pub(crate) fn new() -> Self {
        Self {
            read: None,
            blade: None,
            budget: WalkBudget::new(),
        }
    }

    /// Whether a part was too far to find, so that what followed from it is not known.
    pub(crate) fn is_spent(&self) -> bool {
        self.budget.is_spent()
    }

    /// Where the line that holds `offset` starts, and the nearest of `tags` before its end.
    fn tag(
        &mut self,
        tags: Tags,
        display: &DisplaySnapshot,
        offset: usize,
    ) -> Result<(usize, Option<(usize, Table)>), ScanError> {
        let budget = &mut self.budget;
        let row = display.buffer_point(offset).row;
        // Past the last row it is the buffer's end.
        let start_of = |row| display.buffer_point_to_offset(TabPoint::new(row, 0), Bias::Left);
        let (line, end) = (start_of(row), start_of(row + 1));
        let tag = match self.read {
            Some((upto, tag)) if upto <= end => {
                tag_before(tags, display, end, upto, budget)?.or(tag)
            }
            _ => tag_before(tags, display, end, 0, budget)?,
        };
        self.read = Some((end, tag));
        Ok((line, tag))
    }

    /// The table of the part of a literate file that holds `offset`: Haskell's on a line with a `>` and in a
    /// `\begin{code}` block, and Fundamental's for prose and the lines of the marks.
    fn literate(&mut self, display: &DisplaySnapshot, offset: usize) -> Result<Table, ScanError> {
        let row = display.buffer_point(offset).row;
        let line = display.buffer_point_to_offset(TabPoint::new(row, 0), Bias::Left);
        let first = display.text_in(line..display.len().min(line + 1)).next();
        if first.is_some_and(|text| text.starts_with('>')) {
            return Ok(Table::Haskell);
        }
        let (line, tag) = self.tag(LITERATE, display, offset)?;
        Ok(match tag {
            Some((at, table)) if at < line => table,
            _ => Table::Fundamental,
        })
    }

    /// The table of the part of a component that holds `offset`.
    fn vue(&mut self, display: &DisplaySnapshot, offset: usize) -> Result<Table, ScanError> {
        let (line, tag) = self.tag(VUE, display, offset)?;
        let tag = match tag {
            Some((at, table @ (Table::Script | Table::Css))) => {
                Some((at, table_of(display, at, table)))
            }
            tag => tag,
        };
        Ok(match tag {
            Some((at, table)) if at < line => table,
            _ => Table::Html,
        })
    }
}

impl<'a> Syntax<'a> {
    /// The same text, read with the table of the part that holds `offset`: in a Vue component the
    /// template's, a script's or a style's (ADR 0367), in PHP its own or HTML's (ADR 0366), in a Blade
    /// template PHP's, no further than the piece that holds it, or HTML's (ADR 0372), in a literate file Haskell's or
    /// Fundamental's (ADR 0375), and in any other text its own.
    ///
    /// # Errors
    ///
    /// [`ScanError::TooFar`] if the part starts further back than is read, or past `budget`.
    pub(crate) fn at(
        &self,
        offset: usize,
        budget: &mut WalkBudget,
    ) -> Result<Syntax<'a>, ScanError> {
        let mut parts = Parts {
            read: None,
            blade: None,
            budget: *budget,
        };
        let read = self.at_with(offset, &mut parts);
        *budget = parts.budget;
        read
    }

    /// [`Syntax::at`], for a command at many places, which keeps `parts` between them.
    pub(crate) fn at_with(
        &self,
        offset: usize,
        parts: &mut Parts,
    ) -> Result<Syntax<'a>, ScanError> {
        let table = match self.table {
            Table::Vue => parts.vue(self.display, offset)?,
            Table::Literate => parts.literate(self.display, offset)?,
            // The PHP of a piece of a template is read as far as that.
            Table::Php if self.within.is_some() => return Ok(*self),
            Table::Php => parts.php(self.display, offset)?,
            Table::Blade => return parts.blade(self, offset),
            _ => return Ok(*self),
        };
        Ok(Self { table, ..*self })
    }

    /// Whether `other` reads the same part of the text: the same piece of a Blade template, or its HTML.
    pub(crate) fn same_part(&self, other: &Self) -> bool {
        self.table == other.table && self.within == other.within
    }

    /// The table the text is read with.
    pub(crate) fn table(&self) -> Table {
        self.table
    }
}

#[cfg(test)]
mod tests;
