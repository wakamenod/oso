//! From key presses to commands: the keymaps, the key resolver and the
//! command registry, wired together without a window so that key sequences
//! can be tested as plain functions of the editor state. The prefix argument a
//! command leaves waits here for the next one, next to the pending prefix keys
//! (ADR 0034, ADR 0058). A command's arguments are read in a prompt before it runs,
//! in [`prompts`] (ADR 0072).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a
//! window.

use oso_core::command::{
    Args, CommandId, Ctx, Effects, ExecuteError, Invocation, Prefix, Registry,
};
use oso_core::editor::{Editor, MacroEvent};
use oso_core::key::Key;
use oso_core::key::KeyPress;
use oso_core::keymap::{KeyResolver, Keymap, Resolution};

use crate::emergency::Publisher;
use crate::{bindings, commands};

mod agent;
mod answers;
mod args;
mod branches;
mod buffers;
pub use crate::terminal::route::ToProgram as TerminalSend;
pub use agent::{Unshowable, unshowable};
pub use args::Given;
pub(crate) use buffers::{abbreviated, picked_kind, size};
mod clipboard;
mod describe;
mod device;
mod extended;
mod float_text;
mod held;
mod hidden;
mod hold_all;
mod host;
pub use hold_all::{Cancelled, holds_input};
pub use key_list::{KeyListEntry, KeyListShown};
mod jump;
pub(crate) mod kept;
mod key_list;
mod keymaps;
mod lossage;
mod macros;
mod menus;
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
mod page;
pub use menus::{Described, HeadNow, OpenMenu};
mod paste_guard;
pub use paste_guard::PasteGuard;
mod project_wait;
mod prompts;
mod reads;
mod refused;
#[cfg(any(test, feature = "dev"))]
mod run_command;
mod session_help;
mod shown;
mod slash;
mod terminal;
mod text_input;
mod transient;
mod unbound;
mod zoom;

use keymaps::Keymaps;
use shown::masked;

/// Whether a command's edits may join the undo step before, if it asks.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    MayJoin,
    Apart,
}

/// Runs commands for key presses. Keys from the window and from the dev
/// control socket both come through here.
pub struct Dispatcher {
    registry: Registry,
    /// Every keymap, held apart from the resolver, so that working out which are active
    /// borrows only them.
    keymaps: Keymaps,
    /// The commands that run in a search rather than end it, for `run-command` (ADR 0082).
    #[cfg(any(test, feature = "dev"))]
    isearch_commands: Vec<CommandId>,
    /// The commands that run in a query-replace rather than end it, for `run-command`
    /// (ADR 0113).
    #[cfg(any(test, feature = "dev"))]
    replace_commands: Vec<CommandId>,
    /// The commands that run in a jump rather than end it, for `run-command` (ADR 0116).
    #[cfg(any(test, feature = "dev"))]
    jump_commands: Vec<CommandId>,
    /// Commands waiting for a prompt's answer, the outermost first.
    reading: Vec<prompts::Reading>,
    /// Commands whose prompt closed with no answer since the host last took them, as `C-g`
    /// in the search a terminal's `C-s` opens leaves its copy (ADR 0203).
    given_up: Vec<CommandId>,
    /// The next command run gets a passphrase.
    passphrase_next: bool,
    resolver: KeyResolver,
    /// The prefix argument for the next command.
    prefix: Option<Prefix>,
    /// The user's keymap given while a prefix key was pending, which goes in once none is
    /// (ADR 0108).
    user_waiting: Option<Keymap>,
    /// The user's `[keys.session]` and their `C-c ?` line, waiting for a prefix key in the
    /// same way.
    session_waiting: Option<(Keymap, Option<String>)>,
    /// The user's keymaps waiting ones replaced, for the caller to drop elsewhere.
    replaced: Vec<Keymap>,
    /// The menus in force, which go in with the user's keymap (ADR 0117).
    menus: menus::MenuSet,
    /// The key list after a prefix key (ADR 0117, step 6).
    key_list: key_list::KeyList,
    /// The command that ran last, with no undefined or cancelled key since, and
    /// how many times in a row it had run before that.
    last: Option<(CommandId, usize)>,
    /// Keeps the emergency save up to date, in the running app (ADR 0062).
    publisher: Option<Publisher>,
    /// A command waiting for the OS clipboard, and the input held meanwhile (ADR 0074).
    waiting: Option<clipboard::Waiting>,
    /// The review menu's keys, held until its file's repository is known (ADR 0117).
    project_wait: Option<project_wait::ProjectWait>,
    /// An `M-v` held while a dictation's text is due, and the input behind it (ADR 0175).
    paste_guard: paste_guard::PasteHold,
    /// A command waiting for the host to list the project's branches (ADR 0121).
    branch_wait: Option<branches::BranchWait>,
    /// Keyboard macros: what a recording takes, and a replay's state here (ADR 0113).
    macros: macros::MacroInput,
    /// Input held while query-replace's `!` runs (ADR 0113), or an undo or a redo of a large
    /// step (ADR 0119).
    held_during_all: hold_all::HeldDuringAll,
    /// The input being handled came through the dev socket, which never reads the system
    /// clipboard. It travels with what waits or is held.
    from_socket: bool,
    /// Where each `session-yank-image` the host has not taken came from (ADR 0142).
    image_yanks: clipboard::ImageYanks,
    /// The host opens `review-layout`'s menu itself, as the space in front has an orchestrator
    /// recorded, whose start asks for a repository first (ADR 0163).
    review_menu_by_host: bool,
    /// The keys received last, for `view-lossage` (ADR 0150).
    lossage: lossage::Lossage,
    /// How many keys and texts were received, which the host compares (ADR 0207).
    received: u64,
    /// The sequence `describe-key` reads (ADR 0150).
    describe: describe::DescribeKey,
    /// The names the global keymap was last built without, and its default keys (ADR 0191).
    hidden: hidden::HiddenKeys,
    /// `RET` or `TAB`, held while a worker matches the input (ADR 0096).
    completion_held: Option<held::HeldTake>,
    /// Whether the last input made the cursor flash, until the host takes it (ADR 0097).
    view_jumped: Option<bool>,
    /// What runs now is no input of the person's, though it is not the agent's: the dev
    /// socket's `run-command` and the window's close request. It lets no mark go (ADR 0118).
    not_input: bool,
    /// A rename or a format waits for its server, or a rename for its preview: `C-g` stops it.
    rename_waits: bool,
    format_waits: bool,
    /// Code actions are waited for, which `C-g` stops too (ADR 0347, step 6).
    code_actions_wait: bool,
    /// An Xcode project is being bound, which `C-g` stops too (ADR 0346).
    binding_waits: bool,
    /// What runs now was held until now, and answers no request (ADR 0182).
    runs_held: bool,
    /// Whether the key being handled, and the last command, are the person's press.
    presses: slash::Presses,
    /// A command ran for the agent channel since the host last asked: what it queued is the
    /// agent's, so the saves it queued are checked as the channel's (ADR 0108).
    ran_for_agent: bool,
    /// How each terminal reads keys, and what waits there for the next key (ADR 0120).
    terminal_keys:
        std::collections::HashMap<oso_core::buffer::BufferId, crate::terminal::route::State>,
    /// What waits to go to terminals' programs, each with its terminal (ADR 0120).
    terminal_sends: Vec<(oso_core::buffer::BufferId, TerminalSend)>,
    /// The only commands `M-x` lists, for snapshots that a new command must not change.
    #[cfg(test)]
    m_x_only: Option<&'static [&'static str]>,
}

