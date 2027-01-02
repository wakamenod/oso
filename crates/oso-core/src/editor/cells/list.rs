//! A table's rows in another order, or some of them, in a buffer of their own, `*Table: NAME*` (ADR 0384, step 7):
//! what is asked of it, what it shows, and the way back to a row of the table.
//!
//! Must not depend on: `command` or `keymap`, or threads: the host runs each [`ListAsk`] on one, and gives back what
//! came of it.
//!
//! - A table has one list. It is read-only, and the table's text never changes by it.
//! - **Every list is made from the text as it was read,** which shares its memory with the table's. So sorting and
//!   filtering a list again goes by the same rows, until it is told to read the table anew.
//! - A row leads back through the edits made to the table since, and only while it is the same bytes there. After a
//!   reload from disk, or very many edits, none does.
//! - What a list shows stays until what was asked for is there. Where nothing comes of the first, it goes again.
//! - A list takes what keeps its table from agents. Its name has the table's alone, none of the text.

mod query;

use std::fmt;
use std::sync::Arc;

use self::query::{Query, Read};
use crate::buffer::{Buffer, BufferId, ListRows};
use crate::csv::{Direction, Grouped, Listed, NotListed, Wanted, is_same_row};
use crate::decode::FileInfo;
use crate::display_map::TabWidth;
use crate::editor::Editor;
use crate::load::{Change, LoadSnapshot, Reloaded};
use crate::selection::{OffsetEdit, SelectionSet};
use crate::sum_tree::Bias;
use crate::window::Scroll;

/// The most characters of the words in what the header says.
const WORDS_CHARS: usize = 24;

/// Why no list was made, or no row was gone to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListFailed {
    /// The buffer is read in no columns.
    NoColumns,
    /// Its file is still loading.
    Loading,
    /// The cursor is in no column.
    NoField,
    /// No words were given, and there are none to take away.
    NoWords,
    /// The selected buffer is no list.
    NoList,
    /// The cursor is on no row.
    NoRow,
    /// The row is not in the table as it was.
    Changed,
    /// The table was read again since, or edited too often to follow.
    ReadAgain,
    /// The table's buffer was killed.
    Closed,
}

impl fmt::Display for ListFailed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NoColumns => "This buffer is read in no columns",
            Self::Loading => "The file is still loading",
            Self::NoField => "Point is in no field",
            Self::NoWords => "No words to look for",
            Self::NoList => "Not in a list of a table's rows",
            Self::NoRow => "No row here",
            Self::Changed => "That row changed in its table; g lists the rows as they are now",
            Self::ReadAgain => "The table was read again; g lists the rows as they are now",
            Self::Closed => "The table's buffer is closed",
        })
    }
}

/// What a list shows or is to show.
struct Look {
    read: Read,
    query: Query,
}

struct List {
    buffer: BufferId,
    source: BufferId,
    /// None until the first rows are there.
    shown: Option<Look>,
    /// What the host works on.
    asked: Option<Look>,
}

/// The lists, and what the host is to do for them.
#[derive(Default)]
pub(in crate::editor) struct TableLists {
    lists: Vec<List>,
    asks: Vec<(BufferId, Option<ListAsk>)>,
}

/// A list to make, which reads a whole table: not on the UI thread.
pub struct ListAsk {
    wanted: Wanted,
    tab_width: TabWidth,
    info: FileInfo,
}

/// The rows of a list, with all that a buffer needs to show them.
pub struct TableRows {
    listed: Listed,
    snapshot: LoadSnapshot,
}

impl ListAsk {
    /// Makes it.
    ///
    /// # Errors
    ///
    /// There is none, and why. Once `stop` says so, that it was stopped.
    pub fn run(&self, stop: &dyn Fn() -> bool) -> Result<TableRows, NotListed> {
        let listed = self.wanted.list(stop)?;
        let snapshot = LoadSnapshot::of_text(listed.text.clone(), self.tab_width, self.info);
        Ok(TableRows { listed, snapshot })
    }
}

impl fmt::Debug for TableRows {
    /// Leaves out the text.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("TableRows").finish_non_exhaustive()
    }
}

