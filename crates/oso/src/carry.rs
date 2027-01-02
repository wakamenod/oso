//! The state one instance hands to the next on a restart, and whether it may hand over and
//! go: the export, the import, the check and the guard on the exit (ADR 0023, ADR 0047,
//! ADR 0055, ADR 0059, ADR 0090). Two transports carry it: `oso dev`'s control socket, with its
//! supervisor between the instances (`dev`), and the socket pair `oso-restart` shares with the
//! instance it starts ([`pair`], [`going`], [`coming`], ADR 0133). Both ask the app the same
//! [`Op`]s, so the order and the state are one. The binary `oso-restart` starts is here too:
//! its checks ([`binary`]) and the notice that the file changed ([`notice`]).
//!
//! Must not depend on: `app`, `dev` or winit. The state's own modules are plain functions of
//! the editor state, and the caller opens the files; [`binary`] looks at the file system.
//! [`pieces`] starts threads, to copy and build the texts off the UI thread, and [`going`] and
//! [`coming`] run each instance's side of `oso-restart` on threads of their own, over the
//! pair; `going` starts the new instance. [`notice`]'s thread looks at the binary again.
//!
//! A buffer without edits is handed over by its path, and the new instance reads
//! it from disk and judges it like any file it opens. The text of a modified
//! buffer, the kill ring and the histories are carried as items, which the state
//! names by length only: they move in pieces ([`pieces`]), so the state still fits in a line
//! (ADR 0032). The text of a buffer
//! that may hold secrets is never carried (ADR 0044), and such a buffer with
//! edits holds the restart, named and quoting nothing (ADR 0051, ADR 0055). Nor
//! is any position in such a file, so a window showing one starts over from the
//! top (ADR 0058).
//!
//! A generation names what an instance holds that a file does not, so that it can
//! refuse to exit if that has changed since a caller last looked. See [`generation`].
//!
//! While a buffer that may hold secrets is shown, an instance does not hand over, for one
//! reason whatever its buffers are, so that the answer says nothing of that buffer. Keys in
//! progress typed around one are not handed over.
//!
//! Parsing changes nothing, so a state with another version or a bad field
//! leaves the new instance clean, and the old one is kept.

use oso_core::buffer::{Buffer, BufferId, Verdict};
use oso_core::editor::Editor;

use self::handed::{Handed, carried_bytes, comes_back, handed};
use oso_core::frame::Tiling;
use oso_core::key::KeyPress;
use oso_core::keymap::display_keys;
use oso_core::kill::KillEntry;
use oso_core::rope::Rope;
use oso_core::selection::SelectionSet;
use oso_core::window::{Scroll, Window};
use serde_json::{Value, json};

use crate::channel::wire::MAX_LINE;

mod allowed;
pub mod area;
pub mod base64;
pub mod binary;
mod changed;
pub mod coming;
pub mod exit_record;
pub mod fds;
mod format;
pub mod going;
mod handed;
pub mod host_blob;
pub mod host_looks;
mod internal;
mod layout;
mod op;
mod order;
pub mod pair;
pub mod pieces;
use internal::{behind_internal, handed_over};
pub mod letters;
mod look;
pub mod native_carried;
pub mod native_composers;
pub mod native_drafts;
pub mod native_outputs;
pub mod native_windows;
pub mod natives;
pub mod notice;
pub mod notices;
mod restore;
pub mod reviews;
pub mod runs;
pub mod shares;
pub mod terminals;
mod waits;
pub mod wakes;
pub use allowed::{exit_allowed, generation, import_allowed};

use pieces::{Exported, Item, MAX_CARRIED};

pub use format::agent_restarts::add as add_agent_restarts;
#[cfg(feature = "dev")]
pub(crate) use format::goal_state;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub use format::icons;
#[cfg(target_os = "macos")]
pub use format::{DeviceEntry, device::add as add_devices};
pub use format::{ListingEntry, MAX_ITEMS, State, parse};
#[cfg(test)]
use format::{MAX_BUFFERS, MAX_FRAME_SIDE, MAX_SELECTIONS};
use format::{MAX_HISTORIES, MAX_HISTORY_NAME, MAX_KILL_PIECES, facts_state, selections_state};
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub use format::{PageEntry, page::add as add_pages};
use layout::MAX_WINDOWS;
pub use layout::Windows;
pub(crate) use look::{add_float_at, add_float_last, aids_state};
pub use op::{Asked, Op, Passed};
pub use restore::{Restore, restore_wraps};

