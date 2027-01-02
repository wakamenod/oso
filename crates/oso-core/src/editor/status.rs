//! What the modeline and the echo area say (`ui.md`, ADR 0063): plain text from the
//! editor's state. The host gives it faces and draws it, and asks for a frame when it
//! would read differently.
//!
//! Must not depend on: `command`, `keymap`, or the host's window, threads or I/O.
//!
//! Building it reads the buffer only through the cursor's position and the display
//! map's summary, so it costs O(log n) plus a scan of one chunk, as drawing the cursor
//! does, however large the buffer is.
//!
//! The modeline's warnings come first, so that no name can push them off the row. A
//! name gets the columns the rest leaves, down to [`MIN_NAME_CELLS`], or less beside a native
//! session's note, or none beside a web page's site (`note`, `page`).
//!
//! For a buffer that may hold secrets it says no position and no number of cursors
//! ([`Status::state`]). It stays out of `get-state` while one is shown, as screenshots
//! do (ADR 0051), and the warnings remain for the person at the screen.

use std::ops::Range;

pub(super) use self::cut::{keep_end, keep_end_from, keep_start_from};
use self::cut::{keep_middle_from, push_cut, text_cells};
use self::debugged::push_debugged;
use self::flutter::push_flutter;
use self::name::{marker, push_name};
pub use self::parts::StateSplit;
use self::run::{ON_SAVE, push_run};
use self::server::push_server;
use self::state::{StateAt, push_copy_state, push_state};
use super::{Editor, WaitSign};
use crate::buffer::{Buffer, BufferId};
use crate::diagnostic::{Counts, Severity};
use crate::frame::CellRect;
use crate::window::WindowId;

/// Says that the buffer holds bidirectional controls (`ui.md`, Trojan Source).
const BIDI_WARNING: &str = "[bidi controls] ";
/// Says that the file changed under unsaved edits (ADR 0029).
const DISK_WARNING: &str = "[changed on disk] ";
/// Says that the file is gone from disk, or no longer a file, while the buffer holds its text
/// (ADR 0083).
const GONE_WARNING: &str = "[deleted on disk] ";
/// What the modeline says in place of a position, in a buffer judged to hold secrets, or
/// that may.
const NO_POSITION: &str = "secret";
/// Says that an emergency copy of the file waits for an answer (ADR 0064).
const COPY_WARNING: &str = "[emergency copy] ";
/// What a window too short for its docked windows says (ADR 0170).
const DOCKS_HIDDEN: &str = "[docked hidden] ";
/// The cells a name keeps in a narrow window, at the expense of what follows it.
const MIN_NAME_CELLS: usize = 20;
/// The blank cells after a part of the modeline.
const GAP: &str = "  ";
/// Says that the agent channel is on (ADR 0085).
pub(super) const AGENT: &str = "Agent  ";
/// Says that a dictation records (ADR 0175).
const RECORDING: &str = "● REC  ";
/// Says that a dictation stopped recording and waits for its text (ADR 0175).
const WAITING: &str = "…  ";
/// Says that Claude fixes a dictation's text (ADR 0175, step 2).
const FIXING: &str = "fix  ";
/// Says that a keyboard macro is being recorded (ADR 0113).
const DEFINING: &str = "  Def";
/// What a terminal that hosts an agent session calls its mode (ADR 0132).
const SESSION: &str = "Session";

/// The most cells a project's name takes (ADR 0114).
const PROJECT_CELLS: usize = 24;
/// The most cells the name of the space in front takes (ADR 0159).
const SPACE_CELLS: usize = 20;

/// The cells a mode's note, such as a terminal's title, takes at most (ADR 0120).
const NOTE_CELLS: usize = 40;
/// The most cells of the name of a column of a CSV file (ADR 0384).
const COLUMN_CELLS: usize = 24;
/// Says that the buffer's project is not trusted to run its code (ADR 0114).
const RESTRICTED: &str = "restricted  ";

/// How the modeline draws its `lsp` segment (ADR 0138).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ServerFace {
    /// Dim, as `restricted`: the server starts.
    #[default]
    Dim,
    /// As the rest of the modeline: it runs.
    Plain,
    /// In the warning face: it stopped.
    Warning,
}

/// The text of the modeline and the echo area. Comparing two says whether a frame
/// would differ there.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Status {
    /// What waits for the person, first on the row (ADR 0121, ADR 0315, as amended): who, for what, how
    /// many more, and the key that goes there.
    pub sign: WaitSign,
    /// `Agent` while the agent channel is on, after [`Self::sign`] (ADR 0085).
    pub agent: &'static str,
    /// An agent is connected, so the host draws [`Self::agent`] bright.
    pub agent_connected: bool,
    /// `● REC` while a dictation records, then `…` while it waits for its text, and `fix`
    /// while Claude fixes one, with a gap after it, after [`Self::agent`], or nothing (ADR 0175).
    pub dictation: &'static str,
    /// Agent sessions whose turn ended, after [`Self::dictation`] (ADR 0121): `● 3  ` while three are
    /// done or ready for review, or as many blanks while the mark blinks off.
    pub sessions: String,
    /// What the space in front is called, cut to [`SPACE_CELLS`], with a gap after it, in the
    /// selected window's modeline (ADR 0159), or nothing. The host draws it dim.
    pub space: String,
    /// The warnings, each with a blank after it. They come first on the row, and on
    /// the echo row of a frame with no modeline.
    pub warnings: String,
    /// The modified marker and the buffer's name, cut to fit, as they come from disk.
    pub name: String,
    /// The name of the project the buffer's file is in, cut to [`PROJECT_CELLS`], or nothing
    /// (ADR 0114).
    pub project: String,
    /// `restricted` while that project is not trusted, which the host draws dim, or nothing
    /// (ADR 0114). It comes from the record of trusted projects alone, never from a name.
    pub restricted: &'static str,
    /// `lsp`, `lsp 34%` or `lsp!`, after the project, while a language server follows the
    /// buffer, or nothing (ADR 0138), drawn as [`Self::lsp_face`] says.
    pub lsp: String,
    pub lsp_face: ServerFace,
    /// The counts of the buffer's diagnostics that are not zero, ` E2 W5 I1`, then the gap
    /// before what follows, while a server follows the buffer, or nothing (ADR 0138). The host
    /// draws each count in its severity's face, as [`Status::count_parts`] splits them.
    pub lsp_counts: String,
    /// The counts themselves (step 6).
    pub counts: Counts,
    /// Where [`Self::lsp_counts`]' warnings and information start.
    count_starts: [usize; 2],
    /// How the project's Flutter app does, `flutter: iPhone 16`, in its Dart buffers, `private` in
    /// a log that agents may not read, or nothing (ADR 0343). The agent channel is not told.
    pub flutter: String,
    /// The app's last reload failed, so the host draws [`Self::flutter`] as a warning.
    pub flutter_failed: bool,
    /// [`ON_SAVE`] while a save runs the project's tests again, or nothing (ADR 0361). The agent channel is not told.
    pub on_save: &'static str,
    /// How the run of the project's build or tests does, `run 0:42`, `run 12:42, no output for 5 min` or `✗ 3 errors`, or nothing
    /// (ADR 0361). A comma stands only before what a narrow header drops first. The agent channel is not told.
    pub run: String,
    /// That run failed, so the host draws [`Self::run`] as an error.
    pub run_failed: bool,
    /// How the program under the debugger does, `debug 0:42` or `stopped: total.rs:31`, or nothing (ADR 0371).
    /// The agent channel is not told.
    pub debug: String,
    /// That program stands, so the host draws [`Self::debug`] as a warning.
    pub debug_stopped: bool,
    /// `waits: server` while what an agent's open or save would have started waits for the
    /// person, which the host draws dim, or nothing (ADR 0118). It comes from the buffer's marks
    /// alone.
    pub waits: String,
    /// `still` while a device's picture is a still, for its window while it is not selected
    /// (ADR 0314, as amended), or nothing.
    pub still: &'static str,
    /// What is typed goes to the device the window shows (ADR 0357, step 4).
    pub device_keys: bool,
    /// What the name says first of a device that is lent to an agent or folded, with the blanks after it, or
    /// nothing. No cut takes it (ADR 0357, step 8; ADR 0380, step 10).
    pub lent: &'static str,
    /// Loading progress, the position, the major mode, the encoding and line endings.
    pub state: String,
    /// The part of [`Self::state`] in a severity's face: a native session's usage (ADR 0165).
    state_tone: Option<(Range<usize>, Severity)>,
    /// Where the mode and the encoding are in [`Self::state`] (ADR 0300).
    state_at: StateAt,
    /// The size of the selected window's region while it shows, `3L 70c`, with a gap before
    /// it, after [`Self::state`], or nothing (ADR 0300, Q5). get-state's modeline says it; the
    /// agent channel's does not (ADR 0294).
    pub region: String,
    /// A web page's buffer's words after `Page`, its site, its path, its title and how far it
    /// has loaded, fitted to a modeline's row (ADR 0206, B2c), all of them for a header, which
    /// fits them itself (ADR 0328), or nothing. The host draws them as [`Status::page_parts`]
    /// splits them.
    pub page: String,
    /// Where in [`Self::page`] the site, the path, the title and what follows it start.
    page_starts: [usize; 4],
    /// The echo area's line, as it comes from a message.
    pub echo: String,
    /// [`Self::echo`] says that something failed, so the host draws it as an error
    /// (ADR 0301). The control socket and the agent channel are not told.
    pub echo_error: bool,
    /// Where in [`Self::echo`] text is composed in isearch, in bytes: what an input method is
    /// composing, after the search string, or empty while it composes nothing (ADR 0158).
    /// `None` while the line is not isearch's.
    pub composed: Option<Range<usize>>,
    /// The search card's line while it shows (ADR 0301, B2): isearch's or query-replace's,
    /// whatever [`Self::echo`] says, or nothing.
    pub search: String,
    /// Where in [`Self::search`] text is composed, as [`Self::composed`] is in the echo line.
    pub search_composed: Option<Range<usize>>,
    /// A query-replace asks about a match, and its line is the one the echo row, or the search
    /// card, shows, so the host draws its keys beside it (ADR 0113): not while a message has the
    /// echo row, `!` runs or `?` shows every key. The control socket and the agent channel are not
    /// told.
    pub replace_asks: bool,
    /// Its modeline is drawn active (ADR 0112): the window is the selected one, or the host of
    /// the docked one that is (ADR 0170), and no prompt is open.
    pub selected: bool,
    /// A frame has no modeline, so the echo row has its warnings. Under toasts only a frame of
    /// one row has none, which has no echo row either (ADR 0301, B2).
    warnings_on_echo_row: bool,
    /// [`Self::echo`] is a message or a jump's line, which a toast may show (ADR 0301): not
    /// keys in progress, an undo's progress or isearch's line.
    echo_message: bool,
    /// [`Self::echo`] is keys in progress, an undo's progress or a message said as a tell,
    /// which the keys tell may show (ADR 0301, B2; ADR 0323).
    echo_tell: bool,
    /// [`Self::echo`] is a done word (ADR 0301, as amended).
    echo_done: bool,
    /// [`Self::echo`] is what is at point, a diagnostic or a link's target (ADR 0301, as
    /// amended).
    echo_at_point: bool,
    /// `*Messages*` is in view at this revision, so that a message repeated there asks
    /// for a frame though the echo area stays the same.
    messages_in_view: Option<u64>,
}

