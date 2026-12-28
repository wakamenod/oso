//! A message of the person's into the turn of a session on opencode (ADR 0303, step 2; ADR 0341, step 8.4):
//! whether it takes one, what comes of one that no turn took, and that one the turn left unread is read.
//!
//! Must not depend on: key presses, how a frame is drawn, or opencode's lines: `reader::steering` says what became
//! of each, and `composer::steering` sends it.
//!
//! - One waits for opencode's answer at a time. The next is queued.
//! - One that no turn took goes first in the queue, once, or after the person's stop back to them.
//! - A turn that ends with one certainly unread goes on: oso sends opencode an empty prompt, which costs a request.
//!   Not so with anything queued, as that brings it along; after the person's stop; while the session is stopped, or
//!   oso restarts or quits; or where opencode may start a turn itself. It then stays marked as not read.

use std::time::Instant;

use super::super::Native;
use crate::app::App;
use crate::sessions::native::queue::{NotSteered, Sent};
use crate::sessions::native::rows::RowChange;
use crate::sessions::state::Target;
use crate::sessions::worker::SessionKey;

/// Whether the process of `native`, on opencode, takes `text` into a turn, or why not.
pub(in crate::app::sessions::hosting::native) fn able(
    native: &Native,
    text: &str,
) -> Result<(), NotSteered> {
    let watch = native.opencode.as_ref().filter(|it| it.takes_messages());
    let Some(watch) = watch.filter(|_| native.composing.steering.takes()) else {
        return Err(NotSteered::Unable);
    };
    if watch.offered.runs(text) {
        return Err(NotSteered::Command);
    }
    if native.rows.steer_waits() {
        return Err(NotSteered::Waits);
    }
    if !native.rows.may_steer() {
        return Err(NotSteered::Unread);
    }
    Ok(())
}

/// The turn of `native` ended, as `target` says: whether it goes on, as opencode is to read what joined it and is
/// certainly unread, and then which rows changed. Not where nothing may resume it now (`resumable`): it, or oso, is
/// going.
pub(in crate::app::sessions::hosting::native) fn reads_on(
    native: &mut Native,
    target: &Target,
    resumable: bool,
) -> Option<Vec<RowChange>> {
    let composing = &mut native.composing;
    let was = composing.steering.reads_on();
    let ended = matches!(target, Target::Idle { .. } | Target::TurnFailed);
    composing.steering.read_on(was && !ended);
    let watch = native.opencode.as_ref()?;
    let may = matches!(target, Target::Idle { .. })
        && composing.busy
        && composing.queue().is_empty()
        && !composing.steering.stopped()
        && resumable
        && watch.takes_messages()
        && !watch.turning.goes_on();
    // The reader gives a line only if it is certain.
    if !may || native.stream.as_ref()?.read_on().is_err() {
        return None;
    }
    composing.steering.read_on(true);
    composing.turn_since = Some(Instant::now());
    Some(native.rows.read_on())
}

impl App {
    /// No turn of native session `key` took the message `id`, sent into one: it goes first, as the next message, or
    /// after the person's stop back to them. `again`: the oso before heard so, and may have queued it, so that the
    /// person sends it.
    pub(in crate::app::sessions::hosting::native) fn steer_not_taken(
        &mut self,
        key: SessionKey,
        id: &str,
        again: bool,
    ) {
        let ids = [id.to_owned()];
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        if native.composing.steering.stopped() && !again {
            return self.steers_dropped(key, &ids);
        }
        let dropped = native.rows.steers_dropped(&ids);
        let text = native.composing.dropped(&dropped);
        native.rows.steers_back(&ids);
        if text.is_empty() {
            return;
        }
        let goes = !again && !matches!(native.composing.ahead(text.clone()), Sent::Refused(_));
        if goes {
            self.editor
                .message("opencode did not take it into the turn: it goes next");
        } else {
            // The person's to send; or the queue filled meanwhile.
            native.composing.offer(text);
        }
        let ended = native.composing.steering.deadline().is_some();
        super::super::sending::sync(&mut self.editor, native);
        if goes && ended {
            self.goes_now(key);
        } else if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.steering.no_turn_comes();
            self.steering_due(Instant::now());
        }
        self.draw_queue(key);
        self.write_native_note(key);
        self.request_redraw();
    }

    /// Sends the first of native session `key`'s queue, whose turn ended, at once: nobody is told that the session is
    /// idle, unless it did not go.
    fn goes_now(&mut self, key: SessionKey) {
        let idle = Target::Idle { visible: true };
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.composing.steering.turn_started();
            native.composing.stream_turn(key, &idle);
        }
        self.send_waiting_queues();
        let native = self.hosting.natives.map.get(&key);
        if native.is_some_and(|native| !native.composing.busy) {
            self.tell_turn(key, idle);
        }
    }
}
