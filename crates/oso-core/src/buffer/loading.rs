//! What a load gives a buffer: its text so far, and the end of it (ADR 0022, ADR 0040).
//!
//! Must not depend on: `editor` or `window`, or file I/O; the host reads the file.

use super::Buffer;
use crate::load::LoadSnapshot;

impl Buffer {
    /// Replaces the content with what has loaded so far. O(1).
    pub fn apply_load(&mut self, snapshot: LoadSnapshot) {
        if snapshot.done {
            self.loaded_conflicts(snapshot.conflicts);
        }
        self.breaks.loads(&self.text);
        self.text = snapshot.text;
        self.display = snapshot.display;
        self.info = snapshot.info;
        self.loading = (!snapshot.done).then_some(snapshot.progress);
        self.revision += 1;
        // A report or a job from before a load is dropped, not mapped (ADR 0111, ADR 0138).
        self.highlighting.forget();
        self.diagnosed = None;
        (self.breaks).loaded(&self.text, self.loading.is_none());
        self.content = self.new_content();
        self.saved = self.content;
        self.clear_edited();
        self.history.clear();
        self.read_shebang();
        self.guess_columns();
        self.forget_columns();
    }

    /// Ends loading with no content, for a file that does not exist yet.
    pub fn finish_empty(&mut self) {
        self.loading = None;
    }
}
