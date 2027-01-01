//! What the control socket reads from and does to the editor state on the UI
//! thread, apart from running commands (ADR 0023, ADR 0044). It never returns
//! the text of a buffer that may hold secrets, whichever way it is asked, and
//! `get-state` gives no position in one, and no size once it is edited (ADR 0051,
//! ADR 0058).
//!
//! Must not depend on: `app`, winit or sockets; these are plain functions of
//! the editor state.
//!
//! A buffer can be 1 GB and a response line 1 MiB (ADR 0032), so the work is
//! bounded before any text is copied. `get-state` copies only what the
//! selected window shows, clipped to its columns and to [`MAX_VISIBLE_TEXT`].
//! `get-text` checks the size of the rows asked for against [`MAX_TEXT`],
//! and copies them on a background thread from an O(1) snapshot of the
//! buffer, since each row costs a few tree lookups.
//!
//! Text is what the rope holds: invalid bytes read as U+FFFD, not as the
//! `\xNN` escapes on screen, and tabs are tabs.

use oso_core::buffer::{Buffer, BufferId, Mode, ReadOnly};
use oso_core::display_map::{CellKind, DisplayPoint, DisplaySnapshot, Preedit, row_clusters};
use oso_core::editor::{Editor, Status};
use oso_core::frame::{CellRect, PixelRect};
use oso_core::jump::Stage;
use oso_core::key::KeyPress;
use oso_core::keymap::display_keys;
use oso_core::minibuffer::MAX_ENTRY_BYTES;
use oso_core::motion;
use oso_core::rope::Rope;
use oso_core::selection::Selection;
use oso_core::sum_tree::Bias;
use oso_core::window::{Screen, Window, WindowId};
use serde_json::{Value, json};

use super::Reply;
pub use folds::{fold, set_blocks, unfold};

mod folds;
mod pixels;
mod popup;
mod prompt;
mod rings;
mod syntax;
mod text;
use crate::channel::state::{searches_around_secret, slice};
pub use pixels::{add_pixels, grid_state};
pub use text::get_text;

/// The most visible text `get-state` returns, in bytes. A cell usually holds
/// a few bytes but can hold dozens (combining marks), and a response this
/// size still fits a line if every byte needs escaping, so the metadata that
/// comes with it always gets through.
pub const MAX_VISIBLE_TEXT: usize = 128 * 1024;

/// The most text one `get-text` returns, in bytes. Well below the line
/// limit, so that text with few characters to escape fits.
pub const MAX_TEXT: usize = 512 * 1024;

/// The most rows one `get-text` returns. Each costs a few bytes of JSON,
/// even empty.
pub const MAX_TEXT_ROWS: usize = 10_000;

/// Why text or pixels are refused.
const WITHHELD: &str = "the buffer may hold secrets or is still being checked, so its text and pixels stay in the editor (ADR 0044)";

/// The result of `get-state`: every buffer of the user's and every window, the selected
/// window's buffer, cursor, scroll position and visible text, the keys of a pending
/// prefix, and the surface size if there is a window.
///
/// The cursor and each selection carry their mark, and each window says whether its
/// regions show and holds its mark ring (ADR 0071). `global_marks` lists the global mark
/// ring's places outside buffers that may hold secrets, and is left out while one is shown
/// (ADR 0190).
///
/// For a buffer that may hold secrets, `text` is null, and `cursor` and `scroll`
/// are left out, with every mark. Its other metadata stays, as [`buffer_state`] has it. While any window
/// shows one, `modeline` and `echo` are left out too (ADR 0051, ADR 0063), and so are the keys in
/// progress, which stay out until they end if they were typed then.
///
/// The window, its buffer and its text are the tiled window's, also beneath a prompt.
/// `prompts` describes the open prompts, the outermost first (ADR 0072), and `isearch` the
/// search under way (ADR 0082), whose line leaves `echo` while it is around a secret.
pub fn get_state(editor: &Editor, pending: &[KeyPress], surface_size: Option<(u32, u32)>) -> Value {
    let (window, buffer) = editor.tiled();
    let shows_secret = editor.shows_secret();
    let keys_shown = !shows_secret && !editor.keys_withheld();
    let display = buffer.drawn();
    let size = window.size();
    let text = (!buffer.is_secret()).then(|| visible_text(editor, buffer.text(), &display));
    let mut state = json!({
        "buffer": buffer_state(window.buffer(), buffer, shows_secret),
        "window": { "rows": size.rows, "columns": columns(editor, window) },
        "visual_aids": crate::carry::aids_state(editor.visual_aids()),
        "text": text,
        "buffers": editor
            .buffers()
            .map(|(id, buffer)| buffer_state(id, buffer, shows_secret))
            .collect::<Vec<_>>(),
        "windows": editor
            .frame()
            .windows()
            .iter()
            .filter_map(|(id, regions)| Some((editor.window_by_id(*id)?, regions)))
            .map(|(window, regions)| window_state(editor, window, regions))
            .collect::<Vec<_>>(),
        "keys": {
            "pending": keys_shown.then(|| display_keys(pending).to_string()),
            // Who has them, and nothing of them (ADR 0357, step 4).
            "device": editor.device_with_keys().is_some(),
        },
        "prompts": prompt::prompts_state(editor),
        "popup": popup::popup_state(editor),
        "isearch": isearch_state(editor),
        "jump": jump_state(editor),
        // A server's description at point, by the row it shows first, never its text
        // (ADR 0138).
        "hover": editor.hover().map(|shown| json!({ "top": shown.top() })),
        // A float that shows a buffer, by its buffer's name and whether it shows, never its
        // text (ADR 0193); the host says whether a menu hides it.
        "float": crate::channel::state::buffer_float_state(editor, false),
        "replace": replace_state(editor),
        "undoing": crate::channel::state::undoing_state(editor),
        "macro": { "recording": editor.macro_recording(), "replaying": editor.macro_replaying() },
        "surface": surface_size.map(|(width, height)| json!({ "width": width, "height": height })),
    });
    if !buffer.is_secret() {
        let primary = window.selections.primary();
        // Buffer lines and columns, as `get-text`'s rows, folded or not (ADR 0229, 6).
        let point = display.buffer_point(primary.cursor);
        state["cursor"] = json!({
            "offset": primary.cursor,
            "row": point.row,
            "column": point.column,
            "count": window.selections.len(),
            "mark": mark_state(primary.mark, &display),
        });
        state["scroll"] = scroll_state(window, &display);
    }
    state["folds"] = folds::folds_state(editor);
    if !shows_secret && !editor.echo_withheld() {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        state["modeline"] = json!(status.modeline());
        // isearch's line holds its string, and query-replace's both of its; isearch's also what
        // is being composed.
        let search_withheld = searches_around_secret(editor) || editor.preedit_withheld();
        if keys_shown && !search_withheld {
            state["echo"] = json!(status.echo);
        }
    }
    state["kill_ring"] = rings::kill_ring_state(editor);
    if !shows_secret {
        state["global_marks"] = rings::global_marks_state(editor);
    }
    state
}

/// The `jump` field of `get-state`: null, or the jump under way, where it has got to and how
/// many candidates it found (ADR 0116). While a buffer that may hold secrets is shown, or for a
/// jump around one, only that one is under way. Nothing gives the labels' places.
fn jump_state(editor: &Editor) -> Value {
    let Some(jump) = editor.jump() else {
        return Value::Null;
    };
    if editor.shows_secret() || jump.around_secret() {
        return json!({ "active": true });
    }
    let stage = match jump.stage() {
        Stage::Reading => "reading",
        Stage::Labels => "labels",
    };
    json!({ "active": true, "stage": stage, "count": jump.count() })
}

/// The `isearch` field of `get-state`: null, or the search under way, its string, where it
/// has got to, whether it is a regexp's or migemo's (ADR 0116) and its count, `null` while
/// counting (ADR 0082). While a buffer that may hold secrets is shown, or for a search around
/// one, only that one is under way, as its string and its count can say something of the
/// text.
fn isearch_state(editor: &Editor) -> Value {
    let Some(search) = editor.isearch() else {
        return Value::Null;
    };
    if editor.shows_secret() || search.around_secret() {
        return json!({ "active": true });
    }
    let count = search
        .count()
        .map(|(index, total)| json!({ "index": index, "total": total }));
    json!({
        "active": true,
        "string": search.string(),
        "regexp": search.regexp(),
        "migemo": search.migemo(),
        "backward": search.backward(),
        "failing": search.failing(),
        "wrapped": search.wrapped(),
        "case_sensitive": search.case_sensitive(),
        "searching": search.searching(),
        "count": count,
    })
}

