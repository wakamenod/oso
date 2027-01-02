//! The keymaps a dispatcher holds, and which of them are active at a moment: a prefix
//! argument's, the layer `C-x TAB` opens, a prompt's, a web page's find's prompt's (ADR 0206),
//! a completion's, a review comment's
//! draft's or a question's, a jump's, isearch's, the `lsp` minor mode's in a buffer a language
//! server follows, a mode's, a session's terminal's with the user's `[keys.session]` over it,
//! the user's and the global one (ADR 0034, ADR 0072, ADR 0076, ADR 0082, ADR 0108, ADR 0115,
//! ADR 0116, ADR 0121, ADR 0122, ADR 0132, ADR 0138).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.
//!
//! The default keymaps come from `bindings`, the major modes' in `modes`. The user's keymap
//! from the configuration goes in here too, once no prefix key waits for the one before
//! (`user`).

use oso_core::buffer::{Buffer, Mode, ServerMark};
use oso_core::command::{CommandId, Prefix, Registry};
use oso_core::editor::Editor;
use oso_core::frame::FloatFamily;
use oso_core::key::KeyPress;
use oso_core::keymap::{Binding, CANCEL, Keymap, Layers, is_cancel};
use oso_core::minibuffer::{Kind, Prompt, PromptId};

use crate::bindings;

use super::session_help::SessionHelp;

mod jumps;
mod modes;
mod user;

use jumps::JumpKeys;
use modes::Modes;

