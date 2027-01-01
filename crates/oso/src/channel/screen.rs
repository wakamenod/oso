//! The agent channel's `screen` (ADR 0294): oso's frame as text, each tiled window where it is,
//! with its rows as drawn, wrapped as on screen, its point, its region and its modeline; then
//! the echo area, the prompts open, the buffer float and the menu.
//!
//! Must not depend on: sockets, threads or `app`; the host gives a terminal's rows.
//!
//! What it shows follows [`sight`]'s rule, which a picture follows too: a window the agent may
//! not read is a line that says its kind, and while the person is in the middle of what windows
//! would show and the state never gives ([`sight::hold`]), no window gives its rows, cursors or
//! modeline. Built on the UI thread: it reads the rows in view and no more, as a frame does.

use std::fmt::Write;
use std::ops::ControlFlow;

use oso_core::buffer::Buffer;
use oso_core::display_map::{CellKind, DisplayPoint, DisplaySnapshot, Preedit, row_clusters};
use oso_core::editor::{Editor, Gutter, Status};
use oso_core::frame::{CellRect, WindowRegions};
use oso_core::window::{Screen, ScreenRow, Window, WindowId};
use serde_json::{Value, json};

use super::sight::{self, Label, Seen};
use super::text::{ScreenAsk, ScreenOf};

/// The most text one `screen` gives, in bytes, within the channel's line of 1 MiB once
/// escaped.
pub const MAX_SCREEN: usize = 256 * 1024;

/// The most bytes of what one cut field of a table hides that an agent is given with a row (ADR 0384); the
/// `text` tool gives all.
const MOST_OF_CUT: usize = 4 * 1024;

/// The most of it in one `screen`, all windows together, from the top row on, so that long fields leave room
/// for the rows, windows and prompts after them.
const MOST_OF_CUTS: usize = 16 * 1024;

/// The text being made, which stops at [`MAX_SCREEN`] at a line's end.
struct Out {
    text: String,
    budget: usize,
    /// What is left of [`MOST_OF_CUTS`].
    cuts: usize,
    truncated: bool,
}

impl Out {
    fn new(budget: usize) -> Self {
        Self {
            text: String::new(),
            budget,
            cuts: MOST_OF_CUTS,
            truncated: false,
        }
    }

    /// Adds `line`, unless it would take the text past the budget: then nothing more is added.
    fn line(&mut self, line: &str) {
        if self.truncated {
            return;
        }
        let line = line.trim_end();
        if self.text.len() + line.len() + 1 > self.budget {
            self.truncated = true;
            return;
        }
        self.text.push_str(line);
        self.text.push('\n');
    }
}

/// The frame as text, as `{"text": ..., "truncated": bool}`; `menu` is the name of the menu
/// the person has open, and `terminal` gives a terminal's rows as the host keeps its screen.
pub fn screen(editor: &Editor, menu: Option<&str>, terminal: ScreenOf<'_>) -> Value {
    let mut out = Out::new(MAX_SCREEN);
    write(editor, menu, terminal, &mut out);
    if out.truncated {
        out.text
            .push_str("… cut: the screen is more than 256 KiB of text\n");
    }
    json!({ "text": out.text, "truncated": out.truncated })
}

fn write(editor: &Editor, menu: Option<&str>, terminal: ScreenOf<'_>, out: &mut Out) {
    let size = editor.frame().size();
    let selected = editor.tiled().0.id();
    out.line(&format!(
        "frame {} rows x {} columns; selected window {}",
        size.rows,
        size.columns,
        selected.get()
    ));
    let held = sight::hold(editor);
    if let Some(why) = held {
        out.line(&format!("windows' rows withheld: {why}"));
    }
    let mut screen = Screen::default();
    for (id, regions) in editor.frame().windows() {
        let Some(window) = editor.window_by_id(*id) else {
            continue;
        };
        let buffer = editor.shown(window);
        let seen = sight::window(window, buffer);
        if seen == Seen::LeftOut {
            continue;
        }
        out.line(&header(editor, (window, regions), *id == selected));
        match seen {
            Seen::Withheld { kind, .. } => out.line(&format!("  withheld: {}", kind.words())),
            Seen::Read | Seen::LeftOut => {
                out.line(&format!(
                    "  buffer {} {:?} ({})",
                    window.buffer().get(),
                    buffer.name(),
                    what(buffer)
                ));
                if held.is_none() {
                    window_rows(editor, (*id, regions), terminal, &mut screen, out);
                }
            }
        }
    }
    if let Some(echo) = sight::echo(editor).filter(|echo| !echo.is_empty()) {
        out.line(&format!("echo: {echo:?}"));
    }
    floats(editor, menu, out);
}

