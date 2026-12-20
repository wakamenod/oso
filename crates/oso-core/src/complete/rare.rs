//! What few candidates have, boxed apart so that the rest stay small: their text composed for
//! migemo, a name they are also matched by (ADR 0116, ADR 0136), the group they show in
//! (ADR 0313), and what a row that picks a file or a buffer says (ADR 0330).
//!
//! Must not depend on: `editor` or `minibuffer`; a candidate is strings alone.

use super::{Candidate, Folded, Picked};

/// What few candidates have.
pub(super) struct Rare {
    /// Its text with each kana and combining sound mark composed, for a migemo component,
    /// only where it holds such a mark, as names of files on macOS may (ADR 0116).
    composed: Option<Folded>,
    /// What input is also matched against, never drawn, as a session's buffer's name is under
    /// the name `*Spaces*` gives it (ADR 0136): its own text, folded.
    alias: Option<Candidate>,
    /// The title of the group it shows in, which a row of its own shows above the group.
    group: Option<Box<str>>,
    /// What its row says beside its name, if it picks a file or a buffer (ADR 0330).
    picked: Option<Picked>,
}

impl Rare {
    /// A copy of it, as [`Candidate::duplicate`] makes one.
    pub(super) fn duplicate(&self) -> Self {
        Self {
            composed: self.composed.clone(),
            alias: self.alias.as_ref().map(Candidate::duplicate),
            group: self.group.clone(),
            picked: self.picked.clone(),
        }
    }

    /// One that holds nothing yet.
    fn none() -> Box<Self> {
        Box::new(Self {
            composed: None,
            alias: None,
            group: None,
            picked: None,
        })
    }

    /// One that holds only `composed`, a text's kana composed for migemo.
    pub(super) fn composed(composed: Folded) -> Box<Self> {
        Box::new(Self {
            composed: Some(composed),
            alias: None,
            group: None,
            picked: None,
        })
    }
}

impl Candidate {
    /// The same, also matched by input that matches `text`, which is never drawn: a session's
    /// buffer's name under the name `*Spaces*` gives it, so that one typed or from the prompt's
    /// history still picks it (ADR 0136). Its annotation is matched as the candidate's.
    pub fn also_matching(self, text: impl Into<Box<str>>) -> Self {
        let alias = Self::new(text, "", self.annotation.clone());
        let mut rare = self.rare.unwrap_or_else(Rare::none);
        rare.alias = Some(alias);
        Self {
            rare: Some(rare),
            ..self
        }
    }

    /// The same, in the group called `title`: a row above the first of a group's candidates
    /// that show together says its title (ADR 0313). Groups keep the order given.
    pub fn in_group(self, title: impl Into<Box<str>>) -> Self {
        let mut rare = self.rare.unwrap_or_else(Rare::none);
        rare.group = Some(title.into());
        Self {
            rare: Some(rare),
            ..self
        }
    }

    /// The title of the group it shows in, if it is in one.
    pub fn group(&self) -> Option<&str> {
        self.rare.as_ref()?.group.as_deref()
    }

    /// The same, with a row that says `picked` beside its name.
    pub(super) fn with_picked(self, picked: Picked) -> Self {
        let mut rare = self.rare.unwrap_or_else(Rare::none);
        rare.picked = Some(picked);
        Self {
            rare: Some(rare),
            ..self
        }
    }

    /// What its row says beside its name, if it picks a file or a buffer.
    pub(super) fn picks(&self) -> Option<&Picked> {
        self.rare.as_ref()?.picked.as_ref()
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
