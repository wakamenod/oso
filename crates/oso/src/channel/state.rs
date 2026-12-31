//! What the agent channel shows an agent (ADR 0085): a small state of its own, with what
//! `get-state` withholds around a buffer that may hold secrets withheld the same way
//! (ADR 0044, ADR 0058, ADR 0063, ADR 0079), and the commands it may run. A buffer withheld
//! from agents gives neither its text nor its positions either (ADR 0121).
//!
//! Must not depend on: sockets, threads or `app`; these are plain functions of the editor.
//!
//! It never holds keys in progress, a composition, what is typed in a prompt, the kill
//! ring, the clipboard, secure input or timings.

use std::ops::Range;

use oso_core::buffer::{Buffer, BufferId, ServerMark};
use oso_core::command::{ArgSpec, BufferPurpose, Command, Reach};
use oso_core::display_map::{DisplayPoint, DisplaySnapshot};
use oso_core::editor::Editor;
use oso_core::minibuffer::Kind;
use oso_core::rope::Rope;
use oso_core::sum_tree::Bias;
use oso_core::window::Window;
use serde_json::{Value, json};

mod list;

use super::sight::{self, Label, Seen};

/// The state's version. Bumped on incompatible changes and, since ADR 0118, on new fields of
/// each buffer's, which an agent may check before it reads them; new fields of a window's
/// keep it. 2 added each buffer's `waits` (ADR 0118, Q6); 3 each buffer's `server` and
/// `diagnostics` (ADR 0138, step 11); 4 a prompt's `list`, the person's list of a server's
/// places or of diagnostics (ADR 0138, step 15).
pub const STATE_VERSION: u32 = 4;

/// The most text of the selected window's rows the state holds, in bytes.
pub const MAX_VISIBLE_TEXT: usize = 64 * 1024;

/// The most selections of one window the state lists; the rest are counted.
pub const MAX_SELECTIONS: usize = 256;

/// The most buffers one state lists; `buffer_offset` asks for the rest, so that a state
/// always fits a response line.
pub const MAX_BUFFERS: usize = 100;

/// Whether the channel may not read `buffer`'s text or where its cursors are: the rule is
/// [`sight`](super::sight)'s, which a picture and `screen` follow too (ADR 0294).
pub use super::sight::unreadable;

/// The state: every buffer the person has, every tiled window, the selected window's rows,
/// the echo area, the prompts open, the outermost first, and `menu`, the name of the menu the
/// person has open, or null (ADR 0117). `server_of` names the language server that follows a
/// buffer, for each buffer's `server` (ADR 0138, step 11), and `list_server` the server of the
/// list of places open, for the innermost prompt's `list` (step 15).
pub fn state(
    editor: &Editor,
    menu: Option<&str>,
    buffer_offset: usize,
    (server_of, list_server): (&dyn Fn(BufferId) -> Option<String>, Option<&str>),
) -> Value {
    let shows_secret = editor.shows_secret();
    let (window, buffer) = editor.tiled();
    let mut state = json!({
        "version": STATE_VERSION,
        // A buffer the channel is still opening is not there yet for the agent: its open
        // checks it first (ADR 0094).
        "buffers": sight::buffers(editor)
            .filter(|(_, buffer)| !buffer.agent_pending())
            .skip(buffer_offset)
            .take(MAX_BUFFERS)
            .map(|(id, buffer)| buffer_state(id, buffer, shows_secret, server_of))
            .collect::<Vec<_>>(),
        "buffer_offset": buffer_offset,
        "buffer_count": sight::buffers(editor).filter(|(_, b)| !b.agent_pending()).count(),
        "windows": editor
            .frame()
            .windows()
            .iter()
            .filter_map(|(id, regions)| Some((editor.window_by_id(*id)?, regions)))
            // A docked window of a buffer withheld is left out: its size says how much the
            // person wrote (ADR 0170).
            .filter(|(window, _)| sight::window(window, editor.shown(window)) != Seen::LeftOut)
            .map(|(window, regions)| window_state(editor, window, regions))
            .collect::<Vec<_>>(),
        "text": (!unreadable(buffer)).then(|| {
            let base = editor.frame().cell_height();
            visible_text((window, base), buffer.text(), &buffer.display())
        }),
        "undoing": undoing_state(editor),
        // A float that shows a buffer, by its buffer's name, never its text (ADR 0193).
        "float": buffer_float_state(editor, menu.is_some()),
        // A menu's name is the configuration's, never a buffer's text.
        "menu": menu,
        // An agent's question that waits for the person first, as it was before they went to it,
        // so that what an agent reads of it stays as it was (ADR 0315).
        "prompts": editor.waiting_prompts().iter().chain(editor.prompts()).map(|prompt| {
            // Only the questions the agent caused say what they ask; a person's prompt
            // may be about what they type (`sight::prompt`).
            let seen = sight::prompt(prompt);
            let mut state = json!({
                "kind": seen.kind,
                "by": if seen.by_agent { "agent" } else { "person" },
            });
            match seen.label {
                Label::Told(label) => state["label"] = json!(label),
                Label::Withheld => state["label_withheld"] = json!(true),
                Label::Untold => {}
            }
            state
        }).collect::<Vec<_>>(),
    });
    // The person's list of a server's work is the innermost prompt, as only it previews.
    if let Some(list) = list::list_state(editor, list_server)
        && let Some(innermost) = state["prompts"]
            .as_array_mut()
            .and_then(|all| all.last_mut())
    {
        innermost["list"] = list;
    }
    // Keys in progress show in the echo area, and say what and when the person types.
    if let Some(echo) = sight::echo(editor) {
        state["echo"] = json!(echo);
    }
    state
}