impl TableLists {
    fn get(&self, buffer: BufferId) -> Option<&List> {
        self.lists.iter().find(|list| list.buffer == buffer)
    }

    fn of(&mut self, buffer: BufferId) -> Option<&mut List> {
        self.lists.iter_mut().find(|list| list.buffer == buffer)
    }
}

impl Editor {
    /// Lists the rows of the table in the selected window by the column at the cursor, from the lowest value up. In a
    /// list, sorts it so; by the column it is sorted by, the other way round, and then not at all.
    ///
    /// # Errors
    ///
    /// Nothing is listed, and why.
    pub fn sort_rows(&mut self) -> Result<(), ListFailed> {
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let list = buffer.is_table_list();
        buffer.columns().ok_or(ListFailed::NoColumns)?;
        let cell = buffer.cell_at(cursor).ok_or(ListFailed::NoField)?;
        let mut query = if list {
            self.query_here()?
        } else {
            Query::default()
        };
        query.sort_by(cell.column);
        self.ask_here(query, false)
    }

    /// Lists the rows of the table in the selected window that have `words`. In a list, those of its rows that do, or
    /// with no words, all of the table's again.
    ///
    /// # Errors
    ///
    /// Nothing is listed, and why.
    pub fn filter_rows(&mut self, words: &str) -> Result<(), ListFailed> {
        let list = self.current().1.is_table_list();
        let mut query = if list {
            self.query_here()?
        } else {
            Query::default()
        };
        match words.trim() {
            "" if query.words.is_empty() => return Err(ListFailed::NoWords),
            "" => query.words.clear(),
            words if query.words.is_empty() => query.words.push_str(words),
            words => {
                query.words.push(' ');
                query.words.push_str(words);
            }
        }
        self.ask_here(query, false)
    }

    /// Reads the table of the selected list anew, and lists its rows as before.
    ///
    /// # Errors
    ///
    /// Nothing is listed, and why.
    pub fn list_rows_again(&mut self) -> Result<(), ListFailed> {
        let query = self.query_here()?;
        self.ask_here(query, true)
    }

    /// Goes from the row at the cursor of the selected list to that row in its table, at the same place in it.
    ///
    /// # Errors
    ///
    /// The window stays as it is, and why.
    pub fn visit_row(&mut self) -> Result<(), ListFailed> {
        let (window, buffer) = self.current();
        let cursor = window.selections.primary().cursor;
        let rows = buffer.list_rows().ok_or(ListFailed::NoList)?;
        let list = self.derived.lists.get(window.buffer());
        let list = list.ok_or(ListFailed::NoList)?;
        let table = self.buffer(list.source).ok_or(ListFailed::Closed)?;
        let read = &list.shown.as_ref().ok_or(ListFailed::NoRow)?.read;
        let to = match rows.listed.row_at(cursor) {
            Some((row, from)) => {
                let past = cursor.min(row.end) - row.start;
                let at = read.now(from).ok_or(ListFailed::ReadAgain)?;
                if !is_same_row(table.text(), at, (&rows.listed.text, row)) {
                    return Err(ListFailed::Changed);
                }
                at + past
            }
            // Among the names, which are where the table has them.
            None if cursor < rows.listed.head() => read.now(cursor).ok_or(ListFailed::ReadAgain)?,
            None => return Err(ListFailed::NoRow),
        };
        let source = list.source;
        self.show(source);
        let to = (self.current().1.text()).clip_offset(to, Bias::Left);
        self.windows[self.selected].selections = SelectionSet::new(to);
        Ok(())
    }

    /// Stops the work on the selected list, which shows what it showed. Whether there was any.
    pub fn stop_listing(&mut self) -> bool {
        let id = self.current().0.buffer();
        let stopped = self
            .derived
            .lists
            .of(id)
            .is_some_and(|list| list.asked.is_some());
        if stopped {
            self.derived.lists.asks.push((id, None));
            self.not_listed(id);
        }
        stopped
    }