impl Dispatcher {
    /// A dispatcher with the default commands and global keymap.
    pub fn new() -> Self {
        let registry = commands::registry();
        let global = bindings::global_keymap(&registry);
        Self::with(registry, global)
    }

    /// A dispatcher over `registry`, with `global` as the global keymap.
    pub fn with(registry: Registry, global: Keymap) -> Self {
        let keymaps = Keymaps::new(&registry, global);
        let macros = macros::MacroInput::new(&registry);
        let menus = menus::MenuSet::new(bindings::built_in_menus(&registry));
        let image_yanks = clipboard::ImageYanks::new(&registry);
        let lossage = lossage::Lossage::new(&registry);
        let describe = describe::DescribeKey::new(&registry);
        #[cfg(any(test, feature = "dev"))]
        let isearch_commands = bindings::isearch_commands(&registry);
        #[cfg(any(test, feature = "dev"))]
        let replace_commands = bindings::replace_commands(&registry);
        #[cfg(any(test, feature = "dev"))]
        let jump_commands = bindings::jump_commands(&registry);
        Self {
            keymaps,
            #[cfg(any(test, feature = "dev"))]
            isearch_commands,
            #[cfg(any(test, feature = "dev"))]
            replace_commands,
            #[cfg(any(test, feature = "dev"))]
            jump_commands,
            reading: Vec::new(),
            given_up: Vec::new(),
            passphrase_next: false,
            registry,
            resolver: KeyResolver::new(),
            prefix: None,
            user_waiting: None,
            session_waiting: None,
            replaced: Vec::new(),
            menus,
            last: None,
            publisher: None,
            waiting: None,
            paste_guard: paste_guard::PasteHold::default(),
            project_wait: None,
            branch_wait: None,
            macros,
            held_during_all: hold_all::HeldDuringAll::default(),
            from_socket: false,
            image_yanks,
            review_menu_by_host: false,
            lossage,
            received: 0,
            describe,
            hidden: hidden::HiddenKeys::default(),
            key_list: key_list::KeyList::default(),
            completion_held: None,
            view_jumped: None,
            not_input: false,
            rename_waits: false,
            format_waits: false,
            code_actions_wait: false,
            binding_waits: false,
            runs_held: false,
            presses: slash::Presses::default(),
            ran_for_agent: false,
            terminal_keys: std::collections::HashMap::new(),
            terminal_sends: Vec::new(),
            #[cfg(test)]
            m_x_only: None,
        }
    }

    /// Keeps the emergency save up to date through `publisher`.
    pub fn set_publisher(&mut self, publisher: Publisher) {
        self.publisher = Some(publisher);
    }

    /// Tells the emergency save what has changed. A command's end does this itself; the
    /// host calls this for anything else that changes a buffer: a save reporting, a load.
    /// That takes in nothing a panicking command left.
    pub fn publish_for_emergency(&self, editor: &Editor) {
        if let Some(publisher) = &self.publisher {
            publisher.publish(editor);
        }
    }