/// Every keymap a dispatcher holds.
pub(super) struct Keymaps {
    pub(super) global: Keymap,
    /// The user's keys from the configuration, just above the global ones (ADR 0108). Empty
    /// without any, and then not a layer.
    pub(super) user: Keymap,
    /// Active while the prefix argument reads digits, and a minus sign. They come
    /// first among the minor modes, as what is being typed is for them.
    pub(super) prefix: [Keymap; 2],
    /// `M--` and `M-0` on a prefix argument already begun, below the two above (ADR 0324).
    pub(super) begun: Keymap,
    /// The commands that zoom the frame's text, whose keys of one press run whatever is open.
    pub(super) zooms: Vec<CommandId>,
    /// The keys of a prompt that reads an answer, above the global ones (ADR 0072).
    pub(super) minibuffer: Keymap,
    /// The keys of a question, in place of the global ones.
    pub(super) question: Keymap,
    /// The keys of a question with keys of its own, in place of the global ones.
    keyed: Keymap,
    /// The keys of a prompt that completes, with the minibuffer's, above the global ones
    /// (ADR 0076).
    pub(super) completing: Keymap,
    /// The keys of a review comment's draft, above the global ones (ADR 0122).
    pub(super) draft: Keymap,
    /// The keys of a date prompt, with the minibuffer's, above the global ones (ADR 0193).
    pub(super) date: Keymap,
    /// The keys of a search under way, in place of the others (ADR 0082).
    pub(super) isearch: Keymap,
    /// The keys of a jump under way, in place of the others, isearch's too (ADR 0116).
    pub(super) jump: Keymap,
    /// The answers of a query-replace under way, in place of the others (ADR 0113).
    pub(super) replace: Keymap,
    /// The keys of a page's link hints while they are up, in place of the others (ADR 0206,
    /// B4b), and whether they are.
    pub(super) hints: Keymap,
    pub(super) hinting: bool,
    /// The keys of a page's find's prompt (ADR 0206, "Find in a page") and of the one that narrows
    /// the list of the open pages (ADR 0253, as amended on 2026-12-28), each with the minibuffer's,
    /// above the global ones; and either prompt, while it is open.
    page_prompts: [Keymap; 2],
    pub(super) finding: Option<PromptId>,
    pub(super) narrowing: Option<PromptId>,
    /// The keys of a PDF's search's prompt, with the minibuffer's, above the global ones
    /// (ADR 0231, step 6b), and the prompt, while it is open.
    pub(super) pdf_search: Keymap,
    pub(super) pdf_searching: Option<PromptId>,
    /// The keys of the layer `C-x TAB` opens, first while it is open (ADR 0115).
    pub(super) rigid: Keymap,
    /// The commands the layer runs rather than closes for.
    pub(super) rigid_commands: Vec<CommandId>,
    /// The completion popup's keys while it is open, in the place of `C-x TAB`'s (ADR 0138,
    /// step 9), and those of a snippet being filled in, in that place too (ADR 0379).
    pub(super) popup: [Keymap; 2],
    /// The commands the popup stays open for: its own, and typing. Then its own alone, which keep
    /// its preview; any other of the person's commits it (ADR 0238).
    pub(super) popup_commands: [Vec<CommandId>; 2],
    /// `self-insert-command`, the person's typing of which may complete by itself (step 9b).
    pub(super) self_insert: Option<CommandId>,
    /// `keyboard-quit`, which stops a rename waiting for its server (step 14, Q7).
    pub(super) keyboard_quit: Option<CommandId>,
    /// The keys of a server's description at point, in the layer's place while it shows
    /// (ADR 0138, Hover), and the commands it runs rather than closes for.
    pub(super) hover: Keymap,
    pub(super) hover_commands: Vec<CommandId>,
    /// The keys of a float that shows a buffer, below its mode's, in place of the others while
    /// it shows (ADR 0193).
    pub(super) buffer_float: Keymap,
    /// The keys of a float of text to read, above its mode's and with the user's and the global
    /// ones under them (ADR 0193).
    pub(super) reading_float: Keymap,
    /// The picture viewer's keys, above image-mode's, while its float shows (ADR 0325).
    pub(super) picture_float: Keymap,
    /// The floating terminal's keys, below its terminal's, in the same place while it shows
    /// (ADR 0202).
    pub(super) terminal_float: Keymap,
    /// A page's float's keys, as the calendar's (ADR 0253), below its page's, in the same place
    /// while it shows.
    pub(super) page_float: Keymap,
    /// The user's keys from `[keys.session]`, above `session` in a session's terminal
    /// (ADR 0132, step 2). Empty without any, and then not a layer.
    pub(super) user_session: Keymap,
    /// Session mode's keys alone, as the minor mode's of a session's terminal's copy, over copy
    /// mode's (ADR 0268, step 2).
    pub(super) copy_session: Keymap,
    /// The `lsp` minor mode's keys, above the major mode's in a buffer a language server
    /// follows (ADR 0138, Keys in buffers a server follows).
    pub(super) lsp: Keymap,
    /// smerge-mode's keys, alone and over the `lsp` layer's, in a buffer that shows its
    /// conflicts (ADR 0335).
    pub(super) smerge: [Keymap; 2],
    /// `M-.` and `M-?` in a version of a file shown read-only, as a review's side, which no
    /// server follows, so that they say why (ADR 0321).
    pub(super) version: Keymap,
    /// The keys through the jumps that the selected window keeps (ADR 0088).
    jumps: JumpKeys,
    /// Every major mode's keymap.
    modes: Modes,
    /// What `session-help` says: session mode's keys, from its keymap (ADR 0132).
    pub(super) session_help: SessionHelp,
}

