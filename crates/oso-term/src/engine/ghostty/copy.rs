//! Copy mode's read of a terminal (ADR 0203): the whole screen in use, its scrollback's rows
//! and its active area's, read from the bottom up in blocks of rows until the bound, then
//! joined into logical lines by each row's soft wrap, with where the view's first row, the
//! cursor, a region's cells and each prompt's input (OSC 133) stand in them, and the text's
//! foreground colors, as the 16 of the theme (step 3). The rows are read as the formatter's VT
//! text, whose SGR sequences `sgr` reads. It runs on the terminal's thread, between reads.
//!
//! Must not depend on: the policy or the thread. This file is safe code over `raw`.

mod sgr;

use super::raw::Vt;
use super::raw::screen::ScreenReader;
use std::ops::Range;

use crate::snapshot::{Copied, Place, ScreenCell};
use sgr::Ink;

/// Rows formatted at once. Each format walks the library's pages to its selection, so a read
/// takes a format a block, not one a row.
const BLOCK_ROWS: u32 = 64;

/// One row as read: its text, its spaces kept, its runs of color, and whether it goes on in
/// the next row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Read {
    text: String,
    inks: Vec<(Range<usize>, Ink)>,
    wrapped: bool,
}

/// The most VT bytes of the cells before one cell: a row's at the largest grid.
const CELLS_BYTES_MAX: usize = 4 << 20;

/// The length of the text the VT text `bytes` holds, its escapes dropped.
fn shown_len(bytes: &[u8]) -> usize {
    sgr::read(bytes).text.len()
}

/// The most prompts a copy marks, the newest: each costs a few reads of its row's cells.
const PROMPTS_MAX: usize = 1000;

/// The screen in use and its scrollback as copy mode reads them, at most `max` bytes, with
/// the view's first row at `view_top`, a row of the whole screen, and `region`'s cells placed.
/// A read the library refuses gives an empty copy with no cursor.
pub(super) fn copy(
    vt: &Vt,
    max: usize,
    view_top: usize,
    region: Option<[ScreenCell; 2]>,
) -> Copied {
    read(vt, max, view_top, region).unwrap_or_default()
}

fn read(vt: &Vt, max: usize, view_top: usize, region: Option<[ScreenCell; 2]>) -> Option<Copied> {
    let total = u32::try_from(vt.total_rows()).ok()?;
    let mut reader = vt.screen_reader()?;
    let (kept, mut rows) = rows_from_the_bottom(&mut reader, total, max)?;
    let mut prompted = Vec::new();
    let mut goes_on = Vec::with_capacity(rows.len());
    for (y, row) in (kept..).zip(rows.iter_mut()) {
        // A row the library cannot say of ends its line, as an unwrapped row does.
        let marks = reader.row_marks(y).unwrap_or_default();
        row.wrapped = marks.wrapped;
        goes_on.push(marks.continuation);
        if marks.prompt {
            prompted.push(y);
        }
    }
    let joined = join(&rows);
    let (columns, active_rows) = vt.library_size();
    let skip = prompted.len().saturating_sub(PROMPTS_MAX);
    let inputs: Vec<(u32, u16)> = (prompted[skip..].iter())
        .map(|&y| input_of(&mut reader, &rows, &goes_on, (y, kept), columns))
        .collect();
    // Where a cell stands in the copy: before its character, from its row's start.
    let mut place = |y: u32, column: u16| {
        let at = usize::try_from(y.checked_sub(kept)?).ok()?;
        let row = rows.get(at)?;
        // What stands before the cell; a row's cells at most hold its whole text.
        let (before, fit) = reader.cells(y, column, CELLS_BYTES_MAX)?;
        let byte = if fit {
            shown_len(before)
        } else {
            row.text.len()
        };
        joined.at(at, byte.min(row.text.len()))
    };
    let history = total.saturating_sub(u32::from(active_rows));
    let (x, y) = vt.cursor_cell();
    let cursor = place(history.saturating_add(u32::from(y)), x);
    let region = region.and_then(|cells| {
        let [from, to] = if cells[0] <= cells[1] {
            cells
        } else {
            [cells[1], cells[0]]
        };
        let row = |cell: ScreenCell| u32::try_from(cell.row).ok();
        let start = place(row(from)?, from.column)?;
        let end = place(row(to)?, to.column.saturating_add(1).min(columns))?;
        Some([start, end])
    });
    let prompts = (inputs.iter())
        .filter_map(|&(y, column)| place(y, column))
        .collect();
    let top = u32::try_from(view_top)
        .ok()
        .and_then(|top| top.checked_sub(kept))
        .and_then(|top| usize::try_from(top).ok())
        .unwrap_or(0);
    let view_top = joined.at(top, 0).unwrap_or_default();
    Some(Copied {
        ask: 0,
        text: joined.text,
        view_top,
        cursor,
        cut: usize::try_from(kept).unwrap_or(usize::MAX),
        region,
        prompts,
        colors: joined.colors,
    })
}