    /// What the host is to do for the lists, by their buffers: to make one, in place of what it makes for it, or
    /// with none, to stop.
    pub fn take_list_asks(&mut self) -> Vec<(BufferId, Option<ListAsk>)> {
        let lists = std::mem::take(&mut self.derived.lists.lists);
        for list in lists {
            if self.buffer(list.buffer).is_some() {
                self.derived.lists.lists.push(list);
            } else {
                self.derived.lists.asks.push((list.buffer, None));
                self.free_looks([list.shown, list.asked]);
            }
        }
        std::mem::take(&mut self.derived.lists.asks)
    }

    /// The buffers of the lists.
    pub fn table_lists(&self) -> impl Iterator<Item = BufferId> {
        self.derived.lists.lists.iter().map(|list| list.buffer)
    }

    /// Shows what came of the last that was asked of the list in `buffer`: its rows, with the cursor where its row went,
    /// or why there are none.
    pub fn rows_listed(&mut self, buffer: BufferId, rows: Result<TableRows, NotListed>) {
        let lists = &mut self.derived.lists;
        let asked = lists.of(buffer).and_then(|list| list.asked.take());
        let rows = match (asked, rows) {
            (None, rows) => {
                return self.free_on_the_worker(Box::new(rows.ok().map(|it| it.listed)));
            }
            (Some(asked), Ok(rows)) => (asked, rows),
            (Some(asked), Err(why)) => {
                self.free_looks([Some(asked), None]);
                self.not_listed(buffer);
                return self.error(why.to_string());
            }
        };
        self.put_rows(buffer, rows);
    }

    /// The table `buffer` was edited, by `steps`, or has another text whose edits are not known.
    pub(in crate::editor) fn lists_follow(
        &mut self,
        buffer: BufferId,
        steps: Option<&[Vec<OffsetEdit>]>,
    ) {
        let lists = self.derived.lists.lists.iter_mut();
        let mut first = Vec::new();
        for list in lists.filter(|list| list.source == buffer) {
            let was = list
                .shown
                .as_ref()
                .is_some_and(|look| look.read.is_changed());
            for look in [&mut list.shown, &mut list.asked].into_iter().flatten() {
                look.read.follow(steps);
            }
            first.extend((!was).then_some(list.buffer));
        }
        for list in first {
            self.note_list(list);
        }
    }

    /// What the selected list shows, or is to show if it is at work.
    fn query_here(&mut self) -> Result<Query, ListFailed> {
        let id = self.current().0.buffer();
        let list = self.derived.lists.of(id).ok_or(ListFailed::NoList)?;
        let look = list.asked.as_ref().or(list.shown.as_ref());
        Ok(look.map(|look| look.query.clone()).unwrap_or_default())
    }

    /// Asks the host for the rows of `query` in the list of the selected buffer, a table or its list, and shows it; from
    /// the table's text as it is now if `anew`, or if there is no list yet.
    fn ask_here(&mut self, query: Query, anew: bool) -> Result<(), ListFailed> {
        let (window, buffer) = self.current();
        let (here, cursor) = (window.buffer(), window.selections.primary().cursor);
        let (list, read, at) = if let Some(rows) = buffer.list_rows() {
            let at = match rows.listed.row_at(cursor) {
                Some((row, from)) => Some(from + cursor.min(row.end) - row.start),
                None => (cursor < rows.listed.head()).then_some(cursor),
            };
            let list = self.derived.lists.get(here);
            let list = list.ok_or(ListFailed::NoList)?;
            let held = &list.shown.as_ref().ok_or(ListFailed::NoList)?.read;
            if anew {
                let table = self.buffer(list.source).ok_or(ListFailed::Closed)?;
                let at = at.and_then(|at| held.now(at));
                (here, Read::of(table)?, at)
            } else {
                // What is being read anew is what it goes by from now on.
                let asked = list.asked.as_ref().map(|look| &look.read);
                let newer = asked.filter(|read| read.count < held.count);
                let at = match newer {
                    Some(_) => at.and_then(|at| held.now(at)),
                    None => at,
                };
                (here, newer.unwrap_or(held).again(), at)
            }
        } else if buffer.is_table_list() {
            // Its first rows are on their way: the same text, by what is asked now.
            let asked = self
                .derived
                .lists
                .of(here)
                .and_then(|list| list.asked.as_ref());
            let read = asked.ok_or(ListFailed::NoList)?.read.again();
            (here, read, None)
        } else {
            if buffer.is_internal() {
                return Err(ListFailed::NoColumns);
            }
            let read = Read::of(buffer)?;
            (self.list_of_table(here, &read), read, Some(cursor))
        };
        self.protect_list(list);
        self.ask_for(list, Look { read, query }, at);
        self.show(list);
        Ok(())
    }