impl Status {
    /// The warnings that go first on the echo row: all of them in a frame with no
    /// modeline, and otherwise none.
    pub fn echo_warnings(&self) -> &str {
        if self.warnings_on_echo_row {
            &self.warnings
        } else {
            ""
        }
    }

    /// Whether [`Self::echo`] is a message, which `[ui] messages = "toast"` shows as a toast
    /// (ADR 0301), or a jump's line, which shows in the same place, away from the line labels
    /// at the window's left (ADR 0301, B2a). Keys in progress, an undo's progress and isearch's
    /// line are not.
    pub fn echo_is_message(&self) -> bool {
        self.echo_message
    }

    /// Whether [`Self::echo`] is keys in progress, an undo's progress or a message said as a
    /// tell, such as a page's hint letters (ADR 0323), which `[ui] messages = "toast"` shows in
    /// a small tell at the bottom left of the window, not on the echo row (ADR 0301, B2).
    /// isearch's and query-replace's lines are neither this nor a message.
    pub fn echo_is_tell(&self) -> bool {
        self.echo_tell
    }

    /// Whether [`Self::echo`] is a done word, said by
    /// [`Editor::done`](crate::editor::Editor::done) or
    /// [`Editor::echo_done`](crate::editor::Editor::echo_done): under `[ui] messages = "toast"`
    /// it shows dim in the selected window's header, and not for long (ADR 0301, as amended).
    pub fn echo_is_done(&self) -> bool {
        self.echo_done
    }

    /// Whether [`Self::echo`] is what is at point, a diagnostic or a link's target, said by
    /// [`Editor::echo_at_point`](crate::editor::Editor::echo_at_point): a toast of it keeps to
    /// the narrower width, as it is not oso's own words (ADR 0301, as amended).
    pub fn echo_is_at_point(&self) -> bool {
        self.echo_at_point
    }
}

/// `waits: server  ` while something waits in `buffer` for the person (ADR 0118), each name
/// once, or nothing, in place of what `out` held.
fn push_waits(out: &mut String, buffer: &Buffer) {
    out.clear();
    let waits = buffer.waits();
    if waits.is_empty() {
        return;
    }
    out.push_str("waits: ");
    for (n, name) in waits.shown().enumerate() {
        if n > 0 {
            out.push_str(", ");
        }
        out.push_str(name);
    }
    out.push_str(GAP);
}

/// The marker of what cannot be changed and is not modified.
fn marker_read_only() -> &'static str {
    "%% "
}

/// The cells a recent file's modeline keeps for its marker, its gaps and `not open`
/// (ADR 0232, PR B).
const NOT_OPEN_CELLS: usize = 16;

/// The cells `buffer`'s name takes, where the modeline's other parts take `others` of `columns`:
/// once a web page's line is fitted into `status.page` (ADR 0206, B2c), or else as a native
/// session's note at `note` leaves them (ADR 0165).
fn name_cells(
    status: &mut Status,
    buffer: &Buffer,
    note: Option<Range<usize>>,
    others: usize,
    columns: usize,
) -> usize {
    status.page.clear();
    status.page_starts = [0; 4];
    match buffer.page_line() {
        Some(line) => page::fit(status, line, buffer.name(), others, columns),
        None => note::name_cells(status, note, others, columns),
    }
}

/// The warnings a modeline starts with, of `buffer`, into `out`; `docks_hidden` if the window is
/// too short for the windows docked under it (ADR 0170).
fn warnings_into(buffer: &crate::buffer::Buffer, docks_hidden: bool, out: &mut String) {
    out.clear();
    // First: a program wants this file, not the person (ADR 0394).
    if let Some(terminal) = buffer.waited_by() {
        out.push_str(terminal);
        out.push_str(" waits  ");
    }
    // The file may be out of sight, and the program says nothing meanwhile.
    if let Some(file) = buffer.waits_for() {
        out.push_str("waits for ");
        out.push_str(file);
        out.push_str("  ");
    }
    if buffer.has_bidi_controls() {
        out.push_str(BIDI_WARNING);
    }
    if buffer.gone_from_disk() {
        out.push_str(GONE_WARNING);
    } else if buffer.changed_on_disk() && (buffer.is_modified() || buffer.reload_failed()) {
        out.push_str(DISK_WARNING);
    }
    if buffer.copy_waits() {
        out.push_str(COPY_WARNING);
    }
    if docks_hidden {
        out.push_str(DOCKS_HIDDEN);
    }
}

impl Editor {
    /// Fills in what the modeline of the tiled window `id` and the echo area say now, reusing
    /// `status`'s strings. Segments about the frame, as `Agent`, are only in the modeline of
    /// the selected tiled window, also beneath a prompt (ADR 0112). A window that is not tiled
    /// gets the echo area alone.
    pub fn status_into(&self, id: WindowId, status: &mut Status) {
        self.status_of(id, self.window_in_tree(id), status);
    }

