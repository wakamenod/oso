//! Text-grid snapshots (ADR 0037, layer 3; ADR 0045): key sequences run
//! through the [`Dispatcher`], then the screen is compared as text.
//!
//! Must not depend on: `app`, winit, the renderer or the GPU; these run on
//! every OS with no window.
//!
//! The tests live here because `oso` is a binary crate, so `tests/` cannot
//! reach the `Dispatcher`. The grid draws through the code the renderer uses
//! (`DisplayCluster::for_each_run`, `Window::cursor_point`,
//! `motion::cursor_box`, `frame::cursor_rect`), so a snapshot fails when
//! the cells on screen change. Pixels are not covered (ADR 0037, layer 4).
//!
//! A frame is its regions from the top (ADR 0057). Each row of the text area is
//! one line between `│`, the window's status row's between `=` and the echo area's between
//! `"`. The status row comes first in each window, as the header the app has by default
//! (ADR 0300); a scenario that asks for the modeline has it last. Below a row that needs it,
//! a line between `:` marks its cells. See `docs/dev/testing.md`. The status row holds the
//! modeline's spans in their order, not the header's pill and right group, which the app's
//! scene tests check. It and the echo area are the spans the app draws,
//! laid out by `text_clusters`, as the renderer does. A preedit is read into its row
//! through `row_clusters` and placed by `motion::cursor_box`, as the renderer does,
//! and a line between `_` below its row marks its underline with `-` and the segment
//! being converted with `=` (ADR 0069). A line between `+` below a row marks with `*`
//! the cells a region takes, from `Editor::region_cells`, as the renderer fills them
//! (ADR 0071), and with `#` and `~` the current isearch match and the others in view,
//! from `Editor::isearch_cells` (ADR 0082), and with `l`, `t` and `f` the current line's
//! band, trailing whitespace and the cursor flash after a step whose last key flashes
//! (ADR 0097), and with `a`, `r`, `A`, `R`, `h` and `c` a review's added and removed lines,
//! their refined words, its headers and its cards, from `Editor::review_cells` (ADR 0122). A jump's matches are `~` too, and its labels, from `Editor::jump_cells`, are
//! `J` under each one's first key and `j` under the keys after it, over every other mark, with
//! a line between `@` below that gives the keys at their cells (ADR 0116). On the line between
//! `:`, `.` marks the cells
//! of the boxes of the cursors other than the primary, drawn as dim outlines, from
//! `Editor::other_cursor_cells` (ADR 0091).
//!
//! In a buffer a language server follows, the gutter's first cell is its sign column, with
//! `E`, `W` or `I` for a line's sign. A line between `%` below a row marks with `E`, `W` and `I`
//! the cells of each severity's wavy line, in lower case where the text is faded too, and with
//! `u` the cells only faded; a line between `$` marks struck cells with `s`. All of them come
//! from `Editor::diagnostic_cells` and `Gutter::signs` (ADR 0138).
//!
//! With several tiled windows, each comes in the tree's order after a line that says where it
//! starts and whether it is selected; a divider at a window's right ends its rows and status row
//! with `┃`, and the status row of a window that is not selected, as every window beneath a
//! prompt, is between `-`. Only the selected window, or the one a prompt came from, has a region, a
//! band, a flash and isearch's matches, and the others' cursors are `o` (ADR 0112). A jump's
//! matches and labels show in every window.
//!
//! An open prompt's float comes after the frame, as the innermost prompt's cells from its
//! place: its ring as a box of `┌─┐`, and inside it the label, the answer and a message
//! (ADR 0072). Beneath it, the window's hollow cursor is marked `o` in place of `^`. That
//! the float hides what is under it is the renderer's, checked in its scene tests.
//! The completion popup at point comes after it: where it is, then its rows, the selected one
//! with `>` and what matched marked `*` below (ADR 0138). A buffer float that shows comes before
//! the popup: where it and its text are, then its rows between `║`, its cursor `^` below its row
//! (ADR 0193, ADR 0310).

use oso_core::buffer::Buffer;

use oso_core::display_map::{Preedit, text_clusters};
use oso_core::editor::{Editor, Preview, Status};
use oso_core::frame::{self, CellRect, FrameSize};
use oso_core::key::KeySequence;
use oso_core::minibuffer::{self, Kind, Prompt, PromptLayout};
use oso_core::motion;
use oso_core::window::{Screen, ViewSize};

use super::Dispatcher;
use super::motion_tests::drain;

#[cfg(test)]
mod diagnostics;
mod hover;
#[cfg(test)]
mod jumps;
#[cfg(test)]
mod org;
mod popup;
mod preview;
mod questions;
#[cfg(test)]
mod review;
mod rows;
mod text_area;
#[cfg(test)]
mod windows;
#[cfg(test)]
mod wrap;
use preview::preview_row;
use rows::{Style, blank_row, draw_row, draw_run, screen_row};
use text_area::draw_text_area;

/// The frame's screen: its regions from the top, one line per row and one per
/// marked row.
fn text_grid(editor: &Editor) -> String {
    flashing_grid(editor, false)
}

/// As [`text_grid`], with the cursor flash at full strength if `flashing` (ADR 0097).
///
/// With several tiled windows, each comes in the tree's order after a line that says where it
/// starts, its rows and status row ended by `┃` while it has a divider at its right, and the
/// status row of a window that is not selected between `-` (ADR 0112). The status row comes
/// first under headers, last under the modeline (ADR 0300).
fn flashing_grid(editor: &Editor, flashing: bool) -> String {
    let regions = editor.frame();
    let tiled = editor.tiled().0.id();
    let several = regions.windows().len() > 1;
    let mut status = Status::default();
    let mut lines = Vec::new();
    let mut screen = Screen::default();
    for (id, window) in regions.windows() {
        // What the frame draws there: while `C-x b` previews behind it, the stand-in's regions,
        // rows, gutter and modeline (ADR 0232).
        let drawn = (editor.drawn_excerpt(*id).map(|(_, _, regions, _)| regions))
            .or_else(|| editor.drawn_window(*id).map(|(_, _, regions)| regions));
        let window = drawn.as_ref().unwrap_or(window);
        let (text, divider) = (window.text, window.divider.map_or(0, |d| d.columns));
        let (rows, header) = (text.rows + window.header.rows, window.header);
        let columns = window.gutter.columns + text.columns + divider;
        // A header is the window's first row, a modeline its last (ADR 0300).
        let first = header.rows > 0 && header.row < text.row;
        if several {
            let selected = if *id == tiled { ", selected" } else { "" };
            let top = if first { header.row } else { text.row };
            lines.push(format!(
                "{id:?} at row {top}, column {}: {rows} x {columns}{selected}",
                window.gutter.column
            ));
        }
        if rows == 0 || columns == 0 {
            continue;
        }
        editor.drawn_status_into(*id, &mut status);
        editor.drawn_screen_of(*id, &mut screen);
        let flash = editor.flash_cells(*id, &screen).filter(|_| flashing);
        let start = lines.len();
        draw_text_area(editor, (*id, window), &screen, flash, &mut lines);
        let body: Vec<String> = if first {
            lines.drain(start..).collect()
        } else {
            Vec::new()
        };
        let modeline = [
            &status.warnings[..],
            &status.name[..],
            &status.project[..],
            status.restricted,
            // The server's state and its counts (ADR 0138), which the app draws in their faces.
            &status.lsp[..],
            &status.lsp_counts[..],
            &status.waits[..],
            &status.state[..],
            &status.region[..],
        ];
        let edge = if status.selected { '=' } else { '-' };
        let start = lines.len();
        draw_spans(&modeline, header, edge, &mut lines);
        if window.divider.is_some()
            && let Some(line) = lines.get_mut(start)
        {
            line.push('┃');
        }
        lines.extend(body);
    }
    editor.status_into(tiled, &mut status);
    let echo = [status.echo_warnings(), &status.echo[..]];
    draw_spans(&echo, regions.echo, '"', &mut lines);
    draw_float(editor, &mut lines);
    hover::draw_hover(editor, &mut lines);
    questions::draw_buffer_float(editor, &mut lines);
    popup::draw_popup(editor, &mut lines);
    lines.join("\n")
}

