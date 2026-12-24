//! A server's description of what is at point (ADR 0138, Hover, step 10), on the UI thread:
//! the answer to `C-c C-d`'s ask goes to its float, or the echo area says why there is none.
//!
//! Must not depend on: the window system or the drawing; nothing here waits on a server.
//!
//! - An answer shows only while nothing moved since the ask, as a definition goes only then
//!   (`places`); a later one is dropped and says nothing. Nothing shows while it waits.
//! - A Markdown one is drawn as a reply in a conversation is ([`Description`]): at once as its
//!   marks say, then with its code's colours once a syntax thread parsed it, if it still shows.
//! - What is said names the server first, so that none passes as oso, and never reaches the
//!   log: a server's text may quote what it read.

use std::ops::Range;

use oso_core::buffer::{BufferId, Verdict};
use oso_core::editor::AskAt;
use oso_core::rope::Rope;
use oso_core::syntax::Highlights;
use oso_lsp::server::{Answered, AskFailure, AskKind};
use oso_syntax::{Language, Outcome, Report};

use super::super::App;
use super::super::syntax::SyntaxKey;
use super::asks::Asker;
use crate::sessions::native::described::{Description, Run};

/// The Markdown description at point while a syntax thread parses it.
#[derive(Default)]
pub(in crate::app) struct Described {
    /// The number of the last one parsed.
    key: u64,
    /// It, until its report comes.
    parsing: Option<Description>,
    /// Where the fences' code is in the buffer of the one shown, which the band is behind
    /// (ADR 0351).
    code: Vec<Range<usize>>,
}

impl Described {
    /// Where the code is in the description's buffer: what the last one shown had.
    pub(in crate::app) fn code(&self) -> &[Range<usize>] {
        &self.code
    }
}

impl App {
    /// Takes the answer to the description asked of server `index`, by `taken`, who asked and
    /// about which buffer, if it is still that ask's.
    pub(super) fn lsp_described(
        &mut self,
        index: usize,
        taken: Option<(BufferId, Asker)>,
        outcome: Result<Answered, AskFailure>,
    ) {
        // Not over a menu either, which holds the keys a description's layer would take.
        let Some((asked, asker)) = taken.filter(|(asked, asker)| {
            self.still_there(*asked, asker) && !self.dispatcher.menu_open()
        }) else {
            return;
        };
        let name = self.servers.running[index].entry.name.clone();
        let said = match outcome {
            Ok(Answered::Hover(Some(hover))) => {
                // The person's only: the command is `Person`.
                let at = asker.at(asked);
                if self.show_description(at, &name, &hover.text, hover.markdown) {
                    self.request_redraw();
                    return;
                }
                format!("{name}: nothing to describe here")
            }
            Ok(_) => format!("{name}: nothing to describe here"),
            Err(why) => super::places::failed(&name, AskKind::Hover, &why),
        };
        self.editor.message_unlogged(said);
        self.request_redraw();
    }

    /// Shows `text`, `server`'s description of `at`, drawn if it is Markdown, whose code a
    /// syntax thread then parses. Whether it shows.
    fn show_description(&mut self, at: AskAt, server: &str, text: &str, markdown: bool) -> bool {
        // A report still to come is another description's.
        self.described.parsing = None;
        self.described.code.clear();
        if !markdown {
            return self.editor.show_hover(at, server, text);
        }
        let description = Description::new(text);
        let (drawn, runs) = description.drawn();
        if !self.editor.show_hover(at, server, &drawn) {
            return false;
        }
        if let Some(start) = self.put_description_runs(&runs) {
            let code = description.code().into_iter();
            (self.described.code).extend(code.map(|at| start + at.start..start + at.end));
        }
        let Some(documents) = self.unowned_documents() else {
            return true;
        };
        self.described.key += 1;
        let key = SyntaxKey::Described(self.described.key);
        // The buffer asked about holds no secrets, or there would be no answer here.
        let whole = std::iter::once(0..text.len()).collect();
        let source = Rope::from(text);
        // Refused, it stays as its marks say.
        if (documents.open(key, Language::Markdown, Verdict::Ordinary, source, whole)).is_ok() {
            self.described.parsing = Some(description);
        }
        true
    }

    /// Puts `runs`, over the description's text as drawn, in its buffer, below the row that
    /// names the server: where they start, if they were put.
    fn put_description_runs(&mut self, runs: &[Run]) -> Option<usize> {
        if !self.editor.font_lock() {
            return None;
        }
        let id = self.editor.hover()?.buffer();
        let len = self.editor.buffer(id)?.text().len();
        let drawn: usize = runs.iter().map(|(len, _)| len).sum();
        // The text ends in what was drawn; runs longer than it are another text's.
        let start = len.checked_sub(drawn)?;
        let mut highlights = Highlights::new(len);
        highlights.replace(start..len, runs.iter().copied());
        if let Some(old) = self.editor.set_internal_highlights(id, highlights) {
            self.freer.free(old);
        }
        Some(start)
    }

    /// Takes the report on a description's Markdown: its code's colours, if it still shows.
    pub(in crate::app) fn described_reported(&mut self, report: Report<u64>) {
        if !report.done && matches!(report.outcome, Outcome::Highlights(_)) {
            return;
        }
        if let Some(documents) = self.unowned_documents() {
            documents.close(SyntaxKey::Described(report.buffer));
        }
        if report.buffer != self.described.key {
            return;
        }
        let Some(description) = self.described.parsing.take() else {
            return;
        };
        if let Outcome::Highlights(highlights) = &report.outcome
            && let Some(runs) = description.highlighted(highlights)
        {
            self.put_description_runs(&runs);
            self.request_redraw();
        }
    }
}

#[cfg(test)]
mod tests {
    use oso_lsp::server::{AskFailure, AskKind};

    use super::super::places::failed;

    #[test]
    fn an_ask_with_no_answer_says_so_with_the_server_first() {
        let overdue = failed("rust-analyzer", AskKind::Hover, &AskFailure::Overdue);
        assert_eq!(overdue, "rust-analyzer did not answer");
        let late = failed("gopls", AskKind::Definition, &AskFailure::Overdue);
        assert_eq!(late, "gopls did not answer", "a definition's too");
        let why = AskFailure::Other("no index yet".into());
        assert_eq!(
            failed("rust-analyzer", AskKind::Hover, &why),
            "rust-analyzer: description failed: no index yet"
        );
    }
}