/// The `float` field of the state: null, or the float that shows a buffer, by its buffer's name
/// and whether it shows now or waits under a prompt, a search or a menu, `in_menu` (ADR 0193).
/// Its text is a tool's output or the person's data from a service, so nothing of it is told.
pub fn buffer_float_state(editor: &Editor, in_menu: bool) -> Value {
    let Some(buffer) = editor.buffer_float().and_then(|id| editor.buffer(id)) else {
        return Value::Null;
    };
    json!({
        "buffer": buffer.name(),
        "shown": editor.buffer_float_layout().is_some() && !in_menu,
    })
}

/// Whether isearch, a jump or query-replace is on that began, or went on, while a buffer that may
/// hold secrets was shown: the echo line holds its string.
pub fn searches_around_secret(editor: &Editor) -> bool {
    editor
        .isearch()
        .is_some_and(oso_core::editor::Isearch::around_secret)
        || editor
            .jump()
            .is_some_and(oso_core::jump::Jump::around_secret)
        || editor
            .replace()
            .is_some_and(oso_core::editor::Replace::around_secret)
}

/// The `undoing` field of `get-state`: null, or the undo or the redo of a large step under way,
/// which way and its share done (ADR 0119). Around a buffer that may hold secrets, only that
/// one is under way.
pub fn undoing_state(editor: &Editor) -> Value {
    let Some(crossing) = editor.crossing() else {
        return Value::Null;
    };
    if editor.shows_secret() || editor.current().1.is_secret() {
        return json!({ "active": true });
    }
    json!({ "redo": crossing.redo(), "done": crossing.done() })
}

/// Begins undoing a step of 10,000 replacements in the selected window's buffer, which takes
/// more than one slice, for tests elsewhere that need an undo under way.
#[cfg(test)]
pub(crate) fn begin_a_large_undo(editor: &mut Editor) {
    let id = editor.current().0.buffer();
    let text = "ab ".repeat(10_000);
    editor.begin_undo_group();
    editor
        .apply_edits(
            id,
            &[oso_core::buffer::Replacement {
                range: 0..0,
                text: &text,
            }],
        )
        .expect("an insertion");
    let edits: Vec<_> = (0..10_000)
        .map(|at| oso_core::buffer::Replacement {
            range: at * 3..at * 3 + 2,
            text: "c",
        })
        .collect();
    editor.end_undo_group();
    editor.begin_undo_group();
    editor.apply_edits(id, &edits).expect("the replacements");
    editor.end_undo_group();
    editor.begin_crossing(1).expect("an undo");
    assert!(editor.crossing().is_some(), "more than one slice");
}

/// A buffer's metadata, which says nothing that follows what a person does in a buffer that
/// may hold secrets: whether it wraps, which a person toggles there, is withheld while one is
/// shown (ADR 0079).
///
/// A terminal's says that it is one, whether a program runs in it and whether the person
/// let agents read it, and nothing of its title or rows (ADR 0120, Q16). It leaves out
/// `secret` and `wrapped`, which follow a password prompt there, so that no agent learns when
/// one opens in a terminal not shown or how long it stays (Q17).
fn buffer_state(
    id: BufferId,
    buffer: &Buffer,
    shows_secret: bool,
    server_of: &dyn Fn(BufferId) -> Option<String>,
) -> Value {
    let shown = !(buffer.is_secret() && shows_secret);
    let mut state = json!({
        "id": id.get(),
        "name": buffer.name(),
        "path": buffer.path().map(|path| path.to_string_lossy()),
        "secret": buffer.is_secret(),
        "read_only": buffer.read_only().is_some(),
        "loading": buffer.loading().is_some(),
        "wrapped": shown.then(|| buffer.wraps()),
        // What an agent's open or save would have started, waiting for the person (ADR 0118).
        "waits": buffer.waits().shown().collect::<Vec<_>>(),
    });
    // The language server that follows it, and the counts of what it reported, hints left out
    // (ADR 0138, step 11): never of a buffer the channel may not read, as `diagnostics`
    // refuses it.
    if !unreadable(buffer)
        && let Some(mark) = buffer.server()
    {
        let (state_word, progress) = match mark {
            ServerMark::Starting => ("starting", None),
            ServerMark::Ready => ("ready", None),
            ServerMark::Working(progress) => ("working", progress),
            ServerMark::Stopped => ("stopped", None),
        };
        state["server"] = json!({
            "name": server_of(id),
            "state": state_word,
            "progress": progress,
        });
        let counts = buffer
            .diagnostics()
            .map(|set| set.counts())
            .unwrap_or_default();
        state["diagnostics"] = json!({
            "errors": counts.errors,
            "warnings": counts.warnings,
            "information": counts.information,
        });
    }
    if buffer.is_terminal() {
        if let Some(fields) = state.as_object_mut() {
            fields.remove("secret");
            fields.remove("wrapped");
        }
        state["kind"] = json!("terminal");
        state["running"] = json!(buffer.is_running());
        state["agent_reads"] = json!(buffer.agent_reads());
    }
    state
}

/// Where a window is docked, by its host buffer and slot, if it is docked (ADR 0170).
pub(crate) fn docked_state(window: &Window) -> Option<Value> {
    let (host, slot) = window.docked()?;
    let slot = match slot {
        oso_core::window::DockSlot::Request => "request",
        oso_core::window::DockSlot::Strip => "strip",
        oso_core::window::DockSlot::Composer => "composer",
    };
    Some(json!({ "host": host.get(), "slot": slot }))
}