/// The innermost prompt's float, if one is open: where it is, then its cells. The answer's
/// field shows as `[` and `]` in the padding beside it, and a key's chip as `[y]`. A list's
/// rows follow, the selected one with `>` beside it and what matched marked `*` below.
fn draw_float(editor: &Editor, lines: &mut Vec<String>) {
    let (Some(prompt), Some(layout)) = (editor.prompt(), editor.prompt_layout()) else {
        return;
    };
    let (outer, inner) = (layout.regions.outer, layout.regions.inner);
    lines.push(format!(
        "float at row {}, column {}: {} x {}",
        outer.row, outer.column, outer.rows, outer.columns
    ));
    let framed = layout.regions.inner != layout.regions.outer;
    let edge = if framed { '│' } else { '|' };
    let label = prompt.label();
    let rows = &layout.label;
    // Rows of padding above what it shows, as a completion's float has.
    for _ in outer.row..inner.row {
        lines.push(format!("{edge}{}{edge}", " ".repeat(outer.columns)));
    }
    for index in 0..inner.rows {
        let row = inner.row + index;
        // What goes on the row, by column from the inner cells' left edge.
        let mut parts: Vec<(usize, String, Vec<char>)> = Vec::new();
        let cells = layout.label_cells;
        if (cells.row..cells.row + cells.rows).contains(&row) {
            let at = row - cells.row;
            let cut = if at + 1 == rows.len() && layout.label_cut {
                minibuffer::CUT
            } else {
                ""
            };
            let text = rows.get(at).map_or("", |range| &label[range.clone()]);
            let (text, marks) = spans_row(&[text, cut], cells.columns);
            parts.push((cells.column - inner.column, text, marks));
        }
        if row == layout.input.row && layout.input.columns > 0 {
            let (text, marks) = draw_input(editor, layout.input);
            parts.push((layout.input.column - inner.column, text, marks));
        }
        if row == layout.count.row && layout.count.columns > 0 {
            parts.extend(draw_count(editor, prompt, layout));
        }
        if row == layout.message.row && layout.message.columns > 0 {
            let message = prompt.message().unwrap_or("");
            let (message, cut) = minibuffer::fit_message(message, layout.message.columns);
            let (text, marks) = spans_row(&[" [", message, cut, "]"], layout.message.columns);
            parts.push((layout.message.column - inner.column, text, marks));
        }
        draw_keys(prompt, layout, row, &mut parts);
        parts.sort_by_key(|part| part.0);
        let (mut text, mut marks) = (String::new(), Vec::new());
        for (column, part, part_marks) in parts {
            let gap = column.saturating_sub(marks.len());
            text.extend(std::iter::repeat_n(' ', gap));
            marks.extend(std::iter::repeat_n(' ', gap));
            text.push_str(&part);
            marks.extend(part_marks);
        }
        let gap = inner.columns.saturating_sub(marks.len());
        text.extend(std::iter::repeat_n(' ', gap));
        marks.extend(std::iter::repeat_n(' ', gap));
        // A field that spans the row shows by brackets in the padding beside it.
        let field = layout.field.columns == inner.columns && row == layout.field.row;
        let (open, close) = if field { ('[', ']') } else { (' ', ' ') };
        let side = (inner.column - outer.column).saturating_sub(1);
        let pad = " ".repeat(side);
        lines.push(format!("{edge}{pad}{open}{text}{close}{pad}{edge}"));
        if marks.iter().any(|&mark| mark != ' ') {
            let marks = marks.into_iter().collect::<String>();
            lines.push(format!(":{pad} {marks} {pad}:"));
        }
        if row == layout.input.row {
            lines.extend(draw_answer_region(editor, inner, &pad));
        }
    }
    draw_candidates(editor, edge, lines);
    let regions = layout.regions;
    if regions.candidates_padded() || regions.candidates.rows == 0 && regions.padded_below() {
        lines.push(format!("└{}┘", "─".repeat(outer.columns)));
    }
}

/// A question's keys on `row`, as chips such as `[y]`, and their verbs, from the inner cells'
/// left.
fn draw_keys(
    prompt: &Prompt,
    layout: &PromptLayout,
    row: usize,
    parts: &mut Vec<(usize, String, Vec<char>)>,
) {
    let inner = layout.regions.inner;
    let keys = layout.keys.iter().zip(&layout.verbs).zip(minibuffer::KEYS);
    let verbs = match prompt.kind() {
        Kind::Question { verbs, .. } => verbs,
        _ => ["", ""],
    };
    for (((key, verb), shown), said) in keys.zip(verbs) {
        if row == key.row && key.columns > 0 {
            let chip = format!("[{}]", shown.trim());
            let (text, marks) = spans_row(&[&chip], key.columns);
            parts.push((key.column - inner.column, text, marks));
        }
        if row == verb.row && verb.columns > 0 {
            let (text, marks) = spans_row(&[" ", said], verb.columns);
            parts.push((verb.column - inner.column, text, marks));
        }
    }
}

/// A list's count, such as `3/57`, at the start of its cells, from the inner cells' left.
fn draw_count(
    editor: &Editor,
    prompt: &Prompt,
    layout: &PromptLayout,
) -> Option<(usize, String, Vec<char>)> {
    let candidates = prompt.candidates()?;
    let place = candidates.selected().map_or(0, |place| place + 1);
    let more = if editor.files_cut() { "+" } else { "" };
    let count = if editor.files_pending() {
        "…/…".to_owned()
    } else {
        format!("{place}/{}{more}", candidates.len())
    };
    let (text, marks) = spans_row(&[&count], layout.count.columns);
    Some((
        layout.count.column - layout.regions.inner.column,
        text,
        marks,
    ))
}

/// The line under the answer's row marking its region with `*`, if it shows one.
fn draw_answer_region(editor: &Editor, inner: CellRect, pad: &str) -> Option<String> {
    let mut region = Vec::new();
    let mut answer = Screen::default();
    editor.prompt_screen(&mut answer);
    editor.prompt_region_cells(&answer, &mut region);
    let mut marks = vec![' '; inner.columns];
    for cells in &region {
        let start = cells.column - inner.column;
        marks[start..start + cells.columns].fill('*');
    }
    let marks = marks.into_iter().collect::<String>();
    marks
        .contains('*')
        .then(|| format!("+{pad} {marks} {pad}+"))
}

/// The annotation of the candidate at `place`: with no preview beside the list, as `C-x b`'s,
/// the selected row says it may hold secrets, as the app's float does (ADR 0232).
fn annotation<'a>(
    editor: &Editor,
    layout: &PromptLayout,
    (place, candidate): (usize, &'a oso_core::complete::Candidate),
) -> &'a str {
    let selected = editor
        .prompt()
        .and_then(|prompt| prompt.candidates())
        .and_then(|candidates| candidates.selected());
    let withheld = layout.regions.preview.columns == 0
        && selected == Some(place)
        && editor.preview() == Some(Preview::Withheld);
    if withheld {
        "may hold secrets"
    } else {
        candidate.annotation()
    }
}

/// A list's rows below the answer's padding, as the renderer draws them.
fn draw_candidates(editor: &Editor, edge: char, lines: &mut Vec<String>) {
    let (Some(prompt), Some(layout)) = (editor.prompt(), editor.prompt_layout()) else {
        return;
    };
    let (Some(candidates), rows) = (prompt.candidates(), layout.regions.candidates) else {
        return;
    };
    if rows.rows == 0 {
        return;
    }
    let outer = layout.regions.outer;
    let pad = " ".repeat((rows.column - outer.column).saturating_sub(1));
    // A row of padding between the answer and the list, where the float has one.
    let inner = layout.regions.inner;
    if rows.row > inner.row + inner.rows {
        lines.push(format!("{edge}{}{edge}", " ".repeat(outer.columns)));
    }
    let named = candidates
        .shown(rows.rows)
        .map(|(_, candidate)| (candidate.text(), candidate.binding()));
    let column = minibuffer::annotation_column(named, rows.columns);
    let mut highlights = Vec::new();
    for index in 0..rows.rows {
        let place = candidates.top() + index;
        let (beside, beside_marks) = preview_row(editor, layout, index);
        // A search's matches in the preview, marked below its row (ADR 0114).
        let preview_marks = beside_marks
            .iter()
            .any(|mark| *mark != ' ')
            .then(|| format!(" {}", beside_marks.iter().collect::<String>()));
        let Some(candidate) = candidates.get(place) else {
            let blank = " ".repeat(rows.columns);
            lines.push(format!("{edge}{pad} {blank}{beside} {pad}{edge}"));
            if let Some(preview_marks) = &preview_marks {
                lines.push(format!(":{pad} {blank}{preview_marks} {pad}:"));
            }
            continue;
        };
        let (text, binding) = (candidate.text(), candidate.binding());
        let note = annotation(editor, layout, (place, candidate));
        let row = minibuffer::candidate_row(text, binding, note, rows.columns, column);
        let shown = &text[..row.text];
        let mut spans = vec![shown.to_owned()];
        let mut used = minibuffer::cells_of(shown);
        if row.text_cut {
            spans.push(minibuffer::CUT.to_owned());
            used += 1;
        }
        if let Some(column) = row.binding {
            spans.push(" ".repeat(column - used) + "(" + binding + ")");
            used = column + minibuffer::cells_of(binding) + 2;
        }
        if let Some((column, bytes, cut)) = row.annotation {
            let cut = if cut { minibuffer::CUT } else { "" };
            spans.push(" ".repeat(column - used) + &note[..bytes] + cut);
        }
        let spans: Vec<&str> = spans.iter().map(String::as_str).collect();
        let (line, _) = spans_row(&spans, rows.columns);
        let side = if candidates.selected() == Some(place) {
            '>'
        } else {
            ' '
        };
        lines.push(format!("{edge}{pad}{side}{line}{beside} {pad}{edge}"));
        candidates.query().highlights(candidate, &mut highlights);
        let mut marks = vec![' '; rows.columns];
        for range in &highlights {
            let (start, end) = (range.start.min(shown.len()), range.end.min(shown.len()));
            let from = minibuffer::cells_of(&shown[..start]);
            let to = minibuffer::cells_of(&shown[..end]).min(rows.columns);
            marks[from..to].fill('*');
        }
        if marks.contains(&'*') || preview_marks.is_some() {
            lines.push(format!(
                ":{pad} {}{} {pad}:",
                marks.into_iter().collect::<String>(),
                preview_marks.as_deref().unwrap_or("")
            ));
        }
    }
}

