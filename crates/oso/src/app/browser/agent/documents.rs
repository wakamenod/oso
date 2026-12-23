//! The documents an agent's pages show, and the refs their reads gave (ADR 0276, step 2): a
//! node keeps its `[ref=n]` across every read of a document, whatever the view, and an act finds
//! its node by it.
//!
//! Must not depend on: CEF's own types; only the reads' backend ids.
//!
//! - A document is told by its page and the address it was read at: a read at another address,
//!   or after the page loaded, starts a new one, numbered on from the one before, so that a ref
//!   of a document gone is refused and never names a node of the next.
//! - A read's refs are kept only if its document is still the page's when the read is shaped:
//!   one that loaded meanwhile keeps none of them.

use oso_core::buffer::BufferId;

use super::super::super::App;
use super::frames::Frame;
use super::views::Refs;

/// The document a page shows, by the address it was read at, and the refs its reads gave.
pub(super) struct Document {
    number: u64,
    buffer: BufferId,
    address: String,
    refs: Refs,
    /// The page has loaded since: it shows another document.
    loaded: bool,
}

impl Document {
    /// The buffer of its page.
    pub(super) fn buffer(&self) -> BufferId {
        self.buffer
    }
}

impl App {
    /// The number and refs of the document the page of `buffer` shows at `address`: those its
    /// reads gave, or a new one's.
    pub(super) fn agent_document(&mut self, buffer: BufferId, address: String) -> (u64, Refs) {
        let work = &mut self.browser.agent;
        let at = (work.documents.iter()).position(|document| document.buffer == buffer);
        let before = at.map(|at| work.documents.remove(at));
        if let Some(document) = before
            .as_ref()
            .filter(|d| !d.loaded && d.address == address)
        {
            let kept = (document.number, document.refs.clone());
            work.documents.extend(before);
            return kept;
        }
        let refs = before.map_or_else(Refs::default, |before| Refs::after(&before.refs));
        work.documents_made += 1;
        work.documents.push(Document {
            number: work.documents_made,
            buffer,
            address,
            refs: refs.clone(),
            loaded: false,
        });
        (work.documents_made, refs)
    }

    /// The page of `buffer` started loading: its document's refs name no node from now on.
    pub(super) fn agent_document_loads(&mut self, buffer: BufferId) {
        for document in &mut self.browser.agent.documents {
            if document.buffer == buffer {
                document.loaded = true;
            }
        }
    }

    /// A read of the document `number`, at `address`, gave `refs`: kept, if the page still
    /// shows it.
    pub(super) fn agent_document_read(&mut self, number: u64, address: &str, refs: Refs) {
        let kept = (self.browser.agent.documents.iter_mut()).find(|document| {
            document.number == number && document.address == address && !document.loaded
        });
        if let Some(document) = kept {
            document.refs = refs;
        }
    }

    /// The backend id of the DOM node `reference` names in the reads of the document the page
    /// of `buffer` shows at `address` (B6b), and the child frame it is in, if it is in one.
    pub(super) fn agent_tree_node(
        &self,
        buffer: BufferId,
        address: &str,
        reference: usize,
    ) -> Result<(i64, Option<Frame>), &'static str> {
        let document = (self.browser.agent.documents.iter())
            .find(|document| document.buffer == buffer)
            .ok_or("read the page's elements first")?;
        let shown = !document.loaded && document.address == address;
        let node = node_of(&document.refs, shown, reference)?;
        let frame = document.refs.frame(reference).cloned();
        Ok((node, frame))
    }
}

/// The backend id of the DOM node `reference` names in a document's `refs`, if the page still
/// shows it, as `shown` says: it has not loaded since, and shows the same address.
fn node_of(refs: &Refs, shown: bool, reference: usize) -> Result<i64, &'static str> {
    if !shown {
        return Err(STALE);
    }
    refs.node(reference).map_err(|stale| {
        if stale {
            STALE
        } else {
            "no read of the page has given that ref"
        }
    })
}

/// What an act by a ref of a document the page no longer shows is told.
const STALE: &str =
    "that ref is of what the page showed before it loaded or moved: read the page again";

#[cfg(test)]
mod tests {
    use super::super::views::Refs;
    use super::{STALE, node_of};

    #[test]
    fn a_ref_from_before_a_load_is_refused_and_acts_on_no_node() {
        let mut refs = Refs::default();
        refs.number(101);
        assert_eq!(node_of(&refs, true, 1), Ok(101));
        // Loaded, or at another address, since.
        assert_eq!(node_of(&refs, false, 1), Err(STALE));
        // The next document numbers on: its first node is 2, and 1, of the one before, is
        // refused, never another node.
        let mut next = Refs::after(&refs);
        assert_eq!(next.number(201), Some(2));
        assert_eq!(node_of(&next, true, 1), Err(STALE));
        assert_eq!(node_of(&next, true, 2), Ok(201));
    }
}