/// The rows a prompt of several lines takes at most, as the author's starship's three do.
const PROMPT_ROWS_MAX: u32 = 16;

/// Where the input of the prompt that starts on row `y` begins, `kept` the first row read: on
/// the first of its rows with something past the prompt's own cells, else on its last row, the
/// rows after the first being those the library marks as going on the prompt.
fn input_of(
    reader: &mut ScreenReader<'_>,
    rows: &[Read],
    goes_on: &[bool],
    (y, kept): (u32, u32),
    columns: u16,
) -> (u32, u16) {
    let index = |row: u32| usize::try_from(row - kept).unwrap_or(usize::MAX);
    let mut row = y;
    loop {
        let cells = reader.prompt_cells(row, columns);
        let len = rows.get(index(row)).map_or(0, |read| read.text.len());
        let before = reader
            .cells(row, cells, CELLS_BYTES_MAX)
            .map_or(len, |(text, _)| shown_len(text));
        let next = row + 1;
        let more = goes_on.get(index(next)).copied().unwrap_or(false);
        if before < len || !more || next - y >= PROMPT_ROWS_MAX {
            return (row, cells);
        }
        row = next;
    }
}

/// The rows from `kept` to the bottom, top first, and `kept`: the bottom rows of the `total`,
/// as many as `max` bytes hold, each row costing its text and a line feed, read a block at a
/// time from the bottom and, where a block does not fit, a row at a time.
fn rows_from_the_bottom(
    reader: &mut ScreenReader<'_>,
    total: u32,
    max: usize,
) -> Option<(u32, Vec<Read>)> {
    // Blocks bottom first, each top first.
    let mut blocks: Vec<Vec<Read>> = Vec::new();
    let mut left = max;
    let mut bottom = total;
    'blocks: while bottom > 0 {
        let top = bottom.saturating_sub(BLOCK_ROWS);
        let (bytes, fit) = reader.rows(top, bottom - 1, left)?;
        let block = split(bytes, bottom - top);
        if fit && let Some(rest) = left.checked_sub(cost(&block)) {
            left = rest;
            blocks.push(block);
            bottom = top;
            continue;
        }
        // The block does not fit: as many of its rows as do, from its bottom.
        for y in (top..bottom).rev() {
            let (bytes, fit) = reader.rows(y, y, left)?;
            let row = split(bytes, 1);
            match left.checked_sub(cost(&row)) {
                Some(rest) if fit => left = rest,
                _ => break 'blocks,
            }
            blocks.push(row);
            bottom = y;
        }
    }
    let rows = blocks.into_iter().rev().flatten().collect();
    Some((bottom, rows))
}

/// What `rows` may take of the copy: each row's text and a line feed, the most a row adds.
fn cost(rows: &[Read]) -> usize {
    rows.iter().map(|row| row.text.len() + 1).sum()
}

