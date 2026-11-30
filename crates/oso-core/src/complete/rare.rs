//! What few candidates have, boxed apart so that the rest stay small: their text composed for
//! migemo, and a name they are also matched by (ADR 0116, ADR 0136).
//!
//! Must not depend on: `editor` or `minibuffer`; a candidate is strings alone.

use super::{Candidate, Folded};

/// What few candidates have.
pub(super) struct Rare {
    /// Its text with each kana and combining sound mark composed, for a migemo component,
    /// only where it holds such a mark, as names of files on macOS may (ADR 0116).
    composed: Option<Folded>,
    /// What input is also matched against, never drawn, as a session's buffer's name is under
    /// the name `*Spaces*` gives it (ADR 0136): its own text, folded.
    alias: Option<Candidate>,
}

impl Rare {
    /// A copy of it, as [`Candidate::duplicate`] makes one.
    pub(super) fn duplicate(&self) -> Self {
        Self {
            composed: self.composed.clone(),
            alias: self.alias.as_ref().map(Candidate::duplicate),
        }
    }

    /// One that holds only `composed`, a text's kana composed for migemo.
    pub(super) fn composed(composed: Folded) -> Box<Self> {
        Box::new(Self {
            composed: Some(composed),
            alias: None,
        })
    }
}

impl Candidate {
    /// The same, also matched by input that matches `text`, which is never drawn: a session's
    /// buffer's name under the name `*Spaces*` gives it, so that one typed or from the prompt's
    /// history still picks it (ADR 0136). Its annotation is matched as the candidate's.
    pub fn also_matching(self, text: impl Into<Box<str>>) -> Self {
        let alias = Self::new(text, "", self.annotation.clone());
        let mut rare = self.rare.unwrap_or_else(|| {
            Box::new(Rare {
                composed: None,
                alias: None,
            })
        });
        rare.alias = Some(alias);
        Self {
            rare: Some(rare),
            ..self
        }
    }

    /// Its text composed for migemo, where that differs.
    pub(super) fn composed(&self) -> Option<&Folded> {
        self.rare.as_ref()?.composed.as_ref()
    }

    /// The candidate input is also matched against, if it has one.
    pub(super) fn alias(&self) -> Option<&Self> {
        self.rare.as_ref()?.alias.as_ref()
    }
}