/// A window's line: its id, whether it is selected or docked, and its cells from its text's top
/// to its bottom, a modeline's row among them (ADR 0300).
fn header(editor: &Editor, (window, regions): (&Window, &WindowRegions), selected: bool) -> String {
    let area = regions.area();
    let bottom = regions.outer().row + regions.outer().rows;
    let mut line = format!("window {}", window.id().get());
    if selected {
        line.push_str(" [selected]");
    }
    if window.docked().is_some() {
        line.push_str(" [docked]");
    }
    if editor.in_area(window.id()) {
        line.push_str(" [browser area]");
    }
    let _ = write!(
        line,
        ": rows {}, columns {}",
        span(area.row, bottom.saturating_sub(area.row)),
        span(area.column, area.columns),
    );
    line
}

/// `start` to its last of `count`, or `start` alone.
fn span(start: usize, count: usize) -> String {
    match count {
        0 | 1 => start.to_string(),
        _ => format!("{start}-{}", start + count - 1),
    }
}

/// What a buffer the agent may read is.
fn what(buffer: &Buffer) -> String {
    if buffer.is_terminal() {
        return "terminal".into();
    }
    let what = if buffer.path().is_some() {
        "file"
    } else {
        "buffer"
    };
    format!("{what}, {}", buffer.mode().name())
}

/// The rows of a window the agent may read, its point, its region and its modeline.
fn window_rows(
    editor: &Editor,
    (id, regions): (WindowId, &WindowRegions),
    terminal: ScreenOf<'_>,
    screen: &mut Screen,
    out: &mut Out,
) {
    // What a prompt previews in a window is held with the prompt; anything else drawn in a
    // window's place says so rather than show what may follow typing (ADR 0232, ADR 0233).
    if editor.drawn_excerpt(id).is_some() || editor.drawn_insertion(id).is_some() {
        out.line("  rows withheld: the window shows a preview");
        return;
    }
    let Some((window, buffer, regions)) = editor.drawn_window(id).or_else(|| {
        let window = editor.window_by_id(id)?;
        Some((window, editor.shown(window), *regions))
    }) else {
        return;
    };
    if buffer.is_terminal() {
        terminal_rows(window, regions.text, terminal, out);
    } else if buffer.is_viewed() {
        // Its text is its file's bytes; the window draws the picture or the page.
        let shows = if buffer.is_pdf() {
            "a PDF's page"
        } else {
            "a picture"
        };
        out.line(&format!("  [{shows}; state gives its size]"));
    } else {
        text_rows(editor, (id, window, buffer), regions, screen, out);
    }
    let mut status = Status::default();
    editor.drawn_status_into(id, &mut status);
    out.line(&format!("  modeline: {}", sight::modeline(&status, buffer)));
}

/// A terminal's rows in view, as the host keeps its screen.
fn terminal_rows(window: &Window, text: CellRect, terminal: ScreenOf<'_>, out: &mut Out) {
    let ask = ScreenAsk {
        start_row: 0,
        rows: text.rows,
        budget: MAX_SCREEN,
    };
    let Some(screen) = terminal(window.buffer(), ask) else {
        out.line("  [the terminal is starting]");
        return;
    };
    for row in &screen.rows {
        out.line(&format!("  │{row}"));
    }
}

