//! Keys in a terminal (ADR 0120, Q12): before any keymap, a key the terminal's mode does not
//! keep for oso goes to its program, through the host. Each terminal's mode, and whether a
//! `C-q` waits, is held here, as key-reading state.
//!
//! Must not depend on: `app` or the terminal's thread. What goes to a program waits here, each
//! send bound to the terminal it was meant for, until the host takes it after the event, so that
//! a batch of keys that moves to another window sends nothing to the wrong one. Keys sent to a
//! program are recorded into a keyboard macro as any key is, but input typed at a password
//! prompt drops the recording, and a replay stops before it would type at one (the author's
//! choice, 2026-11-14; ADR 0120, Q17).

use oso_core::buffer::{Buffer, BufferId};
use oso_core::command::Effects;
use oso_core::editor::{Editor, TerminalRequest};
use oso_core::key::KeyPress;
use oso_core::keymap::{Binding, display_keys, is_cancel};

use crate::terminal::route::{self, Input, Route, State, ToProgram};

use super::Dispatcher;

/// What `C-z` says in a session's terminal, which keeps it from Claude Code (ADR 0132, Q7).
const KEPT_C_Z: &str =
    "C-z would suspend Claude Code, and nothing here resumes it; C-q C-z sends it";

impl Dispatcher {
    /// Sends `key` to the selected terminal's program if it is not oso's there. `None` when
    /// no terminal is selected or the key is oso's, for the keymaps to resolve.
    pub(super) fn route_to_terminal(
        &mut self,
        editor: &mut Editor,
        key: KeyPress,
    ) -> Option<Effects> {
        self.take_key_requests(editor);
        let (window, buffer) = editor.current();
        if !buffer.is_terminal() || editor.prompt().is_some() {
            return None;
        }
        let id = window.buffer();
        let session = buffer.hosts_session();
        let float = in_float(editor, id);
        // `C-c` and a key the terminal's keymap does not bind after it send both (ADR 0120). In a
        // session's terminal they send nothing: a `C-c` would interrupt Claude Code or clear
        // its draft (ADR 0132, Q2).
        // A prefix argument before it counts in a session only, where `C-c C-u` gives one
        // (ADR 0132): its global and user `C-c` keys must not apply after it either.
        let pending_c_c =
            self.resolver.pending() == [route::C_C] && (self.prefix.is_none() || session);
        if pending_c_c && !is_cancel(key) && !self.binds_c_c(buffer, float, key) {
            self.resolver.reset();
            self.forget_keys(editor);
            // The echo area no longer shows `C-c-`, which only an input of oso's would clear.
            self.show_keys_in_progress(editor);
            if session {
                let keys = display_keys(&[route::C_C, key]).to_string();
                editor.echo(format!("{keys} is undefined (C-c C-c sends C-c)"));
                self.note_undefined();
            } else if self.send_to_program(editor, id, ToProgram::Keys(vec![route::C_C, key])) {
                self.lossage_sent(key);
            }
            return Some(Effects::default());
        }
        let busy = self.oso_busy(editor);
        let float = in_float(editor, id);
        let state = self.terminal_keys.entry(id).or_default();
        let routed = route::route(
            State {
                oso_busy: busy,
                session,
                float,
                ..*state
            },
            key,
        );
        if routed != Route::Oso {
            state.quoted = false;
        }
        match routed {
            Route::Oso => None,
            Route::Send(keys) => {
                if self.send_to_program(editor, id, ToProgram::Keys(keys)) {
                    self.lossage_sent(key);
                }
                Some(Effects::default())
            }
            Route::SuspendKept => {
                editor.echo(KEPT_C_Z);
                Some(Effects::default())
            }
            Route::LeaveCharMode => {
                state.input = Input::SemiChar;
                Some(Effects {
                    redraw: true,
                    ..Effects::default()
                })
            }
        }
    }

    /// Whether `C-c` and `key` are oso's in the terminal `buffer`: its keymap binds them, or the
    /// floating terminal's while it shows there (ADR 0297), or in a session's, the user's
    /// `[keys.session]` binds them over it, and does not leave them undefined (ADR 0132, step 2).
    fn binds_c_c(&self, buffer: &Buffer, float: bool, key: KeyPress) -> bool {
        let keys = [route::C_C, key];
        let user = buffer
            .hosts_session()
            .then(|| self.keymaps.user_session.lookup(&keys))
            .flatten();
        match user {
            Some(Binding::Undefined) => false,
            Some(_) => true,
            None => {
                self.keymaps.terminal_keys(buffer).lookup(&keys).is_some()
                    || (float && self.keymaps.terminal_float.lookup(&keys).is_some())
            }
        }
    }

