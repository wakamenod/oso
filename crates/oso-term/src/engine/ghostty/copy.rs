//! Copy mode's read of a terminal (ADR 0203): the whole screen in use, its scrollback's rows
//! and its active area's, read from the bottom up in blocks of rows until the bound, then
//! joined into logical lines by each row's soft wrap, with where the view's first row and the
//! cursor stand in them. It runs on the terminal's thread, between reads.
//!
//! Must not depend on: the policy or the thread. This file is safe code over `raw`.

use super::raw::Vt;
use super::raw::screen::ScreenReader;
use crate::snapshot::{Copied, Place};

/// Rows formatted at once. Each format walks the library's pages to its selection, so a read
/// takes a format a block, not one a row.
const BLOCK_ROWS: u32 = 64;

/// One row as read: its text, its spaces kept, and whether it goes on in the next row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Read {
    text: String,
    wrapped: bool,
}

/// The screen in use and its scrollback as copy mode reads them, at most `max` bytes, with
/// the view's first row at `view_top`, a row of the whole screen. A read the library refuses
/// gives an empty copy with no cursor.
pub(super) fn copy(vt: &Vt, max: usize, view_top: usize) -> Copied {
    read(vt, max, view_top).unwrap_or_default()
}

fn read(vt: &Vt, max: usize, view_top: usize) -> Option<Copied> {
    let total = u32::try_from(vt.total_rows()).ok()?;
    let mut reader = vt.screen_reader()?;
    let (kept, mut rows) = rows_from_the_bottom(&mut reader, total, max)?;
    for (y, row) in (kept..).zip(rows.iter_mut()) {
        // A row the library cannot say of ends its line, as an unwrapped row does.
        row.wrapped = reader.wrapped(y).unwrap_or(false);
    }
    let (_, active_rows) = vt.library_size();
    let history = total.saturating_sub(u32::from(active_rows));
    let (x, y) = vt.cursor_cell();
    let cursor_row = history.saturating_add(u32::from(y));
    let cursor = cursor_row.checked_sub(kept).and_then(|at| {
        let at = usize::try_from(at).ok()?;
        let row = rows.get(at)?;
        // What stands before the cursor's cell; a row's cells at most hold its whole text.
        let (before, fit) = reader.cells(cursor_row, x, row.text.len())?;
        let before = String::from_utf8_lossy(before);
        let byte = if fit { before.len() } else { row.text.len() };
        Some((at, byte))
    });
    let top = u32::try_from(view_top)
        .ok()
        .and_then(|top| top.checked_sub(kept))
        .and_then(|top| usize::try_from(top).ok())
        .unwrap_or(0);
    let (text, view_top, cursor) = join(&rows, top, cursor);
    Some(Copied {
        ask: 0,
        text,
        view_top,
        cursor,
        cut: usize::try_from(kept).unwrap_or(usize::MAX),
    })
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

/// A block's text as its `rows` rows: one a line, a line feed's carriage return dropped, and
/// the blank rows at its end, which leave no line, made empty again.
fn split(bytes: &[u8], rows: u32) -> Vec<Read> {
    let rows = usize::try_from(rows).unwrap_or(usize::MAX);
    let mut read: Vec<Read> = Vec::with_capacity(rows);
    if !bytes.is_empty() {
        for line in bytes.split(|&byte| byte == b'\n').take(rows) {
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            read.push(Read {
                text: String::from_utf8_lossy(line).into_owned(),
                wrapped: false,
            });
        }
    }
    read.resize_with(rows, Read::default);
    read
}

/// The rows joined into logical lines: a wrapped row's next row goes on its line, each line's
/// trailing spaces are dropped, and blank lines at the end go. Also where row `view_top` starts
/// and where `cursor`, a row and a byte in it, stands, each within its line's text.
fn join(
    rows: &[Read],
    view_top: usize,
    cursor: Option<(usize, usize)>,
) -> (String, Place, Option<Place>) {
    let mut text = String::new();
    // Where each line starts in `text`, and where each row starts as a place.
    let mut lines: Vec<usize> = vec![0];
    let mut starts: Vec<Place> = Vec::with_capacity(rows.len());
    for (index, row) in rows.iter().enumerate() {
        let line_start = lines.last().copied().unwrap_or(0);
        starts.push(Place {
            line: lines.len() - 1,
            byte: text.len() - line_start,
        });
        text.push_str(&row.text);
        let last = index + 1 == rows.len();
        if !row.wrapped || last {
            let kept = text.trim_end_matches(' ').len();
            text.truncate(kept.max(line_start));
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
    let place = |line: usize, byte: usize| {
        let last = lines.len() - 1;
        if line > last {
            // A blank line that went: the end of the text.
            return Place {
                line: last,
                byte: text.len() - lines[last],
            };
        }
        let start = lines[line];
        let end = lines.get(line + 1).map_or(text.len(), |next| next - 1);
        let mut byte = byte.min(end - start);
        while !text.is_char_boundary(start + byte) {
            byte -= 1;
        }
        Place { line, byte }
    };
    let at = |row: usize, byte: usize| {
        starts
            .get(row)
            .map(|start| place(start.line, start.byte + byte))
    };
    let view_top = at(view_top, 0).unwrap_or_default();
    let cursor = cursor.and_then(|(row, byte)| at(row, byte));
    (text, view_top, cursor)
}

#[cfg(test)]
mod tests {
    use super::{Read, join, split};
    use crate::snapshot::Place;

    fn row(text: &str, wrapped: bool) -> Read {
        Read {
            text: text.to_owned(),
            wrapped,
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
        let (text, top, cursor) = join(&rows, 1, Some((3, 2)));
        assert_eq!(text, "hello world\n\n$");
        assert_eq!(
            top,
            Place { line: 0, byte: 6 },
            "row 1 starts after the wrap"
        );
        assert_eq!(
            cursor,
            Some(Place { line: 2, byte: 1 }),
            "past the line's end"
        );
    }

    #[test]
    fn blank_lines_at_the_end_go_and_places_there_come_back_to_the_end() {
        let rows = [row("a", false), row("", false), row("   ", false)];
        let (text, top, cursor) = join(&rows, 2, Some((2, 0)));
        assert_eq!(text, "a");
        assert_eq!(top, Place { line: 0, byte: 1 });
        assert_eq!(cursor, Some(Place { line: 0, byte: 1 }));
    }

    #[test]
    fn a_place_never_falls_inside_a_character() {
        let rows = [row("日本", false)];
        let (_, _, cursor) = join(&rows, 0, Some((0, 4)));
        assert_eq!(cursor, Some(Place { line: 0, byte: 3 }));
    }

    #[test]
    fn nothing_read_is_an_empty_copy() {
        assert_eq!(
            join(&[], 0, Some((0, 0))),
            (String::new(), Place::default(), None)
        );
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
    use crate::snapshot::{Place, Scroll};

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
        let copied = engine.copy(usize::MAX);
        let want: Vec<String> = (0..30)
            .map(|n| format!("line {n}"))
            .chain(["> ab".to_owned()])
            .collect();
        assert_eq!(copied.text, want.join("\n"));
        assert_eq!(copied.cut, 0);
        assert_eq!(copied.view_top, Place { line: 27, byte: 0 });
        assert_eq!(copied.cursor, Some(Place { line: 30, byte: 4 }));

        engine.scroll(Scroll::Lines(-5));
        let copied = engine.copy(usize::MAX);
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
        let copied = engine.copy(usize::MAX);
        assert_eq!(copied.text, "abcd efghij\nnext");
        assert_eq!(copied.cursor, Some(Place { line: 1, byte: 4 }));
    }

    #[test]
    fn the_cursor_stands_after_wide_characters_by_their_bytes() {
        let mut engine = engine(20, 3, 0);
        engine.feed("日本 e\u{301}x".as_bytes());
        engine.feed(b"\x1b[D");
        let copied = engine.copy(usize::MAX);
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
        let copied = engine.copy(2000);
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
        let copied = engine.copy(usize::MAX);
        assert_eq!(copied.text, "full screen");
        assert_eq!(copied.view_top, Place::default());
    }

    /// Copy mode's read of 10,000 lines of 200 columns on this machine (ADR 0203's budget is a
    /// first screen within 50 ms, of which this is the terminal thread's part):
    /// `cargo test --release -p oso-term --lib measure_copy -- --ignored --nocapture`.
    #[test]
    #[ignore = "a measurement, not a check"]
    fn measure_copy() {
        use std::io::Write;
        use std::time::Instant;
        for (lines, columns) in [(10_000, 200), (100_000, 200), (10_000, 1000)] {
            let mut engine = engine(columns, 50, lines);
            let line: String = "x".repeat(usize::from(columns) - 1);
            for _ in 0..lines + 50 {
                engine.feed(format!("{line}\r\n").as_bytes());
            }
            let mut times = Vec::new();
            for _ in 0..5 {
                let started = Instant::now();
                let copied = engine.copy(crate::limits::COPY_BYTES_MAX);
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
