//! Inline images in Org and Markdown (ADR 0246, PR 8), as Emacs's `org-toggle-inline-images`
//! and markdown-mode's `markdown-toggle-inline-images`: which buffers show them, the links to
//! local pictures on their lines, and the lines their edits touched since the host read them.
//!
//! Must not depend on: `command`, `keymap`, files or the host. The host resolves each link's
//! path, reads the picture's size through the view helper, and sets the blocks below the lines
//! (ADR 0250); this says where the links are.
//!
//! - Off at start, as Emacs's are: a buffer that opens reads nothing its links name until the
//!   command turns its images on. Turned off, its blocks go.
//! - Not in a buffer that may hold secrets, an internal one, or an Org buffer past
//!   [`ORG_OUTLINE_LIMIT`], whose src blocks are not indexed.
//! - No link is read in Org's src, example or export blocks, in Markdown's fenced code, or
//!   inside a fold: a folded section's picture shows nowhere, as Emacs hides it with the text.
//! - A line longer than [`LINE_LIMIT`] holds no link, as Org's markup reads none there.
//! - A mode change turns them off; a revert keeps them on, all its lines to read again.

use std::collections::HashMap;
use std::ops::Range;

use crate::buffer::{BufferId, Mode};
use crate::editor::Editor;
use crate::editor::org_visibility::ORG_OUTLINE_LIMIT;
use crate::org::conceal::LINE_LIMIT;

mod scan;

/// The buffers whose inline images are on, with the mode they were turned on in.
#[derive(Debug, Default)]
pub(super) struct InlineImages {
    buffers: HashMap<BufferId, Mode>,
}

/// A link to a local picture: buffer line `line` holds it, and `target` is its path as written,
/// without Org's `file:` or search option, which the host resolves from the buffer's file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageLink {
    pub line: usize,
    pub target: String,
}

impl Editor {
    /// `org-toggle-inline-images` or `markdown-toggle-inline-images` in the selected buffer:
    /// turns its inline images on, or off, all of them. Returns whether they are now on.
    ///
    /// # Errors
    ///
    /// That the buffer is not an Org or Markdown buffer of the person's, may hold secrets, is
    /// not judged yet, or is an Org buffer too large.
    pub fn toggle_inline_images(&mut self) -> Result<bool, String> {
        let id = self.window().buffer();
        if self.views.inline.buffers.contains_key(&id) {
            self.inline_images_off(id);
            return Ok(false);
        }
        let buffer = self.buffer(id).ok_or("No buffer")?;
        let mode = buffer.mode();
        if !matches!(mode, Mode::Org | Mode::Markdown) || buffer.is_internal() {
            return Err("Not an Org or Markdown buffer".into());
        }
        if let Some(why) = buffer.why_withheld() {
            let secret = "No inline images in a buffer that may hold secrets";
            return Err(why.says(secret).into());
        }
        if mode == Mode::Org && buffer.text().len() > ORG_OUTLINE_LIMIT {
            return Err("Org buffer too large for inline images".into());
        }
        self.views.inline.buffers.insert(id, mode);
        if let Some(buffer) = self.buffer_mut(id) {
            buffer.watch_images(true);
        }
        Ok(true)
    }

    /// Whether buffer `id`'s inline images are on: turned on in the mode it is in, and it may
    /// hold no secrets.
    pub fn inline_images(&self, id: BufferId) -> bool {
        let Some(&mode) = self.views.inline.buffers.get(&id) else {
            return false;
        };
        self.buffer(id).is_some_and(|buffer| {
            buffer.mode() == mode && !buffer.is_secret() && buffer.images_watched()
        })
    }

    /// The buffer lines of `id` that edits made or changed since the last call, in order and
    /// apart, for the host to read their links again: all of them after the images are turned
    /// on or the buffer reverts. None while its images are off.
    pub fn take_image_lines(&mut self, id: BufferId) -> Vec<Range<usize>> {
        if !self.inline_images(id) {
            return Vec::new();
        }
        let Some(buffer) = self.buffer_mut(id) else {
            return Vec::new();
        };
        let dirt = buffer.take_image_dirt();
        let text = buffer.text();
        let row = |at: usize| text.offset_to_point(at.min(text.len())).row;
        let mut lines: Vec<Range<usize>> = Vec::with_capacity(dirt.len());
        for range in dirt {
            let span = row(range.start)..row(range.end) + 1;
            match lines.last_mut() {
                Some(last) if span.start <= last.end => last.end = last.end.max(span.end),
                _ => lines.push(span),
            }
        }
        lines
    }

    /// The links to local pictures on buffer lines `lines` of `id`, in order, those Org's
    /// blocks, Markdown's fenced code or a fold hide left out. None while its images are off.
    /// O(the lines' bytes).
    pub fn image_links(&self, id: BufferId, lines: Range<usize>) -> Vec<ImageLink> {
        let Some(buffer) = self.buffer(id).filter(|_| self.inline_images(id)) else {
            return Vec::new();
        };
        let (text, display, mode) = (buffer.text(), buffer.display(), buffer.mode());
        let count = text.line_count();
        let mut links = Vec::new();
        let mut owned = String::new();
        for row in lines.start.min(count)..lines.end.min(count) {
            let (start, end) = (text.line_start(row), text.line_end(row));
            let code = match mode {
                Mode::Org => display.in_protecting_block(start),
                _ => display.in_fenced_code(start),
            };
            if end - start > LINE_LIMIT || code {
                continue;
            }
            owned.clear();
            owned.extend(text.chunks_in_range(start..end));
            let paths = match mode {
                Mode::Org => scan::org(&owned),
                _ => scan::markdown(&owned),
            };
            for path in paths {
                let at = start + path.start;
                if display.folds_in(at..at).next().is_some() {
                    continue;
                }
                links.push(ImageLink {
                    line: row,
                    target: owned[path].to_owned(),
                });
            }
        }
        links
    }

    /// After buffer `id` opened again, reverted or had its mode set: its images stay on, all
    /// its lines to read again, while it is in the mode they were turned on in and holds no
    /// secrets; else they go off.
    pub(in crate::editor) fn inline_images_reopened(&mut self, id: BufferId) {
        let Some(&mode) = self.views.inline.buffers.get(&id) else {
            return;
        };
        match self.buffer_mut(id) {
            Some(buffer) if buffer.mode() == mode && !buffer.is_secret() => {
                buffer.watch_images(true);
            }
            Some(_) => self.inline_images_off(id),
            None => {
                self.views.inline.buffers.remove(&id);
            }
        }
    }

    /// Turns buffer `id`'s inline images off and takes its blocks away.
    fn inline_images_off(&mut self, id: BufferId) {
        self.views.inline.buffers.remove(&id);
        let Some(buffer) = self.buffer_mut(id) else {
            return;
        };
        buffer.watch_images(false);
        let lines = buffer.text().line_count();
        self.set_blocks(id, 0..lines + 1, &[]);
    }
}

#[cfg(test)]
mod tests;