/// What the app answers an [`Op`] with: a JSON result or why not.
pub type Reply = Result<Value, String>;

/// Why an exit was refused, which names nothing the instance holds.
pub const EXIT_REFUSED: &str = "exit refused";

/// The version of the state format. Bump it on any change that the previous
/// reader would get wrong, and keep reading the one before. An older reader ignores a key it
/// does not know and takes its default, so a key that guards what agents may see, or another
/// security property, always bumps it: the older build then refuses the restart and says why
/// (ADR 0133, "Versions"). `tests/keys.txt` pins the keys each entry is written with, and
/// `tests/fixtures/` holds a frozen state of each version.
///
/// Every key the state gets is written in `carry`: the app hands the writers here its values
/// (`add_pages`, `add_float_at`, `terminals::add` and the like) and never sets a key of the
/// state itself, so that the pinned keys see every one.
///
/// Version 6 is the shape of the last version 5, with each page's `withheld` required.
pub const STATE_VERSION: u64 = 6;

/// The longest state, leaving room for the request line that carries it.
const MAX_STATE: usize = MAX_LINE - 256;

/// The OS window's inner size and, where the window system tells, its place on
/// the screen, in physical pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub position: Option<(i32, i32)>,
    pub width: u32,
    pub height: u32,
}

/// Whether `buffer` holds no text of its own to hand over: a terminal's (ADR 0120), or a web
/// page's, whose text is oso's of the moment (ADR 0206).
fn holds_no_text(buffer: &oso_core::buffer::Buffer) -> bool {
    buffer.is_terminal() || buffer.is_page()
}

