//! The pages' texts a PDF search read (ADR 0231, step 6b), kept by buffer, revision and page,
//! so that a search that comes back to a page, or the next search, asks the helper for none of
//! them again.
//!
//! Must not depend on: the host, the viewer or the editor; it keeps what it is given.
//!
//! - A page's text costs its bytes and [`BOX_COST`] a character for its box; a buffer keeps at
//!   most [`MOST_BYTES`] of them, the least recently used going first.
//! - A buffer's texts of another revision go when one of the new revision comes in, and all of
//!   a buffer's go with it.
//! - Nothing here logs or shows a text: it is the PDF's, untrusted.

use std::sync::Arc;

use oso_core::buffer::BufferId;
use oso_view::message::PageText;

/// The most bytes of texts kept for one buffer.
pub(super) const MOST_BYTES: usize = 8 << 20;

/// What a character's box costs, as the helper sends it.
const BOX_COST: usize = 8;

/// One page's text, and when it was last used.
struct Kept {
    buffer: BufferId,
    revision: u64,
    page: u32,
    text: Arc<PageText>,
    used: u64,
}

impl Kept {
    fn cost(&self) -> usize {
        cost(&self.text)
    }
}

/// What `text` costs to keep.
fn cost(text: &PageText) -> usize {
    text.text.len() + text.boxes.len() * BOX_COST
}

/// The texts kept.
#[derive(Default)]
pub(in crate::app::images) struct Texts {
    kept: Vec<Kept>,
    /// The newest use's stamp.
    clock: u64,
}

impl Texts {
    /// The text of `page` of `buffer` at `revision`, if kept, now the most recently used.
    pub(super) fn get(
        &mut self,
        buffer: BufferId,
        revision: u64,
        page: u32,
    ) -> Option<Arc<PageText>> {
        self.clock += 1;
        let clock = self.clock;
        let kept = self
            .kept
            .iter_mut()
            .find(|kept| kept.buffer == buffer && kept.revision == revision && kept.page == page)?;
        kept.used = clock;
        Some(Arc::clone(&kept.text))
    }

    /// Whether the text of `page` of `buffer` at `revision` is kept.
    pub(super) fn holds(&self, buffer: BufferId, revision: u64, page: u32) -> bool {
        self.kept
            .iter()
            .any(|kept| kept.buffer == buffer && kept.revision == revision && kept.page == page)
    }

    /// Keeps `text` as that of `page` of `buffer` at `revision`, letting go of the buffer's
    /// texts of other revisions, and of its least recently used past [`MOST_BYTES`]. A text
    /// past it by itself is not kept.
    pub(super) fn put(
        &mut self,
        (buffer, revision, page): (BufferId, u64, u32),
        text: Arc<PageText>,
    ) {
        if cost(&text) > MOST_BYTES {
            return;
        }
        self.clock += 1;
        self.kept.retain(|kept| {
            kept.buffer != buffer || (kept.revision == revision && kept.page != page)
        });
        let mut total: usize = cost(&text)
            + (self.kept.iter())
                .filter(|kept| kept.buffer == buffer)
                .map(Kept::cost)
                .sum::<usize>();
        while total > MOST_BYTES {
            let oldest = (self.kept.iter().enumerate())
                .filter(|(_, kept)| kept.buffer == buffer)
                .min_by_key(|(_, kept)| kept.used)
                .map(|(at, _)| at);
            let Some(oldest) = oldest else {
                break;
            };
            total -= self.kept.swap_remove(oldest).cost();
        }
        self.kept.push(Kept {
            buffer,
            revision,
            page,
            text,
            used: self.clock,
        });
    }

    /// Lets go of the texts of buffers `alive` says are gone.
    pub(super) fn forget(&mut self, alive: impl Fn(BufferId) -> bool) {
        self.kept.retain(|kept| alive(kept.buffer));
    }

    /// The bytes kept for `buffer`.
    #[cfg(test)]
    fn bytes(&self, buffer: BufferId) -> usize {
        (self.kept.iter())
            .filter(|kept| kept.buffer == buffer)
            .map(Kept::cost)
            .sum()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use oso_core::buffer::Buffer;
    use oso_core::editor::Editor;
    use oso_view::message::{CharBox, PageText};

    use super::{BOX_COST, MOST_BYTES, Texts};

    /// A page's text of `chars` characters, and what it costs.
    fn text(chars: usize) -> (Arc<PageText>, usize) {
        let page = PageText {
            text: "a".repeat(chars),
            boxes: vec![CharBox::default(); chars],
            cut: false,
        };
        (Arc::new(page), chars * (1 + BOX_COST))
    }

    #[test]
    fn a_buffer_keeps_its_newest_used_texts_within_its_bytes() {
        let mut editor = Editor::with_buffer(Buffer::from_text("a.pdf", ""));
        let two = editor.add_buffer(Buffer::from_text("b.pdf", ""));
        let one = editor.window().buffer();
        let mut texts = Texts::default();
        // A third of the bytes each: three fit, a fourth lets the least recently used go.
        let (page, cost) = text(MOST_BYTES / 3 / (1 + BOX_COST));
        for at in 0..3 {
            texts.put((one, 1, at), Arc::clone(&page));
        }
        texts.put((two, 1, 0), Arc::clone(&page));
        assert_eq!(texts.bytes(one), 3 * cost);
        assert!(texts.get(one, 1, 0).is_some());
        texts.put((one, 1, 3), Arc::clone(&page));
        assert!(texts.holds(one, 1, 0), "used last");
        assert!(!texts.holds(one, 1, 1), "the least recently used");
        assert!(texts.holds(one, 1, 2) && texts.holds(one, 1, 3));
        assert!(texts.holds(two, 1, 0), "another buffer's are its own");
        // The same page again replaces it.
        texts.put((one, 1, 3), Arc::clone(&page));
        assert_eq!(texts.bytes(one), 3 * cost);
        // A new revision lets the old one's go.
        texts.put((one, 2, 0), Arc::clone(&page));
        assert_eq!(texts.bytes(one), cost);
        assert!(texts.get(one, 1, 0).is_none() && texts.get(one, 2, 0).is_some());
        // A text past the bytes by itself is not kept.
        let (huge, _) = text(MOST_BYTES / (1 + BOX_COST) + 1);
        texts.put((one, 2, 1), huge);
        assert!(!texts.holds(one, 2, 1));
        texts.forget(|buffer| buffer != one);
        assert_eq!(texts.bytes(one), 0);
        assert!(texts.holds(two, 1, 0));
    }
}
