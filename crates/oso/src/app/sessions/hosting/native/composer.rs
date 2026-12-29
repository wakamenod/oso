//! A native session's composer in the app (ADR 0165, step 2, the author's Q1 (a); ADR 0170):
//! `*compose: NAME*`, an editable buffer withheld from agents, docked under the session's
//! transcript. What it sends goes to the session's standard input, or waits in the queue,
//! whose rules are `sessions::native::queue`'s: this carries out what they come to, and
//! `queued` draws the queue and acts on its rows.
//!
//! Must not depend on: key presses or how a frame is drawn; the commands ask, and this carries
//! out.
//!
//! - What the composer holds is measured before it is copied: nothing longer than
//!   [`MAX_MESSAGE`] is copied out of it, and nothing is sent from a buffer that is no longer
//!   in `Composer` mode or that a yank turned secret.
//! - The queue goes from one place, `queued`'s `send_waiting_queues`, after each event.
//! - What holds it is logged by `queue_log`, counts and flags only, under its own target.
//! - What oso sends a native session is put into the composer, or a review's confirmed
//!   question sent, by `composed` (part 2f).
//! - A send while a dictation's fix runs waits for it, in `held` (ADR 0175, step 2).
//! - What goes into the turn under way is `steering`'s (ADR 0303).
//! - What the person sent, and `M-p` over it, is `past`'s.
//! - What `@cursor` and the like in a draft stand for, and the send that puts it in, is
//!   `references`' (ADR 0373).
//! - What an empty composer's placeholder says is `placeholder`'s (ADR 0170).
//! - A draft that begins with `!` is a shell command, which `shell` runs (ADR 0374).
//! - Which window carries it, and going there and back, is `windows`'.

mod composed;
mod held;
mod hidden;
mod past;
mod placeholder;
mod queue_log;
mod queued;
mod references;
mod says;
mod shell;
mod steering;
mod windows;

pub(in crate::app) use placeholder::Placeholder;
use references::Stood;
pub(in crate::app) use says::Says;
pub(super) use says::run_of;
pub(in crate::app) use steering::Way;
pub(super) use steering::next_turn_comes;

use oso_core::buffer::{BufferId, Mode, Replacement};
use oso_core::editor::{Editor, NativeAction};
use oso_core::window::DockSlot;

use super::NativeSessions;
use super::interrupting::Interrupted;
use crate::app::App;
use crate::app::sessions::withheld_draft;
use crate::sessions::native::letters::Letters;
use crate::sessions::native::queue::{MAX_MESSAGE, Message, Queue, Refusal, Sent, Turn};
use crate::sessions::native::steering::Steering;
use crate::sessions::state::Target;
use crate::sessions::stream::NotSent;
use crate::sessions::worker::{Job, SessionKey};

/// What a key to a composer that is not shown says.
const HIDDEN: &str = "The composer is hidden: the window is too short for it";