/// The result of `export-state`, and the snapshot `export-text` reads its items from.
/// `restores` are what the windows have yet to take from the previous instance: if a file
/// is still loading, those positions are the real ones. `number` names this export. Every
/// tiled window goes, in the tree's order, with the layout and which is selected (ADR 0112).
/// `terminals` are the running terminals the state carries, in its terminals' order, and the
/// bytes their states take, which kills may not use; the caller adds them (ADR 0120, step 11).
/// Without them a running terminal holds the export. `drafts` are the native sessions' composers
/// whose drafts go, if the new instance takes them (ADR 0165, "Drafts across `oso-restart`"), and
/// `outputs` those of their commands (ADR 0374).
#[expect(
    clippy::too_many_arguments,
    reason = "the export's inputs, each the app's own"
)]
pub fn export(
    editor: &Editor,
    pending: &[KeyPress],
    frame: Option<Frame>,
    restores: &[Restore],
    number: u64,
    terminals: Option<(&[BufferId], usize)>,
    reviews: &[reviews::Shown],
    drafts: Option<&[native_drafts::Draft]>,
    outputs: &[native_outputs::CarriedOutput],
) -> Result<(Value, Exported), String> {
    let (terminals, reserved) = terminals.map_or((None, 0), |(ids, room)| (Some(ids), room));
    if shows_judged_secret(editor) {
        return Err(SECRET_SHOWN.into());
    }
    held(editor, terminals.is_some())?;
    carried_bytes(editor, |id| native_drafts::carries(drafts, id))?;
    // The drafts' texts first: their entries go in `native_drafts`.
    let (native_drafts, mut items) = native_drafts::entries(editor, drafts)?;
    let native_outputs = native_outputs::entries(outputs, &mut items)?;
    let mut buffers = Vec::new();
    // A file the agent channel is still opening goes with its open: the next instance would
    // hold it as an ordinary buffer, unchecked (ADR 0094).
    // An ended terminal's buffer holds no text: it is not handed over (ADR 0120).
    for (id, buffer) in editor
        .buffers()
        .filter(|(_, buffer)| !buffer.agent_pending() && !holds_no_text(buffer))
    {
        buffers.push(buffer_state(id, buffer, drafts, &mut items)?);
    }
    buffers.extend(internal::listing_states(editor));
    // Internal buffers are not handed over (ADR 0051). A window on one with nothing to go
    // back to comes back on `*scratch*`, which this entry stands for.
    // Once each, however many windows show it.
    let mut stand_ins = Vec::new();
    for window in editor.windows() {
        let id = window.buffer();
        // Nothing of a buffer float is carried (ADR 0193).
        if editor.buffer_float() == Some(id) {
            continue;
        }
        let shown = editor.shown(window);
        // A carried terminal's window shows it again.
        let carried = terminals.and_then(|carried| carried.iter().position(|&t| t == id));
        if let Some(terminal) = carried {
            if !stand_ins.contains(&id) {
                stand_ins.push(id);
                buffers.push(json!({ "id": id.get(), "path": null, "terminal": terminal }));
            }
            continue;
        }
        // So does a window on an ended terminal, which is not handed over.
        let listed = editor.listing(id).is_some();
        if (holds_no_text(shown)
            || (shown.is_internal() && !listed && behind_internal(editor, window).is_none()))
            && !stand_ins.contains(&id)
        {
            stand_ins.push(id);
            buffers.push(json!({ "id": id.get(), "path": null }));
        }
    }
    let histories = histories_state(editor, &mut items);
    // The buffers' texts, the histories and the terminals come first; kills fill what is left.
    let room = MAX_CARRIED.saturating_sub(items.iter().map(Item::len).sum::<usize>() + reserved);
    let kills = kills_state(editor, room, &mut items);
    let (windows, selected) = windows_state(editor, restores);
    let mut state = json!({
        "version": STATE_VERSION,
        "generation": generation(editor),
        "export": number,
        "items": items.iter().map(Item::len).collect::<Vec<_>>(),
        // The buffers' order, the most recent first, as desktop keeps it (ADR 0171).
        "order": order::state(editor, &buffers),
        "buffers": buffers,
        "windows": windows,
        "layout": layout::layout_state(&editor.tiling(), &mut 0),
        "selected": selected,
        "pending_keys": if editor.keys_withheld() {
            String::new()
        } else {
            display_keys(pending).to_string()
        },
        // The theme drawn in, so a restart right after a switch does not wait for the
        // remembered one to be written (ADR 0089).
        "theme": editor.theme_name(),
        // The visual aids, which nothing else remembers until configuration (ADR 0097).
        "visual_aids": aids_state(editor.visual_aids()),
        "frame": frame.map(|frame| json!({
            "x": frame.position.map(|position| position.0),
            "y": frame.position.map(|position| position.1),
            "width": frame.width,
            "height": frame.height,
        })),
        "kills": kills,
        "histories": histories,
    });
    add_switches(editor, &mut state);
    // The front mode's browser area, which an instance from before ignores (ADR 0234).
    if let Some(area) = area::state(editor) {
        state["area"] = area;
    }
    add_reviews(editor, &mut state, reviews);
    native_drafts::add(&mut state, native_drafts);
    native_outputs::add(&mut state, native_outputs);
    fits(&state)?;
    Ok((state, Exported::new(number, items)))
}

/// Adds to `state` the editor's switches that nothing else remembers until configuration.
fn add_switches(editor: &Editor, state: &mut Value) {
    // Whether buffers are highlighted (`global-font-lock-mode`, ADR 0111).
    state["font_lock"] = json!(editor.font_lock());
    // Whether `RET` indents (`electric-indent-mode`, ADR 0115).
    state["electric_indent"] = json!(editor.electric_indent());
    // Whether typed brackets and quotes pair (`electric-pair-mode`, ADR 0218).
    state["electric_pair"] = json!(editor.electric_pair());
    // The size zoomed to, only then: an instance from before it has the configured size (ADR
    // 0324).
    if let Some(size) = editor.zoomed_text_size() {
        state["text_size"] = json!(size);
    }
    // The family `set-font` chose, only then: an instance from before it draws the configured
    // families (ADR 0338).
    if let Some(family) = editor.chosen_font() {
        state["font"] = json!(family);
    }
    // Said only while off: an instance from before reads the same state (ADR 0194).
    if !editor.spaces_on() {
        state["spaces"] = json!("off");
    }
}

/// Adds to `state` the reviews of `shown` its windows show, which open again (ADR 0122, step
/// 6), unless they would not fit: they never refuse the restart.
fn add_reviews(editor: &Editor, state: &mut Value, shown: &[reviews::Shown]) {
    let entries = reviews::entries(editor, &tiled_windows(editor), shown);
    reviews::add(state, &entries);
}