/// The `replace` field of `get-state`: null, or the query-replace under way, whether it is a
/// regexp's, whether a worker searches, its count, and how many it replaced (ADR 0113). Around
/// a buffer that may hold secrets, only that one is under way.
fn replace_state(editor: &Editor) -> Value {
    let Some(replace) = editor.replace() else {
        return Value::Null;
    };
    if editor.shows_secret() || replace.around_secret() {
        return json!({ "active": true });
    }
    let count = replace
        .count()
        .map(|(index, total)| json!({ "index": index, "total": total }));
    json!({
        "active": true,
        "regexp": replace.regexp(),
        "searching": replace.searching(),
        "count": count,
        "replaced": replace.replaced(),
    })
}

/// What a prompt holds, cut on a character boundary to the longest answer a history keeps,
/// since a yank can put a whole file there.
pub(super) fn answer_text(text: &oso_core::rope::Rope) -> String {
    let mut out = String::new();
    for chunk in text.chunks() {
        let room = MAX_ENTRY_BYTES - out.len();
        if chunk.len() > room {
            out.push_str(&chunk[..chunk.floor_char_boundary(room)]);
            break;
        }
        out.push_str(chunk);
    }
    out
}

pub(super) fn region_state(region: CellRect) -> Value {
    json!({
        "row": region.row,
        "column": region.column,
        "rows": region.rows,
        "columns": region.columns,
    })
}

/// What the app has told the OS of the input method, for [`ime_state`].
pub struct ImeFacts {
    /// Whether the app wants it on (ADR 0069).
    pub wanted: bool,
    /// Whether it last allowed it, which waits for a composition to end.
    pub allowed: bool,
    /// The cursor area last given to the OS, in physical pixels.
    pub area: Option<PixelRect>,
}

/// The `ime` field of `get-state`: what the app wants and allowed, whether a composition
/// is open, its preedit and range, and the area given to the OS. While a buffer that may
/// hold secrets is shown, the preedit, its range and the area are null (ADR 0069), and so
/// they are for a composition that was open then, until it ends (ADR 0079).
pub fn ime_state(editor: &Editor, facts: &ImeFacts) -> Value {
    let preedit = editor.preedit();
    let shown = !editor.shows_secret() && !editor.preedit_withheld();
    let area = facts.area.filter(|_| shown).map(
        |area| json!({ "x": area.x, "y": area.y, "width": area.width, "height": area.height }),
    );
    json!({
        "wanted": facts.wanted,
        "allowed": facts.allowed,
        "composing": preedit.is_some(),
        "preedit": preedit.filter(|_| shown).map(Preedit::text),
        "range": preedit
            .filter(|_| shown)
            .and_then(Preedit::range)
            .map(|range| [range.start, range.end]),
        "area": area,
    })
}

/// Where the window's top starts, its view row, left column (ADR 0100) and `vscroll` (ADR 0246).
fn scroll_state(window: &Window, display: &DisplaySnapshot) -> Value {
    let scroll = window.scroll();
    json!({
        "start": scroll.start,
        "top": window.top_row(display),
        "left": scroll.left,
        "vscroll": window.vscroll(),
    })
}

/// A buffer's metadata. A buffer that may hold secrets gives no size while it is
/// modified (ADR 0058), and no count of invalid bytes. While `shows_secret`, as one is shown,
/// it says neither whether it is modified or being saved, nor its size.
fn buffer_state(id: BufferId, buffer: &Buffer, shows_secret: bool) -> Value {
    let info = buffer.file_info();
    let secret = buffer.is_secret();
    let state_shown = !(secret && shows_secret);
    // The size of a withheld copy or compare says how far it is from its file (ADR 0064).
    let withheld_view = buffer.mode() == Mode::CopyView;
    let size_shown = state_shown && !(secret && (buffer.is_modified() || withheld_view));
    json!({
        "id": id.get(),
        "name": buffer.name(),
        "path": buffer.path().map(|path| path.to_string_lossy()),
        "secret": buffer.is_secret(),
        "read_only": buffer.read_only().map(ReadOnly::as_str),
        "modified": state_shown.then(|| buffer.is_modified()),
        "saving": state_shown.then(|| buffer.is_saving()),
        "line_ending": info.line_ending.as_str(),
        "bom": info.bom,
        "invalid_bytes": (!secret).then(|| buffer.invalid_bytes().len()),
        "bytes": size_shown.then(|| buffer.text().len()),
        "lines": size_shown.then(|| buffer.text().line_count()),
        "wrapped": state_shown.then(|| buffer.wraps()),
        // Whether it holds highlights now (ADR 0111): never one that may hold secrets.
        "highlighted": buffer.highlights().is_some(),
        // Whether any of its first runs is of a syntax class, as a review's side is once
        // highlighted (ADR 0122, step 9).
        "syntax": buffer.highlights().is_some_and(syntax::has_syntax),
        "code": buffer.highlights().is_some_and(syntax::has_code),
        "loading": buffer.loading().map(|progress| json!({
            "read": size_shown.then_some(progress.read),
            "total": if size_shown { progress.total } else { None },
        })),
    })
}

/// A window's columns: a tiled window's gutter and text together, every tiled window's, so the
/// gutter's width, which grows with the line count, says nothing of a secret buffer's in any
/// window (ADR 0097, ADR 0112). A prompt's window has no gutter.
fn columns(editor: &Editor, window: &Window) -> usize {
    editor
        .regions(window.id())
        .map_or(window.size().columns, |regions| regions.area().columns)
}

/// A tiled window, in the tree's order (ADR 0112): its id, its cells, gutter, text and modeline
/// together, so that a secret buffer's gutter says nothing of its lines (ADR 0097), and its
/// positions only if what it shows may hold no secrets. The selected one is the selected tiled
/// window, also beneath a prompt.
fn window_state(
    editor: &Editor,
    window: &Window,
    regions: &oso_core::frame::WindowRegions,
) -> Value {
    let size = window.size();
    let shown = editor.shown(window);
    let mut state = json!({
        "id": window.id().get(),
        "area": area_state(regions),
        "buffer": window.buffer().get(),
        "selected": window.id() == editor.tiled().0.id(),
        "rows": size.rows,
        "columns": columns(editor, window),
    });
    state["docked"] = crate::channel::state::docked_state(window).unwrap_or_default();
    if !shown.is_secret() {
        let display = shown.drawn();
        let selections = &window.selections;
        state["scroll"] = scroll_state(window, &display);
        state["primary"] = json!(selections.primary_index());
        state["selections"] = selections
            .iter()
            .map(|selection| selection_state(selection, &display))
            .collect();
        state["mark_active"] = json!(selections.mark_active().is_active());
        state["mark_ring"] = selections.mark_ring().iter().collect();
    }
    state
}

/// A window's cells from its text's top to its bottom, its docks' rows too (ADR 0170), and a
/// modeline's (ADR 0300).
fn area_state(regions: &oso_core::frame::WindowRegions) -> Value {
    let area = regions.area();
    json!({
        "row": area.row,
        "column": area.column,
        "rows": (regions.outer().row + regions.outer().rows).saturating_sub(area.row),
        "columns": area.columns,
    })
}

fn selection_state(selection: &Selection, display: &DisplaySnapshot) -> Value {
    let point = display.buffer_point(selection.cursor);
    json!({
        "cursor": selection.cursor,
        "row": point.row,
        "column": point.column,
        "goal": crate::carry::goal_state(selection.goal),
        "mark": mark_state(selection.mark, display),
    })
}

/// Where a mark is, or null with none (ADR 0071).
fn mark_state(mark: Option<usize>, display: &DisplaySnapshot) -> Value {
    mark.map_or(Value::Null, |mark| {
        let point = display.buffer_point(mark);
        json!({ "offset": mark, "row": point.row, "column": point.column })
    })
}