/// A tiled window, in the tree's order (ADR 0112): its id, its cells, gutter, text and
/// modeline together, so that a secret buffer's gutter says nothing of its lines (ADR 0097),
/// and its positions only if what it shows may hold no secrets. The selected one is the
/// selected tiled window, also beneath a prompt. New fields of a window's keep the state's
/// version (ADR 0085), as [`STATE_VERSION`] says.
fn window_state(
    editor: &Editor,
    window: &Window,
    regions: &oso_core::frame::WindowRegions,
) -> Value {
    let shown = editor.shown(window);
    let area = regions.area();
    let mut state = json!({
        "id": window.id().get(),
        "area": {
            "row": area.row,
            "column": area.column,
            // To its bottom: a host's rows given to its docks too (ADR 0170), and a modeline's.
            "rows": (regions.outer().row + regions.outer().rows).saturating_sub(area.row),
            "columns": area.columns,
        },
        "buffer": window.buffer().get(),
        "selected": window.id() == editor.tiled().0.id(),
    });
    if let Some(docked) = docked_state(window) {
        state["docked"] = docked;
    }
    // One of the browser area's, at the frame's right outside the tree (ADR 0234).
    if editor.in_area(window.id()) {
        state["browser_area"] = json!(true);
    }
    if !unreadable(shown) {
        let display = shown.display();
        // Buffer lines and columns, as the `text` tool's rows, folded or not (ADR 0229, 6).
        let point = |offset| {
            let point = display.buffer_point(offset);
            json!({ "row": point.row, "column": point.column })
        };
        state["first_row"] = json!(first_line(window, shown.text(), &display));
        state["selection_count"] = json!(window.selections.len());
        state["selections"] = window
            .selections
            .iter()
            .take(MAX_SELECTIONS)
            .map(|selection| {
                json!({
                    "cursor": point(selection.cursor),
                    "mark": selection.mark.map(point),
                })
            })
            .collect();
        state["region"] = json!(window.selections.mark_active().is_active());
    }
    state
}

/// What a prompt reads, as the dev socket's state and the channel's name it.
pub const fn kind(kind: Kind) -> &'static str {
    match kind {
        Kind::Number { .. } => "number",
        Kind::Text { .. } => "text",
        Kind::Passphrase => "passphrase",
        Kind::Complete { .. } => "complete",
        Kind::Question { .. } | Kind::Keyed { .. } => "question",
        Kind::Draft => "draft",
        Kind::Date { .. } => "date",
    }
}

/// The rows the window shows in full, at most [`MAX_VISIBLE_TEXT`], its rows of text `base`
/// physical pixels tall.
fn visible_text((window, base): (&Window, u32), text: &Rope, display: &DisplaySnapshot) -> Value {
    let (rows, truncated) = visible_rows((window, base), text, display, MAX_VISIBLE_TEXT);
    let first = first_line(window, text, display);
    json!({ "first_row": first, "rows": rows, "truncated": truncated })
}

/// The buffer line that holds the window's top. The agent's rows are buffer lines, so that
/// its view depends neither on a window's width (ADR 0100) nor on its folds (ADR 0229, 6).
fn first_line(window: &Window, text: &Rope, display: &DisplaySnapshot) -> usize {
    let start = window.scroll().start.min(text.len());
    display.buffer_point(start).row
}

/// The rows the window shows in full, from its top row and left column, cut at its right
/// edge, and whether `budget` bytes cut them short. A wide character across either edge is
/// included. The block below a line is one entry, `{ "block": height }`, its height in physical
/// pixels (ADR 0250, ADR 0246), and counts as the window's rows of text, `base` pixels tall,
/// that it takes. The dev socket's state shares it (ADR 0044).
pub fn visible_rows(
    (window, base): (&Window, u32),
    text: &Rope,
    display: &DisplaySnapshot,
    budget: usize,
) -> (Vec<Value>, bool) {
    let size = window.size();
    let scroll = window.scroll();
    // The display lines shown: a fold's row with its placeholder, its hidden text left out
    // (ADR 0229, 6).
    let top = (display.offset_to_display_point(scroll.start.min(text.len()))).row;
    let end_row = top.saturating_add(size.rows).min(display.row_count());
    let right = scroll.left.saturating_add(size.columns);
    let mut budget = budget;
    let mut rows: Vec<Value> = Vec::new();
    // The window's rows taken, a block's among them.
    let mut taken = 0;
    for row in top..end_row {
        if taken >= size.rows {
            break;
        }
        taken += 1;
        let start =
            display.display_point_to_offset(DisplayPoint::new(row, scroll.left), Bias::Left);
        let end = display.display_point_to_offset(DisplayPoint::new(row, right), Bias::Right);
        if display.folds_in(start..end).next().is_some() {
            // A fold's row as drawn: its placeholder for what it hides (ADR 0229, 6).
            let drawn = drawn_row(display, DisplayPoint::new(row, scroll.left), right);
            if drawn.len() > budget {
                rows.push(drawn[..drawn.floor_char_boundary(budget)].into());
                return (rows, true);
            }
            budget -= drawn.len();
            rows.push(drawn.into());
        } else {
            if end - start > budget {
                rows.push(slice(text, start..start + budget).into());
                return (rows, true);
            }
            budget -= end - start;
            rows.push(slice(text, start..end).into());
        }
        let below = display.block_height_below(row);
        if below > 0 && taken < size.rows {
            rows.push(json!({ "block": below }));
            taken = taken.saturating_add(below.div_ceil(base.max(1)) as usize);
        }
    }
    (rows, false)
}

/// The clusters of a display line from `from` to the column `right`, as drawn: a fold's
/// placeholder in place of the text it hides.
pub(crate) fn drawn_row(display: &DisplaySnapshot, from: DisplayPoint, right: usize) -> String {
    let mut out = String::new();
    for cluster in display.clusters(from) {
        if cluster.column >= right {
            break;
        }
        out.push_str(cluster.text);
    }
    out
}

/// The text of `range`, as one string.
pub fn slice(text: &Rope, range: Range<usize>) -> String {
    text.chunks_in_range(range).collect()
}