/// The tiled windows in the order the state lists them: the tree's, without the side window,
/// which comes back by itself (ADR 0121), a docked one, which its host docks again
/// (ADR 0170), or one of the browser area's, which the tree's layout does not hold (ADR 0234).
pub fn tiled_windows(editor: &Editor) -> Vec<&Window> {
    let side = editor.side_window();
    editor
        .frame()
        .windows()
        .iter()
        .filter(|(id, _)| Some(*id) != side && !editor.in_area(*id))
        .filter_map(|(id, _)| editor.window_by_id(*id))
        .filter(|window| window.docked().is_none())
        .collect()
}

/// Whether `state` fits in the line that carries it.
pub fn fits(state: &Value) -> Result<(), String> {
    let size = state.to_string().len();
    if size > MAX_STATE {
        return Err(format!(
            "the state takes {size} bytes, more than the {MAX_STATE} it may"
        ));
    }
    Ok(())
}

/// The bytes `state` may still grow by and fit in the line that carries it.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub fn room(state: &Value) -> usize {
    MAX_STATE.saturating_sub(state.to_string().len())
}

/// Every window of the tree as the state keeps it, in the tree's order, and the selected one's
/// place among them: with the side window selected, the one selected last, and with a docked one,
/// its host's. `restores` are positions still waiting for their files, which go on as they
/// came; a window on a buffer that may hold secrets goes at its start (ADR 0090, ADR 0112).
fn windows_state(editor: &Editor, restores: &[Restore]) -> (Vec<Value>, usize) {
    let at_the_top = SelectionSet::default();
    // Not the side window: the layout is the tree's, and it comes back by itself (ADR 0121).
    let tiled = tiled_windows(editor);
    let windows: Vec<Value> = tiled
        .iter()
        .map(|window| {
            let (buffer, selections, scroll) = handed_over(editor, window);
            // Positions still waiting came in with the import, and so say nothing
            // of the text, even while a file counts as secret until it is judged.
            let waiting = restores
                .iter()
                .find(|r| r.window == window.id() && r.buffer == buffer && r.stands(editor));
            let withheld = editor
                .buffer(buffer)
                .is_none_or(|shown| shown.is_secret() || shown.is_internal());
            let (selections, scroll, row) = match waiting {
                Some(restore) => (&restore.selections, restore.scroll, restore.top_is_row),
                None if withheld => (&at_the_top, Scroll::default(), false),
                None => (selections, scroll, false),
            };
            let mut state = selections_state(selections);
            state["buffer"] = json!(buffer.get());
            // A top still waiting as a row, from a state before version 3, goes on as one.
            let top = if row { "top" } else { "start" };
            state["scroll"] = json!({ top: scroll.start, "left": scroll.left });
            state
        })
        .collect();
    let selected = tiled
        .iter()
        .position(|window| window.id() == editor.tree_window())
        .unwrap_or(0);
    (windows, selected)
}

fn buffer_state(
    id: BufferId,
    buffer: &Buffer,
    drafts: Option<&[native_drafts::Draft]>,
    items: &mut Vec<Item>,
) -> Result<Value, String> {
    let (path, text) = match handed(buffer, native_drafts::carries(drafts, id))? {
        // A draft's text goes in `native_drafts`.
        Handed::Nothing | Handed::Draft => (None, Value::Null),
        Handed::Path(path) => (Some(path), Value::Null),
        Handed::Carried(path) => {
            items.push(Item(vec![buffer.text().clone()]));
            (path, facts_state(items.len() - 1, &buffer.file_facts())?)
        }
    };
    let mut entry = json!({ "id": id.get(), "path": path, "text": text });
    // Said only when true, so that a state from before it reads the same (ADR 0085).
    if buffer.opened_by_agent() {
        entry["opened_by_agent"] = Value::Bool(true);
    }
    // Also only when someone did (ADR 0228, Q11).
    changed::export(buffer, &mut entry);
    // What waits for the person, only when something does (ADR 0118, Q8).
    waits::export(buffer, &mut entry);
    // Also only when true (ADR 0100), and of a buffer that comes back.
    if buffer.wraps() && comes_back(buffer) {
        entry["wraps"] = Value::Bool(true);
    }
    // Also only when the person chose one (ADR 0384, step 8).
    if let Some(encoding) = buffer.chosen_encoding() {
        entry["encoding"] = Value::String(encoding.name().to_lowercase());
    }
    Ok(entry)
}