/// The view rows the tiled window shows, as a frame draws them (ADR 0104): from the top's
/// view row, each from its start to where the next starts, cut at the window's left and right
/// edges, so that a space that hangs in the mark's column stays on its row. A wide character
/// across either edge is included. Stops at [`MAX_VISIBLE_TEXT`] and says so. A preedit is no
/// buffer's text: the rows are laid out without it, so they say nothing of one. `leads`, only
/// where a row has one, are the blank cells each row is drawn after (ADR 0237); `glyphs`, only
/// where a row has one, each row as drawn with its glyphs, or null (ADR 0240); `shown`, only
/// where a row hides text, each row as it shows with what it conceals left out, or null
/// (ADR 0244). The row of a block below a line is one entry, `{ "block": height }`, its height in
/// physical pixels (ADR 0246), with no lead,
/// glyphs or shown row (ADR 0250); `start_row` counts them, as scrolling does: the first that
/// shows. `names`, only while it stays over the text, is the row of the names of a table's columns as drawn
/// (ADR 0384). `tops` and `heights` place each entry in pixels from the first's top (ADR 0246).
fn visible_text(editor: &Editor, text: &Rope, display: &DisplaySnapshot) -> Value {
    let mut screen = Screen::default();
    editor.text_screen(&mut screen);
    let mut budget = MAX_VISIBLE_TEXT;
    let mut rows: Vec<Value> = Vec::new();
    // The blank cells before each row's text, a line's prefix (ADR 0237).
    let mut leads = Vec::new();
    let mut glyphs = Vec::new();
    let mut shown = Vec::new();
    let mut truncated = false;
    for row in screen.rows() {
        if row.block.is_some() {
            // A block's row, by its height in physical pixels (ADR 0250, ADR 0246).
            rows.push(json!({ "block": row.height }));
            leads.push(0);
            glyphs.push(None);
            shown.push(None);
            continue;
        }
        let origin = screen.origin(row);
        leads.push(screen.lead(row));
        let right = row.end_column.min(screen.shown_end(row));
        glyphs.push(glyph_row(
            display,
            DisplayPoint::new(row.line, origin),
            right,
        ));
        let offset = |column, bias| {
            let offset = display.display_point_to_offset(DisplayPoint::new(row.line, column), bias);
            offset
                .clamp(row.start, row.end.max(row.start))
                .min(text.len())
        };
        let (start, end) = (offset(origin, Bias::Left), offset(right, Bias::Right));
        // A line's break is no row's text.
        let end = end.min(motion::line_end(display, row.line)).max(start);
        if display.folds_in(start..end).next().is_some() {
            // A fold's row as drawn: its placeholder for what it hides (ADR 0229, 6).
            let from = DisplayPoint::new(row.line, origin);
            let drawn = crate::channel::state::drawn_row(display, from, right);
            if drawn.len() > budget {
                rows.push(drawn[..drawn.floor_char_boundary(budget)].into());
                truncated = true;
                break;
            }
            budget -= drawn.len();
            rows.push(drawn.into());
            shown.push(None);
            continue;
        }
        if end - start > budget {
            rows.push(slice(text, start..start + budget).into());
            truncated = true;
            break;
        }
        budget -= end - start;
        let typed = slice(text, start..end);
        // A row that conceals shows less than its text (ADR 0244).
        let from = DisplayPoint::new(row.line, origin);
        let drawn = crate::channel::state::drawn_row(display, from, right);
        let drawn = drawn.trim_end_matches(['\n', '\r']);
        shown.push((drawn != typed).then(|| drawn.to_owned()));
        rows.push(typed.into());
    }
    let mut text = json!({
        "start_row": screen.top(),
        "start_column": screen.left(),
        "rows": rows,
        "truncated": truncated,
    });
    pixels::add_places(&mut text, &screen, rows.len());
    // Only where a row has one, as in an Org buffer with `org-indent-mode` on.
    if leads.iter().any(|&lead| lead > 0) {
        text["leads"] = json!(leads);
    }
    // Only where a row has one, as in an Org buffer with `org-modern-mode` on.
    if glyphs.iter().any(Option::is_some) {
        text["glyphs"] = json!(glyphs);
    }
    add_names(&mut text, (editor, display), screen.left());
    add_field(&mut text, editor);
    // Only where a row hides text, as in an Org buffer that hides its markup.
    if shown.iter().any(Option::is_some) {
        text["shown"] = json!(shown);
    }
    text
}

/// Adds the lines of a table's open field that are in view to `text` as `field`, each as drawn (ADR 0384), with
/// the row of the text area and the column they start at, only while it has one.
fn add_field(text: &mut Value, editor: &Editor) {
    let mut lines = Screen::default();
    let Some(place) = editor.field_box(editor.tiled().0.id(), &mut lines) else {
        return;
    };
    let rows: Vec<String> = (lines.rows().iter())
        .map(|row| {
            let drawn = lines.drawn(row);
            let clusters = (place.text).clusters(DisplayPoint::new(row.line, drawn.start));
            let clusters = clusters.take_while(|cluster| cluster.column < drawn.end);
            clusters.map(|cluster| cluster.text).collect()
        })
        .collect();
    let area = editor.tiled_regions().text;
    text["field"] = json!({
        "row": place.area.row - area.row,
        "column": place.area.column - area.column,
        "rows": rows,
    });
}

/// Adds the names of a table's columns to `text` as `names`, only while they stay over it (ADR 0384), from
/// the column `left`.
fn add_names(text: &mut Value, (editor, display): (&Editor, &DisplaySnapshot), left: usize) {
    let mut names = Screen::default();
    if let Some(line) = editor.names_screen(editor.tiled().0.id(), &mut names) {
        let right = left + editor.tiled_regions().text.columns;
        text["names"] = json!(glyph_row(display, DisplayPoint::new(line, left), right));
    }
}

/// The row from `from` to column `right` as a frame draws it, if a glyph is on it (ADR 0240).
fn glyph_row(display: &DisplaySnapshot, from: DisplayPoint, right: usize) -> Option<String> {
    let (mut out, mut any) = (String::new(), false);
    row_clusters(display, from, None, false, |cluster, _| {
        if cluster.column >= right || cluster.kind == CellKind::LineBreak {
            return std::ops::ControlFlow::Break(());
        }
        any |= matches!(cluster.kind, CellKind::Glyph { .. });
        out.push_str(cluster.text);
        std::ops::ControlFlow::Continue(())
    });
    any.then_some(out)
}

/// Refuses a screenshot while any window shows a buffer that may hold
/// secrets, while anything `get-state` leaves out for having been around one is on the
/// screen, or while the kill ring or past prompts are listed (ADR 0091). Checked on the UI thread right before the capture, so nothing
/// can switch the buffer in between.
pub fn screenshot_allowed(editor: &Editor) -> Result<(), String> {
    if editor.shows_secret() || editor.around_secret() {
        return Err(WITHHELD.into());
    }
    // The `M-y` list, and that of past prompts, show what `get-state` leaves out (ADR 0091).
    if editor.kill_list_open() {
        return Err("no screenshot while kills or past prompts are listed".into());
    }
    Ok(())
}

/// The reply to `wheel`, which scrolled `window`: its id, and whether its view `moved`, but
/// null for a buffer that may hold secrets, as `get-state` gives no scroll of one: the wheel
/// stopping at an end would tell its rows and the widths of its lines (ADR 0058, ADR 0112).
pub fn wheel_reply(editor: &Editor, window: WindowId, moved: bool) -> Value {
    let secret = editor
        .window_by_id(window)
        .is_none_or(|window| editor.shown(window).is_secret());
    json!({ "window": window.get(), "moved": (!secret).then_some(moved) })
}

/// Shows the buffer numbered `buffer` in the selected window, from its
/// start. There is no command for this until M2 (`switch-to-buffer`).
pub fn show_buffer(editor: &mut Editor, buffer: u64) -> Reply {
    let id = editor
        .buffers()
        .find_map(|(id, _)| (id.get() == buffer).then_some(id))
        .ok_or_else(|| format!("no buffer with id {buffer}"))?;
    editor.show(id);
    Ok(json!({ "buffer": buffer }))
}

#[cfg(test)]
mod tests {
    use super::{
        ImeFacts, MAX_TEXT, MAX_TEXT_ROWS, MAX_VISIBLE_TEXT, Reply, get_state, get_text, ime_state,
        screenshot_allowed, show_buffer, wheel_reply,
    };
    use oso_core::buffer::{Buffer, BufferId, Replacement};
    use oso_core::editor::Editor;
    use oso_core::key::KeySequence;
    use oso_core::selection::{MarkActive, SelectionSet};
    use oso_core::window::{Scroll, ViewSize};
    use serde_json::json;
    use std::path::PathBuf;

    /// `get-text` from start to finish, on this thread.
    fn text(editor: &Editor, start_row: usize, rows: usize) -> Reply {
        get_text(editor, start_row, rows)?.run()
    }

    fn state(editor: &Editor, pending: &[oso_core::key::KeyPress]) -> serde_json::Value {
        get_state(editor, pending, None)
    }