    /// Runs `work` with what it runs taken as no input of the person's: it lets no mark go.
    pub(crate) fn not_as_input<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.not_input, true);
        let out = work(self);
        self.not_input = outer;
        out
    }

    /// Runs `work` as one input, as Emacs does a key: the echo area empties first,
    /// but for what waits behind keys in progress, and then shows the keys it left in
    /// progress (ADR 0063). Every input comes through here, so here alone it is asked
    /// whether the view jumped, for the cursor flash (ADR 0097, ADR 0105).
    fn as_input<R>(
        &mut self,
        editor: &mut Editor,
        work: impl FnOnce(&mut Self, &mut Editor) -> R,
    ) -> R {
        editor.clear_echo();
        self.follow_hidden(editor);
        // A prefix may have been dropped outside an input, as a window's close does.
        self.take_waiting_user();
        let before = editor.view_sample();
        let out = work(self, editor);
        // A menu never sits over what took the keys from it (ADR 0117).
        self.close_menus_if_taken(editor);
        // Before the view is sampled: another digit of line numbers narrows the text area.
        editor.fit_gutter();
        self.view_jumped = Some(editor.flashes(&before, &editor.view_sample()));
        self.take_waiting_user();
        self.show_keys_in_progress(editor);
        out
    }

    /// Handles key presses in order, as from the control socket's `send-keys`,
    /// calling `each` after each one. Keys after one that exits are dropped.
    #[cfg(any(test, feature = "dev"))]
    pub fn handle_keys_with(
        &mut self,
        editor: &mut Editor,
        keys: impl IntoIterator<Item = KeyPress>,
        mut each: impl FnMut(&Editor, Effects),
    ) -> Effects {
        let mut effects = Effects::default();
        for key in keys {
            let key_effects = self.handle_key(editor, key);
            each(editor, key_effects);
            effects = effects.union(key_effects);
            if effects.exit {
                break;
            }
        }
        effects
    }

    /// An undefined or cancelled key sequence drops the prefix argument, ends a run of one
    /// command and drops a wait for the branches (ADR 0121).
    fn forget_keys(&mut self, editor: &mut Editor) {
        self.drop_branch_wait(editor);
        self.prefix = None;
        self.last = None;
        transient::close_all(editor);
        editor.forget_kills();
    }

    /// Runs one command, invoked as `invocation` says but for its repeats, which are
    /// counted here, in an undo group of its own, so that it undoes as one
    /// step across all cursors. Then keeps the prefix argument it left, and scrolls
    /// the selected window to keep its cursor in view, as Emacs's redisplay does. A
    /// failure is not fatal (ADR 0014), and leaves a message, which stays out of the log
    /// around a secret buffer, as what it says can depend on the text. A panic names only the
    /// command, and is a bug to find, so it comes after the command is marked as ended.
    /// What a panicking command left is held back from the emergency save until a command
    /// ends normally, as the person has then seen it and gone on from it.
    fn execute(
        &mut self,
        editor: &mut Editor,
        id: CommandId,
        args: Args,
        invocation: Invocation<'_>,
        step: Step,
    ) -> (Effects, Result<(), ExecuteError>) {
        let repeats = match self.last {
            Some((last, repeats)) if last == id => repeats.saturating_add(1),
            _ => 0,
        };
        self.last = Some((id, repeats));
        self.lossage_ran(id);
        self.close_transient_layers(editor, id, step);
        // The person's answer to the agent's question, `y` or `n`, or `C-g` that puts it off,
        // lets nothing go (ADR 0118, Q11; ADR 0315).
        let answers_the_agent = editor.prompt().is_some_and(|prompt| prompt.from_agent());
        editor.begin_command();
        if std::mem::take(&mut self.passphrase_next) {
            editor.command_reads_passphrase();
        }
        editor.begin_undo_group();
        if step == Step::Apart {
            editor.keep_undo_step_apart();
        }
        let invocation = Invocation {
            repeats,
            ..invocation
        };
        let refused = self.refused(editor, id);
        let (answer, mut ctx) = (invocation.answer, Ctx::invoked(editor, invocation));
        let boundary =
            (self.publisher.as_ref()).map(|publisher| publisher.enter(&self.registry, id));
        let result = match refused {
            Some(refused) => Err(refused),
            None => self.registry.execute(id, &mut ctx, args),
        };
        drop(boundary);
        let mut effects = ctx.effects();
        // What is typed in a prompt that reads a character is part of the command it reads for,
        // so a zap right after a kill appends to it (ADR 0190).
        editor.note_command_ended(effects.prefix.is_some() || self.reads_char(editor));
        self.prefix = effects.prefix.take();
        match &result {
            Ok(()) => {
                editor.end_undo_group();
                // `session-help` says the keys the dispatcher holds (ADR 0132).
                self.keymaps.session_help.answer(id, editor);
                self.answer_help(id, editor, answer);
                self.image_yanks.note(id, self.from_socket);
            }
            Err(ExecuteError::Failed { error, .. }) => {
                editor.end_undo_group();
                refused::say_why(editor, error);
            }
            Err(ExecuteError::Panicked { .. }) => editor.end_undo_group_after_panic(),
            Err(error @ ExecuteError::UnknownId(_)) => {
                editor.end_undo_group();
                editor.message(error.to_string());
            }
        }
        editor.end_command();
        // A command of the person's lets go what an agent's open left in its buffer (ADR 0118).
        if !self.not_input && !answers_the_agent {
            editor.note_persons_command();
        }
        self.macro_ran(id, result.is_err(), editor);
        // What the command typed in a prompt that completes is matched once, now (ADR 0076), and
        // in the word the popup completes (ADR 0138).
        editor.match_completion();
        self.after_command(editor, id, result.is_ok());
        // `review-layout`'s menu opens as it ends, as a menu key's (ADR 0160), and the slash
        // commands' prompt and their arguments' (ADR 0165, step 2d and part 3c).
        if result.is_ok() {
            effects = effects.union(self.open_asked_review_menu(editor));
            effects = effects.union(self.complete_slash(editor, id));
            effects = effects.union(self.complete_argument(editor, id));
        }
        if let Err(error @ ExecuteError::Panicked { .. }) = &result {
            // This names the command and nothing else (ADR 0028).
            editor.error(error.to_string());
            // What it changed may be visible.
            effects.redraw = true;
        }
        effects.redraw |= editor.follow_cursor();
        if let Some(publisher) = &self.publisher {
            if matches!(result, Err(ExecuteError::Panicked { .. })) {
                publisher.command_panicked(editor);
            } else {
                publisher.command_ended(editor);
            }
        }
        (effects, result)
    }

    /// Handles one key press: waits on a prefix, or runs the command the
    /// keys resolve to. Returns what the host should do: redraw only when a
    /// command changed something visible, and exit when one asked to. The echo
    /// area empties first, as in Emacs, but for what waits behind keys in progress, and
    /// then says what the key left.
    pub fn handle_key(&mut self, editor: &mut Editor, key: KeyPress) -> Effects {
        // Every key received is kept for `view-lossage`, before anything takes it (ADR 0150).
        self.received += 1;
        self.lossage_key(editor, key);
        let effects = self.take_key(editor, key);
        self.lossage_close();
        effects
    }

    /// Handles `key` as [`Self::handle_key`] does, without keeping it for `view-lossage`: a
    /// keyboard macro's key is not kept, as in Emacs.
    pub(super) fn take_key(&mut self, editor: &mut Editor, key: KeyPress) -> Effects {
        // A replay takes a key from the window first: `C-g` stops it before anything else.
        // A key held to run later is kept as `<held>`: where it runs is not known yet (ADR 0150).
        if let Some(done) = self.macro_before(editor, (Some(key), || MacroEvent::Key(key))) {
            self.lossage_held(key);
            return done;
        }
        if let Some(done) = self.hold_during_all(editor, self.for_all(editor, key)) {
            self.lossage_held(key);
            return done;
        }
        if let Some(done) = self.hold_for_project(editor, key) {
            self.lossage_held(key);
            return done;
        }
        if self.hold_key(editor, key) {
            self.lossage_held(key);
            return Effects::default();
        }
        // TypeWhisper's Command-V, while a dictation's text is due (ADR 0175).
        if self.guard_takes(editor, key) {
            self.lossage_held(key);
            return Effects::default();
        }
        // `describe-key` reads the sequence and runs nothing, in a terminal or on a device too. A
        // key for a device is never recorded (ADR 0357, step 4).
        let described = self.describes(editor, key);
        if let Some(effects) = described.or_else(|| self.route_to_device(editor, key)) {
            return effects;
        }
        // A key for a terminal's program is recorded as any key is; one typed at a password
        // prompt drops the recording (ADR 0120, Q17).
        if let Some(effects) = self.route_to_terminal(editor, key) {
            self.macro_key(editor, key);
            self.macro_after(editor);
            return effects;
        }
        self.macro_key(editor, key);
        let effects = self.as_input(editor, |this, editor| this.resolve_key(editor, key));
        self.macro_after(editor);
        effects
    }

    fn resolve_key(&mut self, editor: &mut Editor, key: KeyPress) -> Effects {
        if let Some(effects) = self.zoom_takes(editor, key) {
            return effects;
        }
        // An open menu's keys come first, as isearch's do, then the key list's (ADR 0117).
        let menu = self.menu_takes(editor, key);
        if let Some(effects) = menu.or_else(|| self.key_list_takes(editor, key)) {
            return effects;
        }
        self.resolve_usual(editor, key)
    }

    /// Resolves `key` through the keymaps active now, past any open menu.
    fn resolve_usual(&mut self, editor: &mut Editor, key: KeyPress) -> Effects {
        // Any key drops a `RET` or `TAB` held for a result, a prefix's too (ADR 0096).
        let dropped = self.drop_held_completion();
        if let Some(effects) = self.jump_digit(editor, key) {
            return effects;
        }
        let reading = self.keymaps.reading(editor);
        let pending = !self.resolver.pending().is_empty();
        let typed = self.reading_keys(editor, key);
        let (layers, key) = (self.keymaps).for_key(&reading, self.prefix, pending, editor, key);
        let (id, shifted) = match self.resolver.feed(&layers, key) {
            Resolution::Command(id) | Resolution::Shifted(id)
                if hidden::hides(&self.registry, editor, id) =>
            {
                return self.hidden_key(editor);
            }
            Resolution::Command(id) => (id, false),
            // A shifted key that only its unshifted form binds (ADR 0071).
            Resolution::Shifted(id) => (id, true),
            Resolution::Pending => {
                log::debug!("{}-", masked(self.resolver.pending(), true));
                return Effects::default();
            }
            // A menu's commands act beneath a float of text to read (ADR 0193).
            Resolution::Menu(_) if !typed.is_empty() => {
                return self.reading_refuses(editor, &typed);
            }
            Resolution::Menu(menu) => return self.menu_key(editor, menu),
            Resolution::Unbound(_) if editor.jump().is_some() => return self.jump_unbound(editor),
            #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
            Resolution::Unbound(_) if self.keymaps.hinting => return self.hints_unbound(editor),
            Resolution::Unbound(keys) if keymaps::float_closes_unbound(editor) => {
                let keys = keys.to_vec();
                return self.float_unbound(editor, keys);
            }
            Resolution::Unbound(keys)
                if editor.isearch().is_some() || editor.replace().is_some() =>
            {
                // It ends the search, and the key, or a sequence under isearch's `C-c`, does
                // what it would have (ADR 0082, ADR 0091). So it ends query-replace
                // (ADR 0113).
                let keys = keys.to_vec();
                editor.isearch_exit();
                editor.replace_exit();
                return self.resolve_again(editor, keys);
            }
            Resolution::Unbound(_) if !typed.is_empty() => {
                return self.reading_refuses(editor, &typed);
            }
            Resolution::Unbound(keys) => {
                let keys = keys.to_vec();
                return self.undefined(editor, &keys);
            }
            Resolution::Cancelled => {
                log::debug!("Quit");
                editor.drop_cursor_search();
                editor.echo_done("Quit");
                self.forget_keys(editor);
                return Effects::default();
            }
        };
        if let Some(effects) = self.reading_takes(editor, id, &typed) {
            return effects;
        }
        self.drop_branch_wait(editor);
        // The text comes from the key, so keys from the window and from the socket
        // type the same. `KeyEvent.text` would type `q` for an unbound `C-q` (ADR 0051).
        let mut utf8 = [0; 4];
        let input = key.text().map_or("", |c| c.encode_utf8(&mut utf8));
        let key_char = match key.key {
            Key::Char(c) => Some(c),
            Key::Named(_) => None,
        };
        let args = Args::with_prefix(self.prefix.take());
        if self.hold_for_completion(editor, id, args, dropped) {
            return Effects::default();
        }
        let invocation = Invocation {
            input,
            key_char,
            shifted,
            ..Invocation::default()
        };
        let effects = self.run_or_read(editor, id, args, invocation).0;
        effects.union(self.after_prompts(editor))
    }
}

