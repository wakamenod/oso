//! What answers a native session's request only as the person's key is pressed (ADR 0180, ADR 0182):
//! not from a keyboard macro, nor from input held while something else went on, nor by the repeat of
//! a key held down, as none of them is a key pressed now; and what needs spaces while they are off
//! (ADR 0194).
//!
//! Must not depend on: `app` or winit; key sequences stay testable without a window.

use oso_core::command::{Args, CommandError, CommandId, ExecuteError, Invocation};
use oso_core::editor::Editor;

use super::{Dispatcher, Effects};
use crate::commands::agent_sessions::{ANSWERS, SPACES_OFF, WRITTEN, needs_spaces};

const MACRO: &str = "A macro answers no request";
const HELD: &str = "Typed before oso was ready: press it again to answer";
const REPEATS: &str = "A held key answers once: let it go, and press it again";

impl Dispatcher {
    /// Why command `id` does not run now, if it answers a request and the person did not just press
    /// its key.
    pub(super) fn answer_refused(&self, editor: &Editor, id: CommandId) -> Option<ExecuteError> {
        let name = self.registry.get(id)?.name;
        let macro_runs = editor.macro_replaying();
        let why = match () {
            () if macro_runs && WRITTEN.contains(&name) => MACRO,
            () if !ANSWERS.contains(&name) => return None,
            () if macro_runs => MACRO,
            () if self.runs_held => HELD,
            () if self.presses.repeats => REPEATS,
            () => return None,
        };
        Some(ExecuteError::Failed {
            command: name,
            error: CommandError::new(why),
        })
    }

    /// Why command `id` does not run, or read what it asks, while spaces are off (ADR 0194):
    /// said in the echo area at once, before any prompt opens.
    pub(super) fn spaces_refused(
        &self,
        editor: &mut Editor,
        id: CommandId,
    ) -> Option<ExecuteError> {
        let name = self.registry.get(id)?.name;
        if editor.spaces_on() || !needs_spaces(name) {
            return None;
        }
        editor.message(SPACES_OFF);
        Some(ExecuteError::Failed {
            command: name,
            error: CommandError::new(SPACES_OFF),
        })
    }

    /// What the command `id` comes to where it does not run now, before any prompt opens: refused while spaces are
    /// off, or held until it is known whether its file's project is trusted.
    pub(super) fn stopped_first(
        &mut self,
        editor: &mut Editor,
        (id, args): (CommandId, Args),
        invocation: Invocation<'_>,
    ) -> Option<(Effects, Result<(), ExecuteError>)> {
        if let Some(refused) = self.spaces_refused(editor, id) {
            return Some((Effects::default(), Err(refused)));
        }
        let held = invocation.answer.is_none() && self.hold_command(editor, id, args);
        let redraw = Effects {
            redraw: true,
            ..Effects::default()
        };
        held.then_some((redraw, Ok(())))
    }

    /// Whether the key handled next is the repeat of one held down, as the host was told.
    pub fn set_key_repeats(&mut self, repeats: bool) {
        self.presses.repeats = repeats;
    }

    /// Runs `work` with what it runs taken as no input of the person's: it lets no mark go.
    pub(crate) fn not_as_input<R>(&mut self, work: impl FnOnce(&mut Self) -> R) -> R {
        let outer = std::mem::replace(&mut self.not_input, true);
        let out = work(self);
        self.not_input = outer;
        out
    }

    /// Runs `run`, which handles input held until now.
    pub(super) fn as_held(
        &mut self,
        editor: &mut Editor,
        run: impl FnOnce(&mut Self, &mut Editor) -> Effects,
    ) -> Effects {
        let before = std::mem::replace(&mut self.runs_held, true);
        let effects = run(self, editor);
        self.runs_held = before;
        effects
    }
}

#[cfg(test)]
mod tests {
    use oso_core::buffer::Mode;
    use oso_core::editor::{Editor, NativeAction, SessionRequest};
    use oso_core::key::KeySequence;

    use super::{ANSWERS, Dispatcher, MACRO, WRITTEN};
    use crate::commands::agent_sessions::{PLAN_COMMANDS, REQUEST_COMMANDS};
    use crate::commands::registry;

    fn line(editor: &mut Editor) {
        let line = editor.add_internal_buffer("*request: s*", Mode::Request);
        editor.show(line);
    }

    fn send(d: &mut Dispatcher, editor: &mut Editor, keys: &str) {
        let keys: KeySequence = keys.parse().unwrap();
        for key in keys.0 {
            d.handle_key(editor, key);
        }
    }

    fn actions(editor: &mut Editor) -> Vec<NativeAction> {
        (editor.take_session_requests().into_iter())
            .filter_map(|request| match request {
                SessionRequest::Native { action, .. } => Some(action),
                _ => None,
            })
            .collect()
    }

    /// Every command of a plan and of a line answers, is what was written for an answer, or
    /// is named here: a new one is placed.
    #[test]
    fn every_command_of_a_request_is_placed() {
        const NO_ANSWER: [&str; 13] = [
            "native-plan-edit",
            "native-plan-cancel",
            "native-request-input",
            "native-request-read-on",
            "native-request-read-back",
            "native-request-first",
            "native-request-last",
            "native-request-leave",
            "native-session-request",
            // A call's questions' float: the mark moves (ADR 0310).
            "native-request-next-choice",
            "native-request-previous-choice",
            "native-request-next-question",
            "native-request-previous-question",
        ];
        for command in PLAN_COMMANDS.iter().chain(REQUEST_COMMANDS) {
            let placed = [ANSWERS, WRITTEN, &NO_ANSWER[..]]
                .iter()
                .filter(|names| names.contains(&command.name))
                .count();
            assert_eq!(placed, 1, "{}", command.name);
        }
        for name in ANSWERS.iter().chain(WRITTEN) {
            assert!(registry().lookup(name).is_some(), "{name}");
        }
    }