impl Keymaps {
    /// The default keymaps over the commands in `registry`, with `global` as the global keymap
    /// and no user keys.
    pub(super) fn new(registry: &Registry, global: Keymap) -> Self {
        let [digits, minus, begun] = bindings::prefix_keymaps(registry);
        let [minibuffer, question, completing, draft, date, keyed] =
            bindings::prompt_keymaps(registry);
        let modes = Modes::new(registry);
        let (popup, popup_commands) = bindings::popup_keymap(registry);
        let [lsp, version] = bindings::lsp_keymaps(registry);
        Self {
            global,
            user: Keymap::new(),
            prefix: [digits, minus],
            begun,
            zooms: (bindings::text_size::COMMANDS.iter())
                .filter_map(|name| registry.lookup(name))
                .collect(),
            minibuffer,
            question,
            keyed,
            completing,
            draft,
            date,
            isearch: bindings::isearch_keymap(registry),
            jump: bindings::jump_keymap(registry),
            replace: bindings::replace_keymap(registry),
            hints: bindings::hints_keymap(registry),
            hinting: false,
            page_prompts: [
                bindings::page_find_keymap(registry),
                bindings::page_narrow_keymap(registry),
            ],
            finding: None,
            narrowing: None,
            pdf_search: bindings::images::pdf_search_keymap(registry),
            pdf_searching: None,
            rigid: bindings::rigid_keymap(registry),
            rigid_commands: bindings::rigid_commands(registry),
            popup: [popup, bindings::snippet_keymap(registry)],
            popup_commands,
            self_insert: registry.lookup("self-insert-command"),
            keyboard_quit: registry.lookup("keyboard-quit"),
            hover: bindings::hover_keymap(registry),
            hover_commands: bindings::hover_commands(registry),
            buffer_float: bindings::buffer_float_keymap(registry),
            reading_float: bindings::buffer_float::reading_float_keymap(registry),
            picture_float: bindings::picture_float_keymap(registry),
            terminal_float: bindings::terminal_float_keymap(registry),
            page_float: bindings::browser::page_float_keymap(registry),
            session_help: SessionHelp::new(modes.session(), registry),
            modes,
            user_session: Keymap::new(),
            copy_session: bindings::agent_sessions::copy_session_keymap(registry),
            lsp,
            smerge: bindings::smerge_keymaps(registry),
            version,
            jumps: JumpKeys::new(registry),
        }
    }

    /// Every keymap, active or not, the major modes' last. Each field is named here, so that a
    /// keymap added to the struct cannot be left out of what `M-x` judges commands by.
    pub(super) fn all(&self) -> impl Iterator<Item = &Keymap> {
        let Self {
            global,
            user,
            prefix: [digits, minus],
            begun,
            zooms: _,
            minibuffer,
            question,
            keyed,
            completing,
            draft,
            date,
            isearch,
            jump,
            replace,
            hints,
            hinting: _,
            page_prompts: [page_find, page_narrow],
            finding: _,
            narrowing: _,
            pdf_search,
            pdf_searching: _,
            rigid,
            rigid_commands: _,
            popup,
            popup_commands: _,
            self_insert: _,
            keyboard_quit: _,
            hover,
            hover_commands: _,
            buffer_float,
            reading_float,
            picture_float,
            terminal_float,
            page_float,
            user_session,
            copy_session,
            lsp,
            smerge,
            version,
            jumps,
            modes,
            session_help: _,
        } = self;
        [
            global,
            user,
            digits,
            minus,
            begun,
            minibuffer,
            question,
            keyed,
            completing,
            draft,
            date,
            isearch,
            jump,
            replace,
            hints,
            page_find,
            page_narrow,
            pdf_search,
            rigid,
            hover,
            buffer_float,
            reading_float,
            picture_float,
            terminal_float,
            page_float,
            user_session,
            copy_session,
            lsp,
            version,
        ]
        .into_iter()
        .chain(popup)
        .chain(smerge)
        .chain(jumps.all())
        .chain(modes.all())
    }

    /// The prefix argument's keymaps, the buffer's minor mode keys, the layer of `C-x TAB` and
    /// the minor mode keys again, as [`Keymaps::active`] takes them: in this order, so that each
    /// set it makes active is one slice, the layer of `C-x TAB` first among the minor modes
    /// while it is open (ADR 0115). The minor mode keys are the user's session keys in a
    /// session's terminal and the `lsp` layer's elsewhere: a session's terminal is never a
    /// buffer a server follows, so the two share a place. In the float's terminal's copy, which
    /// neither is, they are the floating terminal's keys (ADR 0268), and in the picture viewer
    /// and a float of text to read their own (ADR 0325, ADR 0193).
    pub(super) fn reading(&self, editor: &Editor) -> [&Keymap; 6] {
        let minor = if editor.current().1.hosts_session() {
            &self.user_session
        } else if picture_in_float(editor) {
            &self.picture_float
        } else if editor.buffer_float_reads() {
            &self.reading_float
        } else if copy_in_float(editor) {
            &self.terminal_float
        } else if copy_of_session(editor) {
            &self.copy_session
        } else if editor.current().1.smerge() {
            // smerge-mode's keys over the `lsp` layer's where both are on (ADR 0335).
            &self.smerge[usize::from(lsp_on(editor.current().1))]
        } else if is_version(editor.current().1) {
            &self.version
        } else {
            &self.lsp
        };
        // One place for a layer a key opens for a while: the popup's, a description's, a
        // snippet's or `C-x TAB`'s.
        let transient = if editor.completion_popup().is_some() {
            &self.popup[0]
        } else if editor.hover().is_some() {
            &self.hover
        } else if editor.snippet_filling() {
            &self.popup[1]
        } else {
            &self.rigid
        };
        [
            &self.prefix[1],
            &self.prefix[0],
            &self.begun,
            minor,
            transient,
            minor,
        ]
    }

