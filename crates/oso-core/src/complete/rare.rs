//! What few candidates have, boxed apart so that the rest stay small: their text composed for
//! migemo, a name they are also matched by (ADR 0116, ADR 0136), the group they show in
//! (ADR 0313), what a row that picks a file or a buffer says (ADR 0330), and a text drawn in a
//! column of its own that input matches too, as a session's repository (ADR 0332).
//!
//! Must not depend on: `editor` or `minibuffer`; a candidate is strings alone.

use std::ops::Range;

use super::{Candidate, Folded, Picked, Query};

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
    /// A text in a column of its own between its text and its annotation, which input matches
    /// as it matches the text (ADR 0332): its own text, folded.
    aside: Option<Candidate>,
}

impl Rare {
    /// A copy of it, as [`Candidate::duplicate`] makes one.
    pub(super) fn duplicate(&self) -> Self {
        Self {
            composed: self.composed.clone(),
            alias: self.alias.as_ref().map(Candidate::duplicate),
            group: self.group.clone(),
            picked: self.picked.clone(),
            aside: self.aside.as_ref().map(Candidate::duplicate),
        }
    }

    /// One that holds nothing yet.
    fn none() -> Box<Self> {
        Box::new(Self {
            composed: None,
            alias: None,
            group: None,
            picked: None,
            aside: None,
        })
    }

    /// One that holds only `composed`, a text's kana composed for migemo.
    pub(super) fn composed(composed: Folded) -> Box<Self> {
        Box::new(Self {
            composed: Some(composed),
            alias: None,
            group: None,
            picked: None,
            aside: None,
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

    /// The same, with `text` in a column of its own between its text and its annotation, in the
    /// annotation's face, which input matches as it matches the text: a word typed is found in
    /// either (ADR 0332). An empty `text` adds nothing.
    pub fn with_aside(self, text: impl Into<Box<str>>) -> Self {
        let text = text.into();
        if text.is_empty() {
            return self;
        }
        let mut rare = self.rare.unwrap_or_else(Rare::none);
        rare.aside = Some(Self::new(text, "", ""));
        Self {
            rare: Some(rare),
            ..self
        }
    }

    /// The text in a column of its own beside its text, if it has one (ADR 0332).
    pub fn aside(&self) -> Option<&str> {
        self.aside_candidate().map(Self::text)
    }

    /// The candidate its aside is matched as.
    pub(super) fn aside_candidate(&self) -> Option<&Self> {
        self.rare.as_ref()?.aside.as_ref()
    }

    /// Whether a narrowing query matches it whole, not only the components that changed: its
    /// alias may have matched alone, and its aside shares the components with its text.
    pub(super) fn matched_whole(&self) -> bool {
        self.alias().is_some() || self.aside_candidate().is_some()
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

impl Query {
    /// Where the components matched `candidate`'s aside, as [`Query::highlights`] gives where
    /// they matched its text (ADR 0332); nothing if it has none.
    pub fn aside_highlights(&self, candidate: &Candidate, out: &mut Vec<Range<usize>>) {
        match candidate.aside_candidate() {
            Some(aside) => self.find(aside, false, out),
            None => out.clear(),
        }
    }
}
