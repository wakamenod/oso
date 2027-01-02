//! Terminals in the app (ADR 0120): what commands and keys ask of them, starting one, the
//! snapshots their threads send, at most one per terminal per frame, the size each PTY takes,
//! and the focus its program is told. Nothing here reads the PTY, parses or blocks: a
//! terminal's thread does that, and the shell is found on a thread of its own.
//!
//! Must not depend on: how a frame is drawn, beyond the size of a cell.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use oso_core::buffer::{Buffer, BufferId};
use oso_core::editor::TerminalRequest;
use oso_platform::process::pty::Size;
use oso_render::GridStyle;

use super::App;
use crate::dispatch::TerminalSend;
use crate::sessions::send::Ink;
use crate::sessions::spaces::AreaSide;
use crate::terminal::colors;
use crate::terminal::hosted::{self, Terminals};

mod adopt;
pub(super) use adopt::Coming;
pub(crate) mod carry;
pub(crate) mod copy;
#[cfg(feature = "dev")]
mod dev_state;
pub(crate) mod edit;
pub(crate) mod float;
mod ime;
mod input;
pub(crate) mod links;
mod mouse;
mod snapshots;
mod start;
mod waits;
mod wheel;

/// How often terminals no window shows are looked at, for their end and their title.
const HIDDEN_PACE: Duration = Duration::from_millis(250);

/// The name of a terminal's buffer; others are `*terminal*<2>` and on.
const NAME: &str = "*terminal*";

/// The terminals the app hosts, and what they share.
pub(super) struct Host {
    pub(super) map: Terminals,
    /// Each theme's colours for a terminal, by the renderer's index: made once.
    pub(super) palettes: Vec<oso_render::theme::TerminalPalette>,
    /// Whether oso's window has the keyboard's focus, for the programs that ask (mode 1004).
    pub(super) focused: bool,
    /// When terminals no window shows are looked at next, while one has sent something.
    pub(super) hidden_due: Option<Instant>,
    /// The mouse, as presses, drags and reports follow it (step 4b-2).
    pub(super) pointer: mouse::Pointing,
    /// The machine's name, read once, which tells a program's directory on it from one on
    /// another machine (ADR 0141).
    pub(super) host_name: Option<String>,
    /// Where the floating terminal shows, for the instance and over a restart (ADR 0202).
    pub(super) float_at: float::FloatAt,
    /// Each side's window ``C-M-` `` split below the tiled area for a floating terminal, and the
    /// window selected before it, while it may show it (ADR 0202, ADR 0297).
    pub(super) float_window:
        HashMap<AreaSide, (oso_core::window::WindowId, oso_core::window::WindowId)>,
    /// Each side's floating terminal shown last, which the prompt lists first (ADR 0297).
    pub(super) float_last: HashMap<AreaSide, BufferId>,
    /// The side each floating terminal belongs to (ADR 0297, Q3).
    pub(super) float_sides: HashMap<BufferId, AreaSide>,
    /// The side in front when the prompt's list was made, until another is.
    pub(super) float_front: Option<AreaSide>,
    /// The floating terminals a restart carried whose side is not known yet, by the key the
    /// state gave, none in a state from before; and each side's shown last, by the side's key
    /// and the buffer's name (ADR 0297).
    pub(super) float_carried: HashMap<BufferId, Option<String>>,
    pub(super) float_lasts_carried: Vec<(String, String)>,
    /// Where the floating terminal picked in the prompt a key opened shows (ADR 0297).
    pub(super) float_asking: Option<float::Asking>,
    /// The prompt whose rows of floating terminals were made as it opened, while it is open.
    pub(super) float_listed: Option<oso_core::minibuffer::PromptId>,
    /// The terminals in copy mode and their copies (ADR 0203).
    pub(super) copies: copy::Copies,
    /// The looks for a `file:` link's file under way (`links`).
    pub(super) link_looks: links::Looks,
    /// Where programs in the terminals ask oso to open files (ADR 0394).
    pub(super) edit_socket: edit::Socket,
    /// The files that programs in them wait for.
    waits: Vec<waits::Wait>,
    /// The terminals whose program the person gave up, until they type there again: its next file
    /// opens unseen.
    gave_up: Vec<BufferId>,
}