    /// The list of the table in `source`, an empty one if it has none yet.
    fn list_of_table(&mut self, source: BufferId, read: &Read) -> BufferId {
        let mut lists = self.derived.lists.lists.iter();
        let old = lists.find(|it| it.source == source && self.buffer(it.buffer).is_some());
        if let Some(list) = old {
            return list.buffer;
        }
        let table = self.current().1;
        let name = self.unique_name(&format!("*Table: {}*", table.name()));
        let list = Buffer::list_of(name, table, read.form);
        let buffer = self.add_buffer(list);
        self.derived.lists.lists.push(List {
            buffer,
            source,
            shown: None,
            asked: None,
        });
        buffer
    }

    /// Keeps the list in `buffer` from agents as its table is, which may be so only since it was listed.
    fn protect_list(&mut self, buffer: BufferId) {
        let source = self.derived.lists.get(buffer).map(|list| list.source);
        let Some(table) = source.and_then(|source| self.buffer(source)) else {
            return;
        };
        let (withheld, kept) = (
            table.withheld_from_agents(),
            table.kept_from_agent_changes(),
        );
        if let Some(list) = self.buffer_mut(buffer) {
            if withheld {
                list.withhold_from_agents();
            }
            if kept {
                list.keep_from_agent_changes();
            }
        }
    }

    /// Asks the host for `look` in the list in `buffer`, with the place `at` of its text under the cursor.
    fn ask_for(&mut self, buffer: BufferId, look: Look, at: Option<usize>) {
        let Some(shown) = self.buffer(buffer) else {
            return;
        };
        let source = self.derived.lists.get(buffer).map(|list| list.source);
        let info = source
            .and_then(|source| self.buffer(source))
            .unwrap_or(shown)
            .file_info();
        let ask = ListAsk {
            wanted: Wanted {
                text: look.read.text.clone(),
                form: look.read.form,
                first: Buffer::first_row_of(&look.read.text),
                order: look.query.order.clone(),
                words: look.query.words.clone(),
                at,
            },
            tab_width: shown.tab_width(),
            info,
        };
        let lists = &mut self.derived.lists;
        lists.asks.push((buffer, Some(ask)));
        let old = lists.of(buffer).and_then(|list| list.asked.replace(look));
        self.free_looks([old, None]);
        self.note_list(buffer);
    }

    /// Nothing came of what was asked of the list in `buffer`: it shows what it did, or if that is nothing, goes.
    fn not_listed(&mut self, buffer: BufferId) {
        let Some(list) = self.derived.lists.of(buffer) else {
            return;
        };
        let asked = list.asked.take();
        let (empty, source) = (list.shown.is_none(), list.source);
        self.free_looks([asked, None]);
        if empty {
            if self.window().buffer() == buffer {
                self.show(source);
            }
            return self.kill_buffer(buffer);
        }
        self.note_list(buffer);
    }