/// The history of the expressions that a debugger works out, conditions among them (ADR 0371): what is typed there may hold a
/// secret, and it goes as oso ends.
const NOT_CARRIED: &str = "debug-work-out";

/// The histories, each as one item of its answers, the newest first. Only as many as a state
/// carries go, each with a name it carries: a project's own history, named after its root
/// after a `:` (ADR 0114), may be too long, and there may be too many, so those named alone
/// go first and the rest is left out.
fn histories_state(editor: &Editor, items: &mut Vec<Item>) -> Vec<Value> {
    let mut histories: Vec<_> = editor
        .histories()
        .filter(|(name, _)| *name != NOT_CARRIED)
        .filter(|(name, _)| !name.is_empty() && name.len() <= MAX_HISTORY_NAME)
        .collect();
    // Stable: each kind keeps its order.
    histories.sort_by_key(|(name, _)| name.contains(':'));
    histories.truncate(MAX_HISTORIES);
    histories
        .into_iter()
        .map(|(name, entries)| {
            let entries: Vec<&str> = entries.collect();
            items.push(Item(vec![Rope::from(entries.concat().as_str())]));
            json!({
                "name": name,
                "item": items.len() - 1,
                "lengths": entries.iter().map(|entry| entry.len()).collect::<Vec<_>>(),
            })
        })
        .collect()
}

/// The kill entries a handover carries, the newest first: none that came from a buffer that
/// may hold secrets or from the clipboard (ADR 0074), and only as many of the newest as fit
/// in `room` bytes and the bound on pieces. An O(1) snapshot of each piece's parts.
fn kills_state(editor: &Editor, mut room: usize, items: &mut Vec<Item>) -> Vec<Value> {
    let mut pieces_left = MAX_KILL_PIECES;
    let mut kills = Vec::new();
    let carried = editor
        .kill_ring()
        .iter()
        .filter(|entry| !entry.is_secret() && !entry.came_from_clipboard() && !entry.is_empty());
    for entry in carried {
        let len: usize = entry.pieces().iter().map(|piece| piece.len()).sum();
        let pieces = entry.pieces().len();
        if len > room || pieces > pieces_left {
            log::info!(
                "restart: kills older than the {} carried do not fit in a restart",
                kills.len()
            );
            break;
        }
        room -= len;
        pieces_left -= pieces;
        kills.push(kill_state(entry, items));
    }
    kills
}

fn kill_state(entry: &KillEntry, items: &mut Vec<Item>) -> Value {
    let parts = entry
        .pieces()
        .iter()
        .flat_map(|piece| piece.parts().iter().cloned())
        .collect();
    items.push(Item(parts));
    json!({
        "item": items.len() - 1,
        "pieces": entry.pieces().iter().map(|piece| piece.len()).collect::<Vec<_>>(),
    })
}

/// The result of `check-handover`: the instance's generation, and whether it holds
/// text no file does, or why its text would not survive a restart. These are the
/// buffers `export` would refuse, without building a state, so that the supervisor can
/// ask before it opens a new window. One that holds such text can hand over, but must
/// not be closed (ADR 0055).
/// With `terminals`, a running terminal holds nothing here: the caller judges terminals.
pub fn check(editor: &Editor, terminals: bool) -> Reply {
    if shows_judged_secret(editor) {
        return Err(SECRET_SHOWN.into());
    }
    // A draft counts as carried here: the export refuses it if the new instance does not take it.
    carried_bytes(editor, |_| true)?;
    let unsaved = (editor.buffers())
        .any(|(_, buffer)| matches!(handed(buffer, true), Ok(Handed::Carried(_) | Handed::Draft)));
    if editor.preedit().is_some() {
        return Err(COMPOSING.into());
    }
    held(editor, terminals)?;
    Ok(json!({ "generation": generation(editor), "unsaved": unsaved }))
}