impl Host {
    pub(super) fn new() -> Host {
        Host {
            map: Terminals::default(),
            palettes: oso_render::theme::sources()
                .iter()
                .map(oso_render::theme::Source::terminal_palette)
                .collect(),
            focused: true,
            hidden_due: None,
            pointer: mouse::Pointing::default(),
            host_name: oso_platform::host::name(),
            float_at: float::FloatAt::default(),
            float_window: HashMap::new(),
            float_last: HashMap::new(),
            float_sides: HashMap::new(),
            float_front: None,
            float_carried: HashMap::new(),
            float_lasts_carried: Vec::new(),
            float_asking: None,
            float_listed: None,
            copies: copy::Copies::default(),
            link_looks: links::Looks::default(),
            edit_socket: edit::Socket::default(),
            waits: Vec::new(),
            gave_up: Vec::new(),
        }
    }
}

impl App {
    /// After each event: carries out what commands and keys asked of terminals, drops the
    /// terminals of buffers that are gone, and keeps each one's size, focus and modeline.
    pub(super) fn sync_terminals(&mut self) {
        // What commands asked is bound to the terminal it was asked in first; only starting
        // one, and a restart, are left in the editor.
        let sends = self.dispatcher.take_terminal_sends(&mut self.editor);
        for request in self.editor.take_terminal_requests() {
            match request {
                TerminalRequest::Open { new } => self.open_terminal(new),
                TerminalRequest::RestartAsks => self.restart_asks(),
                TerminalRequest::Restart => self.restart_asked_for(),
                TerminalRequest::Float(ask) => self.float_asked(ask),
                TerminalRequest::CopyMode { at } => self.copy_asked(at),
                TerminalRequest::LeaveCopyMode { keys } => self.copy_left(keys),
                TerminalRequest::OpenLink => self.link_asked(true),
                TerminalRequest::CopyLink => self.link_asked(false),
                TerminalRequest::WaitedDone { buffer } => self.waited_done(buffer),
                TerminalRequest::WaitedGivenUp { buffer } => self.waited_given_up(buffer),
                _ => {}
            }
        }
        self.sync_waits();
        self.sync_copies();
        self.resolve_carried_floats();
        self.float_side_changed();
        self.forget_float_window();
        self.forget_float_asking();
        self.renew_floats_listed();
        for (buffer, send) in sends {
            self.terminal_send(buffer, send);
        }
        if self.terminals.map.is_empty() {
            return;
        }
        self.drop_unasked_pastes();
        let editor = &self.editor;
        let gone = self.terminals.map.retain(|id| editor.buffer(id).is_some());
        if !gone.is_empty() {
            // A session whose buffer went is archived before its terminal is hung up (ADR 0121).
            let buffers: Vec<BufferId> = gone.iter().map(|(id, _)| *id).collect();
            self.archive_killed_sessions(&buffers);
            let floats = gone.iter().any(|(_, hosted)| hosted.float);
            // Dropping each handle hangs it up; its thread finishes on its own.
            drop(gone);
            // A floating terminal's killed, as `C-x k` kills one, leaves the prompt's list.
            if floats {
                self.list_floats();
            }
        }
        let editor = &self.editor;
        self.dispatcher
            .forget_terminals(|id| editor.buffer(id).is_some());
        self.note_terminal_selected();
        self.lend_review_ask_size();
        self.size_terminals();
        self.focus_terminals();
        self.want_pointer_motion();
        if self.note_terminals() {
            self.request_redraw();
        }
    }

