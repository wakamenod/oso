//! The editor's buffers by their ids, and its windows with the buffers they show.
//!
//! Must not depend on: `command` or `keymap`.

use super::Editor;
use crate::buffer::{Buffer, BufferId};
use crate::window::Window;

impl Editor {
    /// The buffer with `id`, if it exists.
    pub fn buffer(&self, id: BufferId) -> Option<&Buffer> {
        self.buffers
            .iter()
            .find_map(|(other, buffer)| (*other == id).then_some(buffer))
    }

    /// The buffer with `id`, if it exists, to change.
    pub fn buffer_mut(&mut self, id: BufferId) -> Option<&mut Buffer> {
        self.buffers
            .iter_mut()
            .find_map(|(other, buffer)| (*other == id).then_some(buffer))
    }

    /// The selected window.
    pub fn window(&self) -> &Window {
        &self.windows[self.selected]
    }

    /// The selected window and the buffer it shows.
    pub fn current(&self) -> (&Window, &Buffer) {
        let window = &self.windows[self.selected];
        (window, self.shown(window))
    }

    /// The selected window, to change, and the buffer it shows.
    pub fn current_mut(&mut self) -> (&mut Window, &Buffer) {
        self.window_mut(self.selected)
    }

    /// The window at `index`, to change, and the buffer it shows.
    #[expect(
        clippy::expect_used,
        reason = "every window shows a buffer that exists: kill_buffer moves windows off a buffer before it goes"
    )]
    pub(super) fn window_mut(&mut self, index: usize) -> (&mut Window, &Buffer) {
        let window = &mut self.windows[index];
        let id = window.buffer();
        let buffer = self
            .buffers
            .iter()
            .find_map(|(other, buffer)| (*other == id).then_some(buffer))
            .expect("every window shows a buffer that exists");
        (window, buffer)
    }
}