    /// Puts `rows` in the list in `buffer`, which `look` asked for.
    fn put_rows(&mut self, buffer: BufferId, (look, rows): (Look, TableRows)) {
        let TableRows { listed, snapshot } = rows;
        let found = listed.len() > 0;
        let to = listed
            .at
            .unwrap_or_else(|| listed.head().min(listed.text.len()));
        let sorted = look.query.order.last().copied();
        let old = self
            .buffer(buffer)
            .map(|old| (old.text().clone(), old.display().clone()));
        let change = Change {
            start: 0,
            old_end: old.as_ref().map_or(0, |(text, _)| text.len()),
            new_end: listed.text.len(),
        };
        let text = Reloaded {
            snapshot,
            change: Some(change),
        };
        // How far to the side each window is, as the columns stay where they are.
        let sides: Vec<(usize, usize)> = (self.windows.iter().enumerate())
            .filter(|(_, window)| window.buffer() == buffer)
            .map(|(index, window)| (index, window.scroll().left))
            .collect();
        let left = self.set_internal_reloaded(buffer, text);
        let rows = Arc::new(ListRows {
            listed,
            source: look.read.text.clone(),
        });
        let source = self.derived.lists.of(buffer).map(|list| list.source);
        let widths = (source.and_then(|source| self.buffer(source)))
            .filter(|table| table.columns() == Some(look.read.form))
            .and_then(Buffer::widths);
        let form = look.read.form;
        let before = self.buffer_mut(buffer).and_then(|list| {
            list.read_list_as(form);
            if let Some(widths) = widths {
                list.take_widths(widths);
            }
            list.set_list_rows(rows, sorted)
        });
        self.free_on_the_worker(Box::new((left, old, before)));
        let shown = self
            .derived
            .lists
            .of(buffer)
            .and_then(|list| list.shown.replace(look));
        self.free_looks([shown, None]);
        let display = self.buffer(buffer).map(Buffer::drawn);
        for (index, left) in sides {
            if let Some(display) = &display {
                let scroll = Scroll { start: 0, left };
                self.windows[index].restore_positions(SelectionSet::new(to), scroll, display);
            }
        }
        self.note_list(buffer);
        // Where its columns are to show, and then the cursor in them.
        self.line_up_tables();
        self.follow_buffer_windows(buffer);
        if !found && self.window().buffer() == buffer {
            self.message("No row has these words");
        }
    }

    /// Frees texts that no list goes by any more, which may be large.
    fn free_looks(&mut self, looks: [Option<Look>; 2]) {
        for look in looks.into_iter().flatten() {
            self.free_on_the_worker(Box::new(look.read));
        }
    }

    /// Writes what the header says of the list in `buffer`: by which columns it is sorted, its words, how many rows it
    /// has, and that it is at work or that its table changed.
    fn note_list(&mut self, buffer: BufferId) {
        let Some(shown) = self.buffer(buffer) else {
            return;
        };
        let Some(list) = self.derived.lists.get(buffer) else {
            return;
        };
        let mut note = Vec::new();
        if let Some(look) = &list.shown {
            let by: Vec<String> = (look.query.order.iter().rev())
                .map(|&(column, direction)| {
                    let arrow = match direction {
                        Direction::Up => '↑',
                        Direction::Down => '↓',
                    };
                    let name = shown.column_name(column);
                    let name = name.unwrap_or_else(|| format!("column {}", column + 1));
                    format!("{name} {arrow}")
                })
                .collect();
            note.extend((!by.is_empty()).then(|| by.join(", ")));
            note.extend((!look.query.words.is_empty()).then(|| cut(&look.query.words)));
            if let Some(rows) = shown.list_rows() {
                note.push(counted(rows.listed.len(), rows.listed.of));
            }
        }
        if list.asked.is_some() {
            note.push("listing…".to_owned());
        } else if list
            .shown
            .as_ref()
            .is_some_and(|look| look.read.is_changed())
        {
            note.push("the table changed, g".to_owned());
        }
        self.set_mode_note(buffer, note.join(" · "));
    }
}

/// `words` in one line and no longer than the header has room for.
fn cut(words: &str) -> String {
    let plain = words.chars().map(|c| if c.is_control() { ' ' } else { c });
    let mut out: String = plain.take(WORDS_CHARS).collect();
    if words.chars().count() > WORDS_CHARS {
        out.push('…');
    }
    out
}

/// How many rows of how many, as `12 of 8,214 rows`.
fn counted(rows: usize, of: usize) -> String {
    let some = (rows != of).then(|| format!("{} of ", Grouped(rows)));
    let s = if of == 1 { "" } else { "s" };
    format!("{}{} row{s}", some.unwrap_or_default(), Grouped(of))
}

#[cfg(test)]
mod tests;