    pub(super) fn terminal_send(&mut self, buffer: BufferId, send: TerminalSend) {
        // Sent from its copy, as a session's command does: copy mode is left first (ADR 0268).
        self.leave_copy_of(buffer);
        // What is typed or pasted into a terminal clears its selection.
        self.clear_terminal_selection(buffer);
        // And the program asks for their files again at once (ADR 0394).
        self.terminals.gave_up.retain(|gave_up| *gave_up != buffer);
        // And is typed text at its prompt, for the floating terminal's `cd` (ADR 0202).
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.prompt.sent();
            // Keys and an input method's text are the person's input, which lets the
            // program's clipboard writes reach the OS clipboard for a moment (ADR 0120, Q8).
            if matches!(send, TerminalSend::Keys(_) | TerminalSend::Text(_)) {
                hosted.program_copy.person_input(Instant::now());
                // A link shown before the key is shown again before a click opens it.
                hosted.link_shown = None;
            }
        }
        // Typed while the shell is found: it goes once the terminal starts.
        if let Some(hosted) = self.terminals.map.get_mut(buffer)
            && hosted.terminal.is_none()
            && hosted.ended.is_none()
        {
            if !hosted.wait(send) {
                self.editor
                    .message("The terminal is starting; input dropped");
            }
            return;
        }
        match send {
            TerminalSend::Keys(keys) => self.send_keys(buffer, &keys),
            TerminalSend::Text(text) => self.send_text(buffer, &text),
            TerminalSend::Paste(text) => {
                self.paste(buffer, text);
            }
            TerminalSend::PasteLines => {
                let text = self
                    .terminals
                    .map
                    .get_mut(buffer)
                    .and_then(|hosted| hosted.pending_paste.take());
                if let Some((_, text)) = text {
                    self.send_paste(buffer, text, true);
                }
            }
        }
    }

    /// Drops a paste of lines whose question closed without a yes: a later
    /// `terminal-paste-lines` never pastes it unasked.
    fn drop_unasked_pastes(&mut self) {
        let prompts = self.editor.prompts();
        for (_, hosted) in self.terminals.map.iter_mut() {
            if hosted
                .pending_paste
                .as_ref()
                .is_some_and(|(asked, _)| !prompts.iter().any(|prompt| prompt.id() == *asked))
            {
                hosted.pending_paste = None;
            }
        }
    }

    /// The window selected now owns its terminal's size (ADR 0120), and a size lent to it
    /// becomes its own by the selection (ADR 0169): the floating terminal's float while it
    /// shows (ADR 0202).
    fn note_terminal_selected(&mut self) {
        let (window, buffer) = self.selected_view();
        if self
            .terminals
            .map
            .get(buffer)
            .is_some_and(|hosted| hosted.owner != Some(window) || hosted.lent_from.is_some())
        {
            self.terminals.map.selected(buffer, window);
        }
        if let Some(hosted) = self.terminals.map.get_mut(buffer) {
            hosted.used = Some(std::time::SystemTime::now());
        }
    }

    /// The window keys go to and the buffer it shows, for a terminal's size and focus: the
    /// floating terminal's float while it shows (ADR 0202), else the tiled window selected,
    /// also beneath a prompt.
    pub(super) fn selected_view(&self) -> (oso_core::window::WindowId, BufferId) {
        self.float_shown().unwrap_or_else(|| {
            let window = self.editor.tiled().0;
            (window.id(), window.buffer())
        })
    }

    /// Where `window`'s text is: a tiled window's text area, or the floating terminal's float's
    /// text while it shows (ADR 0202).
    pub(super) fn terminal_text(
        &self,
        window: oso_core::window::WindowId,
    ) -> Option<oso_core::frame::CellRect> {
        match self.editor.frame().regions(window) {
            Some(regions) => Some(regions.text),
            None => {
                self.float_shown().filter(|(shown, _)| *shown == window)?;
                Some(self.editor.buffer_float_layout()?.inner)
            }
        }
    }

    /// The size, in cells and pixels, of `window`'s text: a tiled window's, or the floating
    /// terminal's float's while it shows (ADR 0202).
    pub(super) fn window_size(&self, window: oso_core::window::WindowId) -> Option<Size> {
        let text = self.terminal_text(window)?;
        let metrics = self.view.as_ref()?.render_state.cell_metrics();
        let cells = |n: usize| u16::try_from(n).unwrap_or(u16::MAX);
        // Whole pixels, as the grid has them; past `u16` the size only says less.
        let pixels = |n: usize, cell: f32| {
            let n = u16::try_from(n).unwrap_or(u16::MAX);
            let total = (f32::from(n) * cell).round();
            if total >= f32::from(u16::MAX) {
                u16::MAX
            } else if total > 0.0 {
                // In range and whole: the cast loses nothing.
                #[expect(
                    clippy::cast_possible_truncation,
                    clippy::cast_sign_loss,
                    reason = "checked above"
                )]
                let total = total as u16;
                total
            } else {
                0
            }
        };
        Some(Size {
            rows: cells(text.rows),
            columns: cells(text.columns),
            width: pixels(text.columns, metrics.width),
            height: pixels(text.rows, metrics.height),
        })
    }

    /// Gives each PTY the size of the window that owns it, when that changed: the last that
    /// selected it, or the review layout's window below the slot it was lent to (ADR 0169). One whose program is under
    /// the debugger draws at it, and the program may be told later (ADR 0371).
    pub(in crate::app) fn size_terminals(&mut self) {
        let sizes: Vec<(BufferId, Size, bool)> = self
            .terminals
            .map
            .iter()
            .filter_map(|(id, hosted)| {
                let window = hosted.owner?;
                // A window gone, or showing another buffer, leaves the size as it was.
                let shows = window_shows(&self.editor, Some(window), id);
                let size = shows.then(|| self.window_size(window))??;
                (hosted.sized != Some(size) || hosted.untold)
                    .then(|| (id, size, self.debug_tells_size(id)))
            })
            .collect();
        for (id, size, tells) in sizes {
            if let Some(hosted) = self.terminals.map.get_mut(id) {
                if tells {
                    hosted.resize(size);
                } else {
                    hosted.resize_untold(size);
                }
            }
        }
    }

    /// Tells each program whether its terminal has the focus: shown in the selected window, or
    /// the floating terminal's float (ADR 0202), with oso's window focused (mode 1004; the
    /// terminal's thread sends only when asked).
    fn focus_terminals(&mut self) {
        let selected = (self.editor.prompt().is_none() && self.terminals.focused)
            .then(|| self.selected_view().1);
        for (id, hosted) in self.terminals.map.iter_mut() {
            let focused = selected == Some(id);
            if hosted.focused != Some(focused)
                && let Some(terminal) = &hosted.terminal
            {
                terminal.set_focused(focused);
                hosted.focused = Some(focused);
            }
        }
    }

    /// A terminal started over in its buffer runs another program: what the last left, a
    /// password prompt and the agent's leave to read, is taken back (ADR 0120, Q16, Q17).
    pub(super) fn terminal_restarted(&mut self, buffer: BufferId) {
        self.editor.set_agent_reads(buffer, false);
        if self.editor.buffer(buffer).is_some_and(reads_a_password) {
            self.editor.set_echo_off(buffer, false);
            self.secret_changed();
        }
    }

    /// The rows of the terminal `buffer`'s screen that `ask` names, as the UI keeps them, for
    /// the agent channel's `text`, which checks first that the person let agents read it and
    /// that its program reads no password (ADR 0120, Q16, Q17). Only those rows are copied, up
    /// to the budget.
    pub(super) fn terminal_screen(
        &self,
        buffer: BufferId,
        ask: crate::channel::text::ScreenAsk,
    ) -> Option<crate::channel::text::TerminalScreen> {
        let hosted = self.terminals.map.get(buffer)?;
        let grid = &hosted.grid;
        let row_count = grid.row_count();
        let end = ask.start_row.saturating_add(ask.rows).min(row_count);
        let start_row = ask.start_row.min(end);
        let (mut rows, mut wraps, mut truncated) = (Vec::new(), Vec::new(), false);
        let mut budget = ask.budget;
        for row in start_row..end {
            let text = grid.row_text(row).unwrap_or_default();
            if text.len() > budget {
                truncated = true;
                break;
            }
            budget -= text.len();
            rows.push(text);
            wraps.push(grid.row_wraps(row));
        }
        Some(crate::channel::text::TerminalScreen {
            row_count,
            start_row,
            rows,
            wraps,
            truncated,
            history: grid.history(),
            scrolled: grid.scrolled(),
        })
    }

    /// Whether the terminal `buffer`'s view is scrolled back: its rows show its history, not
    /// what its program draws at the bottom, as Claude Code's input box (ADR 0248).
    pub(in crate::app) fn scrolled_back(&self, buffer: BufferId) -> bool {
        (self.terminals.map.get(buffer)).is_some_and(|hosted| hosted.grid.scrolled() > 0)
    }

    /// The rows of the terminal `buffer` as the UI has them, each with each character's ink,
    /// for reading Claude Code's input box (ADR 0248).
    pub(in crate::app) fn drawn_of(
        &self,
        buffer: BufferId,
    ) -> Option<(Vec<String>, Vec<Vec<Ink>>)> {
        let hosted = self.terminals.map.get(buffer)?;
        let ink = |style: &GridStyle| Ink {
            dim: style.contains(GridStyle::DIM),
            inverse: style.contains(GridStyle::INVERSE),
        };
        Some(
            (hosted.grid.row_texts_styled().into_iter())
                .map(|(text, styles)| (text, styles.iter().map(ink).collect()))
                .unzip(),
        )
    }

    /// Puts each terminal's mode, end and title in its modeline, when one of them changed.
    /// Returns whether a note changed, which the frame being drawn already shows.
    pub(in crate::app) fn note_terminals(&mut self) -> bool {
        let mut changed = false;
        let ids: Vec<BufferId> = self.terminals.map.iter().map(|(id, _)| id).collect();
        for id in ids {
            let input = self.dispatcher.terminal_input(id);
            let buffer = self.editor.buffer(id);
            let marks = hosted::Marks {
                input,
                secret: buffer.is_some_and(reads_a_password),
                agent_reads: buffer.is_some_and(Buffer::agent_reads),
            };
            let Some(hosted) = self.terminals.map.get_mut(id) else {
                continue;
            };
            if !hosted.note_stale && hosted.noted == marks {
                continue;
            }
            hosted.note_stale = false;
            hosted.noted = marks;
            let note = hosted.note_text(marks);
            if note != hosted.note {
                hosted.note.clone_from(&note);
                self.editor.set_mode_note(id, note);
                changed = true;
            }
        }
        changed
    }
}