    /// Where `key` would go in the selected terminal, said for `describe-key`, which sends
    /// nothing and changes no terminal's state: `None` when the keymaps take it. It asks what
    /// [`Dispatcher::route_to_terminal`] does.
    pub(super) fn terminal_takes(&self, editor: &Editor, key: KeyPress) -> Option<&'static str> {
        const SENT: &str = "is sent to the terminal's program";
        let (window, buffer) = editor.current();
        if !buffer.is_terminal() || editor.prompt().is_some() {
            return None;
        }
        let session = buffer.hosts_session();
        let pending_c_c =
            self.resolver.pending() == [route::C_C] && (self.prefix.is_none() || session);
        let float = in_float(editor, window.buffer());
        if pending_c_c && !is_cancel(key) && !self.binds_c_c(buffer, float, key) {
            return Some(if session {
                "is undefined (C-c C-c sends C-c)"
            } else {
                SENT
            });
        }
        let state = self.terminal_keys.get(&window.buffer()).copied();
        let state = State {
            oso_busy: self.oso_busy(editor),
            session,
            float,
            ..state.unwrap_or_default()
        };
        match route::route(state, key) {
            Route::Oso => None,
            Route::Send(_) => Some(SENT),
            Route::SuspendKept => Some("is kept from the session's program"),
            Route::LeaveCharMode => Some("leaves char mode"),
        }
    }

    /// Whether oso holds the mouse from a terminal's program, as it holds keys from it: a
    /// prompt is open, something of oso's takes every key ([`Dispatcher::oso_busy`]), as
    /// `describe-key` reading does, or input waits for `!` or an undo ([`holds_input`]). The
    /// app adds a composition.
    pub(crate) fn holds_the_mouse(&self, editor: &Editor) -> bool {
        editor.isearch().is_some() || self.holds_the_mouse_but_for_isearch(editor)
    }

    /// Whether isearch alone holds the mouse, so that a click ends the search, as a key it does
    /// not bind does, and then does what it would have (ADR 0183).
    pub(crate) fn click_ends_isearch(&self, editor: &Editor) -> bool {
        editor.isearch().is_some() && !self.holds_the_mouse_but_for_isearch(editor)
    }

    fn holds_the_mouse_but_for_isearch(&self, editor: &Editor) -> bool {
        editor.prompt().is_some()
            || self.busy_but_for_isearch(editor)
            || self.describing()
            || super::holds_input(editor)
    }

    /// Something of oso's is open that takes every key: a key sequence or a prefix argument in
    /// progress, the clipboard awaited, a menu, isearch, a jump or a query-replace.
    pub(super) fn oso_busy(&self, editor: &Editor) -> bool {
        editor.isearch().is_some() || self.busy_but_for_isearch(editor)
    }

    fn busy_but_for_isearch(&self, editor: &Editor) -> bool {
        self.waiting.is_some() || self.busy_but_for_a_wait(editor)
    }

    fn busy_but_for_a_wait(&self, editor: &Editor) -> bool {
        !self.resolver.pending().is_empty()
            || self.prefix.is_some()
            || self.menus.is_open()
            || editor.jump().is_some()
            || editor.replace().is_some()
    }

    /// [`Self::oso_busy`], but not while only the clipboard is awaited, which reads no key: those
    /// typed meanwhile wait, and then go where they would have.
    pub(super) fn reads_a_sequence(&self, editor: &Editor) -> bool {
        editor.isearch().is_some() || self.busy_but_for_a_wait(editor)
    }

    /// Sends `text`, an input method's commit or a key's several characters, to the selected
    /// terminal's program, as a key would go: not while something of oso's is open. Control
    /// characters but tab are dropped, as a paste drops them,
    /// so typed text never carries a sequence of its own. Returns whether it went there; the
    /// caller has held it while `!`, an undo or a macro's replay runs, as it holds keys.
    pub(super) fn text_to_terminal(&mut self, editor: &mut Editor, text: &str) -> bool {
        self.take_key_requests(editor);
        let (window, buffer) = editor.current();
        if !buffer.is_terminal() || editor.prompt().is_some() || self.oso_busy(editor) {
            return false;
        }
        let id = window.buffer();
        self.terminal_keys.entry(id).or_default().quoted = false;
        let clean: String = text
            .chars()
            .filter(|c| *c == '\t' || !c.is_control())
            .collect();
        if !clean.is_empty() {
            self.send_to_program(editor, id, ToProgram::Text(clean));
        }
        true
    }

    /// Binds what commands asked of the selected terminal to it, at once: `C-q` and `C-c M-d`
    /// change how the very next key is read, from the same batch of the dev socket or a
    /// macro's replay, and keys or a paste go to the terminal the command ran in, whatever is
    /// selected when the host acts. Starting a terminal, and a restart, stay for the host.
    pub(super) fn take_key_requests(&mut self, editor: &mut Editor) {
        let requests = editor.take_terminal_requests();
        if requests.is_empty() {
            return;
        }
        let selected = editor.window().buffer();
        for request in requests {
            match request {
                TerminalRequest::QuoteNext => self.quote_next(selected),
                TerminalRequest::ToggleCharMode => self.toggle_char_mode(selected),
                TerminalRequest::Keys(keys) => {
                    self.send_to_program(editor, selected, ToProgram::Keys(keys));
                }
                TerminalRequest::Paste { text } => {
                    self.send_to_program(editor, selected, ToProgram::Paste(text));
                }
                TerminalRequest::PasteLines => {
                    self.send_to_program(editor, selected, ToProgram::PasteLines);
                }
                TerminalRequest::Open { .. }
                | TerminalRequest::RestartAsks
                | TerminalRequest::Restart
                | TerminalRequest::Float(_)
                | TerminalRequest::CopyMode { .. }
                | TerminalRequest::LeaveCopyMode { .. }
                | TerminalRequest::OpenLink
                | TerminalRequest::CopyLink
                | TerminalRequest::WaitedDone { .. }
                | TerminalRequest::WaitedGivenUp { .. } => {
                    self.macros.host_asked = true;
                    editor.request_terminal(request);
                }
            }
        }
    }

    /// Queues `send` for the terminal `id`'s program. Every send goes through here: a replay
    /// stops before it reaches a terminal whose program reads a password, and a recording
    /// notes the terminal (ADR 0120, Q17). Returns whether it was queued.
    fn send_to_program(&mut self, editor: &mut Editor, id: BufferId, send: ToProgram) -> bool {
        if self.replay_meets_a_password(editor, id) {
            return false;
        }
        self.macro_typed_into(editor, id);
        self.terminal_sends.push((id, send));
        true
    }

    /// Queues `keys` for the terminal `id`'s program, as keys typed there go: a replay stops
    /// before a password prompt and a recording notes the terminal. For the key that left copy
    /// mode (ADR 0203), sent once its terminal shows again. Returns whether they were queued.
    pub(crate) fn send_keys_to(
        &mut self,
        editor: &mut Editor,
        id: BufferId,
        keys: Vec<KeyPress>,
    ) -> bool {
        self.send_to_program(editor, id, ToProgram::Keys(keys))
    }

    /// What waits to go to terminals' programs, each with its terminal, oldest first. What
    /// commands asked is bound to the selected terminal first. The host acts on the rest of
    /// what they asked from here on.
    pub fn take_terminal_sends(&mut self, editor: &mut Editor) -> Vec<(BufferId, ToProgram)> {
        self.take_key_requests(editor);
        self.macros.host_asked = false;
        std::mem::take(&mut self.terminal_sends)
    }

    /// Whether a command asked the host for something that changes where keys go, which it
    /// has not taken yet: a replay goes on only once it has (ADR 0202).
    pub fn host_asked(&self) -> bool {
        self.macros.host_asked
    }

    /// How the terminal `buffer` reads keys.
    pub fn terminal_input(&self, buffer: BufferId) -> Input {
        self.terminal_keys
            .get(&buffer)
            .map_or(Input::SemiChar, |state| state.input)
    }

    /// Switches the terminal `buffer` between semi-char and char mode (`C-c M-d`).
    pub fn toggle_char_mode(&mut self, buffer: BufferId) {
        let state = self.terminal_keys.entry(buffer).or_default();
        state.input = match state.input {
            Input::SemiChar => Input::Char,
            Input::Char => Input::SemiChar,
        };
    }

    /// Sends the next key in the terminal `buffer` to its program as it is (`C-q`).
    pub fn quote_next(&mut self, buffer: BufferId) {
        self.terminal_keys.entry(buffer).or_default().quoted = true;
    }

    /// Forgets the key state of terminals that are gone.
    pub fn forget_terminals(&mut self, mut alive: impl FnMut(BufferId) -> bool) {
        self.terminal_keys.retain(|id, _| alive(*id));
        self.terminal_sends.retain(|(id, _)| alive(*id));
    }
}

/// Whether the terminal `id` shows in the floating terminal, which is selected (ADR 0202).
fn in_float(editor: &Editor, id: BufferId) -> bool {
    editor.buffer_float() == Some(id) && editor.buffer_float_layout().is_some()
}