/// What a native session keeps of its composer.
#[derive(Debug, Default)]
pub(super) struct Composing {
    /// `*compose: NAME*`, once docked.
    pub(super) buffer: Option<BufferId>,
    queue: Queue,
    /// The message of another agent's to it (ADR 0370).
    pub(super) letters: Letters,
    /// The messages of the queue's rows as drawn, so that point stays on its own.
    drawn: Vec<u64>,
    /// The width the queue's rows were drawn for, and whether point was on them, so that they are
    /// drawn again once either changes; `None` once the keys they name may have.
    looked: Option<(usize, bool)>,
    /// The CLI's prompt suggestion since its turn ended, until a turn starts, the person
    /// sends or the process ends (part 3f), which its empty composer's placeholder shows.
    pub(super) suggestion: Option<String>,
    /// Where `M-p` is in the history, while it walks it.
    walk: Option<past::Walk>,
    /// A turn is under way: what is sent now is queued.
    pub(super) busy: bool,
    /// Whether its process takes a message into a turn (ADR 0303).
    pub(super) steering: Steering,
    /// When the turn under way started, as far as the stream said it: what `oso-restart`
    /// carries of it (ADR 0281).
    pub(super) turn_since: Option<std::time::Instant>,
    /// A send that waits for a dictation's fix (ADR 0175, step 2).
    held: Option<held::Held>,
    /// What the log last said of the queue at debug, so that it says it once a change.
    logged: Option<queue_log::Seen>,
    /// What the names in its draft stand for (ADR 0373).
    referring: references::Referring,
    /// What was typed for each of the last messages sent into a turn with such a name, by its id.
    steered: steering::Steered,
    /// The shell commands run from it (ADR 0374).
    shell: shell::Commands,
    /// What it says its send key does (ADR 0305), as the last frame had it.
    says: Option<says::Says>,
    /// What the row above it says its session does, as the last frame had it (`doing`).
    pub(super) doing: Option<crate::sessions::native::doing::Doing>,
    /// Whether its calls under way run, as the last frame had it, and none waits (`doing`).
    pub(super) runs: bool,
}

/// Whose a message is that oso writes to a session, as its row says.
#[derive(Clone, Copy, Debug)]
pub(super) enum Whose<'a> {
    Person,
    /// oso's own wake, whose row says this (ADR 0302).
    Oso(&'a str),
    /// Another agent's, below oso's line (ADR 0370).
    Agent,
}

impl Composing {
    /// A composer of a session whose turn is under way if `busy`, as its first message's is.
    pub(super) fn starting(busy: bool) -> Self {
        Self {
            busy,
            ..Self::default()
        }
    }

    /// The person's messages that wait, and whether they are paused.
    pub(super) fn queue(&self) -> &Queue {
        &self.queue
    }

    /// How many messages wait.
    pub(super) fn queued(&self) -> usize {
        self.queue.waiting().len()
    }

    /// The process runs again after it ended: the queue waits for an empty `C-c C-c`.
    pub(super) fn resumed(&mut self) {
        self.queue.resumed();
    }

    /// The person interrupted the turn: the queue waits for them (step 2c).
    pub(super) fn interrupted(&mut self) {
        self.queue.interrupted();
    }
}

/// A new composer of the session named `name`, docked under its transcript `transcript`. Its
/// long lines wrap, as its window's height counts them (ADR 0170). It stands in the session's
/// directory, as its transcript does, not in that of the buffer shown now (ADR 0141).
pub(super) fn new_docked_composer(
    editor: &mut Editor,
    transcript: BufferId,
    name: &str,
) -> BufferId {
    let name = format!("*compose: {name}*");
    let id = withheld_draft(editor, &name, Mode::Composer, "");
    editor.set_buffer_directory(id, editor.process_directory(transcript));
    editor.set_wraps(id, true);
    editor.set_dock(transcript, DockSlot::Composer, Some(id));
    id
}

/// A composer `id` that holds nothing is unmodified: what it held was sent, queued, given up or
/// cleared, and nothing in it is at risk, so neither its modeline nor an exit counts it. One
/// that holds text is left as it is.
pub(super) fn settle_empty(editor: &mut Editor, id: BufferId) {
    let Some(buffer) = editor.buffer_mut(id) else {
        return;
    };
    if buffer.mode() == Mode::Composer && buffer.text().is_empty() && buffer.is_modified() {
        let now = buffer.content_id();
        buffer.mark_saved(now);
    }
}

impl NativeSessions {
    /// The session whose composer `buffer` is.
    fn composer_session(&self, buffer: BufferId) -> Option<SessionKey> {
        (self.map.iter())
            .find_map(|(key, native)| (native.composing.buffer == Some(buffer)).then_some(*key))
    }
}