/// A block's VT text as its `rows` rows: one a line, with its runs of color, a line feed's
/// carriage return dropped, and the blank rows at its end, which leave no line, made empty.
fn split(bytes: &[u8], rows: u32) -> Vec<Read> {
    let rows = usize::try_from(rows).unwrap_or(usize::MAX);
    let inked = sgr::read(bytes);
    let mut read: Vec<Read> = Vec::with_capacity(rows);
    let mut runs = inked.runs.iter().peekable();
    let mut start = 0;
    if !inked.text.is_empty() {
        for line in inked.text.split(|&byte| byte == b'\n').take(rows) {
            let end = start + line.len();
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            let shown = start..start + line.len();
            let mut inks = Vec::new();
            // Runs are in order: those that end in this line are its, a longer one its part.
            while let Some((range, ink)) = runs.peek() {
                if range.start >= end {
                    break;
                }
                let from = range.start.max(shown.start);
                let to = range.end.min(shown.end);
                if from < to {
                    inks.push((from - shown.start..to - shown.start, *ink));
                }
                if range.end > end {
                    break;
                }
                runs.next();
            }
            read.push(Read {
                text: String::from_utf8_lossy(line).into_owned(),
                inks,
                wrapped: false,
            });
            start = end + 1;
        }
    }
    read.resize_with(rows, Read::default);
    read
}

/// The theme's color of the 16 that `ink` is, or is nearest to; `None` for the default.
fn ansi(ink: Ink) -> Option<u8> {
    let rgb = match ink {
        Ink::Default => return None,
        Ink::Palette(n) if n < 16 => return Some(n),
        Ink::Palette(n) if n < 232 => {
            // The 6 × 6 × 6 cube's levels.
            let level = |v: u8| if v == 0 { 0 } else { 55 + 40 * v };
            let n = n - 16;
            (level(n / 36), level((n / 6) % 6), level(n % 6))
        }
        Ink::Palette(n) => {
            let grey = 8 + 10 * (n - 232);
            (grey, grey, grey)
        }
        Ink::Rgb(r, g, b) => (r, g, b),
    };
    nearest(rgb)
}

/// xterm's 16 colors, by which a color of the 256 or a true color is told as one of them.
const XTERM_16: [(u8, u8, u8); 16] = [
    (0, 0, 0),
    (205, 0, 0),
    (0, 205, 0),
    (205, 205, 0),
    (0, 0, 238),
    (205, 0, 205),
    (0, 205, 205),
    (229, 229, 229),
    (127, 127, 127),
    (255, 0, 0),
    (0, 255, 0),
    (255, 255, 0),
    (92, 92, 255),
    (255, 0, 255),
    (0, 255, 255),
    (255, 255, 255),
];

fn nearest((r, g, b): (u8, u8, u8)) -> Option<u8> {
    let distance = |(x, y, z): (u8, u8, u8)| {
        let d = |a: u8, b: u8| (i32::from(a) - i32::from(b)).pow(2);
        d(r, x) + d(g, y) + d(b, z)
    };
    (0u8..16).min_by_key(|&n| distance(XTERM_16[usize::from(n)]))
}

/// The rows as logical lines, where each row starts in them, and their runs of the 16 colors.
struct Joined {
    text: String,
    colors: Vec<(Range<usize>, u8)>,
    /// Where each line starts in `text`.
    lines: Vec<usize>,
    /// Where each row starts, as a place.
    starts: Vec<Place>,
}

/// The rows joined into logical lines: a wrapped row's next row goes on its line, each line's
/// trailing spaces are dropped, and blank lines at the end go.
fn join(rows: &[Read]) -> Joined {
    let mut text = String::new();
    let mut lines: Vec<usize> = vec![0];
    let mut starts: Vec<Place> = Vec::with_capacity(rows.len());
    let mut colors: Vec<(Range<usize>, u8)> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let line_start = lines.last().copied().unwrap_or(0);
        starts.push(Place {
            line: lines.len() - 1,
            byte: text.len() - line_start,
        });
        let base = text.len();
        for (range, ink) in &row.inks {
            let Some(color) = ansi(*ink) else { continue };
            let range = base + range.start..base + range.end;
            match colors.last_mut() {
                Some((last, was)) if *was == color && last.end == range.start => {
                    last.end = range.end;
                }
                _ => colors.push((range, color)),
            }
        }
        text.push_str(&row.text);
        let last = index + 1 == rows.len();
        if !row.wrapped || last {
            let kept = text.trim_end_matches(' ').len();
            text.truncate(kept.max(line_start));
            clip(&mut colors, text.len());
            if !last {
                text.push('\n');
                lines.push(text.len());
            }
        }
    }
    // Blank lines at the end go, with the line feeds before them.
    let kept = text.trim_end_matches('\n').len();
    text.truncate(kept);
    lines.retain(|&start| start <= text.len());
    clip(&mut colors, text.len());
    Joined {
        text,
        colors,
        lines,
        starts,
    }
}