/// A buffer's rows in view as drawn, each after its gutter, then its point and its region.
fn text_rows(
    editor: &Editor,
    (id, window, buffer): (WindowId, &Window, &Buffer),
    regions: WindowRegions,
    screen: &mut Screen,
    out: &mut Out,
) {
    let display = buffer.drawn();
    let primary = window.selections.primary();
    let point = |offset| {
        let point = display.buffer_point(offset);
        format!("{}:{}", point.row, point.column)
    };
    let mut place = format!("  point {}", point(primary.cursor));
    if window.selections.len() > 1 {
        let _ = write!(place, ", {} cursors", window.selections.len());
    }
    if let Some(mark) = primary
        .mark
        .filter(|_| window.selections.mark_active().is_active())
    {
        let (start, end) = (mark.min(primary.cursor), mark.max(primary.cursor));
        let _ = write!(place, ", region {}-{}", point(start), point(end));
    }
    out.line(&place);
    editor.drawn_screen_of(id, screen);
    let mut gutter = Gutter::default();
    editor.drawn_gutter_into(id, screen, &mut gutter);
    let served = buffer.server().is_some();
    let gutters: Vec<String> = gutter_rows(&gutter, regions.gutter.columns, served);
    // A completion's preview is drawn as a preedit (ADR 0238); a composition holds the rows.
    let preedit = (editor.completion_preview()).filter(|_| screen.preedit().is_some());
    let splice_at = screen.preedit().map(|(at, _)| at);
    let columns = regions.text.columns;
    for (index, row) in screen.rows().iter().enumerate() {
        let gutter = gutters.get(index).map_or("", String::as_str);
        let text = match row.block {
            // Its table's row gives the field whole.
            Some(block) if block.of_field => continue,
            Some(_) => format!("[block, {} px]", row.height),
            None => {
                let spliced = preedit
                    .zip(splice_at)
                    .filter(|(_, at)| at.row == row.line)
                    .map(|(preedit, at)| (at.column, preedit));
                row_text(&display, (screen, row, columns), spliced, &mut out.cuts)
            }
        };
        out.line(&format!("  {gutter}│{text}"));
    }
}

/// Each row's gutter as drawn: its sign, `E`, `W` or `I`, while a server follows the buffer
/// (`served`), then its number, in the gutter's `columns`. A column that is there for breakpoints
/// alone is left out, as no agent learns of them (ADR 0371).
fn gutter_rows(gutter: &Gutter, columns: usize, served: bool) -> Vec<String> {
    if columns == 0 {
        return Vec::new();
    }
    let signs = gutter.signs();
    let numbers = columns - usize::from(!signs.is_empty());
    gutter
        .rows()
        .enumerate()
        .map(|(index, (text, _))| {
            let sign = match signs.get(index) {
                Some(_) if !served => "",
                None => "",
                Some(Some(oso_core::diagnostic::Severity::Error)) => "E",
                Some(Some(oso_core::diagnostic::Severity::Warning)) => "W",
                Some(Some(oso_core::diagnostic::Severity::Information)) => "I",
                Some(_) => " ",
            };
            format!("{sign}{text:<numbers$}")
        })
        .collect()
}

/// What a table's cut field hides from `offset` on, drawn as the rest of a row is: `most` bytes of it, or a
/// character more, and `…` if there is more.
fn hidden_text(display: &DisplaySnapshot, offset: usize, most: usize) -> String {
    let mut text = String::new();
    let Some(cut) = display.cut_at(offset) else {
        return text;
    };
    let whole = display.undrawn();
    for cluster in whole.clusters(whole.offset_to_display_point(cut.start)) {
        if cluster.offset >= cut.end {
            break;
        }
        if text.len() >= most {
            text.push('…');
            break;
        }
        cluster.for_each_run(|run| text.push_str(run.text));
    }
    text
}