    /// The layers `key` resolves through, and the key to feed: [`Keymaps::active`]'s, but
    /// `C-g` is never the user's, Shift or not. With keys `pending` it cancels whatever is
    /// bound, and on its own it runs what the defaults bind (ADR 0108, ADR 0110). A key that
    /// runs and `describe-key` both resolve through this (ADR 0150).
    pub(super) fn for_key<'a>(
        &'a self,
        reading: &'a [&'a Keymap; 6],
        prefix: Option<Prefix>,
        pending: bool,
        editor: &Editor,
        key: KeyPress,
    ) -> (Layers<'a>, KeyPress) {
        let mut layers = self.active(reading, prefix, editor);
        let cancels = is_cancel(key);
        if cancels {
            layers.user = None;
        }
        (layers, if cancels && pending { CANCEL } else { key })
    }

    /// The keys of `buffer`'s major mode, the selected one, or a code block's or a field's
    /// edit buffer's in their place (ADR 0286, ADR 0384).
    pub(super) fn major<'a>(&'a self, editor: &Editor, buffer: &Buffer) -> Option<&'a Keymap> {
        let id = editor.current().0.buffer();
        if editor.code_block_source(id).is_some() {
            return Some(self.modes.code_block());
        }
        match editor.field_source(id) {
            Some(_) => Some(self.modes.field()),
            None => self.modes.keys(buffer),
        }
    }

    /// The keymaps active now. A question's keys take the global keymap's place, so that
    /// no other key reaches a command, and a prompt's go above it (ADR 0072), a completion's
    /// with them (ADR 0076), and a draft's in their place (ADR 0122). So do isearch's, and a
    /// key they do not bind ends the search first (ADR 0082). The user's keys go just above
    /// the global ones, so neither a question nor a search under way sees them (ADR 0108), and
    /// the user's session keys above a session's terminal's (ADR 0132), or the `lsp` layer in a
    /// buffer a server follows (ADR 0138). A jump's keys, then a page's link hints', take every
    /// other's place (ADR 0116, ADR 0206). `reading` holds them as [`Keymaps::reading`] gives
    /// them.
    pub(super) fn active<'a>(
        &'a self,
        reading: &'a [&'a Keymap; 6],
        prefix: Option<Prefix>,
        editor: &Editor,
    ) -> Layers<'a> {
        match editor.prompt().map(Prompt::kind) {
            Some(Kind::Question { .. }) => return Layers::global(&self.question),
            Some(Kind::Keyed { .. }) => return Layers::global(&self.keyed),
            _ => {}
        }
        if editor.jump().is_some() {
            return Layers::global(&self.jump);
        }
        if self.hinting {
            return Layers::global(&self.hints);
        }
        if editor.isearch().is_some() {
            return Layers::global(&self.isearch);
        }
        if editor.replace().is_some() {
            return Layers::global(&self.replace);
        }
        let buffer = editor.current().1;
        // A buffer float's mode keys, then its own, and no other: any other key closes it
        // (ADR 0193). The floating terminal's are its own (ADR 0202), and so are a page's
        // (ADR 0253). The floating terminal's copy takes a tiled window's, with the floating
        // terminal's as its minor mode's (ADR 0268), and so does a float of text to read, whose
        // commands `float_text` holds to those that read (ADR 0193).
        let copy_float = copy_in_float(editor) || editor.buffer_float_reads();
        if editor.buffer_float_layout().is_some() && !copy_float {
            let own = if buffer.is_terminal() {
                &self.terminal_float
            } else if buffer.is_page() {
                &self.page_float
            } else {
                &self.buffer_float
            };
            // The picture viewer's own come before its image-mode's (ADR 0325).
            let minor = &reading[3..3 + usize::from(picture_in_float(editor))];
            return Layers {
                minor,
                major: self.major(editor, buffer),
                ..Layers::global(own)
            };
        }
        // The user's session keys, or the `lsp` layer's, come after the prefix argument's,
        // which bind no `C-c` or `C-M-` key.
        let minor_on = if buffer.hosts_session() {
            !self.user_session.is_empty()
        } else {
            copy_float || copy_of_session(editor) || minor_mode_on(buffer)
        };
        let minor_len = usize::from(minor_on && editor.prompt().is_none());
        let minor: &[&Keymap] = match prefix {
            Some(prefix) if prefix.reads_minus() => &reading[..3 + minor_len],
            Some(prefix) if prefix.reads_digits() => &reading[1..3 + minor_len],
            Some(_) => &reading[2..3 + minor_len],
            _ if editor.indent_rigidly_layer()
                || editor.completion_popup().is_some()
                || editor.hover().is_some()
                || editor.snippet_filling() =>
            {
                &reading[4..5 + minor_len]
            }
            _ => &reading[3..3 + minor_len],
        };
        let major = if let Some(prompt) = editor.prompt() {
            match prompt.kind() {
                Kind::Complete { history } => Some(self.completing_over(editor, history)),
                // `RET` breaks a line in a draft, which `C-c C-c` keeps (ADR 0122).
                Kind::Draft => Some(&self.draft),
                // The calendar's keys move its day (ADR 0193).
                Kind::Date { .. } => Some(&self.date),
                // A page's find's `C-s` and `C-r` (ADR 0206).
                Kind::Text { .. } if self.finding == Some(prompt.id()) => {
                    Some(&self.page_prompts[0])
                }
                // The list of the open pages' own, while it is narrowed (ADR 0253).
                Kind::Text { .. } if self.narrowing == Some(prompt.id()) => {
                    Some(&self.page_prompts[1])
                }
                // A PDF's search's (ADR 0231).
                Kind::Text { .. } if self.pdf_searching == Some(prompt.id()) => {
                    Some(&self.pdf_search)
                }
                _ => Some(&self.minibuffer),
            }
        } else {
            self.major(editor, buffer)
        };
        Layers {
            minor,
            major,
            user: self.user(),
            window: self.jumps.of(editor),
            ..Layers::global(&self.global)
        }
    }

    /// The keys of a prompt that completes, whose history is `history`: completion's, or a prompt's
    /// own over them.
    fn completing_over(&self, editor: &Editor, history: &str) -> &Keymap {
        if editor.searches_conversations() {
            // `session-search` (ADR 0145).
            self.modes.searching()
        } else if editor.searches_files() || editor.searches_lines() || editor.may_list_places() {
            // `M-s o` in a search of a project or of a buffer's lines, and in a list of places,
            // a language server's, its diagnostics or a run's errors (ADR 0368).
            self.modes.searching_files()
        } else if history == crate::commands::agent_sessions::PICK {
            // The float `claude` opens marks and archives sessions (ADR 0333).
            self.modes.picking()
        } else {
            &self.completing
        }
    }

    /// The command that zooms the frame's text which `key` alone runs, by the user's keys or else
    /// the global ones, whatever is open (ADR 0324). `None` where what is open binds `key` to
    /// something else.
    pub(super) fn zoom(&self, editor: &Editor, key: KeyPress) -> Option<CommandId> {
        let of = |keymap: &Keymap| match keymap.lookup(&[key]) {
            Some(Binding::Command(id)) => Some(id),
            _ => None,
        };
        let bound = self.user().and_then(|user| user.lookup(&[key]));
        let id = match bound {
            Some(Binding::Command(id)) => id,
            Some(_) => return None,
            None => of(&self.global)?,
        };
        let reading = self.reading(editor);
        let here = self.active(&reading, None, editor).lookup(&[key]);
        let free = here.is_none_or(|bound| matches!(bound, Binding::Command(now) if now == id));
        (free && self.zooms.contains(&id)).then_some(id)
    }

    /// A web page buffer's own keymap (ADR 0206, B3a).
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    pub(super) fn page(&self) -> &Keymap {
        self.modes.page()
    }

    /// The keymap of a terminal's buffer: session mode's over the terminal's in one that hosts
    /// a session (ADR 0132), else the terminal's.
    pub(super) fn terminal_keys(&self, buffer: &Buffer) -> &Keymap {
        self.modes.terminal_keys(buffer)
    }

    /// The user's keymap as a layer, none when it is empty, so that a key costs nothing more
    /// without user keys.
    pub(super) fn user(&self) -> Option<&Keymap> {
        Some(&self.user).filter(|user| !user.is_empty())
    }

    /// A native session's composer's keymap, whatever buffer is current.
    pub(super) fn composer(&self) -> &Keymap {
        self.modes.composer()
    }

    /// A native session's transcript's keymap, whatever buffer is current.
    pub(super) fn transcript(&self) -> &Keymap {
        self.modes.transcript()
    }
}