#[cfg(test)]
impl Dispatcher {
    /// Handles key presses in order. Keys after one that exits are dropped.
    pub fn handle_keys(
        &mut self,
        editor: &mut Editor,
        keys: impl IntoIterator<Item = KeyPress>,
    ) -> Effects {
        self.handle_keys_with(editor, keys, |_, _| {})
    }

    /// Has `M-x` list only the commands named in `names`.
    pub(crate) fn list_only_in_m_x(&mut self, names: &'static [&'static str]) {
        self.m_x_only = Some(names);
    }
}

#[cfg(test)]
mod area_buffers_tests;
#[cfg(test)]
mod branch_tests;
#[cfg(test)]
mod buffer_float_tests;
#[cfg(test)]
mod buffer_tests;
#[cfg(test)]
mod card_tests;
#[cfg(test)]
mod case_tests;
#[cfg(test)]
mod comment_tests;
#[cfg(test)]
mod complete_tests;
#[cfg(test)]
mod composer_tests;
#[cfg(test)]
mod cursor_tests;
#[cfg(test)]
mod date_prompt_tests;
#[cfg(test)]
mod defun_tests;
#[cfg(test)]
mod describe_tests;
#[cfg(test)]
mod dictation_tests;
#[cfg(test)]
mod directory_and_text_tests;
#[cfg(test)]
mod dired_tests;
#[cfg(test)]
mod docks_tests;
#[cfg(test)]
mod draft_end_tests;
#[cfg(test)]
mod draft_tests;
#[cfg(test)]
mod edit_tests;
#[cfg(test)]
mod editorconfig_tests;
#[cfg(test)]
mod emacs_probe_tests;
#[cfg(test)]
mod emergency_tests;
#[cfg(test)]
mod enghi_tests;
#[cfg(test)]
mod file_tests;
#[cfg(test)]
mod float_terminal_tests;
#[cfg(test)]
mod float_text_tests;
#[cfg(test)]
mod fold_tests;
#[cfg(test)]
mod format_tests;
#[cfg(test)]
mod git_status_tests;
#[cfg(test)]
mod global_mark_tests;
#[cfg(test)]
pub(crate) mod grid_tests;
#[cfg(test)]
mod held_tests;
#[cfg(test)]
mod help_tests;
#[cfg(test)]
mod hidden_tests;
#[cfg(test)]
mod idle_exit_tests;
#[cfg(test)]
mod ime_tests;
#[cfg(test)]
mod imenu_tests;
#[cfg(test)]
mod indent_tests;
#[cfg(test)]
mod isearch_tests;
#[cfg(test)]
mod jump_history_tests;
#[cfg(test)]
mod jump_tests;
#[cfg(test)]
mod kill_tests;
#[cfg(test)]
mod late_rows_tests;
#[cfg(test)]
mod lines_tests;
#[cfg(test)]
mod listed_on_prefix_tests;
#[cfg(test)]
mod lsp_tests;
#[cfg(test)]
mod macro_tests;
#[cfg(test)]
mod mark_tests;
#[cfg(test)]
mod markdown_code_block_tests;
#[cfg(test)]
mod markdown_heading_tests;
#[cfg(test)]
mod markdown_table_tests;
#[cfg(test)]
mod menu_builtin_tests;
#[cfg(test)]
mod menu_close_tests;
#[cfg(test)]
mod menu_tests;
#[cfg(test)]
mod motion_tests;
#[cfg(test)]
mod org_fold_tests;
#[cfg(test)]
mod org_heading_tests;
#[cfg(test)]
mod org_indent_mode_tests;
#[cfg(test)]
mod org_indent_tests;
#[cfg(test)]
mod org_modern_mode_tests;
#[cfg(test)]
mod org_reveal_tests;
#[cfg(test)]
mod org_tab_level_tests;
#[cfg(test)]
mod org_tests;
#[cfg(all(
    test,
    feature = "browser",
    target_os = "macos",
    target_arch = "aarch64"
))]
mod page_float_tests;
#[cfg(test)]
mod pair_tests;
#[cfg(test)]
mod past_prompt_tests;
#[cfg(test)]
mod paste_guard_tests;
#[cfg(test)]
mod picked_tests;
#[cfg(test)]
mod picture_float_tests;
#[cfg(test)]
mod prefix_tests;
#[cfg(test)]
mod project_tests;
#[cfg(all(test, unix))]
mod project_trust_tests;
#[cfg(all(test, unix))]
mod project_wait_tests;
#[cfg(test)]
mod prompt_tests;
#[cfg(test)]
mod recent_tests;
#[cfg(test)]
mod recovery_tests;
#[cfg(test)]
mod registers_tests;
#[cfg(test)]
mod registry_help_tests;
#[cfg(test)]
mod rename_tests;
#[cfg(test)]
mod replace_tests;
#[cfg(test)]
mod results_tests;
#[cfg(test)]
mod review_files_tests;
#[cfg(test)]
mod review_tests;
#[cfg(test)]
mod runs_tests;
#[cfg(test)]
mod save_tests;
#[cfg(test)]
mod screen_tests;
#[cfg(test)]
mod session_keys_tests;
#[cfg(test)]
mod sessions_send_tests;
#[cfg(test)]
mod sessions_tests;
#[cfg(test)]
mod sexp_tests;
#[cfg(test)]
mod snippet_tests;
#[cfg(test)]
mod status_tests;
#[cfg(test)]
mod terminal_copy_tests;
#[cfg(test)]
mod terminal_tests;
#[cfg(test)]
mod text_on_prefix_tests;
#[cfg(test)]
mod transpose_tests;
#[cfg(test)]
mod undo_tests;
#[cfg(test)]
mod user_tests;
#[cfg(test)]
mod version_tests;
#[cfg(test)]
mod winner_tests;
#[cfg(test)]
mod worktree_tests;
#[cfg(test)]
mod wrap_tests;
#[cfg(test)]
mod yank_pop_tests;
#[cfg(test)]
mod zap_tests;
#[cfg(test)]
mod zoom_tests;