/// The text one row of `screen` draws in an area `columns` wide, as the renderer draws it: its
/// lead, its clusters with a tab as spaces, a fold's placeholder, and `↩` where its line goes on
/// in the next row. A wide character cut by an edge is a blank. `preedit` goes in at its column.
/// An inlay hint and the padding of a table are left out, and what follows them moves left, as they are no
/// text of the buffer (ADR 0369, ADR 0384); what parts a table's fields is as the file has it, and a field
/// that is cut on the screen is whole, but for what goes past [`MOST_OF_CUT`] or `cuts`, which it takes from.
fn row_text(
    display: &DisplaySnapshot,
    (screen, row, columns): (&Screen, &ScreenRow, usize),
    preedit: Option<(usize, &Preedit)>,
    cuts: &mut usize,
) -> String {
    let origin = screen.origin(row);
    let (view_start, view_end) = (origin, origin + columns);
    let start = screen.drawn(row).start;
    let end = view_end.min(screen.text_end(row));
    let mut text = String::new();
    let mut drawn = start.max(view_start);
    blanks(&mut text, drawn - view_start);
    row_clusters(
        display,
        DisplayPoint::new(row.line, start),
        preedit,
        false,
        |cluster, _| {
            if cluster.column >= end {
                return ControlFlow::Break(());
            }
            if cluster.kind.adds_cells() {
                blanks(&mut text, cluster.column.saturating_sub(drawn));
                drawn = drawn.max((cluster.column + cluster.cells).min(view_end));
                return ControlFlow::Continue(());
            }
            if cluster.kind == CellKind::Cut {
                let hidden = hidden_text(display, cluster.offset, MOST_OF_CUT.min(*cuts));
                *cuts = cuts.saturating_sub(hidden.len());
                text.push_str(&hidden);
                drawn = (cluster.column + cluster.cells).min(view_end);
                return ControlFlow::Continue(());
            }
            cluster.for_each_run(|run| {
                let from = run.column.max(view_start);
                let to = (run.column + run.cells).min(view_end);
                if from >= to {
                    return;
                }
                blanks(&mut text, from.saturating_sub(drawn));
                if let Some(separator) = display.separator_at(cluster.offset) {
                    text.push(separator);
                } else if run.text != " " && run.cells == to - from {
                    text.push_str(run.text);
                } else {
                    blanks(&mut text, to - from);
                }
                drawn = to;
            });
            ControlFlow::Continue(())
        },
    );
    if let Some(mark) = screen.mark(row).filter(|&column| column < columns) {
        blanks(&mut text, (view_start + mark).saturating_sub(drawn));
        text.push('↩');
    }
    text
}

fn blanks(text: &mut String, count: usize) {
    text.extend(std::iter::repeat_n(' ', count));
}

/// The prompts open, the outermost first, the buffer float and the menu, as `state` tells them,
/// with where the innermost prompt and the buffer float are.
fn floats(editor: &Editor, menu: Option<&str>, out: &mut Out) {
    let prompts = editor.prompts();
    for (index, prompt) in prompts.iter().enumerate() {
        let seen = sight::prompt(prompt);
        let by = if seen.by_agent { "agent" } else { "person" };
        let mut line = format!("prompt: {}, by the {by}", seen.kind);
        match seen.label {
            Label::Told(label) => {
                let _ = write!(line, ", asks {label:?}");
            }
            Label::Withheld => line.push_str(", its label withheld"),
            Label::Untold => {}
        }
        if index + 1 == prompts.len()
            && let Some(layout) = editor.prompt_layout()
        {
            let _ = write!(line, ", {}", cells(layout.regions.outer));
        }
        out.line(&line);
    }
    if let Some(buffer) = editor.buffer_float().and_then(|id| editor.buffer(id)) {
        let mut line = format!("float: buffer {:?}", buffer.name());
        match editor.buffer_float_layout().filter(|_| menu.is_none()) {
            Some(layout) => {
                let _ = write!(line, ", {}", cells(layout.outer));
            }
            None => line.push_str(", waiting"),
        }
        out.line(&line);
    }
    if let Some(menu) = menu {
        out.line(&format!("menu: {menu:?}"));
    }
}

/// Where a float is, in the frame's cells.
fn cells(rect: CellRect) -> String {
    format!(
        "rows {}, columns {}",
        span(rect.row, rect.rows),
        span(rect.column, rect.columns)
    )
}

#[cfg(test)]
mod tests;