/// Whether the buffer float shows, and is the picture viewer's (ADR 0325).
fn picture_in_float(editor: &Editor) -> bool {
    editor.buffer_float_layout().is_some() && editor.buffer_float_family() == FloatFamily::Picture
}

/// Whether the buffer float shows, and shows the floating terminal's copy (ADR 0268).
fn copy_in_float(editor: &Editor) -> bool {
    editor.buffer_float_layout().is_some() && editor.current().1.mode() == Mode::TerminalCopy
}

/// Whether the selected buffer is the copy of a terminal that hosts a session (ADR 0268).
fn copy_of_session(editor: &Editor) -> bool {
    let marks = (editor.current().1.copy_marks()).and_then(|marks| marks.terminal);
    marks
        .and_then(|terminal| editor.buffer(terminal))
        .is_some_and(|terminal| terminal.hosts_session())
}

/// Whether a key nothing binds closes the buffer float: it shows, and not the floating
/// terminal's copy or text to read, which take a tiled window's keys (ADR 0193, ADR 0268).
pub(super) fn float_closes_unbound(editor: &Editor) -> bool {
    editor.buffer_float_layout().is_some() && !copy_in_float(editor) && !editor.buffer_float_reads()
}

/// Whether the buffer float that shows keeps keys and text nothing binds, and says so: a call's
/// questions' float, which a stray key does not take away (ADR 0310, ADR 0315).
pub(super) fn float_keeps_unbound(editor: &Editor) -> bool {
    editor.buffer_float_layout().is_some()
        && (editor.buffer_float())
            .and_then(|id| editor.buffer(id))
            .is_some_and(|buffer| buffer.mode() == oso_core::buffer::Mode::Questions)
}

/// Whether a minor mode's keys are on in `buffer`, which hosts no session: the `lsp` layer's,
/// smerge-mode's, or a read-only version's.
fn minor_mode_on(buffer: &Buffer) -> bool {
    lsp_on(buffer) || buffer.smerge() || is_version(buffer)
}

/// Whether `buffer` is a version of a file shown read-only, as a review's side is: a buffer of
/// oso's own highlighted as its language's mode says, which no server follows (ADR 0321). A
/// library's class whose server runs has that server's keys instead (ADR 0356).
fn is_version(buffer: &Buffer) -> bool {
    buffer.is_internal() && buffer.can_highlight() && !buffer.is_table_list() && !lsp_on(buffer)
}

/// Whether the `lsp` layer is on in `buffer`: a server follows it, open with it, as the
/// modeline's `lsp` says, and has not stopped for the session; one that waits to start again
/// after a crash keeps it (ADR 0138).
fn lsp_on(buffer: &Buffer) -> bool {
    buffer
        .server()
        .is_some_and(|mark| mark != ServerMark::Stopped)
}