    /// A plan's and a question's answers, as a line's: from a macro, held, and repeated.
    #[test]
    fn only_a_key_pressed_now_answers_of_every_kind() {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        let refused = |d: &Dispatcher, editor: &Editor, name: &str| {
            d.answer_refused(editor, registry().lookup(name).unwrap())
                .is_some()
        };
        let all = || ANSWERS.iter().chain(WRITTEN);
        assert!(all().all(|name| !refused(&d, &editor, name)));
        d.set_key_repeats(true);
        assert!(ANSWERS.iter().all(|name| refused(&d, &editor, name)));
        assert!(WRITTEN.iter().all(|name| !refused(&d, &editor, name)));
        assert!(!refused(&d, &editor, "native-request-read-on"));
        d.set_key_repeats(false);
        d.as_held(&mut editor, |d, editor| {
            assert!(ANSWERS.iter().all(|name| refused(d, editor, name)));
            assert!(WRITTEN.iter().all(|name| !refused(d, editor, name)));
            oso_core::command::Effects::default()
        });
    }

    #[test]
    fn a_macro_answers_no_request() {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        line(&mut editor);
        send(&mut d, &mut editor, "C-x ( y C-x )");
        assert_eq!(actions(&mut editor), [NativeAction::Allow]);
        send(&mut d, &mut editor, "C-x e");
        let refused = |name: &str| {
            let id = registry().lookup(name).unwrap();
            d.answer_refused(&editor, id).is_some()
        };
        assert!(ANSWERS.iter().chain(WRITTEN).all(|name| refused(name)));
        assert!(!refused("native-request-read-on"));
        let soon = std::time::Instant::now() + std::time::Duration::from_secs(5);
        d.replay(&mut editor, soon);
        assert_eq!(actions(&mut editor), [], "its only key is the answer");
        let said = editor.messages_buffer();
        let said = editor.buffer(said).unwrap().text().to_string();
        assert!(said.contains(MACRO), "{said}");
        send(&mut d, &mut editor, "n");
        assert_eq!(actions(&mut editor), [NativeAction::Deny]);
    }

    /// What an input method commits, and a paste, is text, which a line takes none of.
    #[test]
    fn a_text_that_is_committed_or_typed_by_no_key_answers_no_request() {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        line(&mut editor);
        d.commit_text(&mut editor, "y");
        d.insert_text(&mut editor, "n");
        assert_eq!(actions(&mut editor), []);
        assert_eq!(editor.current().1.text().to_string(), "");
    }

    /// A key held behind a yank answers nothing.
    #[test]
    fn a_key_typed_behind_a_yank_answers_no_request() {
        use oso_core::kill::FromClipboard;
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        send(&mut d, &mut editor, "C-y y SPC n");
        assert!(d.take_clipboard_request().is_some());
        line(&mut editor);
        d.clipboard_answered(&mut editor, &FromClipboard::Nothing);
        assert_eq!(actions(&mut editor), [NativeAction::ReadOn(1)]);
        send(&mut d, &mut editor, "n");
        assert_eq!(actions(&mut editor), [NativeAction::Deny]);
    }

    /// Nor one held behind a macro's replay.
    #[test]
    fn a_key_typed_while_a_macro_replays_answers_no_request() {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        send(&mut d, &mut editor, "C-x ( C-f C-x ) C-x e");
        send(&mut d, &mut editor, "y SPC");
        line(&mut editor);
        let soon = std::time::Instant::now() + std::time::Duration::from_secs(5);
        d.replay(&mut editor, soon);
        assert_eq!(actions(&mut editor), [NativeAction::ReadOn(1)]);
    }

    /// Nor one held behind a long replacement.
    #[test]
    fn a_key_typed_while_work_went_on_answers_no_request() {
        let (mut d, mut editor) = super::super::motion_tests::at(&"a ".repeat(3000), &[0]);
        send(&mut d, &mut editor, "M-% a RET b RET !");
        send(&mut d, &mut editor, "y SPC");
        while editor.replace_works() {
            editor.replace_continue();
        }
        line(&mut editor);
        d.run_held_during_all(&mut editor);
        assert_eq!(actions(&mut editor), [NativeAction::ReadOn(1)]);
    }

    #[test]
    fn input_held_until_now_answers_no_request_and_does_what_else_it_does() {
        let (mut d, mut editor) = (Dispatcher::new(), Editor::default());
        line(&mut editor);
        d.as_held(&mut editor, |d, editor| {
            send(d, editor, "y C-u y n N C-c C-k SPC");
            oso_core::command::Effects::default()
        });
        assert_eq!(actions(&mut editor), [NativeAction::ReadOn(1)]);
        send(&mut d, &mut editor, "C-u y C-c C-k");
        assert_eq!(
            actions(&mut editor),
            [NativeAction::Unread, NativeAction::Deny]
        );
    }
}