/// Theme `index`'s colours as a terminal's engine takes them.
fn palette_of(palettes: &[oso_render::theme::TerminalPalette], index: usize) -> oso_term::Palette {
    let theme = palettes
        .get(index)
        .or_else(|| palettes.first())
        .copied()
        .unwrap_or(colors::FALLBACK);
    colors::palette(&theme)
}

/// After a switch to theme `index`: each terminal answers colour queries from it.
pub(super) fn retheme(
    terminals: &Terminals,
    palettes: &[oso_render::theme::TerminalPalette],
    index: usize,
) {
    let palette = palette_of(palettes, index);
    for (_, hosted) in terminals.iter() {
        if let Some(terminal) = &hosted.terminal {
            terminal.set_palette(palette);
        }
    }
}

/// Whether `buffer` is a terminal whose program reads a password (ADR 0120, Q17).
pub(crate) fn reads_a_password(buffer: &Buffer) -> bool {
    buffer.verdict() == oso_core::buffer::Verdict::EchoOff
}

impl App {
    /// Before the event loop waits: what a restart of terminals waits for, which goes on or
    /// gives up once its moment came (ADR 0120, step 11; ADR 0133).
    pub(super) fn handover_due(&mut self) {
        self.carried_terminals_due();
        self.coming_terminals_due();
    }

    /// When the event loop wakes for a restart of terminals.
    pub(super) fn handover_deadline(&self) -> Option<Instant> {
        [
            self.carried_terminals_deadline(),
            self.coming_terminals_deadline(),
        ]
        .into_iter()
        .flatten()
        .min()
    }
}

/// Whether `window` is one of the editor's and shows `buffer`: the window owning a terminal's
/// size sizes it only then.
pub(in crate::app) fn window_shows(
    editor: &oso_core::editor::Editor,
    window: Option<oso_core::window::WindowId>,
    buffer: BufferId,
) -> bool {
    (window.and_then(|window| editor.window_by_id(window)))
        .is_some_and(|window| window.buffer() == buffer)
}