/// The answer's cells in `area`, as the renderer draws them: the prompt's window, or one `*`
/// per character of a passphrase.
fn draw_input(editor: &Editor, area: CellRect) -> (String, Vec<char>) {
    let (window, buffer) = editor.current();
    let display = buffer.display();
    let point = window.cursor_point(&display);
    let mut screen = Screen::default();
    editor.prompt_screen(&mut screen);
    if editor
        .prompt()
        .is_some_and(|prompt| prompt.kind() == Kind::Passphrase)
    {
        let cursor = window.selections.primary().cursor;
        let (stars, column) = minibuffer::mask(buffer.text(), cursor, area.columns);
        let mut marks = vec![' '; area.columns];
        if let Some(mark) = marks.get_mut(column) {
            *mark = '^';
        }
        let text = "*".repeat(stars) + &" ".repeat(area.columns - stars);
        return (text, marks);
    }
    let (place, cells) = motion::cursor_box(&display, point, None);
    let cursor = frame::cursor_rect(area, &screen, place, cells).map_or(0..0, |cells| {
        let start = cells.column - area.column;
        start..start + cells.columns
    });
    let style = Style {
        cursor: '^',
        whitespace: false,
    };
    match screen_row(&screen, 0, area.columns) {
        Some(row) => draw_row(&display, &row, cursor, None, style),
        None => blank_row(area.columns),
    }
}

/// A region of at most one row, between `edge`s: `spans`, one after the other, up to
/// its last column.
fn draw_spans(spans: &[&str], area: CellRect, edge: char, lines: &mut Vec<String>) {
    if area.rows == 0 {
        return;
    }
    let (text, marks) = spans_row(spans, area.columns);
    lines.push(format!("{edge}{text}{edge}"));
    if marks.iter().any(|&mark| mark != ' ') {
        let marks: String = marks.into_iter().collect();
        lines.push(format!(":{marks}:"));
    }
}

/// `spans`, one after the other, in a row of `columns` cells, and a mark for each.
pub(super) fn spans_row(spans: &[&str], columns: usize) -> (String, Vec<char>) {
    let mut text = String::new();
    let mut marks = vec![' '; columns];
    let mut drawn = 0;
    let mut next = 0;
    for span in spans {
        for cluster in text_clusters(span, next) {
            next = cluster.column + cluster.cells;
            cluster.for_each_run(|run| {
                let end = (run.column + run.cells).min(columns);
                if run.column < end {
                    draw_run(&run, run.column, &mut marks[run.column..end], &mut text);
                    drawn = end;
                }
            });
        }
    }
    text.extend(std::iter::repeat_n(' ', columns - drawn));
    (text, marks)
}

/// How `bytes` reads in a snapshot's description: no raw invisible characters
/// or invalid bytes.
fn describe(bytes: &[u8]) -> String {
    let mut out = String::new();
    for chunk in bytes.utf8_chunks() {
        out.extend(chunk.valid().chars().flat_map(char::escape_debug));
        for byte in chunk.invalid() {
            out.push_str(&format!("\\x{byte:02X}"));
        }
    }
    out
}

/// Lays each window out with its header first, as the app does by default (ADR 0300), and
/// turns the visual aids off, so that a scenario shows only the aids it turns on (ADR 0097).
fn as_the_app(editor: &mut Editor) {
    editor.set_window_line(frame::WindowLine::Header);
    editor.set_visual_aids(oso_core::editor::VisualAids {
        whitespace: false,
        current_line: false,
        flash: false,
        line_numbers: false,
    });
}

/// An editor showing `bytes` in a window of `rows` by `columns`, with the visual aids off.
fn open(bytes: &[u8], (rows, columns): (usize, usize)) -> Editor {
    let mut editor = Editor::with_buffer(Buffer::from_bytes("test", bytes));
    as_the_app(&mut editor);
    editor.set_view_size(ViewSize::new(rows, columns));
    editor
}

/// Compares `frames` of a scenario on `bytes` with the snapshot `name`.
fn assert_frames(name: &str, bytes: &[u8], frames: &[String]) {
    let mut settings = insta::Settings::clone_current();
    settings.set_prepend_module_to_snapshot(false);
    settings.set_omit_expression(true);
    settings.set_description(format!("text: {}", describe(bytes)));
    settings.bind(|| insta::assert_snapshot!(name, frames.join("\n\n")));
}

/// Opens `text` in a window of `size` (rows, columns) and checks one frame per
/// entry of `steps`: the keys to press first, on top of the earlier ones, or `run:` and a
/// command's name, with a count after a space, to run it as the control socket does.
fn check(name: &str, text: impl AsRef<[u8]>, size: (usize, usize), steps: &[&str]) {
    check_bytes(name, text.as_ref(), size, steps);
}

fn check_bytes(name: &str, bytes: &[u8], size: (usize, usize), steps: &[&str]) {
    check_editor(name, bytes, open(bytes, size), steps);
}

/// As [`check`], with the whole frame given in rows and columns, so that the rows
/// it reserves come out of them.
fn check_frame(name: &str, text: &str, (rows, columns): (usize, usize), steps: &[&str]) {
    let mut editor = Editor::with_buffer(Buffer::from_bytes("test", text.as_bytes()));
    as_the_app(&mut editor);
    editor.set_frame_size(FrameSize { rows, columns });
    check_editor(name, text.as_bytes(), editor, steps);
}

fn check_editor(name: &str, bytes: &[u8], editor: Editor, steps: &[&str]) {
    run_steps(name, bytes, editor, Dispatcher::new(), steps);
}

fn run_steps(
    name: &str,
    bytes: &[u8],
    mut editor: Editor,
    mut dispatcher: Dispatcher,
    steps: &[&str],
) {
    let mut frames = Vec::new();
    for &keys in steps {
        if let Some(command) = keys.strip_prefix("run:") {
            // A command by its name and a count, for those with no keys.
            let mut words = command.split(' ');
            let name = words.next().unwrap_or_default();
            let count = words.next().map(|count| count.parse().unwrap());
            let (_, result) = dispatcher.run_command(&mut editor, name, count);
            assert_eq!(result, Ok(()), "{keys}");
        } else if !keys.is_empty() {
            let sequence: KeySequence = keys.parse().unwrap();
            // A key at a time, each with what isearch's worker gives it before the next, as
            // when it is typed: a key searches on its own for a few milliseconds only, and a
            // search left to the worker that the next key replaces leaves no place to go back
            // to with DEL.
            for key in sequence.0 {
                dispatcher.handle_keys(&mut editor, [key]);
                drain(&mut editor);
            }
            assert!(dispatcher.pending().is_empty(), "{keys} left a prefix");
        }
        // Whether the step's last key flashes, as the app asks after each input.
        let flashing = dispatcher.take_view_jumped() == Some(true);
        // isearch's count, as its worker would give it before the frame.
        drain(&mut editor);
        let keys = if keys.is_empty() { "none" } else { keys };
        frames.push(format!(
            "keys: {keys}\n{}",
            flashing_grid(&editor, flashing)
        ));
    }
    assert_frames(name, bytes, &frames);
}

// `cfg(test)` again so that the size limit counts the grid and its helpers, not
// the scenarios, which grow with every visible feature (ADR 0045).
#[cfg(test)]
mod scenarios {
    use super::*;