/// What holds a handover back whatever the buffers hold: a prompt, a search, or windows
/// split deeper or into more than a state may say.
fn held(editor: &Editor, terminals: bool) -> Result<(), String> {
    if editor.prompt().is_some() {
        return Err(PROMPTING.into());
    }
    if let Some(why) = under_way(editor) {
        return Err(format!("cannot hand over: {why}"));
    }
    // A running terminal holds the restart until terminals are handed over (ADR 0120).
    if let Some(buffer) = editor
        .running_terminals()
        .find_map(|id| editor.buffer(id))
        .filter(|_| !terminals)
    {
        return Err(format!(
            "cannot hand over {}: a program runs in it",
            buffer.name()
        ));
    }
    let tiling = editor.tiling();
    if tiling.depth() > Tiling::MAX_DEPTH {
        return Err(NESTED.into());
    }
    if tiling.windows() > MAX_WINDOWS {
        return Err(MANY.into());
    }
    Ok(())
}

/// Why a restart waits while windows are split inside each other deeper than a state keeps:
/// deleting some lets it go (ADR 0112).
const NESTED: &str = "cannot hand over: the windows are split more than 16 deep";

/// Why a restart waits while the frame has more windows than a state keeps: deleting some
/// lets it go (ADR 0112).
const MANY: &str = "cannot hand over: the frame has more than 256 windows";

/// Why a restart waits for a composition to end: its text is in no buffer, so a new
/// instance would lose it (ADR 0069).
const COMPOSING: &str = "cannot hand over: a composition is open";

/// Why a restart waits for every prompt to close: it is no unsaved work, but a new
/// instance would take it away from the person mid-answer (ADR 0072).
const PROMPTING: &str = "cannot hand over: a prompt is open";

/// Why a restart waits for isearch to end: a new instance would take the search away
/// mid-typing (ADR 0082).
const SEARCHING: &str = "a search is under way";

/// Why a restart waits for a jump to end, as for a search (ADR 0116).
const JUMPING: &str = "a jump is under way";

/// Why a handover waits for what the person is doing: a search, a jump or a query-replace, a
/// keyboard macro being recorded or run, an undo or a redo of a large step, or a list of search
/// results with changes not applied (ADR 0082, ADR 0113, ADR 0116, ADR 0119, ADR 0368). A restart and a guarded `exit` both say it after their own
/// words.
pub(crate) fn under_way(editor: &Editor) -> Option<&'static str> {
    if editor.crossing().is_some() {
        Some(UNDOING)
    } else if editor.jump().is_some() {
        Some(JUMPING)
    } else if editor.isearch().is_some() || editor.replace().is_some() {
        Some(SEARCHING)
    } else if editor.macro_recording() || editor.macro_replaying() {
        Some(MACRO)
    } else if editor.results_unapplied().next().is_some() {
        Some(EDITING_RESULTS)
    } else {
        None
    }
}

/// Why a restart waits for an undo or a redo to end: the handoff carries no history, so the
/// person could not make that undo after it (ADR 0119).
const UNDOING: &str = "an undo or a redo is under way";

/// Why a restart waits for a keyboard macro: a new instance would lose the recording, or
/// stop the replay part way (ADR 0113).
const MACRO: &str = "a keyboard macro is being recorded or run";

/// Why a restart waits for a list of search results to be applied or given back: no handoff
/// carries a list, so what was typed would be lost (ADR 0368).
const EDITING_RESULTS: &str = "a list of search results has changes not applied";

/// Why a restart waits while a buffer that may hold secrets is shown: the reason is the same
/// whatever that buffer holds.
pub(super) const SECRET_SHOWN: &str =
    "cannot hand over while a buffer that may hold secrets is shown";

/// Whether a window shows a buffer judged to may hold secrets. A file not judged yet does not
/// count: it is loading, and its positions are the ones it came in with. Nor does a device that has
/// the person's keys: nothing of it is handed over, and the next oso has the keys itself (ADR 0357).
pub(super) fn shows_judged_secret(editor: &Editor) -> bool {
    editor.windows().any(|window| {
        let verdict = editor.shown(window).verdict();
        verdict.is_withheld() && !matches!(verdict, Verdict::Unjudged | Verdict::DeviceKeys)
    })
}

/// [`export`]'s state alone, for tests.
#[cfg(test)]
fn export_value(
    editor: &Editor,
    pending: &[KeyPress],
    frame: Option<Frame>,
    restore: Option<&Restore>,
) -> Reply {
    let restores = restore.map(std::slice::from_ref).unwrap_or_default();
    export(editor, pending, frame, restores, 1, None, &[], None, &[]).map(|(state, _)| state)
}

#[cfg(test)]
mod internal_tests;
#[cfg(test)]
mod listing_tests;

#[cfg(test)]
mod tests;
