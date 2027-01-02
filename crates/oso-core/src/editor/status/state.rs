//! What a modeline says after the buffer's place: its position, its mode, its host's note and its
//! encoding.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.

use std::fmt::Write;
use std::ops::Range;

use super::note::NATIVE_NOTE_CELLS;
use super::{COLUMN_CELLS, GAP, NO_POSITION, NOTE_CELLS, SESSION, push_cut};
use crate::buffer::{Buffer, Mode, SqlDialect, Verdict};
use crate::csv::Separator;
use crate::decode::{Encoding, FileInfo, LineEnding};
use crate::window::Window;

/// The most cells of what a table's list is sorted by and has the words of.
const LIST_CELLS: usize = 80;

/// Where the mode and the encoding are in a status's state, for a header that draws them apart
/// (ADR 0300): empty ranges where it has none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct StateAt {
    pub(super) mode: Range<usize>,
    pub(super) encoding: Range<usize>,
    /// What a file calls the column at the cursor, with the blank before it and its place (ADR 0384).
    pub(super) column: Range<usize>,
}

/// Writes `mode` into `out`, and where it is into `at`.
fn push_mode(out: &mut String, mode: &str, at: &mut StateAt) {
    let start = out.len();
    out.push_str(mode);
    at.mode = start..out.len();
}

/// Writes what the modeline of a copy of `terminal` says of its state into `out`: `Copy` in
/// place of the terminal's mode, then what the host notes of the terminal (ADR 0268, S2-3).
pub(super) fn push_copy_state(
    out: &mut String,
    terminal: &Buffer,
    at: &mut StateAt,
) -> Option<Range<usize>> {
    push_mode(out, Mode::TerminalCopy.name(), at);
    if !terminal.mode_note().is_empty() {
        out.push_str(GAP);
        push_cut(out, terminal.mode_note(), NOTE_CELLS);
    }
    None
}

/// Writes where the cursor of `window` is in `buffer`, and how many cursors there are, if more
/// than one: the buffer's line and column, as Emacs's `line-number-at-pos` and `current-column`
/// count them, folds or not (ADR 0229). A review's rows are its own and the gutter has its
/// files' line numbers, so it says which hunk the cursor is in instead, elsewhere (ADR 0201).
fn push_position(out: &mut String, window: &Window, buffer: &Buffer) {
    let cursors = window.selections.len();
    let review = buffer.mode() == Mode::Review;
    if !review {
        let cursor = window.selections.primary().cursor;
        let point = buffer.display().buffer_point(cursor);
        // A table's list says the line of its file, as the gutter does.
        let line = buffer.line_number(point.row).unwrap_or(point.row + 1);
        let _ = write!(out, "{line}:{}", point.column);
    }
    if cursors > 1 {
        let gap = if review { "" } else { " " };
        let _ = write!(out, "{gap}({cursors} cursors)");
    }
    if !review || cursors > 1 {
        out.push_str(GAP);
    }
}

