//! Compiling the queries a document needs before its first piece is highlighted (ADR 0147, ADR 0192).
//!
//! Must not depend on: buffers, windows or faces; it sees a language and the worker's queries, and runs only on the
//! worker.
//!
//! - They are compiled one after another while what is left of the slice is as long as the last took, so that a large
//!   grammar's share no slice. Each call compiles one at least.

use std::time::Instant;

use super::Document;
use crate::language::Language;
use crate::queries::{Defined, Host, Kind, Queries};

/// Whether a document's queries are ready for a call to highlight.
pub(super) enum Prepare {
    /// They are, and whether this call compiled one.
    Ready(bool),
    /// Too little of the slice is left for one still to compile: the next call compiles it.
    Waits,
    /// Its highlights could not be compiled.
    Broken,
}

impl Document {
    /// Compiles the queries the document's language needs before any piece, and says whether
    /// they compiled.
    pub(super) fn prepare(&self, queries: &mut Queries, deadline: Instant) -> Prepare {
        // Org, a diff and SQL have no query, and a component's parts have theirs compiled when met.
        if self.language.grammar().is_none() {
            return Prepare::Ready(false);
        }
        let mut kinds = vec![Kind::Highlights(self.language)];
        // The queries of a host's code wait for code of theirs (`highlight_piece`): a fence's,
        // or an HTML element's. Markdown's inline grammar is part of Markdown's.
        // So does a script's own, which most scripts never need.
        if let Some(host) = Host::of(self.language).filter(|host| !host.is_script()) {
            kinds.push(Kind::Injections(host));
        }
        if self.language == Language::Markdown {
            kinds.push(Kind::Highlights(Language::MarkdownInline));
        }
        let needed = kinds.len();
        // A definitions query that does not compile leaves defuns to the lines, and the
        // highlights as they are.
        if let Some(defined) = Defined::of(self.language) {
            kinds.push(Kind::Definitions(defined));
        }
        // One after another, at least one a call, the next only while the slice still holds
        // as long as the last took: C++'s two take about 20 and 25 ms (ADR 0192, step 2a).
        let mut last = None;
        for kind in &kinds {
            if !queries.tried(*kind) {
                let now = Instant::now();
                if last.is_some_and(|took| deadline.saturating_duration_since(now) < took) {
                    return Prepare::Waits;
                }
                queries.prepare(*kind);
                last = Some(now.elapsed());
            }
        }
        if kinds[..needed]
            .iter()
            .all(|kind| queries.get(*kind).is_some())
        {
            Prepare::Ready(last.is_some())
        } else {
            Prepare::Broken
        }
    }
}
