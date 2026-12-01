//! How a candidate and a prompt's candidates show in a debug print: a candidate's text and
//! binding, and only the counts of a prompt's, never its input, which may be about a secret
//! buffer.
//!
//! Must not depend on: `job`, `merge` or `query`; this reads the two types' own fields only.

use std::fmt;

use super::{Candidate, Candidates};

impl fmt::Debug for Candidate {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Candidate")
            .field("text", &self.text)
            .field("binding", &self.binding)
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for Candidates {
    /// The counts, and never the input, which may be about a secret buffer.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Candidates")
            .field("total", &self.total())
            .field("matches", &self.len())
            .field("selected", &self.selected())
            .finish_non_exhaustive()
    }
}