#[cfg(test)]
mod tests {
    use super::Dispatcher;
    use crate::commands;
    use oso_core::buffer::Buffer;
    use oso_core::command::{ArgSpec, Args, Command, CommandError, Ctx, Effects};
    use oso_core::display_map::DisplayPoint;
    use oso_core::editor::Editor;
    use oso_core::key::KeySequence;
    use oso_core::keymap::Keymap;
    use oso_core::window::{Scroll, ViewSize};

    /// Feeds the keys of `s` and returns the combined effects.
    fn send(dispatcher: &mut Dispatcher, editor: &mut Editor, s: &str) -> Effects {
        let keys: KeySequence = s.parse().unwrap();
        dispatcher.handle_keys(editor, keys.0)
    }

    const REDRAW: Effects = Effects {
        redraw: true,
        exit: false,
        prefix: None,
    };

    fn editor(text: &str) -> Editor {
        let mut editor = Editor::with_buffer(Buffer::from_text("test", text));
        editor.set_view_size(ViewSize::new(10, 20));
        editor
    }

    fn cursor(editor: &Editor) -> usize {
        editor.window().selections.primary().cursor
    }

    /// The cursor as a display point.
    fn point(editor: &Editor) -> DisplayPoint {
        let (window, buffer) = editor.current();
        buffer
            .display()
            .offset_to_display_point(window.selections.primary().cursor)
    }

