//! `M-%` and `C-M-%` in isearch (ADR 0082, ADR 0113): the search ends, one prompt reads the
//! replacement of its string, and query-replace begins at the match it was at.
//!
//! Must not depend on: `command` or `keymap`, or the host's window or threads.

use std::fmt;

use super::ReplaceError;
use crate::editor::Editor;
use crate::minibuffer::{Kind, PromptId};
use crate::search::{self, Needle, Query};

/// What a search left for the session its prompt begins. Its `Debug` prints no string.
pub(in crate::editor) struct Searched {
    from: String,
    regexp: bool,
    /// What it looks for, and whether case matters, as the search had it.
    needle: (Needle, bool),
    around_secret: bool,
}

impl fmt::Debug for Searched {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Searched")
            .field("regexp", &self.regexp)
            .finish_non_exhaustive()
    }
}

impl Editor {
    /// Ends the search under way as `RET` does, with its string in the history `history` too,
    /// and opens a prompt that says `label` for the string's replacement, kept in `history`.
    /// The string is a regexp if `regexp` or the search is one, and else literal, not migemo's
    /// pattern. The cursor goes to the match's start, so that it is the first asked about,
    /// unless a region is shown that ends at the cursor. `None` with no search or no string.
    ///
    /// # Errors
    ///
    /// Why query-replace cannot begin: the search goes on.
    pub fn isearch_query_replace(
        &mut self,
        regexp: bool,
        label: String,
        history: &'static str,
    ) -> Result<Option<PromptId>, ReplaceError> {
        self.replace_may_begin()?;
        self.replacing.searched = None;
        self.follow_text();
        let Some(state) = self.isearch().filter(|state| !state.string().is_empty()) else {
            return Ok(None);
        };
        let regexp = regexp || state.regexp();
        let from = state.string().to_owned();
        let case_sensitive = state.case_sensitive_as(regexp);
        let needle = if regexp {
            search::compile_regexp_with_case(&from, case_sensitive)
                .map(Needle::Regexp)
                .map_err(ReplaceError::Regexp)?
        } else {
            Query::new(&from, case_sensitive)
                .map(Needle::Literal)
                .ok_or(ReplaceError::EmptyString)?
        };
        let around_secret = state.around_secret() || self.shows_secret();
        self.isearch_exit_to_match(regexp);
        if !around_secret {
            self.histories.record(history, &from);
        }
        let kind = Kind::Text {
            history: Some(history),
        };
        let Ok(prompt) = self.open_prompt(label, kind) else {
            return Ok(None);
        };
        if let Some(open) = self.prompts.last_mut() {
            // Its label shows the string.
            open.around_secret |= around_secret;
        }
        self.replacing.searched = Some(Searched {
            from,
            regexp,
            needle: (needle, case_sensitive),
            around_secret,
        });
        Ok(Some(prompt))
    }

    /// Begins replacing the string [`Editor::isearch_query_replace`] took from a search with
    /// `to`, as [`Editor::replace_begin`] does, with the search's case.
    ///
    /// # Errors
    ///
    /// Why it did not begin: [`ReplaceError::EmptyString`] with no such string. Nothing
    /// changes.
    pub fn replace_begin_searched(&mut self, to: &str) -> Result<(), ReplaceError> {
        self.replace_may_begin()?;
        let searched = (self.replacing.searched.take()).ok_or(ReplaceError::EmptyString)?;
        self.replace_start(
            (searched.from, to.to_owned()),
            searched.regexp,
            searched.needle,
            searched.around_secret,
        )
    }
}

#[cfg(test)]
mod tests;