/// Cuts the runs at `len`, where the text now ends, dropping those past it.
fn clip(colors: &mut Vec<(Range<usize>, u8)>, len: usize) {
    while let Some((range, _)) = colors.last_mut() {
        if range.start >= len {
            colors.pop();
            continue;
        }
        range.end = range.end.min(len);
        break;
    }
}

impl Joined {
    /// Where byte `byte` of row `row` stands, within its line's text and on a character's
    /// boundary; a place on a blank line that went is the end of the text.
    fn at(&self, row: usize, byte: usize) -> Option<Place> {
        let start = self.starts.get(row)?;
        Some(self.place(start.line, start.byte + byte))
    }

    fn place(&self, line: usize, byte: usize) -> Place {
        let last = self.lines.len() - 1;
        if line > last {
            return Place {
                line: last,
                byte: self.text.len() - self.lines[last],
            };
        }
        let start = self.lines[line];
        let end = (self.lines.get(line + 1)).map_or(self.text.len(), |next| next - 1);
        let mut byte = byte.min(end - start);
        while !self.text.is_char_boundary(start + byte) {
            byte -= 1;
        }
        Place { line, byte }
    }
}

#[cfg(test)]
mod tests {
    use super::{Read, join, split};
    use crate::snapshot::Place;

    fn row(text: &str, wrapped: bool) -> Read {
        Read {
            text: text.to_owned(),
            wrapped,
            ..Read::default()
        }
    }

    #[test]
    fn wrapped_rows_join_and_keep_the_space_at_the_wrap() {
        let rows = [
            row("hello ", true),
            row("world   ", false),
            row("", false),
            row("$ ", false),
        ];
        let joined = join(&rows);
        assert_eq!(joined.text, "hello world\n\n$");
        assert_eq!(
            joined.at(1, 0),
            Some(Place { line: 0, byte: 6 }),
            "row 1 starts after the wrap"
        );
        assert_eq!(
            joined.at(3, 2),
            Some(Place { line: 2, byte: 1 }),
            "past the line's end"
        );
    }

    #[test]
    fn blank_lines_at_the_end_go_and_places_there_come_back_to_the_end() {
        let rows = [row("a", false), row("", false), row("   ", false)];
        let joined = join(&rows);
        assert_eq!(joined.text, "a");
        assert_eq!(joined.at(2, 0), Some(Place { line: 0, byte: 1 }));
    }

    #[test]
    fn a_place_never_falls_inside_a_character() {
        let joined = join(&[row("日本", false)]);
        assert_eq!(joined.at(0, 4), Some(Place { line: 0, byte: 3 }));
    }

    #[test]
    fn nothing_read_is_an_empty_copy() {
        let joined = join(&[]);
        assert_eq!(joined.text, "");
        assert_eq!(joined.at(0, 0), None);
    }

    #[test]
    fn a_blocks_trailing_blank_rows_come_back_empty() {
        let read = split(b"a\r\n b\n", 4);
        let texts: Vec<&str> = read.iter().map(|row| row.text.as_str()).collect();
        assert_eq!(texts, ["a", " b", "", ""]);
        assert_eq!(split(b"", 2).len(), 2);
    }
}

#[cfg(test)]
mod engine_tests {
    use oso_platform::process::pty::Size;

    use crate::engine::Engine;
    use crate::engine::ghostty::Ghostty;
    use crate::engine::ghostty::tests::XTVERSION;
    use crate::snapshot::{Place, ScreenCell, Scroll};

    fn engine(columns: u16, rows: u16, scrollback: usize) -> Ghostty {
        let size = Size {
            columns,
            rows,
            width: 0,
            height: 0,
        };
        Ghostty::new(size, scrollback, XTVERSION).expect("an engine")
    }