    #[test]
    fn char_motion_through_the_keymap() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abcdef");
        assert_eq!(send(&mut dispatcher, &mut editor, "C-f C-f C-b"), REDRAW);
        assert_eq!(cursor(&editor), 1);
        assert_eq!(
            send(&mut dispatcher, &mut editor, "<right> <right> <left>"),
            REDRAW
        );
        assert_eq!(cursor(&editor), 2);
    }

    #[test]
    fn one_key_passes_one_character_on_screen() {
        let mut dispatcher = Dispatcher::new();
        // Full width, a combining mark, a ZWJ family, a flag, a tab, CRLF.
        let text = "日か\u{3099}👨‍👩‍👧🇯🇵\tx\r\n";
        let mut editor = editor(text);
        let mut stops = vec![0];
        for _ in 0..7 {
            send(&mut dispatcher, &mut editor, "C-f");
            stops.push(cursor(&editor));
        }
        let pieces: Vec<&str> = stops.windows(2).map(|w| &text[w[0]..w[1]]).collect();
        assert_eq!(pieces, ["日", "か\u{3099}", "👨‍👩‍👧", "🇯🇵", "\t", "x", "\r\n"]);
        assert_eq!(point(&editor), DisplayPoint::new(1, 0));
        send(&mut dispatcher, &mut editor, "C-b C-b");
        assert_eq!(point(&editor), DisplayPoint::new(0, 16), "x after the tab");
    }

    #[test]
    fn line_motion_keeps_the_goal_column_across_widths() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abcdefgh\n日本語\n\nab\tc\r\nabcdefgh");
        send(&mut dispatcher, &mut editor, "C-f C-f C-f C-f C-f");
        assert_eq!(point(&editor), DisplayPoint::new(0, 5));
        send(&mut dispatcher, &mut editor, "C-n");
        assert_eq!(
            point(&editor),
            DisplayPoint::new(1, 4),
            "inside 語: its start"
        );
        send(&mut dispatcher, &mut editor, "C-n");
        assert_eq!(point(&editor), DisplayPoint::new(2, 0), "an empty line");
        send(&mut dispatcher, &mut editor, "C-n");
        assert_eq!(
            point(&editor),
            DisplayPoint::new(3, 2),
            "inside the tab: its start"
        );
        send(&mut dispatcher, &mut editor, "C-n");
        assert_eq!(point(&editor), DisplayPoint::new(4, 5), "back at the goal");
        send(&mut dispatcher, &mut editor, "C-p C-p C-p C-p");
        assert_eq!(point(&editor), DisplayPoint::new(0, 5));
        // Another motion resets the goal.
        send(&mut dispatcher, &mut editor, "C-b C-n");
        assert_eq!(point(&editor), DisplayPoint::new(1, 4));
    }

    #[test]
    fn line_motion_from_a_line_end_stays_at_line_ends() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc\r\n日本語です\nx\nabcdefgh");
        send(&mut dispatcher, &mut editor, "C-e C-n");
        assert_eq!(point(&editor), DisplayPoint::new(1, 10));
        send(&mut dispatcher, &mut editor, "C-n C-n");
        assert_eq!(point(&editor), DisplayPoint::new(3, 8));
        send(&mut dispatcher, &mut editor, "C-a C-p");
        assert_eq!(point(&editor), DisplayPoint::new(2, 0));
        send(&mut dispatcher, &mut editor, "M-> M-<");
        assert_eq!(cursor(&editor), 0);
        send(&mut dispatcher, &mut editor, "M->");
        assert_eq!(point(&editor), DisplayPoint::new(3, 8));
    }

    #[test]
    fn the_window_follows_the_cursor_by_the_fewest_rows_and_columns() {
        let mut dispatcher = Dispatcher::new();
        let long = "x".repeat(30);
        let text: String = (0..30).map(|_| format!("{long}\n")).collect();
        let mut editor = editor(&text);
        for _ in 0..10 {
            send(&mut dispatcher, &mut editor, "C-n");
        }
        assert_eq!((editor.top_row(), editor.window().scroll().left), (1, 0));
        assert_eq!(send(&mut dispatcher, &mut editor, "C-e"), REDRAW);
        assert_eq!((editor.top_row(), editor.window().scroll().left), (1, 11));
        send(&mut dispatcher, &mut editor, "C-b");
        assert_eq!(editor.window().scroll().left, 11, "still in view");
        send(&mut dispatcher, &mut editor, "C-a M->");
        assert_eq!((editor.top_row(), editor.window().scroll().left), (21, 0));
        send(&mut dispatcher, &mut editor, "M-<");
        assert_eq!(editor.window().scroll(), Scroll::default());
    }

    #[test]
    fn page_keys_scroll_by_a_screen() {
        let mut dispatcher = Dispatcher::new();
        let text: String = (0..30).map(|i| format!("{i:02}\n")).collect();
        let mut editor = editor(&text);
        send(&mut dispatcher, &mut editor, "C-v <next>");
        assert_eq!(editor.top_row(), 16);
        assert_eq!(point(&editor), DisplayPoint::new(16, 0));
        send(&mut dispatcher, &mut editor, "M-v <prior>");
        assert_eq!(editor.top_row(), 0);
        assert_eq!(point(&editor), DisplayPoint::new(9, 0));
        // At the start M-v signals and changes nothing.
        assert_eq!(
            send(&mut dispatcher, &mut editor, "M-v"),
            Effects::default()
        );
    }

    #[test]
    fn a_prefix_then_an_unbound_key_changes_nothing() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abcdef");
        send(&mut dispatcher, &mut editor, "C-f C-f C-f");
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-x"),
            Effects::default()
        );
        assert_eq!(
            dispatcher.pending(),
            &"C-x".parse::<KeySequence>().unwrap().0[..]
        );
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-y"),
            Effects::default()
        );
        assert_eq!(cursor(&editor), 3);
        assert!(dispatcher.pending().is_empty());
        // The next key starts afresh.
        assert_eq!(send(&mut dispatcher, &mut editor, "C-f"), REDRAW);
        assert_eq!(cursor(&editor), 4);
    }

    #[test]
    fn c_g_cancels_a_prefix_and_quits_without_one() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc");
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-x C-g"),
            Effects::default()
        );
        assert!(dispatcher.pending().is_empty());
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-g"),
            Effects::default()
        );
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-c"),
            Effects::default()
        );
        assert_eq!(cursor(&editor), 0);
    }

    #[test]
    fn c_x_c_c_exits() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("");
        assert_eq!(
            send(&mut dispatcher, &mut editor, "C-x C-c"),
            Effects {
                redraw: false,
                exit: true,
                prefix: None,
            }
        );
    }

    #[test]
    fn keys_after_an_exit_are_dropped() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc");
        let effects = send(&mut dispatcher, &mut editor, "C-f C-x C-c <right> C-x");
        assert!(effects.exit);
        assert_eq!(cursor(&editor), 1);
        assert!(dispatcher.pending().is_empty());
    }

    #[test]
    fn each_key_of_a_batch_is_reported_on_its_own_up_to_an_exit() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc");
        let keys: KeySequence = "C-f <f35> C-f C-x C-c C-f".parse().unwrap();
        let mut seen = Vec::new();
        let effects = dispatcher.handle_keys_with(&mut editor, keys.0, |editor, effects| {
            seen.push((cursor(editor), effects.redraw, effects.exit));
        });
        assert!(effects.exit);
        assert_eq!(
            seen,
            [
                (1, true, false),
                (1, false, false),
                (2, true, false),
                (2, false, false),
                (2, false, true),
            ],
        );
        assert_eq!(cursor(&editor), 2, "the key after the exit did not run");
    }

    /// Shows the first buffer for which `secret` is what `is_secret` says.
    #[cfg(feature = "dev")]
    fn show_where(ctx: &mut Ctx<'_>, secret: bool) -> Result<(), CommandError> {
        let found = ctx.editor.buffers().find(|(_, b)| b.is_secret() == secret);
        let id = found.map(|(id, _)| id).unwrap();
        ctx.editor.show(id);
        ctx.request_redraw();
        Ok(())
    }

    #[cfg(feature = "dev")]
    #[test]
    fn a_key_around_a_secret_buffer_leaves_no_timing_one_by_one_in_a_batch() {
        use crate::dev::{HandledKey, SecretWatch, Timings};
        use std::time::Instant;
        let mut registry = commands::registry();
        let secret_command = Command {
            name: "show-secret",
            doc: "Show a secret buffer, as `C-x b` will.",
            args: ArgSpec::None,
            reach: oso_core::command::Reach::Look,
            run: |ctx, _| show_where(ctx, true),
            state: None,
        };
        let plain_command = Command {
            name: "show-plain",
            doc: "Show an ordinary buffer, as `C-x b` will.",
            args: ArgSpec::None,
            reach: oso_core::command::Reach::Look,
            run: |ctx, _| show_where(ctx, false),
            state: None,
        };
        registry
            .register_all(&[secret_command, plain_command])
            .unwrap();
        let table = [
            ("C-f", "forward-char"),
            ("<f1>", "show-secret"),
            ("<f2>", "show-plain"),
        ];
        let global = Keymap::from_table(&registry, &table).unwrap();
        let mut dispatcher = Dispatcher::with(registry, global);
        let mut editor = editor("abcdef");
        // A path counts as secret until it is judged.
        editor.add_buffer(Buffer::visiting("/p/.env".into()));

        let mut timings = Timings::new(Instant::now());
        let mut watch = SecretWatch::new(&editor);
        // Only the first and the last key here have nothing secret around them.
        let keys: KeySequence = "C-f <f1> C-f <f2> C-f".parse().unwrap();
        let mut seen = Vec::new();
        dispatcher.handle_keys_with(&mut editor, keys.0, |editor, effects| {
            let withheld = watch.after_key(editor);
            seen.push(withheld);
            let key = HandledKey {
                redraw: effects.redraw,
                withheld,
            };
            timings.key_handled(Instant::now(), key);
        });
        assert_eq!(seen, [false, true, true, true, false]);
        timings.frame_presented(true, false);
        let taken = timings.take();
        let samples = taken["key_latency_us"].as_array().map(Vec::len);
        assert_eq!(
            samples,
            Some(1),
            "the key before the secret one was dropped"
        );
    }

    fn explode(ctx: &mut Ctx<'_>, _: Args) -> Result<(), CommandError> {
        ctx.editor.current_mut().0.selections = oso_core::selection::SelectionSet::new(2);
        panic!("deliberate panic in a test command");
    }

    #[test]
    fn a_panicking_command_does_not_stop_the_editor() {
        let mut registry = commands::registry();
        registry
            .register(Command {
                name: "explode",
                doc: "Panic, to test the command boundary.",
                args: ArgSpec::None,
                reach: oso_core::command::Reach::Look,
                run: explode,
                state: None,
            })
            .unwrap();
        let global =
            Keymap::from_table(&registry, &[("C-c p", "explode"), ("C-f", "forward-char")])
                .unwrap();
        let mut dispatcher = Dispatcher::with(registry, global);
        let mut editor = editor("abcdef");
        assert_eq!(send(&mut dispatcher, &mut editor, "C-c p"), REDRAW);
        assert_eq!(cursor(&editor), 2);
        assert!(dispatcher.pending().is_empty());
        assert_eq!(send(&mut dispatcher, &mut editor, "C-f"), REDRAW);
        assert_eq!(cursor(&editor), 3);
    }

    #[test]
    fn run_command_runs_by_name_with_its_argument() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abcdef");
        let (effects, result) = dispatcher.run_command(&mut editor, "forward-char", None);
        assert_eq!((effects, result), (REDRAW, Ok(())));
        assert_eq!(cursor(&editor), 1);
        let (_, result) = dispatcher.run_command(&mut editor, "forward-char", Some(3));
        assert_eq!(result, Ok(()));
        assert_eq!(cursor(&editor), 4);
        let (_, result) = dispatcher.run_command(&mut editor, "backward-char", Some(-1));
        assert_eq!(result, Ok(()));
        assert_eq!(cursor(&editor), 5);
    }

    #[test]
    fn run_command_scrolls_to_the_cursor_and_asks_to_exit() {
        let mut dispatcher = Dispatcher::new();
        let text: String = (0..100).map(|i| format!("{i}\n")).collect();
        let mut editor = editor(&text);
        let (_, result) = dispatcher.run_command(&mut editor, "next-line", Some(50));
        assert_eq!(result, Ok(()));
        assert_eq!(editor.top_row(), 41);
        let (effects, result) =
            dispatcher.run_command(&mut editor, "save-buffers-kill-terminal", None);
        assert!(effects.exit);
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn run_command_reports_errors_and_keeps_what_they_changed() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc");
        let (effects, result) = dispatcher.run_command(&mut editor, "no-such-command", None);
        assert_eq!(effects, Effects::default());
        assert_eq!(result, Err("no command named \"no-such-command\"".into()));
        let (effects, result) = dispatcher.run_command(&mut editor, "forward-char", Some(10));
        assert_eq!(result, Err("forward-char: End of buffer".into()));
        assert_eq!(effects, REDRAW, "it moved as far as it could");
        assert_eq!(cursor(&editor), 3);
    }

    #[test]
    fn run_command_reports_a_panic_and_an_unwanted_argument() {
        let mut registry = oso_core::command::Registry::new();
        registry
            .register(Command {
                name: "explode",
                doc: "Panics.",
                args: ArgSpec::None,
                reach: oso_core::command::Reach::Look,
                run: explode,
                state: None,
            })
            .unwrap();
        let mut dispatcher = Dispatcher::with(registry, Keymap::new());
        let mut editor = editor("abc");
        let (effects, result) = dispatcher.run_command(&mut editor, "explode", None);
        assert_eq!(result, Err("explode panicked".into()));
        assert!(effects.redraw, "what it changed may be visible");
        let (effects, result) = dispatcher.run_command(&mut editor, "explode", Some(1));
        assert_eq!(result, Err("explode takes no argument".into()));
        assert_eq!(effects, Effects::default(), "it did not run");
    }

    #[test]
    fn a_restored_prefix_waits_for_its_next_key_and_runs_nothing() {
        let mut dispatcher = Dispatcher::new();
        let mut editor = editor("abc");
        let keys = |s: &str| s.parse::<KeySequence>().unwrap().0;
        dispatcher.restore_pending(&mut editor, &keys("C-x"));
        assert_eq!(dispatcher.pending(), keys("C-x"));
        assert!(send(&mut dispatcher, &mut editor, "C-c").exit);

        // Not a prefix any more: a command, or nothing at all.
        dispatcher.restore_pending(&mut editor, &keys("C-f"));
        assert!(dispatcher.pending().is_empty());
        assert_eq!(cursor(&editor), 0, "the command did not run");
        dispatcher.restore_pending(&mut editor, &keys("C-x C-z C-z"));
        assert!(dispatcher.pending().is_empty());
    }
}