/// The commands an agent may run: name, the first line of the docstring, what argument it
/// takes, and its reach.
pub fn commands<'a>(commands: impl Iterator<Item = &'a Command>) -> Value {
    commands
        .filter(|command| command.reach != Reach::Person)
        .map(|command| {
            json!({
                "name": command.name,
                "doc": command.doc.lines().next().unwrap_or_default(),
                "arg": match command.args {
                    ArgSpec::None => "none",
                    ArgSpec::Count => "count",
                    ArgSpec::Number { .. } => "number",
                    ArgSpec::Line { .. } => "line",
                    ArgSpec::Text { .. } => "text",
                    // A registered command's name, given as text (ADR 0290).
                    ArgSpec::CommandName { .. } => "command name",
                    ArgSpec::TextOnPrefix { .. } => "optional text",
                    // One character, given as text (ADR 0190).
                    ArgSpec::CountAndChar { .. } => "character",
                    // With no prefix it reads nothing, and the channel gives no prefix.
                    ArgSpec::DirectoryAndTextOnPrefix { .. } | ArgSpec::ListedOnPrefix { .. } => {
                        "none"
                    }
                    // The name of a buffer `C-x b` lists (ADR 0094).
                    ArgSpec::Buffer {
                        purpose: BufferPurpose::Switch,
                        ..
                    } => "buffer",
                    // A kill's buffer, a mark or a path is read in a prompt, which the channel
                    // never opens.
                    ArgSpec::Passphrase { .. }
                    | ArgSpec::Date { .. }
                    | ArgSpec::CountAndClipboard
                    | ArgSpec::Command { .. }
                    | ArgSpec::Theme { .. }
                    | ArgSpec::Listed { .. }
                    | ArgSpec::Project { .. }
                    | ArgSpec::ListedAndNoteUnlessRegion { .. }
                    | ArgSpec::Menu { .. }
                    | ArgSpec::Buffer { .. }
                    | ArgSpec::RecentFile { .. }
                    | ArgSpec::Mark { .. }
                    | ArgSpec::Definitions { .. }
                    | ArgSpec::Diagnostics { .. }
                    | ArgSpec::Xref
                    | ArgSpec::CodeAction
                    | ArgSpec::NewName { .. }
                    | ArgSpec::File { .. }
                    | ArgSpec::Directory { .. }
                    | ArgSpec::Target { .. }
                    | ArgSpec::ProjectFile { .. }
                    | ArgSpec::ProjectSearch { .. }
                    | ArgSpec::BufferLines { .. }
                    | ArgSpec::ConversationSearch { .. }
                    | ArgSpec::KillEntry { .. }
                    | ArgSpec::PastPrompt { .. }
                    | ArgSpec::Replace { .. }
                    | ArgSpec::ReplaceSearched { .. }
                    | ArgSpec::BranchAndBaseOnPrefix { .. }
                    | ArgSpec::Key => "person",
                },
                "reach": if command.reach == Reach::Change { "change" } else { "look" },
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{MAX_VISIBLE_TEXT, STATE_VERSION, begin_a_large_undo, commands};
    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;
    use oso_core::window::ViewSize;
    use serde_json::json;
    use std::path::PathBuf;

    /// The state with no language server named.
    fn state(editor: &Editor, menu: Option<&str>, buffer_offset: usize) -> serde_json::Value {
        super::state(editor, menu, buffer_offset, (&|_| None, None))
    }

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", text));
        editor.set_view_size(ViewSize::new(10, 40));
        editor
    }

    #[test]
    fn a_block_is_one_entry_and_counts_as_the_windows_rows_it_takes() {
        let mut editor = editor("a\nb\nc\nd\ne");
        editor.set_view_size(ViewSize::new(5, 40));
        editor.set_pixel_grid(oso_core::frame::PixelGrid::new(9.0, 18.0));
        let id = editor.tiled().0.buffer();
        let block = |line, height| oso_core::display_map::Block {
            line,
            height,
            key: 0,
        };
        // Two rows of 18 px, then three.
        assert!(editor.set_blocks(id, 0..5, &[block(0, 36), block(2, 54)]));
        let shown = state(&editor, None, 0);
        assert_eq!(
            shown["text"]["rows"],
            json!(["a", { "block": 36 }, "b", "c"]),
            "c's block is past the window's rows"
        );
        // Shorter than a row: a row.
        assert!(editor.set_blocks(id, 0..5, &[block(0, 5)]));
        let shown = state(&editor, None, 0);
        assert_eq!(
            shown["text"]["rows"],
            json!(["a", { "block": 5 }, "b", "c", "d"])
        );
        assert!(editor.set_blocks(id, 0..5, &[block(4, 18)]));
        let state = super::state(&editor, None, 0, (&|_| None, None));
        assert_eq!(
            state["text"]["rows"],
            json!(["a", "b", "c", "d", "e"]),
            "the last line's block is past the window's rows"
        );
    }

    /// A float that shows a buffer is named and said to show, but none of its text is read:
    /// the text and the window are the tiled window's beneath it (ADR 0193).
    #[test]
    fn a_buffer_float_is_named_and_its_text_never_read() {
        use oso_core::buffer::Mode;
        use oso_core::frame::FloatPlace;
        let mut editor = editor("one");
        assert_eq!(state(&editor, None, 0)["float"], json!(null));
        let id = editor.add_internal_buffer("*results*", Mode::Fundamental);
        editor.set_internal_text(id, "SECRET-LOOKING OUTPUT\n");
        editor
            .open_buffer_float(id, FloatPlace::CompletionPlace { rows: 5 })
            .unwrap();
        let now = state(&editor, None, 0);
        assert_eq!(
            now["float"],
            json!({ "buffer": "*results*", "shown": true })
        );
        assert!(!now.to_string().contains("SECRET-LOOKING"));
        assert!(now["text"].to_string().contains("one"));
        editor
            .open_prompt("Ask: ", oso_core::minibuffer::Kind::Text { history: None })
            .unwrap();
        let now = state(&editor, None, 0);
        assert_eq!(now["float"]["shown"], false);
    }

    /// A window of the browser area says so; its page is withheld, so only its cells are read.
    #[test]
    fn a_window_of_the_browser_area_is_marked() {
        let mut editor = editor("one");
        editor.set_frame_size(oso_core::frame::FrameSize {
            rows: 24,
            columns: 120,
        });
        let page = editor.add_page_buffer("example.com");
        let area = editor.place_page(page).unwrap().window();
        let now = state(&editor, None, 0);
        let windows = now["windows"].as_array().unwrap();
        let marked: Vec<_> = (windows.iter())
            .filter(|window| window["browser_area"] == json!(true))
            .map(|window| window["id"].clone())
            .collect();
        assert_eq!(marked, [json!(area.get())]);
        assert_eq!(windows.len(), 2);
    }

    /// Of the internal buffers, only the logs of Flutter runs are there for an agent (ADR 0343).
    #[test]
    fn a_flutter_log_is_listed_and_no_other_internal_buffer() {
        let mut editor = editor("one");
        editor.add_flutter_log("*flutter: app*");
        editor.add_internal_buffer("*other*", oso_core::buffer::Mode::Help);
        let state = state(&editor, None, 0);
        let names: Vec<_> = (state["buffers"].as_array().unwrap().iter())
            .map(|buffer| buffer["name"].clone())
            .collect();
        assert_eq!(names, ["notes.md", "*flutter: app*"]);
        assert_eq!(state["buffer_count"], 2);
    }

    #[test]
    fn a_file_the_channel_is_still_opening_is_not_listed() {
        let mut editor = editor("one");
        let mut opening = Buffer::visiting(PathBuf::from("/tmp/plain.txt"));
        opening.set_agent_pending(true);
        editor.add_buffer(opening);
        let state = state(&editor, None, 0);
        let names: Vec<_> = state["buffers"]
            .as_array()
            .unwrap()
            .iter()
            .map(|buffer| buffer["name"].clone())
            .collect();
        assert!(!names.contains(&json!("plain.txt")), "{names:?}");
        assert_eq!(state["buffer_count"], names.len());
    }

    #[test]
    fn what_is_composed_in_isearch_is_not_told_nor_a_search_around_a_secret() {
        use oso_core::display_map::Preedit;
        let mut editor = editor("日本");
        editor.isearch_begin(false, false);
        editor.isearch_add("日");
        assert!(state(&editor, None, 0)["echo"].is_string());
        editor.set_preedit(Some(Preedit::new("ほん".into(), None)));
        let composing = state(&editor, None, 0);
        assert!(composing.get("echo").is_none());
        assert!(!composing.to_string().contains("ほん"));
        editor.set_preedit(None);
        assert!(state(&editor, None, 0)["echo"].is_string());
        editor.isearch_exit();

        // A buffer not judged yet as the search began, then found ordinary.
        let path = PathBuf::from("/tmp/plain.txt");
        let unjudged = editor.add_buffer(Buffer::visiting(path.clone()));
        editor.show(unjudged);
        editor.isearch_begin(false, false);
        let buffer = editor.buffer_mut(unjudged).unwrap();
        buffer.judge_secret(Some(&[path]));
        assert!(!editor.shows_secret());
        assert!(state(&editor, None, 0).get("echo").is_none());
    }

    #[test]
    fn a_buffer_a_server_follows_says_its_server_and_counts() {
        use oso_core::buffer::ServerMark;
        use oso_core::diagnostic::{Diagnostics, New, Severity, Tags};
        let mut editor = editor("let x = 1;\n");
        let id = editor.tiled().0.buffer();
        let plain = state(&editor, None, 0);
        assert_eq!(plain["version"], 4);
        assert!(
            plain["buffers"][0].get("server").is_none(),
            "none follows it"
        );
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.set_followed(true);
        buffer.set_server(Some(ServerMark::Working(Some(40))));
        let new = |severity| New {
            range: 0..1,
            severity,
            tags: Tags::default(),
            source: "",
            code: "",
            message: "m",
        };
        let set = Diagnostics::new(
            "fake",
            [
                new(Severity::Error),
                new(Severity::Warning),
                new(Severity::Hint),
            ],
            11,
        );
        let revision = buffer.revision();
        assert!(buffer.take_diagnostics(revision, set));
        let state = super::state(&editor, None, 0, (&|_| Some("rust-analyzer".into()), None));
        let shown = &state["buffers"][0];
        assert_eq!(
            shown["server"],
            json!({ "name": "rust-analyzer", "state": "working", "progress": 40 })
        );
        assert_eq!(
            shown["diagnostics"],
            json!({ "errors": 1, "warnings": 1, "information": 0 })
        );
        // One the channel may not read says neither, as `diagnostics` refuses it.
        editor.buffer_mut(id).unwrap().withhold_from_agents();
        let state = super::state(&editor, None, 0, (&|_| Some("rust-analyzer".into()), None));
        let shown = &state["buffers"][0];
        assert!(shown.get("server").is_none() && shown.get("diagnostics").is_none());
    }

    #[test]
    fn says_how_far_an_undo_under_way_is_but_not_around_a_secret() {
        let mut editor = editor("");
        assert_eq!(state(&editor, None, 0)["undoing"], json!(null));
        begin_a_large_undo(&mut editor);
        let undoing = &state(&editor, None, 0)["undoing"];
        assert_eq!(undoing["redo"], false);
        assert!(
            undoing["done"]
                .as_f64()
                .is_some_and(|done| done > 0.0 && done < 1.0)
        );
        editor.cancel_crossing();
        let path = PathBuf::from("/tmp/.env");
        let mut secret = Buffer::visiting(path.clone());
        secret.apply_load(oso_core::load::decode_all(
            b"",
            oso_core::display_map::TabWidth::default(),
        ));
        secret.judge_secret(Some(&[path]));
        let secret = editor.add_buffer(secret);
        editor.show(secret);
        begin_a_large_undo(&mut editor);
        assert_eq!(
            state(&editor, None, 0)["undoing"],
            json!({ "active": true })
        );
    }

    #[test]
    fn shows_buffers_windows_and_the_rows_in_view() {
        let state = state(&editor("one\ntwo"), None, 0);
        assert_eq!(state["version"], STATE_VERSION);
        assert_eq!(state["buffers"][0]["name"], "notes.md");
        assert_eq!(state["buffers"][0]["waits"], json!([]));
        assert_eq!(state["buffers"][0]["secret"], false);
        assert_eq!(state["windows"][0]["selected"], true);
        assert_eq!(
            state["windows"][0]["selections"][0]["cursor"],
            json!({ "row": 0, "column": 0 })
        );
        assert_eq!(state["text"]["rows"], json!(["one", "two"]));
        assert_eq!(state["prompts"], json!([]));
        for left_out in ["kill_ring", "keys", "ime", "modeline", "surface"] {
            assert!(state.get(left_out).is_none(), "{left_out}");
        }
    }

    #[test]
    fn split_windows_come_in_the_trees_order_with_their_ids_and_cells_and_version_1() {
        let lines = |n: usize| "x\n".repeat(n);
        let shown = |n: usize| {
            let path = PathBuf::from("/tmp/.env");
            let mut secret = Buffer::visiting(path.clone());
            secret.apply_load(oso_core::load::decode_all(
                lines(n).as_bytes(),
                oso_core::display_map::TabWidth::default(),
            ));
            secret.judge_secret(Some(&[path]));
            let mut editor = editor("one\ntwo");
            editor.set_frame_size(oso_core::frame::FrameSize {
                rows: 20,
                columns: 41,
            });
            editor.set_visual_aids(oso_core::editor::VisualAids {
                line_numbers: true,
                ..oso_core::editor::VisualAids::default()
            });
            editor
                .split_window(oso_core::frame::Way::Across, false)
                .unwrap();
            let secret = editor.add_buffer(secret);
            editor.show(secret);
            editor.other_window(1);
            state(&editor, None, 0)
        };
        let state = shown(3);
        assert_eq!(
            state["version"], STATE_VERSION,
            "the windows' fields keep the version"
        );
        let windows = state["windows"].as_array().unwrap();
        assert_eq!(windows.len(), 2);
        assert_eq!(
            (windows[0]["id"].clone(), windows[1]["id"].clone()),
            (json!(0), json!(1))
        );
        assert_eq!(windows[0]["selected"], false, "the secret one, at the left");
        assert_eq!(windows[1]["selected"], true);
        assert_eq!(
            windows[0]["area"],
            json!({ "row": 0, "column": 0, "rows": 19, "columns": 20 })
        );
        assert_eq!(windows[1]["area"]["column"], 21, "past the divider");
        for withheld in ["first_row", "selections", "selection_count", "region"] {
            assert!(windows[0].get(withheld).is_none(), "{withheld}");
            assert!(windows[1].get(withheld).is_some(), "{withheld}");
        }
        // Its cells say nothing of how many lines it has.
        assert_eq!(shown(2000)["windows"][0]["area"], windows[0]["area"]);
    }

    #[test]
    fn an_echo_withheld_is_not_read_and_one_echoed_is() {
        let mut editor = Editor::with_buffer(Buffer::new("notes"));
        editor.echo("Mark set");
        assert_eq!(state(&editor, None, 0)["echo"], "Mark set");
        editor.echo_withheld_text("proj: Done.");
        assert!(state(&editor, None, 0).get("echo").is_none());
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_gives_no_text_or_positions() {
        let mut editor = Editor::with_buffer(Buffer::visiting(PathBuf::from("/tmp/.env")));
        editor.set_view_size(ViewSize::new(10, 40));
        assert!(editor.shows_secret());
        let state = state(&editor, None, 0);
        assert_eq!(state["text"], json!(null));
        assert_eq!(state["buffers"][0]["secret"], true);
        assert!(state["windows"][0].get("selections").is_none());
        assert!(state["windows"][0].get("first_row").is_none());
        assert!(state.get("echo").is_none());
    }

    #[test]
    fn a_wrapped_buffer_that_may_hold_secrets_gives_no_row_or_whether_it_wraps() {
        let path = PathBuf::from("/tmp/.env");
        let mut buffer = Buffer::visiting(path.clone());
        buffer.apply_load(oso_core::load::decode_all(
            "KEY ".repeat(300).as_bytes(),
            Default::default(),
        ));
        buffer.judge_secret(Some(&[path]));
        let mut editor = Editor::with_buffer(buffer);
        editor.set_view_size(ViewSize::new(10, 40));
        let id = editor.window().buffer();
        assert!(editor.set_wraps(id, true));
        let state = state(&editor, None, 0);
        assert_eq!(state["text"], json!(null));
        assert!(state["windows"][0].get("first_row").is_none());
        assert_eq!(state["buffers"][0]["wrapped"], json!(null));
    }

    #[test]
    fn a_wrapped_buffer_says_so_and_its_first_row_is_a_logical_line() {
        let mut editor = editor(&format!("{}\nnext\n", "word ".repeat(100)));
        let id = editor.window().buffer();
        assert!(editor.set_wraps(id, true));
        assert!(editor.scroll_lines(3).is_ok());
        let state = state(&editor, None, 0);
        assert_eq!(state["buffers"][0]["wrapped"], true);
        assert_eq!(state["windows"][0]["first_row"], 0, "still the long line");
        assert_eq!(state["text"]["first_row"], 0);
    }

    /// An Org buffer's concealed markup is no agent's concern: the rows are the lines as typed,
    /// a link's target and emphasis's markers in them (ADR 0244).
    #[test]
    fn rows_of_concealed_org_markup_are_the_text_as_typed() {
        let mut buffer = Buffer::from_text("notes.org", "x\nA *b* [[t][d]]\n");
        assert!(buffer.set_mode(oso_core::buffer::Mode::Org));
        let mut editor = Editor::with_buffer(buffer);
        editor.set_view_size(ViewSize::new(10, 40));
        editor.set_org_hide_emphasis_markers(true);
        let id = editor.window().buffer();
        editor.org_opened(id);
        // The cursor on the first line: the second conceals.
        let display = editor.buffer(id).unwrap().display();
        let row = crate::channel::state::drawn_row(
            &display,
            oso_core::display_map::DisplayPoint::new(1, 0),
            40,
        );
        assert!(row.starts_with("A b d"), "{row:?}");
        let state = state(&editor, None, 0);
        assert_eq!(state["text"]["rows"], json!(["x", "A *b* [[t][d]]", ""]));
    }

    /// A fold's row shows as drawn, its placeholder for what it hides, while rows and columns
    /// are the buffer's, as the `text` tool reads them (ADR 0229, 6).
    #[test]
    fn a_folded_row_shows_its_placeholder_and_points_are_buffer_lines() {
        let mut editor = editor("* A\nbody1\nbody2YZ\n* B\n");
        let id = editor.window().buffer();
        assert!(editor.fold(id, 3..15, " ▼"));
        editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(17);
        let state = state(&editor, None, 0);
        assert_eq!(state["text"]["rows"], json!(["* A ▼YZ", "* B", ""]));
        assert_eq!(state["text"]["first_row"], 0);
        assert_eq!(
            state["windows"][0]["selections"][0]["cursor"],
            json!({ "row": 2, "column": 7 })
        );
    }

    #[test]
    fn the_state_names_the_open_menu_or_none() {
        let editor = editor("one");
        assert_eq!(state(&editor, None, 0)["menu"], json!(null));
        assert_eq!(state(&editor, Some("toggles"), 0)["menu"], "toggles");
    }

    #[test]
    fn keys_in_progress_never_show() {
        let mut editor = editor("ab");
        editor.message("Saved");
        assert_eq!(state(&editor, None, 0)["echo"], "Saved");
        editor.set_keys_in_progress("C-u 5");
        assert!(state(&editor, None, 0).get("echo").is_none());
    }

    #[test]
    fn buffers_come_a_page_at_a_time() {
        let mut editor = editor("");
        for n in 0..150 {
            editor.add_buffer(Buffer::from_text(format!("b{n}"), ""));
        }
        let first = state(&editor, None, 0);
        let count = first["buffer_count"].as_u64().unwrap();
        assert!(count > 150);
        assert_eq!(
            first["buffers"].as_array().unwrap().len(),
            super::MAX_BUFFERS
        );
        let rest = state(&editor, None, super::MAX_BUFFERS);
        let left = usize::try_from(count).unwrap() - super::MAX_BUFFERS;
        assert_eq!(rest["buffers"].as_array().unwrap().len(), left);
        assert_eq!(rest["buffer_offset"], super::MAX_BUFFERS);
    }

    #[test]
    fn the_text_stops_at_its_limit() {
        let long = "a".repeat(MAX_VISIBLE_TEXT * 2);
        let mut editor = editor(&format!("{long}\n{long}"));
        editor.set_view_size(ViewSize::new(10, MAX_VISIBLE_TEXT * 2));
        let state = state(&editor, None, 0);
        assert_eq!(state["text"]["truncated"], true);
        let rows = state["text"]["rows"].as_array().unwrap();
        assert!(
            rows.iter()
                .map(|row| row.as_str().unwrap().len())
                .sum::<usize>()
                <= MAX_VISIBLE_TEXT
        );
    }

    #[test]
    fn a_persons_prompt_says_only_its_kind_and_an_agents_its_label() {
        let mut editor = editor("");
        editor.ask("Exit?", "save-buffers-kill-terminal").unwrap();
        editor.for_agent(|editor| editor.ask("Save over notes.md?", "save-buffer").unwrap());
        let prompts = state(&editor, None, 0)["prompts"].clone();
        // The agent's waits for the person, listed first (ADR 0315).
        assert_eq!(prompts[1], json!({ "kind": "question", "by": "person" }));
        assert_eq!(prompts[0]["by"], "agent");
        assert!(
            prompts[0]["label"]
                .as_str()
                .unwrap()
                .contains("Agent: Save over notes.md?")
        );
    }

    /// An expression for the debugger can hold a secret: no agent reads it as it is typed, as it is brought back
    /// from its history, or once it was given (ADR 0371).
    #[test]
    fn what_the_person_types_in_a_prompt_reaches_no_agent() {
        use crate::channel::{screen, sight, text};

        let typed = "check(TOKEN-4711)";
        let mut editor = editor("abc");
        let kind = oso_core::minibuffer::Kind::Text {
            history: Some("debug-work-out"),
        };
        let told = |editor: &Editor| {
            let screen = screen::screen(editor, None, &|_, _| None).to_string();
            format!("{}{screen}", state(editor, None, 0))
        };
        for brought_back in [false, true] {
            editor.open_prompt("Work out: ", kind).unwrap();
            if brought_back {
                editor.walk_history(true).unwrap();
            } else {
                let (window, _) = editor.current();
                let text = typed;
                let put = oso_core::buffer::Replacement { range: 0..0, text };
                let prompt = window.buffer();
                editor.apply_edits(prompt, &[put]).unwrap();
            }
            let (_, prompt) = editor.current();
            assert_eq!(prompt.text().to_string(), typed);
            assert!(!told(&editor).contains("TOKEN"), "{}", told(&editor));
            assert!(sight::hold(&editor).is_some(), "no picture");
            let rows = crate::channel::protocol::TextOf::Rows {
                buffer: editor.prompt().unwrap().buffer().get(),
                start_row: 0,
                rows: 1,
            };
            assert!(text::start(&editor, &|_, _| None, rows).is_err());
            editor.submit_prompt().unwrap();
            assert!(!told(&editor).contains("TOKEN"));
        }
    }

    /// An agent's question whose label quotes the person's draft is listed open, by an
    /// agent, with its label withheld: no word of the draft reaches the state (ADR 0248).
    #[test]
    fn an_agents_question_with_its_label_withheld_shows_open_with_no_label() {
        let mut editor = editor("");
        let draft = "DRAFT-WORDS-NOT-FOR-AGENTS";
        let id = editor
            .ask_for_agent(
                format!("remove it? Session \"w\" has text in its input box: \"{draft}\""),
                "agent-channel-allow",
                ["allow", "refuse"],
            )
            .unwrap();
        let before = state(&editor, None, 0);
        assert!(before.to_string().contains(draft), "not withheld yet");
        editor.withhold_prompt_label_from_agents(id);
        let now = state(&editor, None, 0);
        assert!(!now.to_string().contains(draft), "{now}");
        assert_eq!(
            now["prompts"],
            json!([{ "kind": "question", "by": "agent", "label_withheld": true }])
        );
    }

    /// A docked composer whose buffer is withheld (ADR 0170) is not listed, and its host's
    /// area is the same however much the person wrote.
    #[test]
    fn a_withheld_dock_is_not_listed_and_its_host_keeps_its_area() {
        use oso_core::buffer::Buffer;
        use oso_core::frame::FrameSize;
        use oso_core::window::DockSlot;
        let area = |typed: &str| {
            let mut editor = Editor::with_buffer(Buffer::from_text("*claude: s*", "one\n"));
            editor.set_frame_size(FrameSize {
                rows: 30,
                columns: 80,
            });
            let host = editor.window().buffer();
            let mut buffer = Buffer::from_text("*compose: s*", typed);
            buffer.withhold_from_agents();
            let input = editor.add_buffer(buffer);
            editor.set_dock(host, DockSlot::Composer, Some(input));
            let windows = state(&editor, None, 0)["windows"].clone();
            assert_eq!(windows.as_array().map(Vec::len), Some(1), "{windows}");
            windows[0]["area"].clone()
        };
        assert_eq!(area(""), area(&"line\n".repeat(9)));
    }

    #[test]
    fn lists_no_command_that_needs_a_person() {
        use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Reach};
        fn run(_: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
            Ok(())
        }
        let command = |name, args, reach| Command {
            name,
            doc: "First line.\n\nMore.",
            args,
            reach,
            run,
            state: None,
        };
        let all = [
            command("forward-word", ArgSpec::Count, Reach::Look),
            command("save-buffer", ArgSpec::None, Reach::Change),
            command("yank", ArgSpec::CountAndClipboard, Reach::Person),
        ];
        let listed = commands(all.iter());
        assert_eq!(
            listed,
            json!([
                { "name": "forward-word", "doc": "First line.", "arg": "count", "reach": "look" },
                { "name": "save-buffer", "doc": "First line.", "arg": "none", "reach": "change" },
            ])
        );
    }

    #[test]
    fn a_terminal_is_listed_by_kind_and_running_and_nothing_of_its_text() {
        let mut editor = Editor::default();
        let id = editor.add_terminal_buffer("*terminal*");
        editor.set_running(id, true);
        editor.set_mode_note(id, "\u{201c}a title\u{201d}".to_owned());
        let first = state(&editor, None, 0);
        let listed = first["buffers"]
            .as_array()
            .unwrap()
            .iter()
            .find(|buffer| buffer["id"] == id.get())
            .unwrap()
            .clone();
        assert_eq!(listed["kind"], "terminal");
        assert_eq!(listed["running"], true);
        assert_eq!(listed["agent_reads"], false);
        assert!(!listed.to_string().contains("a title"), "{listed}");
        assert!(listed.get("secret").is_none(), "{listed}");
        editor.set_agent_reads(id, true);
        let again = state(&editor, None, 0);
        assert!(again.to_string().contains("\"agent_reads\":true"));
    }

    #[test]
    fn a_hidden_terminals_password_prompt_is_not_told_while_another_secret_is_shown() {
        let mut editor = Editor::default();
        let shown = editor.add_terminal_buffer("*terminal*");
        let hidden = editor.add_terminal_buffer("*terminal*");
        editor.show(shown);
        editor.set_echo_off(shown, true);
        assert!(editor.shows_secret());
        let listed = |editor: &Editor| {
            state(editor, None, 0)["buffers"]
                .as_array()
                .unwrap()
                .iter()
                .find(|buffer| buffer["id"] == hidden.get())
                .cloned()
                .unwrap()
        };
        let before = listed(&editor);
        editor.set_echo_off(hidden, true);
        assert_eq!(listed(&editor), before);
    }

    #[test]
    fn a_password_prompt_in_a_terminal_not_shown_changes_nothing_in_the_state() {
        let mut editor = Editor::default();
        let id = editor.add_terminal_buffer("*terminal*");
        let before = state(&editor, None, 0);
        editor.set_echo_off(id, true);
        assert_eq!(state(&editor, None, 0), before);
    }

    #[test]
    fn a_terminal_reading_a_password_is_a_secret_shown_so_the_channel_waits() {
        let mut editor = Editor::default();
        let id = editor.add_terminal_buffer("*terminal*");
        editor.show(id);
        assert!(!editor.shows_secret());
        editor.set_echo_off(id, true);
        assert!(editor.shows_secret());
    }
}