    #[test]
    fn the_scrollback_and_the_screen_are_read_with_the_views_top_and_the_cursor() {
        let mut engine = engine(20, 4, 100);
        for n in 0..30 {
            engine.feed(format!("line {n}\r\n").as_bytes());
        }
        engine.feed(b"> ab");
        let copied = engine.copy(usize::MAX, None);
        let want: Vec<String> = (0..30)
            .map(|n| format!("line {n}"))
            .chain(["> ab".to_owned()])
            .collect();
        assert_eq!(copied.text, want.join("\n"));
        assert_eq!(copied.cut, 0);
        assert_eq!(copied.view_top, Place { line: 27, byte: 0 });
        assert_eq!(copied.cursor, Some(Place { line: 30, byte: 4 }));

        engine.scroll(Scroll::Lines(-5));
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(
            copied.view_top,
            Place { line: 22, byte: 0 },
            "the view scrolled back"
        );
        assert_eq!(copied.cursor, Some(Place { line: 30, byte: 4 }));
    }

    #[test]
    fn a_soft_wrapped_line_is_one_line_with_the_space_at_its_wrap() {
        let mut engine = engine(5, 4, 100);
        engine.feed(b"abcd efghij\r\nnext   \r\n");
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "abcd efghij\nnext");
        assert_eq!(copied.cursor, Some(Place { line: 1, byte: 4 }));
    }

    #[test]
    fn the_cursor_stands_after_wide_characters_by_their_bytes() {
        let mut engine = engine(20, 3, 0);
        engine.feed("日本 e\u{301}x".as_bytes());
        engine.feed(b"\x1b[D");
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "日本 e\u{301}x");
        let at = copied.cursor.expect("a cursor");
        assert_eq!(&copied.text[..at.byte], "日本 e\u{301}", "before the x");
    }

    #[test]
    fn past_the_bound_the_oldest_rows_are_left_out() {
        let mut engine = engine(20, 4, 1000);
        for n in 0..500 {
            engine.feed(format!("row {n:03}\r\n").as_bytes());
        }
        let copied = engine.copy(2000, None);
        assert!(copied.text.len() <= 2000);
        assert!(copied.cut > 0);
        assert!(copied.text.ends_with("row 499"), "{:?}", &copied.text);
        let first = copied.text.lines().next().expect("a line");
        let number: usize = first["row ".len()..].parse().expect("a number");
        assert_eq!(number, copied.cut, "the rows left out are the oldest");
    }

    #[test]
    fn the_alternate_screen_is_read_alone() {
        let mut engine = engine(20, 3, 100);
        for n in 0..10 {
            engine.feed(format!("shell {n}\r\n").as_bytes());
        }
        engine.feed(b"\x1b[?1049h\x1b[Hfull screen");
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "full screen");
        assert_eq!(copied.view_top, Place::default());
    }

    #[test]
    fn a_region_s_cells_are_placed_in_either_order_its_last_character_in() {
        let mut engine = engine(10, 4, 100);
        engine.feed("abcd efghij\r\n日本語\r\n".as_bytes());
        // Rows: `abcd efghi` wrapping into `j`, then `日本語`; from `b` to the second wide
        // character, given end first.
        let from = ScreenCell { row: 0, column: 1 };
        let to = ScreenCell { row: 2, column: 2 };
        let copied = engine.copy(usize::MAX, Some([to, from]));
        assert_eq!(copied.text, "abcd efghij\n日本語");
        let [start, end] = copied.region.expect("a region");
        assert_eq!(start, Place { line: 0, byte: 1 });
        assert_eq!(
            end,
            Place { line: 1, byte: 6 },
            "past `本`, the cell's character"
        );
        let past = ScreenCell { row: 99, column: 0 };
        assert_eq!(engine.copy(usize::MAX, Some([from, past])).region, None);
    }

    /// A prompt of three lines, as the author's starship draws one: a blank line, its facts,
    /// then `> ` where the input goes.
    #[test]
    fn a_prompt_of_several_lines_has_its_input_on_its_last_line() {
        let mut engine = engine(20, 8, 100);
        for command in ["ls", ""] {
            engine.feed(b"\x1b]133;A\x07\x1b]133;P;k=i\x07\r\nfacts\r\n> \x1b]133;B\x07");
            engine.feed(format!("{command}\r\n").as_bytes());
        }
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "\nfacts\n> ls\n\nfacts\n>");
        assert_eq!(
            copied.prompts,
            [Place { line: 2, byte: 2 }, Place { line: 5, byte: 1 }],
            "past `> `, also with no input"
        );
    }

    #[test]
    fn each_prompt_s_input_is_placed_past_the_prompt() {
        let mut engine = engine(20, 4, 100);
        for command in ["ls", "pwd"] {
            engine.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
            engine.feed(format!("{command}\r\n\x1b]133;C\x07out\r\n").as_bytes());
        }
        engine.feed(b"\x1b]133;A\x07$ \x1b]133;B\x07");
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "$ ls\nout\n$ pwd\nout\n$");
        assert_eq!(
            copied.prompts,
            [
                Place { line: 0, byte: 2 },
                Place { line: 2, byte: 2 },
                Place { line: 4, byte: 1 },
            ],
            "the last, with no input, at its line's end"
        );
    }

    /// The text's foreground colors come as runs of the 16, joined across a soft wrap and cut
    /// where a line's trailing spaces go; a color of the 256 and a true color are the nearest.
    #[test]
    fn colors_are_runs_of_the_sixteen() {
        let mut engine = engine(6, 4, 100);
        engine
            .feed(b"a\x1b[31mredred x\x1b[0m\r\n\x1b[38;5;196mhot\x1b[38;2;0;0;250mb \x1b[0m\r\n");
        let copied = engine.copy(usize::MAX, None);
        assert_eq!(copied.text, "aredred x\nhotb");
        assert_eq!(
            copied.colors,
            [(1..9, 1), (10..13, 9), (13..14, 4)],
            "red over the wrap; 196 as bright red; a blue true color as blue, its space gone"
        );
    }

    #[test]
    fn the_256_and_true_colors_go_to_the_nearest_of_the_sixteen() {
        use super::{Ink, ansi};
        assert_eq!(ansi(Ink::Default), None);
        assert_eq!(ansi(Ink::Palette(3)), Some(3));
        assert_eq!(ansi(Ink::Palette(16)), Some(0), "the cube's black");
        assert_eq!(ansi(Ink::Palette(231)), Some(15), "the cube's white");
        assert_eq!(ansi(Ink::Palette(244)), Some(8), "a grey");
        assert_eq!(ansi(Ink::Rgb(0, 200, 0)), Some(2));
    }

    /// Copy mode's read of 10,000 lines of 200 columns on this machine (ADR 0203's budget is a
    /// first screen within 50 ms, of which this is the terminal thread's part), a prompt every
    /// tenth line, so that the newest 1000 prompts are read too, and each line in two colors:
    /// `cargo test --release -p oso-term --lib measure_copy -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_copy() {
        use std::io::Write;
        use std::time::Instant;
        for (lines, columns) in [(10_000, 200), (100_000, 200), (10_000, 1000)] {
            let mut engine = engine(columns, 50, lines);
            let line: String = "x".repeat(usize::from(columns) - 1);
            for n in 0..lines + 50 {
                // A prompt every tenth line, OSC 133's, with a long prompt of 40 cells.
                if n % 10 == 0 {
                    let prompt = "p".repeat(40);
                    engine.feed(format!("\x1b]133;A\x07{prompt}\x1b]133;B\x07").as_bytes());
                }
                // Every line in two colors, as `ls --color` writes.
                let (head, tail) = line.split_at(line.len() / 2);
                engine.feed(format!("\x1b[34m{head}\x1b[32m{tail}\x1b[0m\r\n").as_bytes());
            }
            let mut times = Vec::new();
            for _ in 0..5 {
                let started = Instant::now();
                let copied = engine.copy(crate::limits::COPY_BYTES_MAX, None);
                times.push(started.elapsed());
                assert!(!copied.text.is_empty());
            }
            times.sort();
            let _ = writeln!(
                std::io::stderr(),
                "copy {lines} x {columns}: median {:?}, worst {:?}",
                times[2],
                times[4]
            );
        }
    }
}