    /// As [`Editor::status_into`], for what the tiled window `id` draws: while `C-x b` previews
    /// behind it, the modeline of the selected buffer there (ADR 0232). Only drawing reads it.
    pub fn drawn_status_into(&self, id: WindowId, status: &mut Status) {
        self.status_of(id, self.drawn_window(id), status);
        // A recent file's lines behind `C-x b`'s float: its name, and that it is not open, with
        // nothing of the window's own buffer (ADR 0232, PR B).
        if let Some(name) = self.excerpt_name(id) {
            for part in [&mut status.warnings, &mut status.project, &mut status.lsp] {
                part.clear();
            }
            for part in [&mut status.lsp_counts, &mut status.waits, &mut status.name] {
                part.clear();
            }
            for part in [&mut status.region, &mut status.page, &mut status.flutter] {
                part.clear();
            }
            status.on_save = "";
            status.run.clear();
            status.debug.clear();
            // Read-only, as nothing of it can be changed here, its name cut to leave the state.
            status.name.push_str(marker_read_only());
            let columns = self.regions(id).map_or(0, |regions| regions.header.columns);
            let cells = columns.saturating_sub(NOT_OPEN_CELLS);
            // Cut with the marker's space, as `push_name` cuts.
            status.name.push_str(name);
            let marker = marker_read_only().len() - 1;
            keep_middle_from(&mut status.name, marker, 1 + cells);
            status.name.push_str(GAP);
            status.state.clear();
            status.state.push_str(super::behind::NOT_OPEN);
            status.state_tone = None;
            status.state_at = StateAt::default();
            status.restricted = "";
            status.counts = Counts::default();
            status.messages_in_view = None;
        }
    }

    /// Writes what the modeline of window `id`, `window`, says of its `buffer`'s state into
    /// `out`, with where a native session's note is in it, and the buffer it names: a
    /// terminal's copy's are its terminal's, `Copy` its mode (ADR 0268).
    fn push_shown_state<'a>(
        &'a self,
        (out, at): (&mut String, &mut StateAt),
        (id, window): (WindowId, &crate::window::Window),
        buffer: &'a Buffer,
    ) -> (Option<Range<usize>>, &'a Buffer) {
        *at = StateAt::default();
        if let Some(terminal) = self.copied_terminal(buffer) {
            return (push_copy_state(out, terminal, at), terminal);
        }
        let shown = (window, self.view_note(window.id()));
        let footer = self.shows_footer(id);
        let dialect = self.sql_dialect(buffer);
        (
            push_state(out, shown, (buffer, dialect), (footer, at)),
            buffer,
        )
    }

    /// The name of `buffer`'s project and `restricted` while it is not trusted, or nothing in both
    /// (ADR 0114).
    fn push_project(&self, status: &mut Status, buffer: &Buffer) {
        status.project.clear();
        status.restricted = "";
        if let Some(id) = buffer.project()
            && let Some(project) = self.project(id)
        {
            push_cut(&mut status.project, project.name(), PROJECT_CELLS);
            status.project.push_str(GAP);
            if !self.project_trusted(id) {
                status.restricted = RESTRICTED;
            }
        }
    }

    /// What a header calls a buffer that is no file's: a device, or a file's previews.
    fn header_label(&self, buffer: BufferId) -> Option<(&str, &str)> {
        (self.device_label(buffer).map(|of| ("device", of)))
            .or_else(|| self.previews_label(buffer).map(|of| ("preview", of)))
    }

    /// The status of the window `id`, as `found`, it with the buffer it shows and its regions,
    /// says.
    fn status_of(
        &self,
        id: WindowId,
        found: Option<(&crate::window::Window, &Buffer, crate::frame::WindowRegions)>,
        status: &mut Status,
    ) {
        // A prompt has no modeline: it speaks of the window beneath (ADR 0072). Nor has a
        // docked window: its host's speaks for it while it is selected (ADR 0170).
        let tiled = if self.dock_selected() {
            self.tree_id()
        } else {
            self.tiled_id()
        };
        let Some((window, buffer, regions)) = found else {
            // The echo area alone, its string's room kept.
            let echo = std::mem::take(&mut status.echo);
            *status = Status {
                echo,
                ..Status::default()
            };
            self.echo_into(status);
            return;
        };
        let agent = self.agent_channel();
        status.selected = id == tiled && self.prompts.is_empty();
        let frame_segments = self.shows_frame_segments(id, tiled);
        if frame_segments {
            status.sign.clone_from(self.wait_sign());
        } else {
            status.sign = WaitSign::default();
        }
        status.agent = Self::agent_mark(frame_segments, agent);
        status.agent_connected = frame_segments && agent == super::AgentChannel::Connected;
        status.dictation = match self.dictation_mark() {
            _ if !frame_segments => "",
            super::DictationMark::Off => "",
            super::DictationMark::Recording => RECORDING,
            super::DictationMark::Waiting => WAITING,
            super::DictationMark::Fixing => FIXING,
        };
        status.sessions.clear();
        if frame_segments {
            self.session_marks().write(&mut status.sessions);
        }
        warnings_into(buffer, self.docks_hidden(id), &mut status.warnings);
        status.state.clear();
        let state = (&mut status.state, &mut status.state_at);
        let (note, named) = self.push_shown_state(state, (id, window), buffer);
        status.state_tone = note::tone(&status.state, note.clone(), named);
        self.review_status_into(window.buffer(), &mut status.state);
        // `Def` while a keyboard macro is recorded, as Emacs's (ADR 0113).
        if id == tiled && self.macro_recording() {
            status.state.push_str(DEFINING);
        }
        self.push_project(status, buffer);
        self.push_front_space(&mut status.space, frame_segments);

        self.push_work(status, (window.buffer(), buffer));
        status.region.clear();
        if id == tiled {
            state::push_region(&mut status.region, window, buffer);
        }
        let marker = marker(buffer);
        let others = status.cells_beside_name(marker);
        let columns = self.columns_to_fit(named, &regions);
        let cells = name_cells(status, named, note, others, columns);
        let label = self.header_label(window.buffer());
        push_name(&mut status.name, (named, label), marker, cells);

        status.warnings_on_echo_row = Self::warnings_on_echo_row(window, &regions);
        self.echo_into(status);
        status.messages_in_view =
            (window.buffer() == self.messages_buffer).then(|| buffer.revision());
    }

    /// Writes what goes on for the buffer `id`: its language server, its project's app and run,
    /// what waits for the person, and that a device shows by a still.
    fn push_work(&self, status: &mut Status, (id, buffer): (BufferId, &Buffer)) {
        push_server(status, buffer);
        push_flutter(status, self.flutter_state_for(buffer), buffer);
        status.on_save = if self.tests_on_save_for(id) {
            ON_SAVE
        } else {
            ""
        };
        push_run(status, self.run_state_for(id));
        push_debugged(
            status,
            status.selected.then(|| self.debugged_for(id)).flatten(),
        );
        push_waits(&mut status.waits, buffer);
        status.still = super::devices::still_of(buffer);
        status.device_keys = super::devices::keys_of(buffer);
        status.lent = self.device_lent(id);
    }

    /// Writes the name of the space in front, cut, with a gap after it, into `out` when the
    /// window's modeline says what is about the frame (ADR 0159); else leaves it empty.
    fn push_front_space(&self, out: &mut String, frame_segments: bool) {
        out.clear();
        if frame_segments && !self.front_space_label().is_empty() {
            push_cut(out, self.front_space_label(), SPACE_CELLS);
            out.push_str(GAP);
        }
    }

    /// Whether window `id` shows a footer, which says some of its note itself: not while a prompt's
    /// float covers it, as its modeline then says it all (ADR 0170).
    fn shows_footer(&self, id: WindowId) -> bool {
        (self.frame.footer(id)).is_some_and(|row| !self.prompt_covers(row))
    }

    /// Whether a prompt's float is over any of `cells`.
    fn prompt_covers(&self, cells: CellRect) -> bool {
        (self.prompt_layout()).is_some_and(|layout| {
            let float = layout.regions.outer;
            cells.row < float.row + float.rows
                && float.row < cells.row + cells.rows
                && cells.column < float.column + float.columns
                && float.column < cells.column + cells.columns
        })
    }

    /// Whether the modeline of the window `id` says what is about the frame, as `Agent`: the
    /// selected tiled window's, `tiled`, and while a prompt's float covers that one, the
    /// bottom-most window's too, the left-most of those on the bottom row, so that it stays in
    /// sight (ADR 0085, ADR 0112).
    fn shows_frame_segments(&self, id: WindowId, tiled: WindowId) -> bool {
        if id == tiled {
            return true;
        }
        let covered =
            (self.regions(tiled)).is_some_and(|regions| self.prompt_covers(regions.header));
        let bottom = self
            .frame
            .windows()
            .iter()
            .filter(|(_, regions)| regions.header.rows > 0 && regions.header.columns > 0)
            .min_by_key(|(_, regions)| {
                let header = regions.header;
                (std::cmp::Reverse(header.row), header.column)
            });
        covered && bottom.is_some_and(|(bottom, _)| *bottom == id)
    }
}

mod cut;
mod debugged;
mod echo;
mod flutter;
mod name;
mod note;
mod page;
mod parts;
mod run;
mod server;
mod state;