/// Writes what the modeline says of `buffer`'s state into `out`, and where a native session's
/// note is in it, with what the host notes for the window's PDF; `footer` if the window shows
/// its footer, which says some of the note itself (ADR 0170). Where the mode and the encoding are
/// goes into `at`.
pub(super) fn push_state(
    out: &mut String,
    (window, view_note): (&Window, &str),
    (buffer, dialect): (&Buffer, Option<SqlDialect>),
    (footer, at): (bool, &mut StateAt),
) -> Option<Range<usize>> {
    // A terminal has no position, no file and no encoding: its mode and what the host notes,
    // such as its program's title (ADR 0120). A session's says `Session` (ADR 0132). Nor has
    // a web page's buffer (ADR 0206).
    if buffer.is_terminal() || buffer.is_page() {
        let mode = if buffer.hosts_session() {
            SESSION
        } else {
            buffer.mode().name()
        };
        push_mode(out, mode, at);
        if !buffer.mode_note().is_empty() {
            out.push_str(GAP);
            push_cut(out, buffer.mode_note(), NOTE_CELLS);
        }
        return None;
    }
    // `*Spaces*` has no position worth saying: what the host notes, its name, grouping and
    // keys (ADR 0131, ADR 0140).
    if buffer.mode() == Mode::Sessions && !buffer.mode_note().is_empty() {
        push_cut(out, buffer.mode_note(), NOTE_CELLS);
        return None;
    }
    // Nor has a device's or a file's previews: only how it does (ADR 0357, ADR 0360).
    if matches!(buffer.mode(), Mode::Device | Mode::Previews) {
        push_cut(out, buffer.mode_note(), NOTE_CELLS);
        return None;
    }
    if let Some(progress) = buffer.loading() {
        let _ = match progress.total {
            Some(total) => write!(out, "Loading {}%{GAP}", percent(progress.read, total)),
            None => write!(out, "Loading {} MiB{GAP}", progress.read >> 20),
        };
    }
    // A picture's or a PDF's buffer has no line, column or encoding worth saying: a PDF's page
    // takes the position's place, as pdf-tools' `P3/12` does, and a picture's animation says
    // which frame shows after its mode, `[2/12]`, as Emacs's `mode-line-process` does in
    // image-mode (ADR 0231, steps 4c and 5b). A PDF's recolour's lighter, `Mid` or `Thm`, follows
    // its mode as pdf-tools' minor modes' do (step 5e-2).
    if buffer.is_viewed() {
        if buffer.is_pdf() && !view_note.is_empty() {
            push_cut(out, view_note, NOTE_CELLS);
            out.push_str(GAP);
        }
        push_mode(out, buffer.mode().name(), at);
        if !buffer.mode_note().is_empty() {
            out.push(' ');
            push_cut(out, buffer.mode_note(), NOTE_CELLS);
        }
        return None;
    }
    match buffer.verdict() {
        // Nothing has loaded, and whether it may hold secrets is not known yet.
        Verdict::Unjudged => {}
        Verdict::Ordinary => push_position(out, window, buffer),
        Verdict::Unresolved
        | Verdict::SecretName
        | Verdict::Passphrase
        | Verdict::Yanked
        | Verdict::EchoOff
        | Verdict::DeviceKeys => {
            out.push_str(NO_POSITION);
            out.push_str(GAP);
        }
    }
    if let Some(name) = edited_name(buffer) {
        push_mode(out, name, at);
        return None;
    }
    push_mode(out, buffer.mode().name(), at);
    // SQL's dialect, as `SQL[postgres]` (ADR 0348), and what parts a file's fields, as `CSV[tab]` (ADR 0384).
    if let Some(form) = dialect.map(SqlDialect::name).or_else(|| parted(buffer)) {
        let _ = write!(out, "[{form}]");
        at.mode.end = out.len();
    }
    push_column(out, at, window, buffer);
    // smerge-mode's word after the mode's, as Emacs shows a minor mode's (ADR 0335).
    if buffer.smerge() {
        out.push_str(" SMerge");
    }
    // A listing has no encoding: its order instead, as dired's `Dired by name` (ADR 0134). A git
    // status or graph has none either (ADR 0127), nor a native session, whose state follows (ADR
    // 0165), nor a review, text oso writes, whose hunk count follows, in a pane's narrow
    // modeline too (ADR 0201), nor a review's message, which says whom it goes to (ADR 0122,
    // step 12), nor an annotation, whose revision and staleness follow (ADR 0209).
    if notes_in_place_of_encoding(buffer.mode()) {
        if buffer.mode() == Mode::NativeSession {
            return push_native_note(out, buffer, footer);
        }
        if !buffer.mode_note().is_empty() {
            out.push(' ');
            push_cut(out, buffer.mode_note(), NOTE_CELLS);
        }
        return None;
    }
    push_encoding_or_note(out, at, buffer);
    None
}