    /// The commands `M-x` lists in [`check_m_x`]: enough to fill and scroll its list and to
    /// narrow it, and none that a new command would push out of it.
    const M_X_COMMANDS: [&str; 28] = [
        "undo",
        "yank",
        "insert",
        "newline",
        "find-file",
        "goto-line",
        "kill-line",
        "kill-word",
        "next-line",
        "undo-redo",
        "edit-lines",
        "load-theme",
        "write-file",
        "beacon-mode",
        "delete-char",
        "kill-buffer",
        "next-buffer",
        "save-buffer",
        "forward-char",
        "forward-word",
        "end-of-buffer",
        "revert-buffer",
        "isearch-forward",
        "previous-buffer",
        "switch-to-buffer",
        "mark-whole-buffer",
        "kill-buffer-anyway",
        "beginning-of-buffer",
    ];

    /// As [`check_frame`], with `M-x` listing only [`M_X_COMMANDS`], so that a new command
    /// changes neither the list nor its count. That `M-x` lists every command is checked in
    /// `extended`'s tests.
    fn check_m_x(name: &str, text: &str, (rows, columns): (usize, usize), steps: &[&str]) {
        let mut editor = Editor::with_buffer(Buffer::from_bytes("test", text.as_bytes()));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize { rows, columns });
        let mut dispatcher = Dispatcher::new();
        dispatcher.list_only_in_m_x(&M_X_COMMANDS);
        run_steps(name, text.as_bytes(), editor, dispatcher, steps);
    }

    #[test]
    fn full_width_and_half_width() {
        check(
            "widths_japanese",
            "日本語abc\nｱｲｳ半角\nＡＢＣ全角\n",
            (4, 16),
            &[""],
        );
    }

    #[test]
    fn emoji_and_combining_marks_take_their_cluster_width() {
        let text = "👨\u{200d}👩\u{200d}👧|family\n🇯🇵|flag\n🍣|sushi\n1\u{fe0f}\u{20e3}|keycap\n\
                    か\u{3099}|voiced\ne\u{301}|acute\n\u{301}|lone mark";
        check("widths_emoji_and_marks", text, (7, 16), &[""]);
    }

    #[test]
    fn tabs_reach_the_next_stop() {
        let text = "a\tb\n\tc\n日本\td\n1234567\te\n12345678\tf";
        check("tabs", text, (5, 24), &["", "C-n C-f C-f"]);
    }

    #[test]
    fn line_breaks_and_lone_carriage_returns() {
        check(
            "line_endings",
            "crlf\r\nlone\rcr\nlf\r\n\r\nend\r",
            (6, 12),
            &["", "C-n C-f C-f C-f C-f"],
        );
    }

    #[test]
    fn control_characters_are_escapes() {
        check(
            "controls",
            "bell\x07 del\x7f nul\0\nc1\u{85} esc\x1b[31m",
            (2, 24),
            &[""],
        );
    }

    /// The keys that run `command` from `M-x`.
    fn m_x(command: &str) -> String {
        let typed: Vec<String> = command.chars().map(String::from).collect();
        format!("M-x {} RET", typed.join(" "))
    }

    #[test]
    fn whitespace_marks_tabs_and_spaces_and_fills_trailing_runs_but_the_cursors() {
        let text = "a\tb\u{3000}c\u{a0}d  \ne\t \nf  \n";
        let on = m_x("global-whitespace-mode");
        check("whitespace_marks", text, (4, 24), &["", &on, "C-n"]);
    }

    #[test]
    fn the_current_line_band_follows_the_primary_cursor() {
        let on = m_x("global-hl-line-mode");
        check(
            "current_line_band",
            "one\ntwo\nthree\n",
            (4, 12),
            &[&on, "C-n"],
        );
    }

    #[test]
    fn the_cursor_flashes_after_a_jump_and_not_after_a_step() {
        let text: String = (1..=30).map(|n| format!("line {n}\n")).collect();
        let on = m_x("beacon-mode");
        let steps = [&on[..], "C-n", "C-v", "C-p", "M-v", "M->", "C-x b RET"];
        check("cursor_flash", text, (8, 16), &steps);
    }

    #[test]
    fn line_numbers_take_a_gutter_and_follow_the_view() {
        let text: String = (1..=12).map(|n| format!("line {n}\n")).collect();
        let on = m_x("global-display-line-numbers-mode");
        let steps = [&on[..], "C-n", "M->", "C-x h"];
        check("line_numbers", text, (5, 16), &steps);
    }

    #[test]
    fn invisible_and_bidi_characters_are_boxed() {
        let text =
            "ok\u{202e}evil\nz\u{200b}w\u{200d}j\n\u{2066}iso\u{2069}\nE\u{e0041}tag\na\u{feff}b";
        check("invisible_and_bidi", text, (5, 24), &[""]);
    }

    #[test]
    fn characters_past_a_clusters_limits_are_boxed() {
        let at_limit = format!("e{}", "\u{301}".repeat(8));
        let past_limit = format!("o{}", "\u{301}".repeat(10));
        let text = format!("{at_limit}x\n{past_limit}x\n");
        let steps = ["", "C-n C-f", "C-f", "C-f", "C-f"];
        check("past_cluster_limits", &text, (3, 24), &steps);
    }

    #[test]
    fn invalid_bytes_are_escapes() {
        check(
            "invalid_bytes",
            b"a\xFFb\n\xE3\x81x\n\xC0\xAF\n",
            (4, 16),
            &["", "C-f"],
        );
    }

    #[test]
    fn escapes_differ_from_text_that_reads_the_same() {
        check(
            "escapes_and_lookalikes",
            b"^M \\xFF U+202E\n\r \xFF \xE2\x80\xAE\n".as_slice(),
            (2, 20),
            &[""],
        );
    }

    #[test]
    fn the_cursor_box_covers_its_whole_cluster() {
        let text = "日a👨\u{200d}👩\u{200d}👧🇯🇵か\u{3099}\tb\r\u{202e}";
        let steps = [
            "", "C-f", "C-f", "C-f", "C-f", "C-f", "C-f", "C-f", "C-f", "C-f",
        ];
        check("cursor_box", text, (1, 32), &steps);
        check("cursor_on_invalid_byte", b"a\xFF", (1, 8), &["", "C-f"]);
    }

    #[test]
    fn page_keys_scroll_by_a_screen() {
        let text: String = (0..12).map(|i| format!("line {i:02}\n")).collect();
        let steps = ["", "C-v", "C-v", "C-v", "M-v", "M-v", "M-v", "M->", "M-<"];
        check("page_scrolling", text, (5, 12), &steps);
    }

    #[test]
    fn the_cursor_and_the_view_stop_above_the_reserved_rows() {
        let text: String = (0..12).map(|i| format!("line {i:02}\n")).collect();
        let steps = ["", "C-n C-n C-n", "C-n", "C-v", "M->", "M-<"];
        check_frame("frame_reserved_rows", &text, (6, 12), &steps);
    }

    #[test]
    fn the_sideways_wheel_can_leave_the_cursor_on_a_cluster_cut_at_the_left_edge() {
        let text = "日本語日本語日本語\n";
        let mut editor = open(text.as_bytes(), (1, 10));
        let mut frames = vec![format!("wheel: none\n{}", text_grid(&editor))];
        editor.scroll_view_sideways(editor.tiled().0.id(), 1);
        frames.push(format!("sideways: 1\n{}", text_grid(&editor)));
        editor.scroll_view_sideways(editor.tiled().0.id(), 1);
        frames.push(format!("sideways: 1, out of view\n{}", text_grid(&editor)));
        assert_frames("cursor_cut_at_the_left_edge", text.as_bytes(), &frames);
    }

    #[test]
    fn a_prompt_hangs_from_the_top_and_its_answer_scrolls_sideways() {
        let text = "# Notes\n\nAgenda\n- budget\n- hiring\n- office\n";
        let steps = [
            "M-g g",
            "4 2",
            "C-a C-b",
            "C-e 0 1 2 3 4 5 6 7 8 9 0 1 2 3 4 5 6 7 8 9 0 1 2",
            "C-g",
        ];
        check_frame("prompt_goto_line", text, (10, 64), &steps);
    }

    #[test]
    fn a_question_has_its_keys_on_a_row_and_breaks_when_it_is_long() {
        let text = "notes\n";
        check_frame("prompt_question", text, (8, 64), &["x C-x C-c", "a"]);
        check_frame("prompt_long_question", text, (8, 30), &["x C-x C-c"]);
    }

    #[test]
    fn a_nested_prompt_shows_alone_with_its_depth() {
        check_frame(
            "prompt_nested",
            "notes\n",
            (8, 64),
            &["x M-g g 4 C-x C-c", "C-g"],
        );
    }

    #[test]
    fn a_short_frame_gives_up_the_padding_then_the_gap_then_shares_a_row() {
        check_frame("prompt_in_5_rows", "notes\n", (5, 64), &["M-g g 1"]);
        check_frame("prompt_in_4_rows", "notes\n", (4, 64), &["M-g g 1"]);
        check_frame(
            "prompt_in_3_rows",
            "notes\n",
            (3, 64),
            &["M-g g 1", "C-g x C-x C-c"],
        );
    }

    #[test]
    fn m_x_lists_commands_below_the_answer_with_their_keys_and_summaries() {
        let text = "# Notes\n\nAgenda\n- budget\n";
        let steps = [
            "M-x",
            "f o r w",
            "C-n",
            "SPC , w",
            "C-a C-SPC C-e",
            "C-g C-g",
        ];
        check_m_x("complete_m_x", text, (30, 100), &steps);
    }

    #[test]
    fn c_x_b_previews_the_selected_buffer_but_never_one_that_may_hold_secrets() {
        let mut editor = Editor::with_buffer(Buffer::from_text("plan.md", "budget\nhiring\n"));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let path = std::path::PathBuf::from("/tmp/.env");
        let mut secret = Buffer::visiting(path.clone());
        secret.finish_empty();
        secret.judge_secret(Some(&[path]));
        let secret = editor.add_buffer(secret);
        editor.show(secret);
        let notes = editor.add_buffer(Buffer::from_text("test", "notes\n"));
        editor.show(notes);
        check_editor(
            "buffers_preview",
            b"notes\n",
            editor,
            &["C-x b", "C-n", "C-g"],
        );
    }

    /// An editor on `plan.md` that remembers recent files under a home directory, so that
    /// their rows read the same on every OS (ADR 0148).
    fn with_recent_files() -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("plan.md", "budget\nhiring\n"));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let home = if cfg!(windows) {
            std::path::PathBuf::from(r"C:\Users\me")
        } else {
            std::path::PathBuf::from("/home/me")
        };
        editor.set_home(Some(home.clone()));
        editor.remember_recent_files([
            home.join("notes").join("todo.md"),
            home.join("src").join("main.rs"),
        ]);
        editor
    }

    #[test]
    fn c_x_b_lists_recent_files_after_the_buffers_and_never_reads_one_to_preview() {
        let editor = with_recent_files();
        check_editor(
            "buffers_recent_files",
            b"budget\nhiring\n",
            editor,
            &["C-x b", "C-n C-n", "C-g"],
        );
    }

    #[test]
    fn c_m_n_draws_a_recent_files_first_lines_behind_the_float_until_a_buffers_row() {
        // The host's read stands in for the preview's thread (ADR 0232, PR B).
        let mut editor = with_recent_files();
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        for keys in ["C-x b", "C-n C-n", "C-M-n", "read", "C-p"] {
            if keys == "read" {
                let request = editor.take_preview_request().unwrap();
                let at = (1, oso_core::editor::VisitColumn::Chars(0));
                let lines = b"# Todo\n\n- budget\n- hiring\n";
                let excerpt = oso_core::editor::Excerpt::new(lines, 1, at, None);
                let read = oso_core::editor::FilePreviewRead::Text(excerpt);
                editor.preview_read(request.generation, read);
                editor.follow_cursor();
            } else {
                let sequence: KeySequence = keys.parse().unwrap();
                dispatcher.handle_keys(&mut editor, sequence.0);
            }
            frames.push(format!("keys: {keys}\n{}", flashing_grid(&editor, false)));
        }
        assert_frames("buffers_recent_file_behind", b"budget\nhiring\n", &frames);
    }

    #[test]
    fn m_s_l_draws_the_selected_match_behind_the_float_and_c_g_leaves_the_window() {
        // The search runs here as on the host's thread (ADR 0233).
        let text: String = (1..=40)
            .map(|line| {
                let mark = if line % 12 == 0 { " needle" } else { "" };
                format!("line {line}{mark}\n")
            })
            .collect();
        let mut editor = Editor::with_buffer(Buffer::from_bytes("test", text.as_bytes()));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 24,
            columns: 100,
        });
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        for keys in ["M-s l", "n e e d l e", "search", "C-n", "C-n", "C-g"] {
            if keys == "search" {
                let request = editor.take_line_search_request().unwrap();
                let mut rows = Vec::new();
                let oso_core::editor::LinesEnd::Ended(end) = request.run(&mut |row| {
                    rows.extend(row);
                    true
                }) else {
                    panic!("stopped");
                };
                editor.lines_found(request.generation, rows, Some(end));
                editor.follow_cursor();
            } else {
                let sequence: KeySequence = keys.parse().unwrap();
                dispatcher.handle_keys(&mut editor, sequence.0);
            }
            frames.push(format!("keys: {keys}\n{}", flashing_grid(&editor, false)));
        }
        assert_frames("lines_behind", text.as_bytes(), &frames);
    }

    #[test]
    fn m_g_m_g_draws_the_line_typed_behind_its_prompt_with_line_numbers() {
        // consult-goto-line (ADR 0233): line numbers while it reads, the line typed recentred,
        // other text says so and shows the window's own place, and C-g leaves the window.
        let text: String = (1..=40).map(|line| format!("line {line}\n")).collect();
        let mut editor = Editor::with_buffer(Buffer::from_bytes("test", text.as_bytes()));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 12,
            columns: 60,
        });
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        for keys in ["M-g M-g", "3", "0", ": 4", "x", "C-g"] {
            let sequence: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(&mut editor, sequence.0);
            frames.push(format!("keys: {keys}\n{}", flashing_grid(&editor, false)));
        }
        assert_frames("consult_goto_line", text.as_bytes(), &frames);
    }

    #[test]
    fn c_x_c_r_lists_the_recent_files_newest_first() {
        let editor = with_recent_files();
        check_editor(
            "recent_files_c_x_c_r",
            b"budget\nhiring\n",
            editor,
            &["C-x C-r", "m a i n", "C-g"],
        );
    }

    #[test]
    fn c_dot_previews_the_text_around_each_mark() {
        let text = "# Notes\n\nAgenda\n- budget\n- hiring\n";
        let steps = [
            "M-> C-SPC C-SPC M-< C-n C-n C-SPC C-SPC",
            "C-.",
            "C-n",
            "RET",
        ];
        check_frame("marks_c_dot", text, (24, 100), &steps);
    }

    #[test]
    fn c_x_b_lists_buffers_with_what_they_are_and_c_p_selects_what_is_typed() {
        let steps = ["C-x b", "t e", "C-p", "C-g"];
        check_frame("buffers_c_x_b", "notes\n", (24, 100), &steps);
    }

    #[test]
    fn a_narrow_list_cuts_the_summary_then_drops_it_then_the_key() {
        check_m_x("complete_narrow", "notes\n", (12, 44), &["M-x b u f"]);
    }

    #[test]
    fn a_short_frame_gives_up_candidate_rows_first() {
        check_m_x("complete_in_9_rows", "notes\n", (9, 80), &["M-x", "C-v"]);
        check_m_x("complete_in_7_rows", "notes\n", (7, 80), &["M-x"]);
        check_m_x("complete_in_3_rows", "notes\n", (3, 80), &["M-x"]);
    }

    #[cfg(feature = "dev")]
    #[test]
    fn a_passphrase_shows_one_star_per_character() {
        check_frame(
            "prompt_passphrase",
            "notes\n",
            (8, 64),
            &["<f34> s e c r e t"],
        );
    }

    #[test]
    fn a_small_frame_gives_up_the_reserved_rows_before_the_text() {
        let text = "one\ntwo\nthree\n";
        check_frame("frame_of_3_rows", text, (3, 8), &["", "C-n", "M->"]);
        check_frame("frame_of_2_rows", text, (2, 8), &["", "C-n"]);
        check_frame("frame_of_1_row", text, (1, 8), &["", "C-n"]);
    }

    #[test]
    fn the_view_follows_the_cursor_by_the_fewest_rows() {
        let text: String = (0..8).map(|i| format!("line {i}\n")).collect();
        check(
            "follow_rows",
            text,
            (3, 8),
            &["", "C-n C-n", "C-n", "C-p C-p C-p"],
        );
    }

    #[test]
    fn a_long_line_scrolls_sideways() {
        let text = "0123456789abcdefghijklmnopqrstuvwxyz\nshort\n";
        check(
            "horizontal_scrolling",
            text,
            (3, 12),
            &["", "C-e", "C-b C-b", "C-a", "C-e C-n", "C-p C-e"],
        );
    }

    #[test]
    fn edges_cut_wide_clusters_escapes_and_tabs() {
        let wide = format!("a{}", "あ".repeat(20));
        check("edges_wide", wide, (1, 10), &["", "C-e"]);
        check("edges_label", "\u{202e}\u{202e}", (1, 8), &["", "C-e"]);
        check("edges_tab", "abc\tdef", (1, 5), &["", "C-e"]);
        check(
            "edges_narrower_than_a_cluster",
            "日本",
            (1, 1),
            &["", "C-f"],
        );
    }

    #[test]
    fn an_empty_buffer_shows_only_the_cursor() {
        check("empty_buffer", "", (3, 8), &[""]);
    }

    #[test]
    fn typing_draws_what_was_typed_with_the_cursor_after_it() {
        let steps = [
            "",
            "a b SPC c",
            "日 本",
            "RET 🍣",
            "DEL",
            "C-a TAB",
            "C-z C-z",
            "C-M-z",
        ];
        check("typing", "", (3, 16), &steps);
    }

    #[test]
    fn typing_in_a_line_pushes_its_text_and_a_line_break_its_rows() {
        let steps = ["", "C-f x", "RET", "C-d", "C-z", "C-z", "C-z"];
        check("typing_in_a_line", "ab\ncd\n", (4, 8), &steps);
    }

    #[test]
    fn a_crlf_file_breaks_lines_as_it_does() {
        let steps = ["", "C-f RET", "DEL"];
        check("typing_crlf", "ab\r\ncd\r\n", (3, 8), &steps);
    }

    #[test]
    fn a_typed_mark_joins_its_cluster_and_del_takes_them_together() {
        let steps = ["", "か", "\u{3099}", "x", "DEL", "DEL"];
        check("typing_marks", "", (1, 8), &steps);
    }

    #[test]
    fn typing_past_the_edge_scrolls_sideways() {
        let steps = ["", "a b c d e f", "語", "DEL DEL DEL DEL DEL"];
        check("typing_scrolls_sideways", "012", (1, 8), &steps);
    }

    #[test]
    fn a_window_that_shrinks_and_grows_at_the_end_shows_the_text_again() {
        let text: String = (0..8).map(|i| format!("line {i}\n")).collect();
        let mut editor = open(text.as_bytes(), (4, 8));
        let columns = 8;
        let mut dispatcher = Dispatcher::new();
        dispatcher.handle_keys(&mut editor, "M->".parse::<KeySequence>().unwrap().0);
        let mut frames = vec![format!("keys: M->\n{}", text_grid(&editor))];
        for rows in [2, 6] {
            editor.set_frame_size(FrameSize { rows, columns });
            frames.push(format!("frame rows: {rows}\n{}", text_grid(&editor)));
        }
        assert_frames("frame_grows_at_the_end", text.as_bytes(), &frames);
    }

    #[test]
    fn the_wheel_moves_the_view_and_takes_the_cursor_along() {
        let text: String = (0..8).map(|i| format!("line {i}\n")).collect();
        let mut editor = open(text.as_bytes(), (3, 8));
        let mut frames = vec![format!("wheel: none\n{}", text_grid(&editor))];
        for rows in [2, 100, -1, -100] {
            editor.scroll_view(editor.tiled().0.id(), rows);
            frames.push(format!("wheel: {rows}\n{}", text_grid(&editor)));
        }
        assert_frames("wheel", text.as_bytes(), &frames);
    }

    #[test]
    fn the_wheel_takes_a_cursor_it_moves_back_into_view_sideways() {
        let text: String = (0..8)
            .map(|i| format!("line {i} of some length\n"))
            .collect();
        let mut dispatcher = Dispatcher::new();
        let mut editor = open(text.as_bytes(), (3, 8));
        let keys: KeySequence = "C-n C-e".parse().unwrap();
        dispatcher.handle_keys(&mut editor, keys.0);
        let mut frames = vec![format!("keys: C-n C-e\n{}", text_grid(&editor))];
        editor.scroll_view(editor.tiled().0.id(), 1);
        frames.push(format!(
            "wheel: 1, the cursor stays\n{}",
            text_grid(&editor)
        ));
        editor.scroll_view(editor.tiled().0.id(), 1);
        frames.push(format!("wheel: 1, it moves\n{}", text_grid(&editor)));
        assert_frames("wheel_with_the_view_sideways", text.as_bytes(), &frames);
    }

    #[test]
    fn the_sideways_wheel_moves_the_view_and_the_next_key_comes_back() {
        let text = "日本語の文章で書いている長い行です\nabc\n";
        let mut dispatcher = Dispatcher::new();
        let mut editor = open(text.as_bytes(), (3, 12));
        let mut frames = vec![format!("wheel: none\n{}", text_grid(&editor))];
        for columns in [5, 100, -3] {
            editor.scroll_view_sideways(editor.tiled().0.id(), columns);
            frames.push(format!("sideways: {columns}\n{}", text_grid(&editor)));
        }
        let keys: KeySequence = "C-f".parse().unwrap();
        dispatcher.handle_keys(&mut editor, keys.0);
        frames.push(format!("keys: C-f\n{}", text_grid(&editor)));
        assert_frames("wheel_sideways", text.as_bytes(), &frames);
    }

    #[test]
    fn word_motion_stops_on_whole_clusters_and_deletes_them() {
        let steps = ["", "M-f", "M-f", "M-f", "M-b", "M-d", "C-z", "M-DEL"];
        check(
            "word_motion",
            "か\u{3099}き語の文章で😀 end",
            (1, 24),
            &steps,
        );
    }

    #[test]
    fn word_motion_reaches_a_past_limit_box_and_passes_it() {
        let marks = "\u{301}".repeat(10);
        let steps = ["", "M-f", "C-b", "C-b", "M-b", "M-f", "M-DEL"];
        check(
            "word_motion_past_limit",
            format!("a{marks}b c"),
            (1, 32),
            &steps,
        );
    }

    #[test]
    fn c_a_and_c_e_toggle_where_the_cursor_goes() {
        let steps = ["", "C-a", "C-a", "C-e", "C-e", "C-a"];
        check("mwim", "\t  code  \n", (2, 20), &steps);
    }

    #[test]
    fn line_motion_stays_at_line_ends() {
        let steps = ["", "C-e", "C-n", "C-n", "C-n", "C-p", "C-a"];
        check("track_eol", "short\n\nmuch longer\n", (4, 16), &steps);
    }

    #[test]
    fn a_count_repeats_what_a_key_does_on_screen() {
        let steps = [
            "",
            "C-u x",
            "C-u 3 y",
            "C-u 2 C-u 5",
            "C-u - C-d",
            "C-u C-b",
            "M-2 DEL",
        ];
        check("prefix_argument", "", (2, 20), &steps);
    }

    #[test]
    fn c_l_cycles_where_the_cursors_row_goes() {
        let text: String = (0..20).map(|i| format!("line {i}\n")).collect();
        let steps = ["", "C-u 8 C-n", "C-l", "C-l", "C-l", "M-1 C-l", "C-u C-l"];
        check("recenter", text, (5, 8), &steps);
    }

    #[test]
    fn the_modeline_says_where_the_cursor_is_and_the_echo_area_what_failed() {
        windows::check_modeline_frame(
            "status_modeline_and_echo",
            "ab\ncd\n",
            (5, 40),
            &["", "C-n C-f", "M-> C-f", "C-x C-z", "C-u 5", "C-g"],
        );
    }

    #[test]
    fn a_small_frame_keeps_its_warnings_as_long_as_it_can() {
        let text = "a\u{202e}b\n";
        let mut frames = Vec::new();
        let mut editor = Editor::with_buffer(Buffer::from_bytes("test", text.as_bytes()));
        as_the_app(&mut editor);
        editor.message("Wrote test");
        for rows in [4, 3, 2, 1, 0] {
            editor.set_frame_size(FrameSize { rows, columns: 40 });
            frames.push(format!("frame rows: {rows}\n{}", text_grid(&editor)));
        }
        assert_frames("status_small_frame", text.as_bytes(), &frames);
    }

    #[test]
    fn a_long_name_cannot_push_a_warning_off_the_row() {
        let name = format!("{}.md", "very-long-name-".repeat(10));
        let mut editor = Editor::with_buffer(Buffer::from_text(name, "\u{2066}\n"));
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 4,
            columns: 50,
        });
        let frames = [text_grid(&editor)];
        assert_frames("status_long_name", "\u{2066}\n".as_bytes(), &frames);
    }

    #[test]
    fn a_name_from_disk_is_escaped_on_the_modeline() {
        let name = "a\nb\u{202e}\u{1b}c\tいe\u{301}.txt";
        let mut editor = Editor::with_buffer(Buffer::from_text(name, ""));
        as_the_app(&mut editor);
        editor.message(format!("Wrote {name}"));
        editor.set_frame_size(FrameSize {
            rows: 3,
            columns: 56,
        });
        assert_frames(
            "status_escaped_name",
            name.as_bytes(),
            &[text_grid(&editor)],
        );
    }

    #[test]
    fn a_project_name_from_disk_is_escaped_on_the_modeline() {
        let root = "/w/a\nb\u{202e}\u{1b}c\tいe\u{301}";
        let path = std::path::PathBuf::from(root).join("x.rs");
        let mut buffer = Buffer::visiting(path.clone());
        buffer.apply_load(oso_core::load::decode_all(b"", Default::default()));
        buffer.judge_secret(Some(std::slice::from_ref(&path)));
        buffer.set_baseline(oso_core::buffer::Baseline {
            location: path,
            file: None,
        });
        let mut editor = Editor::with_buffer(buffer);
        as_the_app(&mut editor);
        let id = editor.tiled().0.buffer();
        editor.request_project(id);
        let request = editor.take_project_requests().pop().unwrap();
        let found = oso_core::project::Found {
            root: oso_core::project::RootIdentity {
                path: std::path::PathBuf::from(root),
                identity: None,
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.project_found(&request, Some(found));
        editor.set_frame_size(FrameSize {
            rows: 3,
            columns: 70,
        });
        assert_frames(
            "status_escaped_project",
            root.as_bytes(),
            &[text_grid(&editor)],
        );
    }

    /// An editor on `/w/oso/src/main.rs`, holding `text`, in the project `/w/oso`, in a frame of
    /// 14 rows of 100 columns.
    fn on_main_rs_in_oso(text: &[u8]) -> Editor {
        let path = std::path::PathBuf::from("/w/oso/src/main.rs");
        let mut buffer = Buffer::visiting(path.clone());
        buffer.apply_load(oso_core::load::decode_all(text, Default::default()));
        buffer.judge_secret(Some(std::slice::from_ref(&path)));
        buffer.set_baseline(oso_core::buffer::Baseline {
            location: path,
            file: None,
        });
        let mut editor = Editor::with_buffer(buffer);
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 14,
            columns: 100,
        });
        let id = editor.tiled().0.buffer();
        editor.request_project(id);
        let request = editor.take_project_requests().pop().unwrap();
        let found = oso_core::project::Found {
            root: oso_core::project::RootIdentity {
                path: std::path::PathBuf::from("/w/oso"),
                identity: None,
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.project_found(&request, Some(found));
        editor
    }

    #[test]
    fn c_x_p_f_streams_a_projects_files_and_keeps_the_selected_row() {
        let mut editor = on_main_rs_in_oso(b"");
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        let mut frame = |editor: &Editor, step: &str| {
            frames.push(format!("step: {step}\n{}", text_grid(editor)));
        };
        let keys = |dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str| {
            let sequence: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(editor, sequence.0);
        };
        keys(&mut dispatcher, &mut editor, "C-x p f");
        let walk = editor.take_walk_request().unwrap().generation;
        frame(&editor, "C-x p f, nothing walked yet");
        let batch = |names: &[&str]| names.iter().map(|&name| name.into()).collect();
        editor.files_walked(
            walk,
            batch(&["src/main.rs", "docs/ui.md", "Cargo.toml"]),
            None,
        );
        frame(&editor, "a batch");
        keys(&mut dispatcher, &mut editor, "C-n");
        editor.files_walked(walk, batch(&["a.rs", ".github/ci.yml", "src/lib.rs"]), None);
        frame(&editor, "C-n, then a batch: the row moved to stays");
        let end = Some(oso_core::editor::WalkEnd { cut: false });
        editor.files_walked(walk, batch(&["build.rs"]), end);
        frame(&editor, "the last batch, and the walk ends");
        keys(&mut dispatcher, &mut editor, "r s");
        frame(&editor, "r s");
        assert_frames("project_find_file_streams", b"", &frames);
    }

    #[test]
    fn m_s_r_streams_a_searchs_rows_and_keeps_the_selected_row() {
        let mut editor = on_main_rs_in_oso(b"");
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        let mut frame = |editor: &Editor, step: &str| {
            frames.push(format!("step: {step}\n{}", text_grid(editor)));
        };
        let keys = |dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str| {
            let sequence: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(editor, sequence.0);
        };
        let row = |path: &str, line, text: &str, secret| oso_core::editor::ProjectSearchRow {
            path: path.into(),
            line,
            offset: 0,
            column: 0,
            text: text.into(),
            secret,
        };
        keys(&mut dispatcher, &mut editor, "M-s r");
        frame(&editor, "M-s r, nothing typed");
        keys(&mut dispatcher, &mut editor, "f n");
        let search = editor.take_search_request().unwrap().generation;
        frame(&editor, "f n, nothing found yet");
        editor.rows_found(
            search,
            vec![
                row("src/main.rs", 1, "fn main() {", false),
                row("src/main.rs", 9, "fn run(\u{202e}x) {}", false),
            ],
            None,
        );
        frame(&editor, "a file's rows, a control boxed");
        keys(&mut dispatcher, &mut editor, "C-n");
        editor.rows_found(
            search,
            vec![
                row(".env", 2, "", true),
                row(
                    "src/lib.rs",
                    40,
                    &format!("    {}fn", "x".repeat(120)),
                    false,
                ),
            ],
            None,
        );
        frame(
            &editor,
            "C-n, then more: the row moved to stays, a secret row has no text",
        );
        let end = Some(oso_core::editor::WalkEnd { cut: true });
        editor.rows_found(search, Vec::new(), end);
        frame(&editor, "the search ends at a limit");
        assert_frames("project_search_streams", b"", &frames);
    }

    #[test]
    fn m_s_r_draws_the_row_pressed_behind_the_float_but_never_a_file_that_may_hold_secrets() {
        use oso_core::editor::{Excerpt, FilePreviewRead, ProjectSearchRow, VisitColumn};
        let mut editor = on_main_rs_in_oso(b"// main\nfn main() {\n    run();\n}\n");
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        let mut frame = |editor: &Editor, step: &str| {
            frames.push(format!("step: {step}\n{}", text_grid(editor)));
        };
        let keys = |dispatcher: &mut Dispatcher, editor: &mut Editor, keys: &str| {
            let sequence: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(editor, sequence.0);
        };
        let row = |path: &str, line, column, secret| ProjectSearchRow {
            path: path.into(),
            line,
            offset: 0,
            column,
            text: if secret { "" } else { "fn" }.into(),
            secret,
        };
        keys(&mut dispatcher, &mut editor, "M-s r f n");
        let search = editor.take_search_request().unwrap().generation;
        let long = format!("{}fn far()", "x".repeat(150));
        editor.rows_found(
            search,
            vec![
                row("src/main.rs", 2, 0, false),
                row("src/lib.rs", 3, 4, false),
                row(".env", 2, 6, true),
                row("src/long.rs", 1, 150, false),
            ],
            Some(oso_core::editor::WalkEnd { cut: false }),
        );
        frame(
            &editor,
            "the list takes the float's width, and nothing shows behind it",
        );
        keys(&mut dispatcher, &mut editor, "C-M-n");
        assert!(
            editor.take_preview_request().is_none(),
            "an open buffer is drawn from memory"
        );
        frame(&editor, "C-M-n: the open buffer at the row's place");
        keys(&mut dispatcher, &mut editor, "C-n");
        frame(&editor, "C-n: what C-M-n drew stays");
        keys(&mut dispatcher, &mut editor, "C-M-n");
        let read = editor.take_preview_request().expect("a read of src/lib.rs");
        frame(&editor, "C-M-n: the window's own until the read comes");
        let lib = b"use std::fmt;\n\npub fn run() {\n\tprintln!(\"fn\");\n}\n";
        let excerpt = Excerpt::new(lib, 1, (3, VisitColumn::Chars(4)), None);
        editor.preview_read(read.generation, FilePreviewRead::Text(excerpt));
        editor.follow_cursor();
        frame(&editor, "the read came: its lines, the row's match first");
        keys(&mut dispatcher, &mut editor, "C-n C-M-n");
        assert!(
            editor.take_preview_request().is_none(),
            "a secret file is never read"
        );
        frame(&editor, "C-n C-M-n: a file that may hold secrets");
        keys(&mut dispatcher, &mut editor, "C-n C-M-n");
        let read = editor.take_preview_request().unwrap();
        let excerpt = Excerpt::new(long.as_bytes(), 1, (1, VisitColumn::Chars(150)), None);
        editor.preview_read(read.generation, FilePreviewRead::Text(excerpt));
        editor.follow_cursor();
        frame(
            &editor,
            "C-n C-M-n: a match past the window's width scrolls into view",
        );
        keys(&mut dispatcher, &mut editor, "C-g");
        frame(&editor, "C-g: the window as it was");
        assert_frames("project_search_behind", b"", &frames);
    }

    /// While a region shows, the status row says the lines it touches and its characters after
    /// the state, and `C-g` takes them away with it (ADR 0300, Q5).
    #[test]
    fn a_regions_size_follows_the_state_while_it_shows() {
        check_frame(
            "status_region_size",
            "日本語\nab\n",
            (4, 50),
            &["C-SPC C-f C-f", "C-n", "C-g"],
        );
    }

    #[test]
    fn a_secret_buffers_modeline_says_no_position() {
        let path = std::path::PathBuf::from("/tmp/.env");
        let mut buffer = Buffer::visiting(path.clone());
        let text = b"KEY=value\n";
        buffer.apply_load(oso_core::load::decode_all(text, Default::default()));
        buffer.judge_secret(Some(&[path]));
        let mut editor = Editor::with_buffer(buffer);
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 4,
            columns: 40,
        });
        assert_frames("status_secret_buffer", text, &[text_grid(&editor)]);
    }

    #[test]
    fn a_file_with_an_emergency_copy_says_so_first() {
        let path = std::path::PathBuf::from("/tmp/notes.txt");
        let mut buffer = Buffer::visiting(path.clone());
        let text = b"on disk\n";
        buffer.apply_load(oso_core::load::decode_all(text, Default::default()));
        buffer.judge_secret(Some(&[path]));
        buffer.set_copy_waits(true);
        let mut editor = Editor::with_buffer(buffer);
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 4,
            columns: 60,
        });
        let full = text_grid(&editor);
        editor.set_frame_size(FrameSize {
            rows: 2,
            columns: 60,
        });
        assert_frames("status_emergency_copy", text, &[full, text_grid(&editor)]);
    }

    #[test]
    fn the_list_of_emergency_copies_shows_each_row_in_one_row() {
        let rows = concat!(
            "2 emergency copies.  v look  = compare  r recover  d delete  g refresh  q back\n\n",
            "notes.txt            12 min ago  panic    1234 B  file unchanged   /home/me/notes.txt\n",
            "a\\nb\\u{202e}.txt     2 days ago  ?          88 B  not open         /home/me/a\\nb\\u{202e}.txt\n",
        );
        let mut editor = Editor::default();
        as_the_app(&mut editor);
        editor.set_frame_size(FrameSize {
            rows: 6,
            columns: 110,
        });
        let mut dispatcher = Dispatcher::new();
        let keys: KeySequence = "C-h r".parse().unwrap();
        dispatcher.handle_keys(&mut editor, keys.0);
        let list = oso_core::load::decode_all(rows.as_bytes(), Default::default());
        editor.set_copies_text(list, 2, None);
        assert_frames(
            "emergency_copies_list",
            rows.as_bytes(),
            &[text_grid(&editor)],
        );
    }

    #[test]
    fn a_preedit_pushes_its_row_and_the_box_and_view_follow_it() {
        let text = "ab日c\nnext\n";
        let mut editor = open(text.as_bytes(), (2, 12));
        let mut dispatcher = Dispatcher::new();
        let keys: KeySequence = "C-f C-f".parse().unwrap();
        dispatcher.handle_keys(&mut editor, keys.0);
        let mut frames = Vec::new();
        let mut show = |editor: &mut Editor, step: &str, text: &str, range| {
            editor.set_preedit(Some(Preedit::new(text.into(), range)));
            frames.push(format!("{step}\n{}", text_grid(editor)));
        };
        show(&mut editor, "typing", "にほ", Some(6..6));
        show(&mut editor, "caret inside", "にほ", Some(3..3));
        show(
            &mut editor,
            "converting the second clause",
            "日本語",
            Some(6..9),
        );
        show(
            &mut editor,
            "wider than the window",
            "にほんごにゅうりょく",
            None,
        );
        editor.set_preedit(None);
        frames.push(format!("cleared\n{}", text_grid(&editor)));
        assert_frames("preedit_in_its_row", text.as_bytes(), &frames);
    }

    #[test]
    fn other_cursors_are_marked_over_their_cells() {
        // Cursors on `b`, `日` and the empty row; the primary on `c`.
        let text = "ab日本c\n\nline three\n";
        let mut editor = open(text.as_bytes(), (4, 12));
        let parts = [1, 2, 9, 11]
            .into_iter()
            .map(oso_core::selection::Selection::at)
            .collect();
        editor.current_mut().0.selections =
            oso_core::selection::SelectionSet::from_parts(parts, 2).unwrap();
        check_editor("other_cursors", text.as_bytes(), editor, &["", "C-f"]);
    }

    #[test]
    fn m_y_draws_the_selected_kill_put_in_behind_the_float_and_c_g_leaves_the_window() {
        // Two kills: the first line with its break, then a word. The window behind draws the
        // selected one where `RET` would put it (ADR 0233, PR F).
        let text = "first\nsecond line\nthird\n";
        let mut editor = open(text.as_bytes(), (22, 100));
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        for keys in ["C-k C-f M-d", "M-y", "C-n", "C-g"] {
            let sequence: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(&mut editor, sequence.0);
            // The clipboard holds what oso wrote, as the host would answer.
            if dispatcher.take_clipboard_request().is_some() {
                dispatcher.clipboard_answered(&mut editor, &oso_core::kill::FromClipboard::Own);
            }
            frames.push(format!("keys: {keys}\n{}", text_grid(&editor)));
        }
        assert_frames("kill_list", text.as_bytes(), &frames);
    }

    #[test]
    fn a_region_takes_its_cells_and_its_line_breaks_to_the_edge() {
        check_frame(
            "region_across_rows",
            "ab日本c\n\nline three\n",
            (6, 12),
            &[
                "C-f C-SPC",
                "C-n C-n C-f",
                "C-x C-x",
                "C-SPC C-SPC",
                "C-x h",
                "C-g",
            ],
        );
    }

    #[test]
    fn isearch_highlights_its_matches_and_says_its_line() {
        check_frame(
            "isearch_matches",
            "foo bar foo\nbaz foo\nFoo\n",
            (6, 30),
            &[
                // Literal, so the count fits the line (migemo's is below).
                "C-s M-m f o",
                "C-s",
                "C-s C-s C-s",
                "C-s",
                "RET",
                "C-s O",
                "M-c",
                "C-g",
            ],
        );
    }

    #[test]
    fn migemo_highlights_the_kana_romaji_spells_and_m_m_takes_it_back() {
        check_frame(
            "isearch_migemo",
            "かな カナ ｶﾅ kana\nかんじ が\n",
            (6, 40),
            &["C-s k a n", "C-s", "M-m"],
        );
    }

    #[test]
    fn a_regexp_isearch_says_its_line_and_an_incomplete_regexp() {
        check_frame(
            "isearch_regexp",
            "foo1 bar foo22\nfo\n",
            (6, 40),
            &["C-M-s f o + 1", "DEL DEL", "C-s", "[", "DEL M-r"],
        );
    }

    #[test]
    fn shift_selects_until_a_motion_without_it() {
        check(
            "region_by_shift",
            "one two three\nfour\n",
            (3, 16),
            &[
                "S-<right> S-<right>",
                "M-F",
                "C-N",
                "C-f",
                "C-SPC S-<right> C-f",
            ],
        );
    }

    #[test]
    fn a_region_is_cut_at_the_window_and_scrolls_with_it() {
        let long = format!("{}|end\nnext\n", "x".repeat(30));
        check(
            "region_scrolled_sideways",
            &long,
            (2, 10),
            &["C-SPC C-e", "C-n"],
        );
    }

    #[test]
    fn a_preedit_pushes_a_region_after_it() {
        let text = "abcdef\n";
        let mut editor = open(text.as_bytes(), (1, 14));
        let mut dispatcher = Dispatcher::new();
        let mut frames = Vec::new();
        for (keys, step) in [("C-e C-SPC C-a C-f", "after"), ("C-SPC C-e", "before")] {
            let keys: KeySequence = keys.parse().unwrap();
            dispatcher.handle_keys(&mut editor, keys.0);
            editor.set_preedit(Some(Preedit::new("かな".into(), None)));
            frames.push(format!(
                "a region {step} the preedit\n{}",
                text_grid(&editor)
            ));
            editor.set_preedit(None);
        }
        assert_frames("region_and_preedit", text.as_bytes(), &frames);
    }

    #[test]
    fn the_messages_buffer_shows_what_was_said() {
        check_frame(
            "status_messages_buffer",
            "ab\n",
            (5, 40),
            &["C-b", "C-h e", "C-h e"],
        );
    }
}