#[cfg(test)]
mod tests {
    use super::note::NATIVE_NOTE_CELLS;
    use super::state::percent;
    use super::*;
    use crate::buffer::{Mode, Replacement};
    use crate::display_map::text_clusters;
    use crate::editor::AgentChannel;
    use crate::editor::messages::CUT;
    use crate::frame::FrameSize;
    use crate::load::Builder;
    use crate::selection::{Selection, SelectionSet};
    use crate::window::ViewSize;
    use proptest::prelude::*;
    use std::path::PathBuf;

    fn status(editor: &Editor) -> Status {
        let mut status = Status::default();
        editor.status_into(editor.tiled().0.id(), &mut status);
        status
    }

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("notes.md", text));
        editor.set_view_size(ViewSize::new(10, 80));
        editor
    }

    /// A page's window has a header, which has the frame's warnings as any header does, and which
    /// fits the page's line itself, so that the status has all of it; a modeline's is fitted
    /// (ADR 0328).
    #[test]
    fn a_pages_header_has_its_warnings_and_its_whole_line() {
        let mut editor = editor("");
        let page = editor.add_page_buffer("*web: example.com*");
        editor.show(page);
        let title = "A title of more cells than the window has ".repeat(3);
        editor.set_page_line(
            page,
            crate::buffer::PageLine {
                origin: "example.com".into(),
                title: title.trim().into(),
                zoom: Some(120),
                ..crate::buffer::PageLine::default()
            },
        );
        assert!(!status(&editor).page.contains(title.trim()));
        editor.set_window_line(crate::frame::WindowLine::Header);
        for toasts in [false, true] {
            editor.set_toasts(toasts);
            let status = status(&editor);
            assert!(!status.warnings_on_echo_row);
            assert!(status.page.contains(title.trim()) && status.page.ends_with("  120%"));
        }
    }

    /// An editor showing a file judged ordinary.
    fn file(name: &str, columns: usize) -> Editor {
        let path = PathBuf::from("/tmp").join(name);
        let mut buffer = Buffer::visiting(path.clone());
        buffer.judge_secret(Some(&[path]));
        let mut editor = Editor::with_buffer(buffer);
        editor.set_frame_size(FrameSize { rows: 10, columns });
        editor
    }

    /// `text` at the end of the selected window's buffer.
    fn type_text(editor: &mut Editor, text: &str) {
        let id = editor.window().buffer();
        let end = editor.current().1.text().len();
        let edit = Replacement {
            range: end..end,
            text,
        };
        editor.apply_edits(id, &[edit]).unwrap();
    }

    #[test]
    fn it_says_the_name_the_position_the_mode_and_the_encoding() {
        let mut editor = editor("ab\ncd");
        editor.current_mut().0.selections = SelectionSet::new(4);
        let status = status(&editor);
        assert_eq!(status.warnings, "");
        assert_eq!(status.name, "-- notes.md  ");
        assert_eq!(status.state, "2:1  Fundamental  UTF-8 LF");
        assert_eq!(status.modeline(), "-- notes.md  2:1  Fundamental  UTF-8 LF");
    }

    #[test]
    fn a_reviews_message_says_whom_it_goes_to_in_place_of_its_encoding() {
        let mut message = Buffer::from_text("*review message*", "one\n");
        message.set_mode(crate::buffer::Mode::ReviewMessage);
        let mut editor = Editor::with_buffer(message);
        let id = editor.window().buffer();
        editor.set_mode_note(id, "to fix-dates".to_owned());
        let mut status = Status::default();
        editor.status_into(editor.window().id(), &mut status);
        assert_eq!(status.state.trim(), "1:0  Review Message to fix-dates");
    }

    #[test]
    fn a_terminal_says_its_mode_and_note_and_no_position_or_encoding() {
        let mut editor = Editor::default();
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.show(terminal);
        assert_eq!(status(&editor).state, "Terminal");
        editor.set_mode_note(terminal, "vim".to_owned());
        let status = status(&editor);
        assert_eq!(status.name, "%% *terminal*  ");
        assert_eq!(status.state, "Terminal  vim");
    }

    /// A terminal's copy's modeline is its terminal's, `Copy` in place of its mode (ADR 0268).
    #[test]
    fn a_terminal_s_copy_says_its_terminal_s_name_and_note_and_copy() {
        let mut editor = Editor::default();
        let terminal = editor.add_terminal_buffer("*terminal*");
        editor.set_mode_note(terminal, "vim".to_owned());
        let copy = editor.add_internal_buffer("*terminal* (copy)", Mode::TerminalCopy);
        editor.show(copy);
        let own = status(&editor).state;
        assert_eq!(
            own, "1:0  Copy  UTF-8 LF",
            "with no terminal given, a buffer's"
        );
        let marks = crate::buffer::CopyMarks {
            terminal: Some(terminal),
            ..Default::default()
        };
        editor.set_copy_marks(copy, marks);
        let status = status(&editor);
        assert_eq!(status.name, "%% *terminal*  ");
        assert_eq!(status.state, "Copy  vim");
    }

    #[test]
    fn the_selected_windows_modeline_names_the_space_in_front_cut_by_its_cells() {
        let mut editor = editor("a\n");
        assert_eq!(status(&editor).space, "", "no space in front");
        editor.set_front_space("ログイン 👨\u{200D}👩\u{200D}👧");
        let shown = status(&editor);
        assert_eq!(shown.space, "ログイン 👨\u{200D}👩\u{200D}👧  ");
        assert!(shown.modeline().contains("ログイン"));
        editor.set_front_space(&"界".repeat(30));
        assert_eq!(status(&editor).space, format!("{}…  ", "界".repeat(9)));
        let other = editor.window().id();
        editor.split_window(crate::frame::Way::Down, true).unwrap();
        let mut theirs = Status::default();
        editor.status_into(other, &mut theirs);
        assert_eq!(theirs.space, "", "only the selected window's says it");
    }

    #[test]
    fn the_selected_windows_modeline_says_a_dictation_records_then_waits() {
        let mut editor = editor("a\n");
        assert_eq!(status(&editor).dictation, "");
        editor.set_dictation_mark(crate::editor::DictationMark::Recording);
        let shown = status(&editor);
        assert_eq!(shown.dictation, "● REC  ");
        assert!(shown.modeline().starts_with("● REC  -- notes.md"));
        editor.set_dictation_mark(crate::editor::DictationMark::Waiting);
        assert_eq!(status(&editor).dictation, "…  ");
        editor.set_dictation_mark(crate::editor::DictationMark::Fixing);
        assert_eq!(status(&editor).dictation, "fix  ");
        let other = editor.window().id();
        editor.split_window(crate::frame::Way::Down, true).unwrap();
        let mut theirs = Status::default();
        editor.status_into(other, &mut theirs);
        assert_eq!(theirs.dictation, "", "only the selected window's says it");
        editor.set_dictation_mark(crate::editor::DictationMark::Off);
        assert_eq!(status(&editor).dictation, "");
    }

    /// An editor `columns` wide showing a native session whose note is `note`.
    fn native(note: &str, columns: usize) -> Editor {
        named_native("*claude: oso*", note, columns)
    }

    fn named_native(name: &str, note: &str, columns: usize) -> Editor {
        let mut editor = Editor::default();
        editor.set_frame_size(FrameSize { rows: 10, columns });
        let id = editor.add_native_session_buffer(name);
        editor.show(id);
        editor.set_mode_note(id, note.to_owned());
        editor
    }

    #[test]
    fn a_native_sessions_note_is_whole_where_it_fits() {
        let note = "2 queued · Haiku 5.5 · default · ctx 3% · $0.82 · 7d 28%";
        let status = status(&native(note, 120));
        assert_eq!(status.state, format!("1:0  Session {note}"));
        assert_eq!(status.name, "%% *claude: oso*  ");
    }

    #[test]
    fn a_narrow_window_drops_a_native_notes_parts_from_the_right_before_the_name() {
        let name = "*claude: a session with a long name*";
        let note = "2 queued · Haiku 5.5 · default · ctx 3% · $0.82 · 7d 28%";
        let at = |columns| status(&named_native(name, note, columns));
        let wide = at(200);
        let least = 3 + MIN_NAME_CELLS + 2;
        let fits = text_cells(&wide.modeline()) - text_cells(&wide.name) + least;
        // The name is cut to its least first, and the note stays whole.
        assert_eq!(at(fits).state, format!("1:0  Session {note}"));
        assert_eq!(text_cells(&at(fits).name), least);
        // One cell less: the last part goes, and the name keeps its least.
        let less = at(fits - 1);
        assert_eq!(
            less.state,
            "1:0  Session 2 queued · Haiku 5.5 · default · ctx 3% · $0.82"
        );
        assert!(text_cells(&less.name) >= least, "{less:?}");
        assert!(text_cells(&less.modeline()) < fits);
        // Narrower, more parts go, the first one never.
        let narrow = at(fits - 25);
        assert_eq!(narrow.state, "1:0  Session 2 queued · Haiku 5.5 · default");
        let least = at(30);
        assert_eq!(least.state, "2 queued", "nor where it is before it");
        // The name gives way to it, under its least.
        assert!(text_cells(&least.name) < 3 + MIN_NAME_CELLS + 2);
        assert_eq!(text_cells(&least.modeline()), 30);
    }

    #[test]
    fn a_native_sessions_usage_is_drawn_in_its_tone_while_it_is_shown_whole() {
        let name = "*claude: a session with a long name*";
        let note = "2 queued · Haiku 5.5 · ctx 3% · 7d 74% · resets Fri 14:00";
        // `7d 74%`, counted back from the note's end.
        let tone = Some((
            " · resets Fri 14:00".len().."7d 74% · resets Fri 14:00".len(),
            Severity::Warning,
        ));
        let at = |columns| {
            let mut editor = named_native(name, note, columns);
            let id = editor.window().buffer();
            editor.set_mode_note_tone(id, tone.clone());
            status(&editor)
        };
        let wide = at(200);
        assert_eq!(
            wide.state_parts(),
            [
                ("1:0  Session 2 queued · Haiku 5.5 · ctx 3% · ", None),
                ("7d 74%", Some(Severity::Warning)),
                (" · resets Fri 14:00", None),
            ]
        );
        // The reset goes first, and the usage stays toned; once it goes too, nothing is.
        let least = 3 + MIN_NAME_CELLS + 2;
        let fits = text_cells(&wide.modeline()) - text_cells(&wide.name) + least;
        let less = at(fits - 1);
        assert_eq!(less.state_parts()[1], ("7d 74%", Some(Severity::Warning)));
        assert_eq!(less.state_parts()[2], ("", None));
        let narrow = at(fits - 25);
        assert!(!narrow.state.contains("7d"), "{narrow:?}");
        assert_eq!(narrow.state_parts()[0].0, narrow.state);
        assert_eq!(narrow.state_parts()[1], ("", None));
        // Before what is before the note is dropped too, the toned part moves with the note.
        let least = at(30);
        assert_eq!(least.state_parts()[1], ("", None));
    }

    #[test]
    fn a_note_whose_end_is_not_the_toned_ones_tones_nothing() {
        let mut editor = native("ctx 3% · 7d 74%", 120);
        let id = editor.window().buffer();
        // More bytes back than the note holds, and an empty part.
        editor.set_mode_note_tone(id, Some((0..99, Severity::Error)));
        assert_eq!(status(&editor).state_parts()[1], ("", None));
        editor.set_mode_note_tone(id, Some((3..3, Severity::Error)));
        assert_eq!(status(&editor).state_parts()[1], ("", None));
        editor.set_mode_note_tone(id, Some((0..3, Severity::Error)));
        assert_eq!(
            status(&editor).state_parts()[1],
            ("74%", Some(Severity::Error))
        );
        editor.set_mode_note_tone(id, None);
        assert_eq!(status(&editor).state_parts()[1], ("", None));
    }

    /// A native session in a project and a space, `columns` wide, with a session that is done and the
    /// agent channel on, as oso shows one.
    #[cfg(unix)]
    fn placed_native(note: &str, columns: usize) -> Editor {
        let mut editor = named_native("*claude: some-session-of-a-space*", note, columns);
        let id = editor.window().buffer();
        editor.set_front_space("a-space");
        editor.set_agent_channel(crate::editor::AgentChannel::Connected);
        editor.set_session_marks(crate::editor::SessionMarks {
            done: 1,
            ..crate::editor::SessionMarks::default()
        });
        let found = crate::project::Found {
            root: crate::project::RootIdentity {
                path: PathBuf::from("/work/some-project"),
                identity: Some(crate::project::DirIdentity::Device {
                    device: 1,
                    inode: 2,
                }),
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.set_buffer_project(id, Some(found));
        let list = crate::project::TrustList::parse("/work/some-project\tdev=1 ino=2\n").0;
        editor.set_trust_list(Some(list));
        let project = editor.buffer(id).and_then(Buffer::project).unwrap();
        assert!(editor.project_trusted(project), "not restricted");
        editor
    }

    #[cfg(unix)]
    #[test]
    fn a_native_notes_first_part_comes_before_where_it_is() {
        let at = |columns| status(&placed_native("⇄ auto: claude.ai · Opus 5.5", columns));
        let wide = at(200);
        assert!(!wide.project.is_empty() && !wide.space.is_empty());
        assert!(wide.state.starts_with("1:0  Session ⇄ auto: claude.ai · "));
        let mut dropped = Vec::new();
        for columns in (54..200).rev() {
            let status = at(columns);
            assert!(status.state.contains("⇄ auto: claude.ai"), "{columns}");
            let cells = text_cells(&status.modeline());
            assert!(cells <= columns, "{columns}: {}", status.modeline());
            let place = status.state.starts_with("1:0");
            dropped.push((status.space.is_empty(), status.project.is_empty(), !place));
        }
        dropped.dedup();
        // The space first, then the project, then the position and the mode.
        assert_eq!(
            dropped,
            [
                (false, false, false),
                (true, false, false),
                (true, true, false),
                (true, true, true)
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_native_sessions_mark_is_whole_in_narrow_windows() {
        for (columns, marks) in [
            (
                44,
                &[
                    "⇄ claude.ai",
                    "⇄ connecting",
                    "⇄ dropped",
                    "⇄ going off",
                    "⇄ auto: claude.ai",
                ][..],
            ),
            (
                54,
                &[
                    "⇄ claude.ai",
                    "⇄ connecting",
                    "⇄ dropped",
                    "⇄ going off",
                    "⇄ auto: claude.ai",
                    "⇄ plan: connecting",
                    "⇄ auto: dropped",
                ],
            ),
            (99, &["⇄ acceptEdits: connecting", "⇄ auto: claude.ai"]),
        ] {
            for mark in marks {
                let status = status(&placed_native(&format!("{mark} · Opus 5.5"), columns));
                let line = status.modeline();
                assert!(line.contains(mark), "{columns}: {line}");
                assert!(text_cells(&line) <= columns, "{columns}: {line}");
            }
        }
    }

    /// A native session as [`placed_native`] with a composer docked under it and its footer, whose note
    /// is `beside`, in a frame of `rows` rows.
    #[cfg(unix)]
    fn footed_native(note: &str, beside: &str, (rows, columns): (usize, usize)) -> Editor {
        let mut editor = placed_native(note, columns);
        let id = editor.window().buffer();
        let composer = editor.add_internal_buffer("*compose: oso*".to_owned(), Mode::Composer);
        editor.set_dock(id, crate::window::DockSlot::Composer, Some(composer));
        editor.set_footer(id, Some(beside.to_owned()));
        editor.set_frame_size(FrameSize { rows, columns });
        editor
    }

    #[cfg(unix)]
    #[test]
    fn a_window_that_shows_its_footer_says_the_note_beside_it_and_another_the_whole() {
        let (note, beside) = ("Opus 5.5 · auto · ctx 3% · $0.82", "ctx 3% · $0.82");
        let mut editor = footed_native(note, beside, (30, 120));
        let window = editor.window().id();
        assert!(editor.frame().footer(window).is_some());
        assert_eq!(status(&editor).state, format!("1:0  Session {beside}"));
        // The same session in a second window, which carries no docks.
        let other = editor.split_window(crate::frame::Way::Down, false).unwrap();
        let mut theirs = Status::default();
        for id in [window, other] {
            editor.status_into(id, &mut theirs);
            let footer = editor.frame().footer(id).is_some();
            let says = if footer { beside } else { note };
            assert_eq!(theirs.state, format!("1:0  Session {says}"));
        }
        // A short window has no room for it. Wide, as its modeline says its docks are hidden.
        let mut short = footed_native(note, beside, (8, 160));
        let id = short.window().id();
        let rows = (4..12).find(|rows| {
            short.set_frame_size(FrameSize {
                rows: *rows,
                columns: 160,
            });
            short.frame().footer(id).is_some()
        });
        for (rows, says) in [(rows.unwrap(), beside), (rows.unwrap() - 1, note)] {
            short.set_frame_size(FrameSize { rows, columns: 160 });
            assert_eq!(status(&short).state, format!("1:0  Session {says}"));
        }
        // With no footer, the whole again.
        let host = editor.window().buffer();
        editor.set_footer(host, None);
        assert_eq!(editor.frame().footer(window), None);
        assert_eq!(status(&editor).state, format!("1:0  Session {note}"));
    }

    /// While a prompt's float covers the footer, the modeline in sight says the whole.
    #[cfg(unix)]
    #[test]
    fn a_footer_a_float_covers_leaves_nothing_to_itself() {
        let (note, beside) = ("Opus 5.5 · auto · ctx 3%", "ctx 3%");
        // Too narrow for a prompt's float, which is then on the editing area, over the footer too:
        // the window's text, above its footer, holds a float on the window (ADR 0315).
        let mut editor = footed_native(note, beside, (8, 40));
        let window = editor.window().id();
        let row = editor.frame().footer(window).unwrap();
        let says = |editor: &Editor| {
            let mut status = Status::default();
            editor.status_into(window, &mut status);
            status.state.contains("Opus 5.5")
        };
        assert!(!says(&editor));
        // A question over the window's top rows alone.
        editor.ask("Exit?", "keyboard-quit").unwrap();
        let outer = |editor: &Editor| editor.prompt_layout().unwrap().regions.outer;
        assert!(
            outer(&editor).row + outer(&editor).rows <= row.row,
            "{row:?}"
        );
        assert!(!says(&editor));
        editor.quit();
        // One as tall as the window.
        let label = "word ".repeat(400);
        editor.ask(&label, "keyboard-quit").unwrap();
        assert!(
            outer(&editor).row + outer(&editor).rows > row.row,
            "{:?}",
            outer(&editor)
        );
        assert!(says(&editor));
        editor.quit();
        assert!(!says(&editor));
    }

    /// With nothing beside the footer, what is before it goes whole in a narrow window.
    #[cfg(unix)]
    #[test]
    fn a_note_with_nothing_to_say_lets_the_position_go_whole() {
        for columns in [44, 54] {
            let line = status(&footed_native("whole", "", (30, columns)));
            assert!(
                text_cells(&line.modeline()) <= columns,
                "{}",
                line.modeline()
            );
            assert!(
                ["", "1:0  Session"].contains(&line.state.as_str()),
                "{}",
                line.state
            );
        }
    }

    /// What narrow windows keep of the note beside a footer: its mark whole, then as many parts as fit.
    #[cfg(unix)]
    #[test]
    fn a_narrow_window_beside_its_footer_keeps_the_notes_first_parts() {
        let beside = "ctx 40% · $0.82 · 7d 28%";
        let said: Vec<String> = [44, 54, 99]
            .map(|columns| status(&footed_native("whole", beside, (30, columns))).state)
            .to_vec();
        assert_eq!(
            said,
            [
                "ctx 40%",
                "ctx 40%",
                "1:0  Session ctx 40% · $0.82 · 7d 28%"
            ]
        );
        for columns in [44, 54, 99] {
            let beside = format!("⇄ auto: claude.ai · {beside}");
            let line = status(&footed_native("whole", &beside, (30, columns))).modeline();
            assert!(line.contains("⇄ auto: claude.ai"), "{columns}: {line}");
            assert!(text_cells(&line) <= columns);
        }
    }

    #[test]
    fn a_long_native_note_is_cut_at_its_own_cap() {
        let note = format!("{} · end", "x".repeat(120));
        let status = status(&native(&note, 400));
        let shown = status.state.strip_prefix("1:0  Session ").unwrap();
        assert_eq!(text_cells(shown), NATIVE_NOTE_CELLS);
        assert!(shown.ends_with(CUT));
    }

    #[test]
    fn the_sessions_list_says_what_the_host_notes_and_no_position() {
        let mut editor = Editor::default();
        let list = editor.add_internal_buffer("*Spaces*", crate::buffer::Mode::Sessions);
        editor.set_internal_text(list, "▾ oso\n");
        editor.show(list);
        assert!(status(&editor).state.starts_with("1:0"), "no note yet");
        editor.set_mode_note(list, "tree · ? keys".to_owned());
        assert_eq!(status(&editor).state, "tree · ? keys");
    }

    #[test]
    fn a_sessions_terminal_says_session_and_is_in_its_directorys_project() {
        let mut editor = Editor::default();
        let terminal = editor.add_terminal_buffer("*claude: oso*");
        editor.show(terminal);
        // Not yet a session's: no project is asked for.
        editor.request_directory_project(terminal, std::path::Path::new("/work/oso"));
        assert!(editor.take_project_requests().is_empty());
        editor.set_hosts_session(terminal, true);
        editor.set_mode_note(terminal, "working".to_owned());
        assert_eq!(status(&editor).state, "Session  working");
        editor.request_directory_project(terminal, std::path::Path::new("/work/oso"));
        let request = editor.take_project_requests().pop().unwrap();
        assert_eq!(
            request.location.parent(),
            Some(std::path::Path::new("/work/oso"))
        );
        let found = crate::project::Found {
            root: crate::project::RootIdentity {
                path: PathBuf::from("/work/oso"),
                identity: Some(crate::project::DirIdentity::Device {
                    device: 1,
                    inode: 2,
                }),
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.project_found(&request, Some(found));
        assert!(editor.current().1.project().is_some());
        // A plain terminal again: no project, and `Terminal`.
        editor.set_hosts_session(terminal, false);
        assert!(editor.current().1.project().is_none());
        assert_eq!(status(&editor).state, "Terminal  working");
    }

    /// `editor`'s shown buffer, put in the project rooted at `root`.
    fn in_project(editor: &mut Editor, root: &str) {
        let id = editor.window().buffer();
        let found = crate::project::Found {
            root: crate::project::RootIdentity {
                path: PathBuf::from(root),
                identity: Some(crate::project::DirIdentity::Device {
                    device: 1,
                    inode: 2,
                }),
            },
            worktree_of: None,
            checked_main: None,
        };
        editor.set_buffer_project(id, Some(found));
    }

    #[test]
    fn the_project_follows_the_name() {
        let mut editor = file("notes.md", 80);
        in_project(&mut editor, "/w/oso");
        assert_eq!(
            status(&editor).modeline(),
            "%% notes.md  oso  restricted  Loading 0 MiB  1:0  Markdown  UTF-8 LF"
        );
        in_project(&mut editor, "/w/a-very-long-project-name-that-goes-on");
        let long = status(&editor).project;
        assert_eq!(long, format!("a-very-long-project-nam{CUT}  "));
    }

    #[test]
    fn a_buffer_in_no_project_shows_none() {
        let editor = file("notes.md", 80);
        assert_eq!(status(&editor).project, "");
        assert_eq!(status(&editor).restricted, "");
    }

    #[cfg(unix)]
    #[test]
    fn restricted_goes_once_the_record_trusts_the_root() {
        let mut editor = file("notes.md", 80);
        in_project(&mut editor, "/w/oso");
        assert_eq!(status(&editor).restricted, RESTRICTED, "not read yet");
        let (list, _) = crate::project::TrustList::parse("/w/oso\tdev=1 ino=3\n");
        editor.set_trust_list(Some(list));
        assert_eq!(status(&editor).restricted, RESTRICTED, "another directory");
        let (list, _) = crate::project::TrustList::parse("/w/oso\tdev=1 ino=2\n");
        editor.set_trust_list(Some(list));
        assert_eq!(status(&editor).restricted, "");
        assert_eq!(status(&editor).project, "oso  ");
        editor.set_trust_list(None);
        assert_eq!(status(&editor).restricted, RESTRICTED, "refused");
    }

    #[test]
    fn the_server_s_segment_has_the_counts_that_are_not_zero_and_no_hints() {
        use crate::buffer::ServerMark;
        use crate::diagnostic::{Diagnostics, New, Severity, Tags};
        let mut editor = editor("let x = 1;\n");
        let id = editor.window().buffer();
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.set_server(Some(ServerMark::Ready));
        buffer.set_followed(true);
        assert_eq!(status(&editor).lsp, "lsp");
        assert_eq!(status(&editor).lsp_counts, "  ");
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
                new(Severity::Error),
                new(Severity::Information),
                new(Severity::Hint),
            ],
            11,
        );
        let buffer = editor.buffer_mut(id).unwrap();
        let revision = buffer.revision();
        assert!(buffer.take_diagnostics(revision, set));
        let shown = status(&editor);
        assert_eq!(shown.lsp, "lsp");
        assert_eq!(shown.lsp_counts, " E2 I1  ");
        assert_eq!(
            shown.count_parts(),
            [
                (" E2", Severity::Error),
                ("", Severity::Warning),
                (" I1  ", Severity::Information)
            ]
        );
        assert!(shown.modeline().contains("lsp E2 I1  "));
        assert_eq!(
            shown.counts,
            Counts {
                errors: 2,
                warnings: 0,
                information: 1
            }
        );
        editor.buffer_mut(id).unwrap().set_followed(false);
        assert_eq!(status(&editor).lsp_counts, "  ", "gone with the server");
    }

    #[cfg(unix)]
    #[test]
    fn what_waits_for_the_person_follows_restricted_and_goes_when_let_go() {
        use crate::buffer::{Acted, Start, Starts};
        let mut editor = file("main.rs", 80);
        in_project(&mut editor, "/w/oso");
        let (list, _) = crate::project::TrustList::parse("/w/oso\tdev=1 ino=2\n");
        editor.set_trust_list(Some(list));
        let id = editor.window().buffer();
        assert_eq!(status(&editor).waits, "");
        editor.starts_on_open(id, Starts::of(Start::ServerStart), Acted::Agent);
        editor.starts_on_save(id, Starts::of(Start::ServerSave), Acted::Agent);
        assert_eq!(status(&editor).waits, "waits: server  ", "each name once");
        assert!(
            status(&editor)
                .modeline()
                .contains("oso  waits: server  Loading")
        );
        editor.note_persons_command();
        assert_eq!(
            status(&editor).waits,
            "waits: server  ",
            "the save's still waits"
        );
        editor.starts_on_save(id, Starts::NONE, Acted::Person);
        assert_eq!(status(&editor).waits, "");
    }

    #[test]
    fn the_agent_channel_shows_first_while_it_is_on() {
        let mut editor = editor("ab");
        assert_eq!(status(&editor).agent, "");
        editor.set_agent_channel(AgentChannel::On);
        let on = status(&editor);
        assert_eq!(on.agent, "Agent  ");
        assert!(!on.agent_connected);
        assert!(on.modeline().starts_with("Agent  -- notes.md  "));
        editor.set_agent_channel(AgentChannel::Connected);
        assert!(status(&editor).agent_connected);
        assert_ne!(status(&editor), on);
    }

    #[test]
    fn what_waits_is_said_first_with_its_key_in_the_selected_window() {
        let mut editor = editor("ab");
        editor.set_agent_channel(AgentChannel::Connected);
        assert!(status(&editor).modeline().starts_with("Agent  "));
        editor.set_wait_sign(WaitSign::new("fix-login", "approval", 2));
        let said = "⚠ fix-login approval · +1 · C-c C-j  Agent  ";
        assert!(status(&editor).modeline().starts_with(said));
        let other = editor.split_window(crate::frame::Way::Down, false).unwrap();
        let mut beside = Status::default();
        editor.status_into(other, &mut beside);
        assert!(beside.sign.is_empty());
    }

    #[test]
    fn the_marker_follows_the_buffer() {
        let mut editor = editor("ab");
        type_text(&mut editor, "c");
        assert!(status(&editor).name.starts_with("** "));
        editor.undo().unwrap();
        assert!(status(&editor).name.starts_with("-- "));
        let mut editor = Editor::with_buffer(Buffer::from_bytes("bad", b"\xff"));
        assert!(status(&editor).name.starts_with("%% "));
        editor.set_view_size(ViewSize::new(2, 40));
        assert_eq!(
            status(&editor).state,
            "1:0  Fundamental  UTF-8 (invalid) LF"
        );
    }

    #[test]
    fn several_cursors_are_counted() {
        let mut editor = editor("abc");
        let selection = |cursor| Selection::at(cursor);
        let cursors = vec![selection(0), selection(1), selection(2)];
        editor.current_mut().0.selections = SelectionSet::from_parts(cursors, 1).unwrap();
        assert_eq!(
            status(&editor).state,
            "1:1 (3 cursors)  Fundamental  UTF-8 LF"
        );
    }

    /// `editor`'s primary selection from `mark` to `cursor`, its region shown.
    fn select(editor: &mut Editor, mark: usize, cursor: usize) {
        let selection = Selection {
            mark: Some(mark),
            ..Selection::at(cursor)
        };
        let selections = &mut editor.current_mut().0.selections;
        *selections = SelectionSet::from_parts(vec![selection], 0).unwrap();
        selections.set_mark_active(crate::selection::MarkActive::Active);
    }

    #[test]
    fn a_region_says_the_lines_it_touches_and_its_characters_after_the_state() {
        let mut editor = editor("ab\ncd\nef");
        select(&mut editor, 1, 4);
        let shown = status(&editor);
        assert_eq!(shown.region, "  2L 3c");
        assert_eq!(
            shown.modeline(),
            "-- notes.md  2:1  Fundamental  UTF-8 LF  2L 3c"
        );
        // Backwards, the same; an end at a line's start leaves that line out.
        select(&mut editor, 6, 0);
        assert_eq!(status(&editor).region, "  2L 6c");
        // Shown with nothing in it, one line and no characters.
        select(&mut editor, 4, 4);
        assert_eq!(status(&editor).region, "  1L 0c");
    }

    #[test]
    fn a_region_counts_characters_not_bytes() {
        let mut editor = editor("日本語\n");
        select(&mut editor, 0, "日本".len());
        assert_eq!(status(&editor).region, "  1L 2c");
    }

    #[test]
    fn a_hidden_region_or_one_in_a_window_not_selected_says_nothing() {
        let mut editor = editor("ab\ncd");
        select(&mut editor, 0, 4);
        let selections = &mut editor.current_mut().0.selections;
        selections.set_mark_active(crate::selection::MarkActive::Inactive);
        assert_eq!(status(&editor).region, "");
        select(&mut editor, 0, 4);
        let shown = editor.tiled().0.id();
        editor.split_window(crate::frame::Way::Down, true).unwrap();
        let mut other = Status::default();
        // The split's new window is selected; the one with the region is not.
        editor.status_into(shown, &mut other);
        assert!(!other.selected);
        assert_eq!(other.region, "");
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_says_no_region() {
        let mut editor = Editor::with_buffer(super::super::test_buffers::secret_buffer());
        editor.set_view_size(ViewSize::new(10, 80));
        let id = editor.window().buffer();
        let mut builder = Builder::new(None, crate::display_map::TabWidth::default());
        builder.push(b"KEY=value\n");
        builder.finish();
        (editor.buffer_mut(id).unwrap()).apply_load(builder.snapshot());
        select(&mut editor, 0, 4);
        assert_eq!(status(&editor).region, "");
    }

    #[test]
    fn encoding_and_line_endings_are_the_files() {
        let editor = Editor::with_buffer(Buffer::from_bytes("a", b"\xef\xbb\xbfa\r\n"));
        assert_eq!(status(&editor).state, "1:0  Fundamental  UTF-8-BOM CRLF");
        let editor = Editor::with_buffer(Buffer::from_bytes("b", b"a\0"));
        assert_eq!(status(&editor).state, "1:0  Fundamental  Binary LF");
    }

    #[test]
    fn loading_says_how_far_and_stays_under_all_of_it() {
        let mut editor = file("big.txt", 80);
        let id = editor.window().buffer();
        let mut builder = Builder::new(Some(8), crate::display_map::TabWidth::default());
        builder.push(b"abcd");
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.apply_load(builder.snapshot());
        let state = status(&editor).state;
        assert!(state.starts_with("Loading 50%  "), "{state}");
        builder.push(b"efghijkl");
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.apply_load(builder.snapshot());
        assert!(status(&editor).state.starts_with("Loading 99%  "));
        builder.finish();
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.apply_load(builder.snapshot());
        assert!(status(&editor).state.starts_with("1:0  "));
        assert_eq!(percent(0, 0), 99);
        assert_eq!(percent(u64::MAX, u64::MAX), 99);
        assert_eq!(percent(u64::MAX / 2, u64::MAX), 49);
    }

    #[test]
    fn a_load_of_no_known_size_says_how_much() {
        let mut editor = file("pipe", 80);
        let id = editor.window().buffer();
        let mut builder = Builder::new(None, crate::display_map::TabWidth::default());
        builder.push(&[b'a'; 3 << 20]);
        let buffer = editor.buffer_mut(id).unwrap();
        buffer.apply_load(builder.snapshot());
        assert!(status(&editor).state.starts_with("Loading 3 MiB  "));
    }

    #[test]
    fn bidi_controls_warn_while_they_are_in_the_text() {
        let mut editor = editor("ab");
        assert_eq!(status(&editor).warnings, "");
        type_text(&mut editor, "\u{202e}");
        assert_eq!(status(&editor).warnings, BIDI_WARNING);
        editor.undo().unwrap();
        assert_eq!(status(&editor).warnings, "");
    }

    #[test]
    fn a_file_changed_on_disk_warns_only_under_unsaved_edits() {
        let mut editor = editor("ab");
        let id = editor.window().buffer();
        editor.file_changed_on_disk(id);
        assert_eq!(status(&editor).warnings, "", "nothing to lose");
        type_text(&mut editor, "c");
        assert_eq!(status(&editor).warnings, DISK_WARNING);
        type_text(&mut editor, "\u{2066}");
        assert_eq!(
            status(&editor).warnings,
            format!("{BIDI_WARNING}{DISK_WARNING}")
        );
    }

    #[test]
    fn a_long_name_is_cut_in_its_middle_and_the_rest_stays_in_view() {
        let name = format!("{}.rs", "n".repeat(200));
        let status = status(&file(&name, 80));
        assert_eq!(status.state, "Loading 0 MiB  1:0  Rust  UTF-8 LF");
        let cells = status.modeline().chars().count();
        assert_eq!(cells, 80);
        // Its start and its end, the extension whole, on either side of the mark (ADR 0300).
        let (start, end) = status.name.split_once('…').unwrap();
        assert!(
            start.starts_with("%% nnn") && end.ends_with("nn.rs  "),
            "{}",
            status.name
        );
        let (start, end) = (start.len() - "%% ".len(), end.len() - "  ".len());
        assert!(start.abs_diff(end) <= 1, "{}", status.name);
    }

    #[test]
    fn a_middle_cut_keeps_an_extension_longer_than_half_the_room() {
        let mut out = String::from("-- averylongname.markdown");
        keep_middle_from(&mut out, 2, 12);
        assert_eq!(out, "-- a….markdown");
        let mut out = String::from("-- verylongname.tar.gz");
        keep_middle_from(&mut out, 2, 12);
        assert_eq!(out, "-- veryl…ar.gz", "half the room each");
        let mut out = String::from(" .hidden-and-long");
        keep_middle_from(&mut out, 0, 9);
        assert_eq!(out, " .hi…long", "a leading dot is no extension");
        let mut out = String::from(" short.rs");
        keep_middle_from(&mut out, 0, 9);
        assert_eq!(out, " short.rs", "it fits");
    }

    /// A mark at the name's start joins the space before it, and the variation selector after
    /// it is then boxed (`U+E0100`, 7 cells), more than the name alone took: the name is cut as
    /// its span is drawn, so the rest stays in view.
    #[test]
    fn a_name_whose_mark_joins_its_space_is_cut_as_it_is_drawn() {
        let name = format!("\u{1e023}\u{e0100}{}", "n".repeat(200));
        let status = status(&file(&name, 80));
        let modeline = status.modeline();
        assert_eq!(text_cells(&modeline), 80, "{modeline}");
        assert!(
            status.name.starts_with("%% \u{1e023}\u{e0100}n")
                && status.name.contains('…')
                && status.name.ends_with("n  "),
            "{:?}",
            status.name
        );
    }

    #[test]
    fn a_narrow_window_keeps_some_of_the_name_and_cuts_what_follows() {
        let name = "n".repeat(200);
        let status = status(&file(&name, 24));
        assert_eq!(status.name.chars().count(), 3 + MIN_NAME_CELLS + 2);
    }

    #[test]
    fn a_name_is_cut_between_clusters_by_their_cells() {
        let cut = |name: &str, cells: usize| {
            let mut out = String::new();
            push_cut(&mut out, name, cells);
            out
        };
        assert_eq!(cut("abc", 3), "abc", "just fits");
        assert_eq!(cut("abcd", 3), "ab…");
        assert_eq!(cut("日本語", 4), "日…", "a wide character stays whole");
        assert_eq!(cut("e\u{301}e\u{301}e\u{301}", 2), "e\u{301}…");
        assert_eq!(cut("a\nb", 2), "a…", "the escape takes two cells");
        assert_eq!(cut("a\nb", 4), "a\nb");
        assert_eq!(cut("abc", 0), "…");
    }

    #[test]
    fn a_buffer_that_may_hold_secrets_says_no_position_and_no_cursors() {
        let mut editor = Editor::with_buffer(super::super::test_buffers::secret_buffer());
        editor.set_view_size(ViewSize::new(10, 80));
        let id = editor.window().buffer();
        let mut builder = Builder::new(None, crate::display_map::TabWidth::default());
        builder.push(b"KEY=value\n");
        builder.finish();
        editor
            .buffer_mut(id)
            .unwrap()
            .apply_load(builder.snapshot());
        let selection = |cursor| Selection::at(cursor);
        let cursors = vec![selection(1), selection(4)];
        editor.current_mut().0.selections = SelectionSet::from_parts(cursors, 0).unwrap();
        let status = status(&editor);
        assert_eq!(status.state, "secret  Dotenv  UTF-8 LF");
        assert_eq!(status.name, "-- .env  ");
    }

    #[test]
    fn a_file_that_could_not_be_judged_counts_as_secret() {
        let mut buffer = Buffer::visiting(PathBuf::from("/tmp/notes.txt"));
        buffer.judge_unresolved(&[]);
        let editor = Editor::with_buffer(buffer);
        assert_eq!(
            status(&editor).state,
            "Loading 0 MiB  secret  Fundamental  UTF-8 LF"
        );
    }

    #[test]
    fn an_unjudged_file_says_no_position_and_does_not_say_secret() {
        let path = PathBuf::from("/tmp/notes.txt");
        let mut editor = Editor::with_buffer(Buffer::visiting(path.clone()));
        editor.set_view_size(ViewSize::new(10, 80));
        assert_eq!(
            status(&editor).state,
            "Loading 0 MiB  Fundamental  UTF-8 LF"
        );
        let id = editor.window().buffer();
        editor.buffer_mut(id).unwrap().judge_secret(Some(&[path]));
        assert_eq!(
            status(&editor).state,
            "Loading 0 MiB  1:0  Fundamental  UTF-8 LF"
        );
    }

    #[test]
    fn the_echo_area_shows_the_newest_until_the_next_key() {
        let mut editor = editor("");
        assert_eq!(status(&editor).echo, "");
        editor.message("one");
        editor.message("two");
        assert_eq!(status(&editor).echo, "two");
        editor.clear_echo();
        assert_eq!(status(&editor).echo, "");
    }

    #[test]
    fn the_keys_in_progress_come_ahead_of_a_message() {
        let mut editor = editor("");
        editor.message("Saved");
        editor.set_keys_in_progress("C-x-");
        assert_eq!(status(&editor).echo, "C-x-");
        editor.set_keys_in_progress("");
        assert_eq!(status(&editor).echo, "Saved");
    }

    #[test]
    fn a_message_is_there_before_the_first_frame() {
        let mut editor = Editor::default();
        editor.message("No emergency copy can be written if oso crashes");
        assert_eq!(
            status(&editor).echo,
            "No emergency copy can be written if oso crashes"
        );
    }

    proptest! {
        /// The cells of printable ASCII are its bytes, as `text_clusters` counts any text.
        #[test]
        fn text_cells_counts_as_clusters_do(text in "[ -~]{0,40}|\\PC{0,20}|[\\t\\r\\n -~]{0,20}") {
            let clusters: usize = text_clusters(&text, 0).map(|cluster| cluster.cells).sum();
            prop_assert_eq!(text_cells(&text), clusters);
        }

        /// Whatever the name and the width, the warnings come first and whole, and the
        /// name stays within what it was given.
        #[test]
        fn warnings_come_first_and_a_name_never_passes_its_cells(
            name in "[a-z日\u{301}\u{202e}\n]{1,60}",
            columns in 0usize..200,
        ) {
            let mut editor = Editor::with_buffer(Buffer::from_text(name.clone(), "\u{202e}"));
            editor.set_frame_size(FrameSize { rows: 10, columns });
            let status = status(&editor);
            prop_assert_eq!(status.warnings.as_str(), BIDI_WARNING);
            let cells: usize = text_clusters(&status.name, 0).map(|c| c.cells).sum();
            let budget = columns.saturating_sub(BIDI_WARNING.len() + status.state.len() + 5);
            prop_assert!(cells <= 3 + budget.max(MIN_NAME_CELLS) + 2);
        }
    }
}