    fn editor(text: &str, rows: usize, columns: usize) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("t", text));
        editor.set_view_size(ViewSize::new(rows, columns));
        editor
    }

    /// An editor showing `path`, loaded with `content`, with its path
    /// resolved to `resolved`.
    fn visiting(path: &str, resolved: Option<&str>, content: &str) -> (Editor, BufferId) {
        let mut editor = Editor::default();
        let mut buffer = Buffer::visiting(PathBuf::from(path));
        buffer.apply_load(oso_core::load::decode_all(
            content.as_bytes(),
            oso_core::display_map::TabWidth::default(),
        ));
        let resolved = resolved.map(|path| [PathBuf::from(path)]);
        buffer.judge_secret(resolved.as_ref().map(|paths| &paths[..]));
        let id = editor.add_buffer(buffer);
        editor.show(id);
        (editor, id)
    }

    #[test]
    fn the_wheel_says_whether_a_view_moved_but_not_a_secret_buffers() {
        let (mut editor, _) = visiting("/p/.env", None, &"KEY=value\n".repeat(200));
        editor.set_view_size(ViewSize::new(20, 40));
        let secret = editor.window().id();
        let plain = editor
            .split_window(oso_core::frame::Way::Down, true)
            .unwrap();
        let notes = editor.add_buffer(Buffer::from_text("notes", &"x\n".repeat(200)));
        editor.show(notes);
        for moved in [true, false] {
            assert_eq!(
                wheel_reply(&editor, plain, moved),
                json!({ "window": plain.get(), "moved": moved })
            );
            assert_eq!(
                wheel_reply(&editor, secret, moved),
                json!({ "window": secret.get(), "moved": null }),
                "the window beside, not selected, shows a secret buffer"
            );
        }
    }

    #[test]
    fn a_windows_columns_are_its_gutter_and_text_together() {
        let mut editor = editor(&"x\n".repeat(2000), 5, 20);
        editor.set_visual_aids(oso_core::editor::VisualAids {
            line_numbers: true,
            ..oso_core::editor::VisualAids::default()
        });
        assert_eq!(editor.tiled_regions().gutter.columns, 5);
        let state = get_state(&editor, &[], None);
        assert_eq!(state["window"]["columns"], 20);
        assert_eq!(state["windows"][0]["columns"], 20);
    }

    #[test]
    fn a_window_not_selected_gives_no_secret_buffers_gutter_width_away() {
        let columns = |lines: usize| {
            let (mut editor, _) = visiting("/a/.env", None, &"x\n".repeat(lines));
            editor.set_frame_size(oso_core::frame::FrameSize {
                rows: 20,
                columns: 41,
            });
            editor.set_visual_aids(oso_core::editor::VisualAids {
                line_numbers: true,
                ..oso_core::editor::VisualAids::default()
            });
            editor
                .split_window(oso_core::frame::Way::Across, true)
                .unwrap();
            let scratch = editor.buffers().next().unwrap().0;
            editor.show(scratch);
            let state = get_state(&editor, &[], None);
            let windows = state["windows"].as_array().unwrap().clone();
            (windows, editor.frame().windows()[0].1.gutter.columns)
        };
        let (few, few_gutter) = columns(3);
        let (many, many_gutter) = columns(20_000);
        assert_ne!(few_gutter, many_gutter, "the gutters differ");
        let widths = |windows: &[serde_json::Value]| -> Vec<serde_json::Value> {
            windows
                .iter()
                .map(|window| window["columns"].clone())
                .collect()
        };
        assert_eq!(widths(&few), widths(&many), "the columns do not");
        let areas = |windows: &[serde_json::Value]| -> Vec<serde_json::Value> {
            windows
                .iter()
                .map(|window| window["area"].clone())
                .collect()
        };
        assert_eq!(areas(&few), areas(&many), "nor the cells (ADR 0112)");
        // In the tree's order, by their ids, the secret one at the left giving no positions.
        let ids: Vec<_> = few.iter().map(|window| window["id"].clone()).collect();
        assert_eq!(ids, [serde_json::json!(0), serde_json::json!(1)]);
        assert_eq!(few[1]["selected"], true);
        for withheld in [
            "scroll",
            "selections",
            "primary",
            "mark_ring",
            "mark_active",
        ] {
            assert!(few[0].get(withheld).is_none(), "{withheld}");
        }
    }

    #[test]
    fn state_reports_the_buffer_cursor_scroll_and_surface() {
        let mut editor = Editor::with_buffer(Buffer::from_bytes("bad.txt", b"a\r\n\xffSECRET"));
        editor.set_view_size(ViewSize::new(5, 2));
        editor.current_mut().0.selections = SelectionSet::new(6);
        editor.follow_cursor();
        let state = get_state(&editor, &[], Some((800, 600)));
        let buffer = json!({
            "id": 0,
            "name": "bad.txt",
            "path": null,
            "secret": false,
            "read_only": "invalid-utf8",
            "modified": false,
            "saving": false,
            "line_ending": "crlf",
            "bom": false,
            "invalid_bytes": 1,
            "bytes": 12,
            "lines": 2,
            "loading": null,
            "wrapped": false,
            "highlighted": false,
            "syntax": false,
            "code": false,
        });
        assert_eq!(
            state,
            json!({
                "modeline": "%% bad.txt  2:4  Fundamental  UTF-8 (invalid) CRLF",
                "echo": "", "global_marks": [],
                "buffer": buffer,
                "cursor": { "offset": 6, "row": 1, "column": 4, "count": 1, "mark": null },
                "scroll": { "start": 0, "top": 0, "left": 3, "vscroll": 0 },
                "window": { "rows": 5, "columns": 2 },
                "visual_aids": {
                    "whitespace": true,
                    "current_line": true,
                    "flash": true,
                    "line_numbers": false,
                },
                "text": {
                    "start_row": 0,
                    "start_column": 3,
                    "rows": ["", "\u{fffd}S"],
                    "truncated": false, "tops": [0, 1], "heights": [1, 1], "vscroll": 0,
                },
                "buffers": [buffer],
                "windows": [{
                    "id": 0,
                    "area": { "row": 0, "column": 0, "rows": 6, "columns": 2 },
                    "buffer": 0,
                    "selected": true,
                    "rows": 5,
                    "columns": 2,
                    "docked": null,
                    "scroll": { "start": 0, "top": 0, "left": 3, "vscroll": 0 },
                    "primary": 0,
                    "selections": [
                        { "cursor": 6, "row": 1, "column": 4, "goal": null, "mark": null },
                    ],
                    "mark_active": false,
                    "mark_ring": [],
                }],
                "keys": { "pending": "", "device": false },
                "kill_ring": { "entries": 0, "newest": null },
                "prompts": [],
                "popup": null,
                "isearch": null,
                "jump": null, "hover": null, "float": null,
                "replace": null,
                "undoing": null,
                "macro": { "recording": false, "replaying": false },
                "surface": { "width": 800, "height": 600 },
                "folds": { "shown": [], "truncated": false },
            })
        );
        let pending: KeySequence = "C-x 4".parse().unwrap();
        let state = get_state(&Editor::default(), &pending.0, None);
        assert_eq!(state["keys"]["pending"], "C-x 4");
        assert_eq!(state["buffer"]["name"], "*scratch*");
        assert_eq!(state["surface"], json!(null));
    }

    #[test]
    fn visible_text_is_what_the_window_shows() {
        let content: String = (0..100).map(|i| format!("line {i:02}\n")).collect();
        let mut editor = editor(&content, 3, 6);
        assert_eq!(
            state(&editor, &[])["text"],
            json!({
                "start_row": 0,
                "start_column": 0,
                "rows": ["line 0", "line 0", "line 0"],
                "truncated": false,
                "tops": [0, 1, 2],
                "heights": [1, 1, 1],
                "vscroll": 0,
            })
        );
        // The cursor at the view's first cell, so that following it moves nothing.
        let cursor = SelectionSet::new(98 * "line 00\n".len() + 5);
        editor.restore_positions(
            cursor,
            Scroll {
                start: 98 * "line 00\n".len(),
                left: 5,
            },
        );
        assert_eq!(
            state(&editor, &[])["text"],
            json!({
                "start_row": 98,
                "start_column": 5,
                "rows": ["98", "99", ""],
                "truncated": false,
                "tops": [0, 1, 2],
                "heights": [1, 1, 1],
                "vscroll": 0,
            }),
            "only rows that exist, and the columns from the left edge",
        );
    }

    #[test]
    fn a_blocks_row_is_one_entry_between_the_rows_of_text() {
        let mut editor = editor("a\nb\nc\nd\n", 5, 10);
        let id = editor.tiled().0.buffer();
        let block = |line, height| oso_core::display_map::Block {
            line,
            height,
            key: 0,
        };
        assert!(editor.set_blocks(id, 0..5, &[block(0, 36)]));
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(9.0, 18.0));
        assert_eq!(
            state(&editor, &[])["text"],
            json!({
                "start_row": 0,
                "start_column": 0,
                "rows": ["a", { "block": 36 }, "b", "c"],
                "truncated": false,
                "tops": [0, 18, 54, 72],
                "heights": [18, 36, 18, 18],
                "vscroll": 0,
            }),
            "four rows: a, the block, b and c, in the window's 90 px (ADR 0246)",
        );
        // From c, the block above is out of view; the top counts its row.
        editor.restore_positions(SelectionSet::new(4), Scroll { start: 4, left: 0 });
        assert_eq!(state(&editor, &[])["text"]["start_row"], 3);
    }

    #[test]
    fn a_view_into_a_block_taller_than_the_window_gives_its_vscroll() {
        // Three rows of 18 px, and a block of 108 below a: C-v pages a row at a time.
        let mut editor = editor("a\nb\nc\n", 3, 10);
        let id = editor.tiled().0.buffer();
        let block = oso_core::display_map::Block {
            line: 0,
            height: 108,
            key: 0,
        };
        assert!(editor.set_blocks(id, 0..4, &[block]));
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(9.0, 18.0));
        for _ in 0..2 {
            assert_eq!(editor.scroll_screen(true), Ok(true));
        }
        let state = state(&editor, &[]);
        assert_eq!(
            state["scroll"],
            json!({ "start": 0, "top": 0, "left": 0, "vscroll": 36 })
        );
        assert_eq!(
            state["text"],
            json!({
                "start_row": 1,
                "start_column": 0,
                "rows": [{ "block": 108 }],
                "truncated": false,
                "tops": [0],
                "heights": [108],
                "vscroll": 18,
            }),
            "from 18 px into the block: a is above"
        );
    }

    #[test]
    fn visible_text_includes_wide_characters_across_the_edges() {
        // In 2 columns, a view can start inside a wide character only while the
        // cursor is on another row: the cursor shows a whole cluster.
        let mut editor = editor("日本語\nabc\n", 2, 2);
        let cursor = SelectionSet::new("日本語\nab".len());
        editor.restore_positions(cursor, Scroll { start: 0, left: 1 });
        assert_eq!(state(&editor, &[])["text"]["rows"], json!(["日本", "bc"]));
    }

    #[test]
    fn a_huge_line_is_clipped_to_the_window() {
        let long = "x".repeat(2 * 1024 * 1024);
        let editor = editor(&long, 2, 80);
        let state = state(&editor, &[]);
        assert_eq!(state["text"]["rows"], json!(["x".repeat(80)]));
    }

    #[test]
    fn rows_of_combining_marks_are_cut_and_the_metadata_survives() {
        // Each cell holds 33 bytes, more than it looks.
        let cell = format!("a{}", "\u{1d165}".repeat(8));
        let row = cell.repeat(200) + "\n";
        let editor = editor(&row.repeat(100), 50, 200);
        let state = state(&editor, &[]);
        assert_eq!(state["text"]["truncated"], true);
        let rows = state["text"]["rows"].as_array().unwrap();
        let bytes: usize = rows.iter().map(|r| r.as_str().unwrap().len()).sum();
        assert!(bytes <= MAX_VISIBLE_TEXT, "{bytes}");
        assert!(bytes > MAX_VISIBLE_TEXT - 4, "{bytes}");
        let places = |key: &str| state["text"][key].as_array().unwrap().len();
        assert_eq!(
            (places("tops"), places("heights")),
            (rows.len(), rows.len())
        );
        assert_eq!(state["buffers"][0]["id"], 0);
    }

    #[test]
    fn get_text_returns_whole_rows_without_line_breaks() {
        let editor = editor("one\r\ntwo\n\nfour", 1, 1);
        let reply = text(&editor, 0, 10).unwrap();
        assert_eq!(
            reply,
            json!({
                "buffer": 0,
                "start_row": 0,
                "row_count": 4,
                "rows": ["one", "two", "", "four"],
            })
        );
        assert_eq!(text(&editor, 1, 2).unwrap()["rows"], json!(["two", ""]));
        assert_eq!(text(&editor, 3, 1).unwrap()["rows"], json!(["four"]));
        assert_eq!(
            text(&editor, 4, 1).unwrap()["rows"],
            json!([]),
            "past the end"
        );
        assert_eq!(text(&editor, usize::MAX, 1).unwrap()["rows"], json!([]));
        assert_eq!(text(&editor, 0, 0).unwrap()["rows"], json!([]));
    }

    #[test]
    fn get_text_errors_clearly_past_its_limits() {
        let at_limit = "x".repeat(MAX_TEXT);
        let editor_at = editor(&at_limit, 1, 1);
        assert_eq!(
            text(&editor_at, 0, 1).unwrap()["rows"][0]
                .as_str()
                .unwrap()
                .len(),
            MAX_TEXT
        );
        let over = "x".repeat(MAX_TEXT + 1);
        let message = text(&editor(&over, 1, 1), 0, 1).unwrap_err();
        assert!(message.contains("ask for fewer rows"), "{message}");
        assert!(message.contains(&(MAX_TEXT + 1).to_string()), "{message}");

        let lines = "\n".repeat(MAX_TEXT_ROWS + 5);
        let editor = editor(&lines, 1, 1);
        assert_eq!(
            text(&editor, 0, MAX_TEXT_ROWS).unwrap()["rows"]
                .as_array()
                .unwrap()
                .len(),
            MAX_TEXT_ROWS
        );
        assert!(
            text(&editor, 0, MAX_TEXT_ROWS + 1)
                .unwrap_err()
                .contains("at most")
        );
    }

    #[test]
    fn a_secret_buffer_gives_no_text_or_pixels_but_keeps_its_metadata() {
        const CONTENT: &str = "SECRET-VALUE\n";
        for (path, resolved) in [
            ("/p/.env", Some("/p/.env")),
            ("/h/.ssh/id_rsa", Some("/h/.ssh/id_rsa")),
            ("/p/notes.txt", Some("/h/.ssh/id_rsa")),
            ("/p/notes.txt", None),
        ] {
            let (mut editor, _) = visiting(path, resolved, CONTENT);
            let state = state(&editor, &[]);
            assert_eq!(state["text"], json!(null), "{path}");
            assert_eq!(state["buffer"]["secret"], true, "{path}");
            assert_eq!(state["buffer"]["path"], path);
            // While it is shown, nothing that an edit or a save would change.
            for hidden in ["modified", "saving", "bytes", "lines", "invalid_bytes"] {
                assert_eq!(state["buffer"][hidden], json!(null), "{path} {hidden}");
            }
            assert!(!state.to_string().contains("SECRET-VALUE"), "{path}");
            let scratch = editor.buffers().next().unwrap().0;
            show_buffer(&mut editor, scratch.get()).unwrap();
            let listed = &self::state(&editor, &[])["buffers"][1];
            assert_eq!(listed["bytes"], CONTENT.len(), "{path}");
            assert_eq!(listed["modified"], false);
            assert_eq!(listed["saving"], false);
            assert_eq!(listed["invalid_bytes"], json!(null), "never for it");
            show_buffer(&mut editor, listed["id"].as_u64().unwrap()).unwrap();
            assert!(text(&editor, 0, 1).unwrap_err().contains("ADR 0044"));
            assert!(
                screenshot_allowed(&editor)
                    .unwrap_err()
                    .contains("ADR 0044")
            );
        }
    }

    #[test]
    fn the_modeline_and_the_echo_area_read_back_unless_a_secret_is_shown() {
        let mut editor = Editor::with_buffer(Buffer::from_text("plain.txt", "ab"));
        editor.message("Saved");
        let state = get_state(&editor, &[], None);
        assert_eq!(state["echo"], "Saved");
        let modeline = state["modeline"].as_str().unwrap();
        assert!(modeline.starts_with("-- plain.txt  1:0  "), "{modeline}");

        let secret = editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/.env")));
        editor.show(secret);
        let state = get_state(&editor, &[], None);
        assert!(state.get("modeline").is_none());
        assert!(state.get("echo").is_none());
    }

    #[test]
    fn query_replace_reads_back_unless_it_is_around_a_secret() {
        let mut editor = Editor::with_buffer(Buffer::from_text("plain.txt", "ab ab"));
        editor.replace_begin("ab", "c", false).unwrap();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["replace"]["active"], true);
        assert_eq!(state["replace"]["regexp"], false);
        assert!(
            state["echo"]
                .as_str()
                .is_some_and(|echo| echo.contains("ab"))
        );
        editor.replace_exit();

        // Begun while a buffer that may hold secrets is shown.
        let path = PathBuf::from("/tmp/.env");
        let mut key = Buffer::visiting(path.clone());
        key.judge_secret(Some(&[path]));
        key.apply_load(oso_core::load::decode_all(
            b"TOKEN=x TOKEN=y",
            Default::default(),
        ));
        let key = editor.add_buffer(key);
        editor.show(key);
        editor.replace_begin("TOKEN", "KEY", false).unwrap();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["replace"], json!({ "active": true }));
        assert!(state.get("echo").is_none());
        editor.replace_exit();
        assert_eq!(
            editor.last_replace(false),
            Some(("ab", "c")),
            "no pair from around it"
        );
    }

    #[test]
    fn a_jump_reads_back_its_stage_and_count_unless_around_a_secret() {
        let mut editor = Editor::with_buffer(Buffer::from_text("plain.txt", "ab ab"));
        assert_eq!(
            get_state(&editor, &[], None)["jump"],
            serde_json::Value::Null
        );
        editor.jump_begin(oso_core::jump::Kind::Char, false);
        editor.jump_add("ab");
        let state = get_state(&editor, &[], None);
        assert_eq!(
            state["jump"],
            json!({ "active": true, "stage": "reading", "count": 2 })
        );
        assert_eq!(state["echo"], "Jump: ab");
        editor.jump_end();
        let path = PathBuf::from("/tmp/.env");
        let mut key = Buffer::visiting(path.clone());
        key.judge_secret(Some(&[path]));
        let key = editor.add_buffer(key);
        editor.show(key);
        editor.jump_begin(oso_core::jump::Kind::Char, false);
        editor.jump_add("TOKEN");
        let state = get_state(&editor, &[], None);
        assert_eq!(state["jump"], json!({ "active": true }));
        assert!(!state.to_string().contains("TOKEN"));
    }

    #[test]
    fn isearch_reads_back_unless_it_is_around_a_secret() {
        let mut editor = Editor::with_buffer(Buffer::from_text("plain.txt", "ab ab"));
        editor.isearch_begin(false, false);
        editor.isearch_add("ab");
        let state = get_state(&editor, &[], None);
        assert_eq!(
            state["isearch"],
            json!({
                "active": true,
                "string": "ab",
                "regexp": false,
                "migemo": true,
                "backward": false,
                "failing": false,
                "wrapped": false,
                "case_sensitive": false,
                "searching": false,
                "count": null,
            })
        );
        assert_eq!(state["echo"], "[migemo] I-search: ab [?/…]");
        editor.isearch_toggle_migemo();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["isearch"]["migemo"], false);
        editor.isearch_toggle_regexp();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["isearch"]["regexp"], true);

        // A kill from a buffer that may hold secrets, yanked into the string.
        editor.isearch_exit();
        let plain = editor.window().buffer();
        let path = PathBuf::from("/tmp/.env");
        let mut key = Buffer::visiting(path.clone());
        key.judge_secret(Some(&[path]));
        key.apply_load(oso_core::load::decode_all(b"TOKEN=x", Default::default()));
        let key = editor.add_buffer(key);
        editor.show(key);
        editor
            .kill(
                std::iter::once(0..5),
                oso_core::kill::Direction::Forward,
                true,
            )
            .unwrap();
        editor.show(plain);
        editor.isearch_begin(false, false);
        editor.isearch_yank_kill();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["isearch"], json!({ "active": true }));
        assert!(state.get("echo").is_none());

        let secret = editor.add_buffer(Buffer::visiting(PathBuf::from("/tmp/.env")));
        editor.isearch_exit();
        editor.show(secret);
        editor.isearch_begin(false, false);
        let state = get_state(&editor, &[], None);
        assert_eq!(state["isearch"], json!({ "active": true }));
        // A regexp's search says no more, not even that it is one.
        editor.isearch_exit();
        editor.isearch_begin(false, true);
        editor.isearch_add("a.c");
        let state = get_state(&editor, &[], None);
        assert_eq!(state["isearch"], json!({ "active": true }));
    }

    #[test]
    fn a_withheld_copy_gives_no_size_also_while_it_loads() {
        let mut editor = Editor::default();
        let view = editor.add_internal_buffer("v", oso_core::buffer::Mode::CopyView);
        let shown = editor.buffer_mut(view).unwrap();
        shown.judge_copy(&[], oso_core::buffer::Verdict::Unresolved);
        let mut builder = oso_core::load::Builder::new(Some(100), Default::default());
        builder.push(b"some of it");
        shown.apply_load(builder.snapshot());
        editor.show(view);
        let state = get_state(&editor, &[], None);
        assert!(state["buffer"]["bytes"].is_null());
        assert!(state["buffer"]["lines"].is_null());
        assert!(state["buffer"]["loading"]["read"].is_null());
        assert!(state["buffer"]["loading"]["total"].is_null());
        assert!(
            !state["buffer"]["loading"].is_null(),
            "it says it is loading"
        );
    }

    #[test]
    fn the_messages_buffer_is_not_among_the_users_buffers() {
        let mut editor = Editor::default();
        editor.toggle_messages();
        let state = get_state(&editor, &[], None);
        assert_eq!(state["buffer"]["name"], "*Messages*");
        assert_eq!(state["buffer"]["read_only"], "internal");
        assert_eq!(state["buffers"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn a_wrapped_secret_buffer_shows_no_top_and_not_whether_it_wraps() {
        let text = "WORD ".repeat(200);
        let (mut editor, _) = visiting("/p/.env", Some("/p/.env"), &text);
        let id = editor.window().buffer();
        assert!(editor.set_wraps(id, true));
        editor.restore_positions(
            SelectionSet::new(600),
            Scroll {
                start: 500,
                left: 0,
            },
        );
        let state = state(&editor, &[]);
        assert!(!state.as_object().unwrap().contains_key("scroll"));
        assert!(
            !state["windows"][0]
                .as_object()
                .unwrap()
                .contains_key("scroll")
        );
        assert_eq!(
            state["buffer"]["wrapped"],
            json!(null),
            "a person toggles it there"
        );
        // Nor its view rows, which say how long its words are (ADR 0100).
        assert_eq!(state["text"], json!(null));
        assert!(get_text(&editor, 0, 10).is_err());
    }

    #[test]
    fn a_secret_buffer_shows_no_positions() {
        let (mut editor, _) = visiting("/p/.env", Some("/p/.env"), "ONE\nTWO THREE\n");
        editor.restore_positions(SelectionSet::new(6), Scroll { start: 4, left: 0 });
        // A mark, one in the ring and a region shown, none of which may show either.
        let selections = &mut editor.current_mut().0.selections;
        selections.push_marks();
        selections.update(|selection| {
            selection.move_to(9);
            Ok::<(), ()>(())
        });
        selections.push_marks();
        selections.update(|selection| {
            selection.move_to(11);
            Ok::<(), ()>(())
        });
        selections.set_mark_active(MarkActive::Active);
        let state = state(&editor, &[]);
        assert!(!state.to_string().contains("mark"), "no mark anywhere");
        let result = state.as_object().unwrap();
        assert!(!result.contains_key("cursor"));
        assert!(!result.contains_key("scroll"));
        let window = state["windows"][0].as_object().unwrap();
        for hidden in [
            "scroll",
            "primary",
            "selections",
            "mark_active",
            "mark_ring",
        ] {
            assert!(!window.contains_key(hidden), "{hidden}");
        }
        // What the window is stays, and so does the rest.
        assert_eq!(state["window"]["rows"], state["windows"][0]["rows"]);
        assert_eq!(state["windows"][0]["buffer"], state["buffer"]["id"]);
        assert_eq!(state["buffer"]["lines"], json!(null));
        assert_eq!(state["keys"]["pending"], json!(null));
    }

    #[test]
    fn the_preedit_its_range_and_the_area_are_withheld_while_a_secret_is_shown() {
        let (mut editor, secret) = visiting("/p/.env", Some("/p/.env"), "ONE\n");
        let facts = ImeFacts {
            wanted: true,
            allowed: true,
            area: Some(oso_core::frame::PixelRect {
                x: 8.0,
                y: 8.0,
                width: 10.0,
                height: 20.0,
            }),
        };
        let preedit = oso_core::display_map::Preedit::new("にほ".into(), Some(6..6));
        editor.set_preedit(Some(preedit));
        let withheld = ime_state(&editor, &facts);
        assert_eq!(withheld["composing"], true);
        for hidden in ["preedit", "range", "area"] {
            assert_eq!(withheld[hidden], json!(null), "{hidden}");
        }
        let scratch = editor.buffers().next().unwrap().0;
        show_buffer(&mut editor, scratch.get()).unwrap();
        // Open while it was shown, it stays out until it ends.
        assert_eq!(ime_state(&editor, &facts)["preedit"], json!(null));
        assert!(screenshot_allowed(&editor).is_err());
        editor.set_preedit(None);
        let preedit = oso_core::display_map::Preedit::new("にほ".into(), Some(6..6));
        editor.set_preedit(Some(preedit));
        let shown = ime_state(&editor, &facts);
        assert_eq!(shown["preedit"], "にほ");
        assert_eq!(shown["range"], json!([6, 6]));
        assert_eq!(shown["area"]["width"], 10.0);
        show_buffer(&mut editor, secret.get()).unwrap();
        assert_eq!(ime_state(&editor, &facts)["preedit"], json!(null));
    }

    /// What narrows `*Pages*` can be a part of a withheld page's title: the state has neither what
    /// is typed over the list nor what is composed there, nor a line of the list (ADR 0253, as
    /// amended on 2026-12-28).
    #[test]
    fn what_is_typed_and_composed_over_the_list_of_pages_is_withheld() {
        use oso_core::buffer::Mode;
        use oso_core::display_map::Preedit;
        use oso_core::frame::{FloatPlace, FrameSize};
        use oso_core::minibuffer::Kind;
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize {
            rows: 40,
            columns: 120,
        });
        let list = editor.add_internal_buffer("*Pages*", Mode::PageList);
        editor.set_internal_text(list, "Tide tables\nHarbour map");
        (editor.open_buffer_float(list, FloatPlace::CompletionPlace { rows: 20 })).unwrap();
        let prompt = (editor.open_prompt("/ ", Kind::Text { history: None })).unwrap();
        editor.set_prompt_in_float(prompt);
        let answer = editor.prompt().unwrap().buffer();
        let typed = Replacement {
            range: 0..0,
            text: "harb",
        };
        editor.apply_edits(answer, &[typed]).unwrap();
        editor.set_preedit(Some(Preedit::new("みなと".into(), None)));
        let prompts = super::prompt::prompts_state(&editor);
        assert_eq!(prompts[0]["kind"], "text");
        for hidden in ["prompt", "text", "cursor", "message", "region"] {
            assert_eq!(prompts[0][hidden], json!(null), "{hidden}");
        }
        let facts = ImeFacts {
            wanted: true,
            allowed: true,
            area: None,
        };
        let composed = ime_state(&editor, &facts);
        assert_eq!(composed["composing"], true);
        assert_eq!(composed["preedit"], json!(null));
    }

    #[test]
    fn the_kill_ring_shows_its_newest_own_entry_cut_short_and_nothing_secret_or_copied() {
        use super::rings::{SHOWN_PIECE_BYTES, kill_ring_state};
        use oso_core::kill::{Direction, Fingerprint};
        let (mut editor, secret) = visiting("/p/.env", Some("/p/.env"), "ONE\n");
        let scratch = editor.buffers().next().unwrap().0;
        show_buffer(&mut editor, scratch.get()).unwrap();
        let long = "é".repeat(SHOWN_PIECE_BYTES);
        let typed = Replacement {
            range: 0..0,
            text: &long,
        };
        editor.apply_edits(scratch, &[typed]).unwrap();
        let all = 0..long.len();
        editor
            .kill(std::iter::once(all), Direction::Forward, true)
            .unwrap();
        let copied = oso_core::rope::Rope::from("another app's copy");
        editor.take_from_clipboard(copied, false, Fingerprint { len: 18, hash: 1 });
        show_buffer(&mut editor, secret.get()).unwrap();
        editor
            .kill(std::iter::once(0..3), Direction::Forward, true)
            .unwrap();
        assert!(editor.kill_ring().get(0).unwrap().is_secret());
        assert_eq!(kill_ring_state(&editor), json!(null), "while it is shown");

        show_buffer(&mut editor, scratch.get()).unwrap();
        let state = kill_ring_state(&editor);
        assert_eq!(state["entries"], 1, "the secret one and the copy left out");
        let piece = state["newest"]["pieces"][0].as_str().unwrap();
        assert_eq!(piece.len(), SHOWN_PIECE_BYTES, "cut at a character's start");
        assert_eq!(state["newest"]["truncated"], true);
    }

    #[test]
    fn an_edit_to_a_secret_buffer_hides_its_size_until_undone() {
        let content = "ONE TWO\n";
        let (mut editor, id) = visiting("/p/.env", Some("/p/.env"), content);
        let scratch = editor.buffers().next().unwrap().0;
        let edit = Replacement {
            range: 0..3,
            text: "",
        };
        editor.apply_edits(id, &[edit]).unwrap();
        show_buffer(&mut editor, scratch.get()).unwrap();
        let listed = state(&editor, &[]);
        assert_eq!(listed["buffers"][1]["modified"], true);
        assert_eq!(listed["buffers"][1]["bytes"], json!(null));
        assert_eq!(listed["buffers"][1]["lines"], json!(null));
        assert!(!listed.to_string().contains("\"bytes\":5"));
        show_buffer(&mut editor, id.get()).unwrap();
        editor.undo().unwrap();
        show_buffer(&mut editor, scratch.get()).unwrap();
        assert_eq!(state(&editor, &[])["buffers"][1]["bytes"], content.len());
    }

    #[test]
    fn keys_in_progress_typed_where_a_secret_was_shown_stay_out_until_they_end() {
        let (mut editor, _) = visiting("/p/.env", Some("/p/.env"), "ONE\n");
        let scratch = editor.buffers().next().unwrap().0;
        let pending: KeySequence = "C-x".parse().unwrap();
        editor.set_keys_in_progress("C-u 42 C-x-");
        show_buffer(&mut editor, scratch.get()).unwrap();
        let state = state(&editor, &pending.0);
        assert_eq!(state["keys"]["pending"], json!(null));
        assert!(state.get("echo").is_none());
        assert!(state["modeline"].is_string(), "the modeline is back");
        editor.set_keys_in_progress("");
        let state = self::state(&editor, &[]);
        assert_eq!(state["keys"]["pending"], "");
        assert_eq!(state["echo"], "");
    }

    /// A float that shows a buffer is named and said to show, but none of its text is read:
    /// the text and the window are the tiled window's beneath it (ADR 0193).
    #[test]
    fn a_buffer_float_is_named_and_its_text_never_read() {
        use oso_core::buffer::Mode;
        use oso_core::frame::FloatPlace;
        let mut editor = editor("one", 10, 40);
        assert_eq!(state(&editor, &[])["float"], json!(null));
        let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
        editor.set_internal_text(id, "SECRET-LOOKING OUTPUT\n");
        editor
            .open_buffer_float(id, FloatPlace::CompletionPlace { rows: 5 })
            .unwrap();
        let now = state(&editor, &[]);
        assert_eq!(
            now["float"],
            json!({ "buffer": "*results*", "shown": true })
        );
        assert!(!now.to_string().contains("SECRET-LOOKING"));
        assert!(now["text"].to_string().contains("one"));
        editor
            .open_prompt("Ask: ", oso_core::minibuffer::Kind::Text { history: None })
            .unwrap();
        let now = state(&editor, &[]);
        assert_eq!(now["float"]["shown"], false);
    }

    #[test]
    fn a_date_prompt_says_its_days() {
        let mut editor = editor("one", 10, 40);
        let day = |d| oso_core::date::Date::new(2026, 12, d).unwrap();
        editor.open_date_prompt("Date: ", day(3), day(1)).unwrap();
        editor.move_date(1, 0).unwrap();
        let prompt = state(&editor, &[])["prompts"][0].clone();
        assert_eq!(prompt["kind"], "date");
        assert_eq!(prompt["text"], "2026-12-04");
        assert_eq!(
            prompt["date"],
            json!({ "selected": "2026-12-04", "today": "2026-12-01", "default": "2026-12-03" })
        );
    }

    #[test]
    fn a_prompt_says_the_default_it_shows() {
        let mut editor = editor("one", 10, 40);
        let kind = oso_core::minibuffer::Kind::Text { history: None };
        let prompt = editor.open_prompt("Say: ", kind).unwrap();
        assert_eq!(state(&editor, &[])["prompts"][0]["default"], json!(null));
        editor.offer_prompt_default(prompt, "hello");
        assert_eq!(state(&editor, &[])["prompts"][0]["default"], "hello");
    }

    #[test]
    fn a_prompt_open_while_a_secret_was_shown_beneath_it_stays_out() {
        let mut editor = Editor::default();
        let plain = editor.window().buffer();
        let kind = oso_core::minibuffer::Kind::Number {
            history: Some("line"),
        };
        editor.open_prompt("Go to line: ", kind).unwrap();
        let prompt = state(&editor, &[])["prompts"][0].clone();
        assert_eq!(prompt["prompt"], "Go to line: ");
        let path = PathBuf::from("/p/.env");
        let mut buffer = Buffer::visiting(path.clone());
        buffer.judge_secret(Some(&[path]));
        let secret = editor.add_buffer(buffer);
        show_buffer(&mut editor, secret.get()).unwrap();
        show_buffer(&mut editor, plain.get()).unwrap();
        let prompt = state(&editor, &[])["prompts"][0].clone();
        for hidden in ["prompt", "text", "cursor", "message", "default"] {
            assert_eq!(prompt[hidden], json!(null), "{hidden}");
        }
        assert_eq!(prompt["region"], json!(null), "its size follows the label");
        assert_eq!(prompt["kind"], "number");
    }

    #[test]
    fn a_date_prompt_open_while_a_secret_was_shown_beneath_it_says_no_days() {
        let mut editor = Editor::default();
        let plain = editor.window().buffer();
        let day = oso_core::date::Date::new(2026, 12, 3).unwrap();
        editor.open_date_prompt("Date: ", day, day).unwrap();
        assert_eq!(
            state(&editor, &[])["prompts"][0]["date"]["today"],
            "2026-12-03"
        );
        let path = PathBuf::from("/p/.env");
        let mut buffer = Buffer::visiting(path.clone());
        buffer.judge_secret(Some(&[path]));
        let secret = editor.add_buffer(buffer);
        show_buffer(&mut editor, secret.get()).unwrap();
        show_buffer(&mut editor, plain.get()).unwrap();
        let prompt = state(&editor, &[])["prompts"][0].clone();
        assert_eq!(prompt["date"], json!(null));
        assert_eq!(prompt["kind"], "date");
    }

    #[test]
    fn a_prompt_opened_beside_a_file_not_judged_yet_stays_out_once_it_is_judged() {
        let mut editor = Editor::default();
        // Absolute on this system, as the recent files keep no other.
        let root = if cfg!(windows) { r"C:\p" } else { "/p" };
        let notes = PathBuf::from(root).join("notes.md");
        editor.remember_recent_files([notes.clone()]);
        let path = PathBuf::from("/p/plan.md");
        let plan = editor.add_buffer(Buffer::visiting(path.clone()));
        editor.show(plan);
        let open = |editor: &mut Editor| {
            let row = editor.recent_file_row(&notes);
            let items = [oso_core::complete::Candidate::new(row, "", "file")];
            let style = oso_core::editor::CompletionStyle {
                preview: true,
                ..Default::default()
            };
            editor
                .open_completion_as("Switch to buffer:", "buffer", items.into(), style)
                .unwrap();
        };
        open(&mut editor);
        (editor.buffer_mut(plan).unwrap()).judge_secret(Some(&[path]));
        assert!(!editor.shows_secret());
        // The person has the prompt as any other: only the state withholds it.
        let not_open = Some(oso_core::editor::Preview::NotOpen);
        assert_eq!(editor.preview(), not_open);
        let prompt = state(&editor, &[])["prompts"][0].clone();
        for hidden in ["prompt", "text", "completion"] {
            assert_eq!(prompt[hidden], json!(null), "{hidden}");
        }
        assert_eq!(prompt["kind"], "complete");
        // One opened now is there.
        editor.quit();
        open(&mut editor);
        let prompt = state(&editor, &[])["prompts"][0].clone();
        assert_eq!(prompt["completion"]["preview_kind"], "not-open");
    }

    #[test]
    fn positions_come_back_with_an_ordinary_buffer_and_a_secret_one_in_another_window_stays_out() {
        let (mut editor, secret) = visiting("/p/.env", Some("/p/.env"), "ONE\n");
        let scratch = editor.buffers().next().unwrap().0;
        show_buffer(&mut editor, scratch.get()).unwrap();
        let shown = state(&editor, &[]);
        assert_eq!(shown["cursor"]["offset"], 0);
        assert_eq!(shown["scroll"]["top"], 0);
        assert_eq!(shown["windows"][0]["selections"][0]["cursor"], 0);
        show_buffer(&mut editor, secret.get()).unwrap();
        assert_eq!(state(&editor, &[])["cursor"], json!(null));
    }

    #[test]
    fn a_file_is_withheld_until_its_path_is_resolved() {
        let mut editor = Editor::default();
        let id = editor.add_buffer(Buffer::visiting(PathBuf::from("/p/notes.txt")));
        editor.show(id);
        assert_eq!(state(&editor, &[])["text"], json!(null));
        assert!(screenshot_allowed(&editor).is_err());
        assert!(text(&editor, 0, 1).is_err());
        assert_eq!(state(&editor, &[])["cursor"], json!(null));
        editor
            .buffer_mut(id)
            .unwrap()
            .judge_secret(Some(&[PathBuf::from("/p/notes.txt")]));
        assert!(screenshot_allowed(&editor).is_ok());
        assert!(text(&editor, 0, 1).is_ok());
        assert_eq!(state(&editor, &[])["cursor"]["offset"], 0);
    }

    #[test]
    fn switching_away_from_a_secret_buffer_allows_text_and_pixels_again() {
        let (mut editor, secret) = visiting("/p/.env", Some("/p/.env"), "SECRET-VALUE\n");
        assert!(screenshot_allowed(&editor).is_err());
        let scratch = editor.buffers().next().unwrap().0;
        assert_eq!(
            show_buffer(&mut editor, scratch.get()).unwrap(),
            json!({ "buffer": scratch.get() })
        );
        assert_eq!(screenshot_allowed(&editor), Ok(()));
        let state = state(&editor, &[]);
        assert_eq!(state["text"]["rows"], json!([""]));
        assert_eq!(state["buffers"][1]["secret"], true, "still listed");
        assert!(!state.to_string().contains("SECRET-VALUE"));
        assert!(text(&editor, 0, 1).is_ok());
        show_buffer(&mut editor, secret.get()).unwrap();
        assert!(screenshot_allowed(&editor).is_err());
        assert!(show_buffer(&mut editor, 99).unwrap_err().contains("99"));
    }

    #[test]
    fn every_selection_is_reported() {
        let editor = editor("abc\ndef", 5, 5);
        let state = state(&editor, &[]);
        assert_eq!(state["windows"][0]["primary"], 0);
        assert_eq!(
            state["windows"][0]["selections"],
            json!([{ "cursor": 0, "row": 0, "column": 0, "goal": null, "mark": null }])
        );
    }

    #[test]
    fn marks_the_region_and_the_ring_are_reported() {
        let mut editor = editor("abc\ndef", 5, 5);
        let selections = &mut editor.current_mut().0.selections;
        selections.push_marks();
        selections.update(|selection| {
            selection.move_to(5);
            Ok::<(), ()>(())
        });
        selections.push_marks();
        selections.update(|selection| {
            selection.move_to(6);
            Ok::<(), ()>(())
        });
        selections.set_mark_active(MarkActive::Active);
        let state = state(&editor, &[]);
        let mark = json!({ "offset": 5, "row": 1, "column": 1 });
        assert_eq!(state["cursor"]["mark"], mark);
        let window = &state["windows"][0];
        assert_eq!(window["selections"][0]["mark"], mark);
        assert_eq!(window["mark_active"], true);
        assert_eq!(window["mark_ring"], json!([0]));
    }

    #[test]
    fn the_global_mark_ring_gives_no_place_in_a_buffer_that_may_hold_secrets() {
        let (mut editor, secret) = visiting("/p/.env", Some("/p/.env"), "KEY=value\n");
        let notes = editor.add_buffer(Buffer::from_text("notes", "one two\n"));
        editor.show(notes);
        let push_at = |editor: &mut Editor, at: usize| {
            let selections = &mut editor.current_mut().0.selections;
            selections.move_primary(at);
            selections.push_marks();
            editor.end_command();
        };
        push_at(&mut editor, 4);
        editor.show(secret);
        push_at(&mut editor, 3);
        editor.show(notes);
        assert_eq!(editor.global_marks().len(), 2);
        let state = state(&editor, &[]);
        assert_eq!(
            state["global_marks"],
            json!([{ "buffer": notes.get(), "offset": 4 }]),
            "the secret buffer's place is left out"
        );
        // A secret yanked into `notes` makes it one too: its place goes from the field.
        editor.show(secret);
        editor
            .kill(
                std::iter::once(0..3),
                oso_core::kill::Direction::Forward,
                true,
            )
            .unwrap();
        editor.show(notes);
        editor.yank(0, false).unwrap();
        assert!(editor.current().1.is_secret());
        editor.toggle_messages();
        assert_eq!(
            super::get_state(&editor, &[], None)["global_marks"],
            json!([])
        );
    }

    #[test]
    fn the_kill_ring_listed_gives_no_rows_and_no_pixels() {
        let mut editor = editor("", 20, 80);
        let piece = |text| oso_core::kill::Piece::from(oso_core::rope::Rope::from(text));
        // The newest is in `kill_ring` anyway; only the list's rows would tell the older one.
        editor.carry_kills(vec![vec![piece("NEWEST")], vec![piece("OLDER-KILL")]]);
        editor.open_kill_list("Yank from kill ring:").unwrap();
        let state = state(&editor, &[]);
        assert_eq!(state["prompts"][0]["completion"], json!(null));
        assert!(!state.to_string().contains("OLDER-KILL"));
        assert!(screenshot_allowed(&editor).is_err());
        editor.quit();
        assert!(screenshot_allowed(&editor).is_ok());
    }
}