/// Writes the encoding of `buffer` into `out`, and where it is into `at`; of a list of a table's rows, which is no
/// file's text, what it is a list of (ADR 0384).
fn push_encoding_or_note(out: &mut String, at: &mut StateAt, buffer: &Buffer) {
    out.push_str(GAP);
    if buffer.is_table_list() {
        return push_cut(out, buffer.mode_note(), LIST_CELLS);
    }
    let start = out.len();
    push_encoding(out, buffer.file_info(), !buffer.invalid_bytes().is_empty());
    at.encoding = start..out.len();
}

/// Writes the size of `window`'s primary region into `out`, `3L 70c`, with a gap before it: the
/// lines it touches and its characters. Nothing while its regions do not show, nor where the
/// state says no position: a terminal, a page, a picture or a PDF, `*Spaces*`, or a buffer that
/// may hold secrets or is not judged yet (ADR 0300, Q5). Its rope gives both counts in
/// logarithmic time, so a whole large buffer's region costs as little as a word's.
pub(super) fn push_region(out: &mut String, window: &Window, buffer: &Buffer) {
    out.clear();
    let no_position = buffer.is_terminal()
        || buffer.is_page()
        || buffer.is_viewed()
        || (buffer.mode() == Mode::Sessions && !buffer.mode_note().is_empty())
        || !matches!(buffer.verdict(), Verdict::Ordinary);
    if no_position || !window.selections.mark_active().is_active() {
        return;
    }
    let range = window.selections.primary().range();
    let text = buffer.text();
    let (start, end) = (
        text.offset_to_point(range.start),
        text.offset_to_point(range.end),
    );
    // An end at a line's start leaves that line out, unless the region is on one line.
    let lines = end.row - start.row + usize::from(end.column > 0 || end.row == start.row);
    let chars = text.offset_to_char(range.end) - text.offset_to_char(range.start);
    let _ = write!(out, "{GAP}{lines}L {chars}c");
}

/// What parts the fields of a buffer in CSV mode, if it is no comma: `no separator` where none is known.
/// Nothing for one that may hold secrets, whose text it would tell of (ADR 0384).
fn parted(buffer: &Buffer) -> Option<&'static str> {
    if buffer.mode() != Mode::Csv || buffer.verdict() != Verdict::Ordinary {
        return None;
    }
    match buffer.columns().map(|form| form.separator) {
        Some(Separator::Comma) => None,
        Some(separator) => Some(separator.name()),
        None => Some("no separator"),
    }
}

/// Writes what the first row calls the column of the field at the cursor, its number and how many there
/// are, as ` 売上 (5/6)`, into `out` (ADR 0384). Nothing of a buffer that may hold secrets, nor outside a
/// field. Where it is goes into `at`.
fn push_column(out: &mut String, at: &mut StateAt, window: &Window, buffer: &Buffer) {
    if buffer.mode() != Mode::Csv || buffer.verdict() != Verdict::Ordinary {
        return;
    }
    let Some(here) = buffer.column_here(window.selections.primary().cursor) else {
        return;
    };
    let start = out.len();
    out.push(' ');
    if let Some(name) = here.name.filter(|name| !name.is_empty()) {
        push_cut(out, &name, COLUMN_CELLS);
        out.push(' ');
    }
    let _ = write!(out, "({}/{})", here.number, here.of);
    at.column = start..out.len();
}

/// What a listing whose names are edited says for its mode, as wdired's mode does, and no order; so
/// does a list of search results (ADR 0368).
fn edited_name(buffer: &Buffer) -> Option<&'static str> {
    let name = match buffer.mode() {
        Mode::Directory => "Editable Dired",
        Mode::SearchResults => "Editable Search",
        _ => return None,
    };
    buffer.has_fields().then_some(name)
}

/// Whether a buffer of `mode` says what follows its mode in place of an encoding.
fn notes_in_place_of_encoding(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::Directory
            | Mode::GitStatus
            | Mode::GitGraph
            | Mode::GitBlame
            | Mode::NativeSession
            | Mode::Review
            | Mode::ReviewMessage
    )
}

