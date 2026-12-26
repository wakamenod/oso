//! What a native session carried running had that its transcript does not say: its to-do strip, and
//! what was sent it and not replayed.
//!
//! Must not depend on: the pipes or the threads that take them over.

use super::super::draw;
use super::LINES;
use crate::app::App;
use crate::carry::native_carried::CarriedSteer;
use crate::sessions::worker::SessionKey;

impl App {
    /// Its to-do strip, from the CLI's own lines of its last to-do call, and the texts sent it
    /// that it has not replayed.
    pub(super) fn carried_lines(
        &mut self,
        key: SessionKey,
        todo: Option<&str>,
        sent: &[String],
        steers: &[CarriedSteer],
    ) {
        let Some(native) = self.hosting.natives.map.get_mut(&key) else {
            return;
        };
        let mut todo_changed = false;
        for line in todo.into_iter().flat_map(str::lines) {
            todo_changed |= native.todo.list.apply(&LINES.parse(line.as_bytes()));
        }
        let changes: Vec<_> = (sent.iter().enumerate())
            .filter_map(|(at, text)| match steers.iter().find(|it| it.sent == at) {
                Some(it) => native.rows.steered_before(text, &it.id, it.next),
                None => native.rows.sent(text),
            })
            .collect();
        // Between the turns, the next is waited for as long as ever.
        if steers.iter().any(|it| it.next) {
            (native.composing.steering).turn_ended(true, std::time::Instant::now());
        }
        draw(&mut self.editor, native, changes);
        if todo_changed {
            self.draw_todo(key);
        }
    }
}
