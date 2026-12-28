//! Narrowing `*Pages*` (ADR 0253, as amended on 2026-12-28): `/` reads a part of a title or an
//! address on the list's first row, and the list below it shows only the rows that have it, as
//! each letter is typed. `RET`, `C-n`, `C-p`, `C-k`, `C-v` and `M-v` act in the list
//! (`bindings`), and `C-g` closes the prompt, which gives every row back.
//!
//! Must not depend on: CEF or the threads; the prompt's text and the rows in, rows out.
//!
//! - A review's filter reads the words: each must be in the title or the address, a word after a
//!   `!` in neither, whatever the case unless one is typed in capitals.
//! - They are matched against a title and an address as the row shows them, cleaned as a site's
//!   text (T3), so nothing hidden in one is found, nor a user and password an address had.
//! - What is typed may be a part of a withheld page's title: it goes in no history, and an agent
//!   learns no more of the prompt than that one for a text is open.

use oso_core::minibuffer::{Kind, PromptId};
use oso_core::review::Filter;

use super::super::super::App;
use super::super::names::one_line;
use super::rows::Row;

/// What the prompt says before what is typed: its key.
const LABEL: &str = "/ ";

/// The prompt that narrows the list, and what is typed in it.
#[derive(Debug)]
pub(super) struct Narrowing {
    prompt: PromptId,
    /// The revision of the prompt's text when it was last read.
    read_at: Option<u64>,
    /// Its words, once one is typed.
    filter: Option<Filter>,
}

impl Narrowing {
    /// What narrows the list, once a word is typed.
    pub(super) fn filter(&self) -> Option<&Filter> {
        self.filter.as_ref()
    }
}

impl App {
    /// `/` in the list: opens the prompt on the float's first row.
    pub(super) fn narrow_page_list(&mut self) {
        if self.editor.prompt().is_some() || self.dispatcher.keys_in_progress() {
            return;
        }
        let kind = Kind::Text { history: None };
        let prompt = match self.editor.open_prompt(LABEL, kind) {
            Ok(prompt) => prompt,
            Err(why) => return self.editor.error(why.to_string()),
        };
        self.editor.set_prompt_in_float(prompt);
        self.dispatcher.set_page_narrowing(Some(prompt));
        if let Some(list) = &mut self.browser.page_list {
            list.narrowing = Some(Narrowing {
                prompt,
                read_at: None,
                filter: None,
            });
        }
        let rows = self.listed_rows();
        self.draw_page_list(&rows);
    }

    /// The rows the list open shows: every one, or those what is typed now leaves, which its
    /// edge counts.
    pub(super) fn listed_rows(&mut self) -> Vec<Row> {
        self.read_narrowing();
        let mut rows = self.page_rows_all();
        let Some(list) = &mut self.browser.page_list else {
            return rows;
        };
        list.count.clear();
        list.none = false;
        if let Some(filter) = list.narrowing.as_ref().and_then(Narrowing::filter) {
            let every = rows.len();
            rows.retain(|row| has(filter, row));
            list.count = format!("{} of {every} rows", rows.len());
            list.none = rows.is_empty();
        }
        rows
    }

    /// Reads what is typed where it changed, and ends the narrowing once its prompt closed.
    fn read_narrowing(&mut self) {
        let Some(list) = &mut self.browser.page_list else {
            return;
        };
        let Some(narrowing) = &mut list.narrowing else {
            return;
        };
        let open = (self.editor.prompts().iter()).find(|open| open.id() == narrowing.prompt);
        let Some(typed) = open.and_then(|open| self.editor.buffer(open.buffer())) else {
            list.narrowing = None;
            self.dispatcher.set_page_narrowing(None);
            return;
        };
        if narrowing.read_at != Some(typed.revision()) {
            narrowing.read_at = Some(typed.revision());
            narrowing.filter = Filter::new(&typed.text().to_string());
        }
    }
}

/// Whether `row` has every word of `filter`, in its title or its address as it shows them.
fn has(filter: &Filter, row: &Row) -> bool {
    let (title, address) = (one_line(&row.title), one_line(&row.address));
    filter.matches(title.as_bytes(), &[&address])
}

#[cfg(test)]
#[path = "narrowing_tests.rs"]
mod tests;