/// Writes a native session's note into `out`, the one beside its footer if `footer`, and where it
/// is: beside a footer with nothing to say too, as what is before it gives way to the name alike.
fn push_native_note(out: &mut String, buffer: &Buffer, footer: bool) -> Option<Range<usize>> {
    let beside = buffer.beside_footer().filter(|_| footer);
    let note = beside.unwrap_or(buffer.mode_note());
    if note.is_empty() {
        return beside.map(|_| out.len()..out.len());
    }
    out.push(' ');
    let start = out.len();
    push_cut(out, note, NATIVE_NOTE_CELLS);
    Some(start..out.len())
}

/// How far along a load is. It stays under 100 while the load runs, since a file can
/// grow after its size was read.
pub(super) fn percent(read: u64, total: u64) -> u64 {
    if total == 0 {
        return 99;
    }
    let share = u128::from(read) * 100 / u128::from(total);
    u64::try_from(share).unwrap_or(99).min(99)
}

fn push_encoding(out: &mut String, info: FileInfo, invalid: bool) {
    out.push_str(match (info.binary, invalid, info.bom) {
        _ if info.encoding != Encoding::Utf8 => info.encoding.name(),
        (true, _, _) => "Binary",
        (false, true, _) => "UTF-8 (invalid)",
        (false, false, true) => "UTF-8-BOM",
        (false, false, false) => "UTF-8",
    });
    if invalid && info.encoding != Encoding::Utf8 {
        out.push_str(" (invalid)");
    }
    out.push_str(match info.line_ending {
        LineEnding::Lf => " LF",
        LineEnding::Crlf => " CRLF",
    });
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use crate::buffer::Buffer;
    use crate::display_map::TabWidth;
    use crate::editor::{Editor, Status};
    use crate::load::decode_all;
    use crate::window::ViewSize;

    /// ADR 0384. What an agent is told of a window is made of this line too.
    #[test]
    fn a_csv_buffers_separator_shows_where_it_is_no_comma_and_never_of_secrets() {
        let modeline = |path: &str, text: &str| {
            let path = PathBuf::from(path);
            let mut buffer = Buffer::visiting(path.clone());
            buffer.judge_secret(Some(&[path]));
            buffer.apply_load(decode_all(text.as_bytes(), TabWidth::default()));
            let mut editor = Editor::with_buffer(buffer);
            editor.set_view_size(ViewSize::new(5, 80));
            let mut status = Status::default();
            editor.status_into(editor.window().id(), &mut status);
            status.modeline().to_owned()
        };
        for (text, shown) in [
            ("a;b\n1;2\n", "CSV[semicolon]"),
            ("Prose.\n", "CSV[no separator]"),
        ] {
            let said = modeline("/p/a.csv", text);
            assert!(said.contains(shown), "{said}");
        }
        assert!(modeline("/p/a.tsv", "a\n").contains("CSV[tab]"));
        // What the first row calls the column at the cursor, cut, and where it is.
        for (text, shown) in [
            ("town,b\n1,2\n", "  CSV town (1/2)  UTF-8"),
            (",b\n1,2\n", "  CSV (1/2)  UTF-8"),
            ("\n", "  CSV[no separator]  UTF-8"),
        ] {
            let said = modeline("/p/a.csv", text);
            assert!(said.contains(shown), "{said}");
        }
        let long = modeline("/p/a.csv", &format!("{},b\n1,2\n", "長".repeat(40)));
        assert!(
            long.contains(&format!("CSV {}… (1/2)", "長".repeat(11))),
            "{long}"
        );
        for (path, text) in [
            ("/p/.ssh/a.csv", "town;b\n1;2\n"),
            ("/p/.ssh/a.tsv", "town\tb\n"),
        ] {
            let said = modeline(path, text);
            assert!(said.contains("CSV"), "{said}");
            assert!(!said.contains('[') && !said.contains('('), "{said}");
            assert!(!said.contains("town"), "{said}");
        }
    }
}