impl App {
    /// Makes native session `key`'s composer, `*compose: NAME*`, and docks it under its
    /// transcript `transcript`.
    pub(super) fn dock_composer(&mut self, key: SessionKey, transcript: BufferId, name: &str) {
        let id = new_docked_composer(&mut self.editor, transcript, name);
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.buffer = Some(id);
        }
    }

    /// Native session `key`'s composer, docked again if the person killed it; the edit of a
    /// queued message it held is given up.
    pub(super) fn composer(&mut self, key: SessionKey) -> Option<BufferId> {
        let native = self.hosting.natives.map.get_mut(&key)?;
        let kept = native.composing.buffer;
        if let Some(id) = kept.filter(|id| self.editor.buffer(*id).is_some()) {
            return Some(id);
        }
        native.composing.queue.give_up_edit();
        let transcript = native.buffer;
        let name = self.hosting.table.get(key)?.name.clone();
        self.dock_composer(key, transcript, &name);
        self.draw_queue(key);
        self.hosting.natives.map.get(&key)?.composing.buffer
    }

    /// The native session whose composer `buffer` is.
    pub(in crate::app) fn composer_session(&self, buffer: BufferId) -> Option<SessionKey> {
        self.hosting.natives.composer_session(buffer)
    }

    /// Carries out a composer's or a queue's `action` for native session `key`, at `offset`
    /// of its transcript when the key was there. Whether `action` is one of them.
    pub(super) fn composer_key(
        &mut self,
        key: SessionKey,
        offset: Option<usize>,
        action: NativeAction,
    ) -> bool {
        match action {
            // While a dictation's fix runs, the send waits for it to end, and then sends the
            // fixed text (ADR 0175, step 2).
            NativeAction::Send | NativeAction::SendQueued | NativeAction::SendNow
                if self.hold_send_for_fix(key, action == NativeAction::SendQueued) => {}
            NativeAction::Send => self.composer_send(key, Way::Usual, None),
            NativeAction::SendQueued => self.composer_send(key, Way::Queue, None),
            NativeAction::SendNow => self.composer_send(key, Way::Now, None),
            // From the transcript, an interrupt alone (step 2c).
            NativeAction::Cancel if offset.is_some() => self.person_interrupts(key),
            // A send that waits for a fix is dropped, and nothing more.
            NativeAction::Cancel if self.drop_held_send(key) => {}
            NativeAction::Cancel => self.composer_cancel(key),
            NativeAction::History(count) => self.composer_history(key, count),
            NativeAction::PastPrompt => self.put_past_prompt(key),
            NativeAction::Transcript => self.composer_go(key, false),
            NativeAction::Hide => self.composer_hide(key),
            NativeAction::Compose => self.composer_go(key, true),
            NativeAction::Request => self.go_to_request(key),
            NativeAction::Queue => self.queue_go(key, 0),
            NativeAction::Suggestion => self.suggestion_to_composer(key),
            // The transcript's and the composer's `S-TAB` (part 3b).
            NativeAction::CycleMode => self.native_cycle_mode(key),
            NativeAction::Open if self.shell_row_opens(key, offset) => {}
            NativeAction::DropQueued if self.shell_row_stops(key, offset) => {}
            NativeAction::Open => match offset.and_then(|at| self.queued_at(key, at)) {
                Some(id) => self.queued_take_back(key, id),
                None => return false,
            },
            NativeAction::DropQueued if offset.is_some_and(|at| self.on_wake_row(key, at)) => {
                self.drop_wake(key);
            }
            NativeAction::DropQueued if offset.is_some_and(|at| self.on_letter_row(key, at)) => {
                self.drop_letter(key);
            }
            NativeAction::EditQueued | NativeAction::DropQueued | NativeAction::MoveQueued(_) => {
                match offset.and_then(|at| self.queued_at(key, at)) {
                    Some(id) => self.queued_act(key, id, action),
                    None => self.editor.message("No queued message here"),
                }
            }
            // `native_key` makes it `Open` first (ADR 0198).
            NativeAction::Visit(_)
            | NativeAction::Toggle { .. }
            | NativeAction::CopyMarkdown
            | NativeAction::Prompt(_)
            | NativeAction::Tool(_)
            | NativeAction::Allow
            | NativeAction::Deny
            | NativeAction::Note
            | NativeAction::Choice(_)
            | NativeAction::Question(_)
            | NativeAction::Mark
            | NativeAction::Take
            | NativeAction::Pick(_)
            | NativeAction::ReadOn(_)
            | NativeAction::Unread
            | NativeAction::ReadEarlier
            | NativeAction::Todo
            | NativeAction::Pictures
            | NativeAction::Picture(_)
            | NativeAction::EditPlan
            | NativeAction::Approve(_)
            | NativeAction::Confirmed
            | NativeAction::RemoteControl
            | NativeAction::RemoteConfirmed
            | NativeAction::RemoteAddress
            | NativeAction::SideQuestionAsk
            | NativeAction::SideQuestionCancel
            | NativeAction::SideQuestionCopy
            | NativeAction::SideQuestionClear => return false,
        }
        self.request_redraw();
        true
    }

    /// Where native session `key` is, for the queue's rules.
    pub(super) fn turn(&self, key: SessionKey) -> Option<Turn> {
        let native = self.hosting.natives.map.get(&key)?;
        Some(Turn {
            busy: native.composing.busy,
            run: says::run_of(native, self.native_awaited(key)),
            // A restart under way sends nothing queued (part 4b). An exit or a restart that only
            // waits for the sessions does: its turn holds the wait again, where the exit would
            // lose the message and the restart refuse it (amended 2026-11-29).
            leaving: self.restart_holds(),
        })
    }

    /// `C-c C-c`: sends the composer's text now, also into the turn under way (ADR 0303), queues it,
    /// or puts an edited queued message back in its place, as the queue's rules say, or as `way`
    /// has it. With `held`, a send that waited for a fix, its names stand for what they did then.
    pub(super) fn composer_send(&mut self, key: SessionKey, way: Way, held: Option<Stood>) {
        let Some(id) = self.composer(key) else {
            return;
        };
        let Some(buffer) = self.editor.buffer(id) else {
            return;
        };
        if buffer.mode() != Mode::Composer {
            return self.editor.message("This buffer is no longer the composer");
        }
        // A yank of a secret entry turns the message secret: it stays here, as a review
        // message's does (ADR 0122).
        if buffer.is_secret() {
            return self.editor.message(SECRET);
        }
        // Measured before it is copied.
        if buffer.text().len() > MAX_MESSAGE {
            return self.editor.message(TOO_LONG);
        }
        let typed = buffer.text().to_string();
        if self.command_from_composer(key, id, &typed, held.is_some()) {
            return;
        }
        // What its names stand for goes with it (ADR 0373).
        let Some(message) =
            (self.names_agreed(key, held)).and_then(|stood| self.put_together(key, typed, &stood))
        else {
            return;
        };
        // A side question is asked beside the queue, never sent (ADR 0239).
        if self.side_from_composer(key, &message) {
            return;
        }
        // `/clear` would leave the conversation oso follows (step 2d, Q2 (a)).
        if self.slash_refused(key, &message) || self.set_from_composer(key, &message) {
            return;
        }
        let (Some(turn), Some(native)) = (self.turn(key), self.hosting.natives.map.get_mut(&key))
        else {
            return;
        };
        let taken = message.typed().to_owned();
        let (sent, why) = steering::decided(native, message, turn, way);
        // Sent or queued: the window it was written in follows again.
        let mut went = true;
        match sent {
            Sent::Now(text) if self.deliver(key, &text) => self.sent_from_composer(key, &taken),
            // The person's text stays in the composer, and the queue waits for the person.
            Sent::Now(_) => {
                went = false;
                self.not_sent(key, None);
            }
            Sent::Steered(text) if self.steer(key, &text) => self.sent_from_composer(key, &taken),
            Sent::Steered(_) => went = false,
            Sent::Interrupts(text) => went = self.interrupt_and_steer(key, &text),
            Sent::Next(text) if !self.deliver(key, &text) => {
                went = false;
                self.not_sent(key, Some(text));
            }
            Sent::Next(_) => {}
            Sent::Resumed => {
                went = false;
                self.editor.message("The queue goes on once the turn ends");
            }
            Sent::Queued(count) => {
                self.log_queued(key, count, false, turn);
                self.sent_from_composer(key, &taken);
                self.say_queued(key, count, turn, why);
            }
            // It goes first, the queue not paused: a send now is a send (Q1 (a)).
            Sent::Ahead(count) => {
                self.log_queued(key, count, true, turn);
                self.sent_from_composer(key, &taken);
                self.interrupt_for_queued(key);
            }
            Sent::PutBack => {
                went = false;
                self.sent_from_composer(key, &taken);
            }
            Sent::Refused(why) => {
                went = false;
                self.editor.message(not_queued(why));
            }
        }
        self.draw_queue(key);
        if went {
            self.transcript_to_end(key);
        }
    }

    /// Writes `text` to native session `key` as the person's message. Whether it went.
    fn deliver(&mut self, key: SessionKey, text: &str) -> bool {
        self.write_message(key, text, Whose::Person)
    }

    /// Writes `text`, oso's wake whose row says `summary`, to native session `key` (ADR 0302):
    /// as the person's message goes, but its row is oso's. Whether it went.
    pub(super) fn write_wake(&mut self, key: SessionKey, text: &str, summary: &str) -> bool {
        self.write_message(key, text, Whose::Oso(summary))
    }

    /// Writes `text` to native session `key`, its row being `whose`. Whether it went.
    pub(super) fn write_message(&mut self, key: SessionKey, text: &str, whose: Whose<'_>) -> bool {
        // Every message passes here: one queued before the list named an alias too.
        if self.slash_refused(key, text) {
            return false;
        }
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return false;
        };
        let Some(stream) = &native.stream else {
            return false;
        };
        match stream.send(text) {
            Ok(()) => {
                let starts = !native.composing.busy;
                native.composing.note_turn(key, true, "oso wrote");
                // The CLI replays no command it runs: the person's row is shown now (step 2d).
                // Any other message shows as being sent, until its replay.
                let change = match (whose, native.commands.runs(text)) {
                    (Whose::Agent, _) => native.rows.sent_first(text),
                    (Whose::Oso(summary), _) => native.rows.sent_wake(text, summary),
                    (Whose::Person, true) => Some(native.rows.sent_command(text)),
                    (Whose::Person, false) => native.rows.sent(text),
                };
                super::draw(&mut self.editor, native, change);
                // A `/model` or `/effort` is noted once its turn's result says it was taken.
                native.choice.sent(&native.commands, text);
                // So that an exit asks about it at once, before the stream replays it (ADR
                // 0133); a local command's result ends it again.
                if let Some(worker) = &self.sessions {
                    worker.send(Job::Stream(key, Target::Working));
                }
                native.spoke = true;
                native.composing.suggestion = None;
                // A turn starts: an exit or a restart that waits for the sessions waits for
                // it too.
                self.idle_quit.restart();
                self.restart.wait.restart();
                // Its host keeps the turn's start for the next oso (ADR 0312, step 4a).
                if starts {
                    self.keep_in_host(key);
                }
                true
            }
            Err(NotSent::Full) => {
                self.editor
                    .message("The session is not reading what it is sent; nothing is sent");
                false
            }
            Err(NotSent::Closed) => {
                self.editor.message("The session's input is closed");
                false
            }
            Err(NotSent::Unable) => {
                self.editor
                    .message("The session cannot take that now; nothing is sent");
                false
            }
        }
    }

    /// What the queue gave was not written: the queue's own (`Some`) goes back first, and the
    /// queue waits for the person.
    fn not_sent(&mut self, key: SessionKey, queued: Option<Message>) {
        queue_log::not_written(key, queued.is_some(), "was not written");
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.queue.failed(queued);
        }
    }

    /// Native session `key`'s process ended: no turn runs, and the queue waits for the person.
    pub(super) fn composer_ended(&mut self, key: SessionKey) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.busy = false;
            native.composing.steering.process_ended();
            native.composing.queue.ended();
            native.composing.suggestion = None;
        }
        self.letter_ended(key);
        self.draw_queue(key);
    }

    /// Native session `key`'s process ended to resume: no turn runs, and the queue stays as
    /// the interrupt left it (step 2c).
    pub(super) fn composer_idle(&mut self, key: SessionKey) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.busy = false;
            native.composing.steering.process_ended();
        }
    }

    /// `C-c C-k`: gives up the edit of a queued message, or else interrupts the turn under
    /// way (step 2c).
    fn composer_cancel(&mut self, key: SessionKey) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if native.composing.queue.editing().is_none() {
            return self.person_interrupts(key);
        }
        native.composing.queue.give_up_edit();
        self.set_composer_text(key, "");
        self.draw_queue(key);
    }

    /// The person's `C-c C-k` with no edit to give up, from the composer or the transcript:
    /// the turn under way is interrupted, and the queue waits for them; with none, its subagents'.
    fn person_interrupts(&mut self, key: SessionKey) {
        if self.native_interrupt(key, true) == Interrupted::NoTurn && !self.stop_subagents(key) {
            self.editor.message("No turn runs to interrupt");
        }
    }

    /// Puts `text` in native session `key`'s composer, in place of what is there.
    pub(super) fn set_composer_text(&mut self, key: SessionKey, text: &str) {
        let Some(id) = self.composer(key) else {
            return;
        };
        let Some(len) = self.editor.buffer(id).map(|buffer| buffer.text().len()) else {
            return;
        };
        if len == 0 && text.is_empty() {
            return;
        }
        let edit = Replacement {
            range: 0..len,
            text,
        };
        let _ = self.editor.apply_edits(id, &[edit]);
        // Nothing in it was chosen from a list here.
        self.editor.forget_chosen(id);
        // Emptied by oso, as a send does, it is no longer modified.
        settle_empty(&mut self.editor, id);
    }

    /// After each event: each native session's composer that holds nothing, as the person
    /// cleared it, is not modified, so that an exit counts none of them.
    pub(super) fn settle_empty_composers(&mut self) {
        let docked = (self.hosting.natives.map.values()).filter_map(|n| n.composing.buffer);
        for id in docked {
            settle_empty(&mut self.editor, id);
        }
    }

    /// Whether native session `key`'s composer holds nothing, read without a copy.
    pub(super) fn composer_empty(&self, key: SessionKey) -> bool {
        let id = (self.hosting.natives.map.get(&key)).and_then(|native| native.composing.buffer);
        id.and_then(|id| self.editor.buffer(id))
            .is_none_or(|buffer| buffer.text().is_empty())
    }
}

/// Why a message that holds secret text stays in the composer.
const SECRET: &str = "The message holds secret text, which is not sent: C-x k drops it";

/// Why a message past [`MAX_MESSAGE`] is not sent.
const TOO_LONG: &str = "The message is over 64 KiB";

/// What `C-c C-c` says as the queue refuses a message.
fn not_queued(why: Refusal) -> &'static str {
    match why {
        Refusal::Empty => "The message is empty",
        Refusal::TooLong => TOO_LONG,
        Refusal::Full => "The queue is full: wait for a turn to end",
        Refusal::Editing => "A queued message is edited here: C-c C-c puts it back first",
    }
}

#[cfg(test)]
mod tests;
