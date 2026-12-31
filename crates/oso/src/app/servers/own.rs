//! The person's own snippets in the completion list (ADR 0383): with a server's rows, and alone where
//! no server answers.
//!
//! Must not depend on: the window system or the drawing; the snippets come read, from the
//! configuration's thread.
//!
//! - They go after the server's items, so that an item's place in the answer stays the server's. The
//!   editor puts them first, and leaves them out after a `.`, `::` or `->`.
//! - With no server to ask, the typing opens the list of them alone as it would ask one, but not in
//!   prose, where only `C-M-i` does.
//! - `new-snippet` opens a file for one. Only once it is known that none was there does the selected text
//!   go in it, and only the person's save writes it. Text from a buffer that may hold secrets makes the
//!   new one such a buffer too, as a yank does (ADR 0074).
//! - An agent's ask has none of them: `C-M-i` puts in a sole match, which would show it one.

use std::path::{Path, PathBuf};

use oso_core::buffer::{BufferId, Mode};
use oso_core::editor::{AskAt, CompletionPopupAnswer, CompletionPopupItem, CompletionPopupKind};

use super::super::App;
use crate::config::{SnippetsReport, new_snippet};

/// What a row says of a snippet with no description.
const MINE: &str = "snippet mine";

/// A file `new-snippet` opened: its buffer, its name to say, and the text for it, `secret` if it is from a
/// buffer that may hold secrets.
#[derive(Debug)]
pub(super) struct NewSnippet {
    buffer: BufferId,
    name: String,
    text: String,
    secret: bool,
    mode: Mode,
}

impl App {
    /// `new-snippet`: opens the file of the snippet typed as `word`, for the language of the buffer at hand.
    pub(super) fn new_snippet(&mut self, word: &str) {
        if let Err(why) = self.open_new_snippet(word) {
            self.editor.error(why);
        }
        self.request_redraw();
    }

    fn open_new_snippet(&mut self, word: &str) -> Result<(), String> {
        let config = (self.configuration.file.as_deref())
            .ok_or("Snippets are kept beside config.toml, and this oso reads none")?;
        let from = self.editor.current().1;
        let (mode, secret) = (from.mode(), from.is_secret());
        let (path, name) = new_snippet::place(config, mode, word)?;
        let path = std::path::absolute(&path).unwrap_or(path);
        let text = new_snippet::text_of(&self.selected_lines())?;
        if let Some(open) = self.open_at(&path) {
            self.editor.show(open);
            self.editor.message(format!("{name} is there already"));
            return Ok(());
        }
        if let Some(buffer) = self.visit(path, oso_core::load::UNASKED) {
            self.editor.show(buffer);
            self.servers.new_snippet = Some(NewSnippet {
                buffer,
                name,
                text,
                secret,
                mode,
            });
        }
        Ok(())
    }

    /// The buffer that visits `path`.
    fn open_at(&self, path: &Path) -> Option<BufferId> {
        (self.editor.buffers())
            .find(|(_, buffer)| buffer.path() == Some(path))
            .map(|(id, _)| id)
    }

    /// The selected text, with the blanks before it if nothing else is there on its line.
    fn selected_lines(&self) -> String {
        let (window, buffer) = self.editor.current();
        let selections = &window.selections;
        if !selections.mark_active().is_active() {
            return String::new();
        }
        let (range, rope) = (selections.primary().range(), buffer.text());
        let start = rope.offset_to_point(range.start);
        let line = range.start - start.column..range.start;
        let before = rope.slice(line.clone()).to_string();
        let from = match before.trim().is_empty() {
            true => line.start,
            false => range.start,
        };
        rope.slice(from..range.end).to_string()
    }

    /// The load of `id` came to something: if `new-snippet` opened it and no file was there, the text
    /// goes in.
    pub(in crate::app) fn new_snippet_loaded(&mut self, id: BufferId) {
        let mine = (self.servers.new_snippet.as_ref()).is_some_and(|new| new.buffer == id);
        let loading = (self.editor.buffer(id)).is_some_and(|shown| shown.loading().is_some());
        if !mine || loading {
            return;
        }
        let Some(new) = self.servers.new_snippet.take() else {
            return;
        };
        let Some(shown) = self.editor.buffer(id) else {
            return;
        };
        let there = shown.baseline().is_some_and(|known| known.file.is_some());
        let missing = !there && shown.text().is_empty();
        self.editor.set_buffer_mode(id, new.mode);
        if !missing {
            self.editor
                .message(format!("{} is there already", new.name));
            return;
        }
        if !new.text.is_empty() {
            let put = self.editor.put_taken_text(id, &new.text, new.secret);
            if let Err(why) = put {
                self.editor.error(why.to_string());
                return;
            }
        }
        let secret = match new.secret && !new.text.is_empty() {
            true => ", now treated as secret",
            false => "",
        };
        self.editor.message(format!(
            "New snippet {}{secret}: ${{1:name}} is a place to fill in, $0 the end. Save it to use it",
            new.name
        ));
    }

    /// The folders that a save of `path` makes if they are not there: those a snippet goes in.
    pub(in crate::app) fn folders_of_a_snippet(&self, path: &Path) -> Vec<PathBuf> {
        let config = self.configuration.file.as_deref();
        let config = config.and_then(|config| std::path::absolute(config).ok());
        config.map_or_else(Vec::new, |config| new_snippet::folders(&config, path))
    }

    /// What a look at the person's snippets found: they are in force from the next list on.
    pub(in crate::app) fn own_snippets_reported(&mut self, report: SnippetsReport) {
        self.servers.own = report.snippets;
        for note in report.notes {
            self.editor.note(note);
        }
        self.request_redraw();
    }

    /// The person's snippets for `buffer`, as the list takes them.
    pub(super) fn own_items(&self, buffer: BufferId) -> Vec<CompletionPopupItem> {
        let Some(mode) = self.editor.buffer(buffer).map(|shown| shown.mode()) else {
            return Vec::new();
        };
        (self.servers.own.of(mode))
            .map(|own| CompletionPopupItem {
                label: own.word.clone(),
                annotation: match &own.description {
                    Some(description) => format!("snippet {description}").into(),
                    None => MINE.into(),
                },
                text: own.text.clone(),
                stops: own.stops.clone(),
                choices: own.choices.clone(),
                kind: CompletionPopupKind::Template,
                own: true,
                ..CompletionPopupItem::default()
            })
            .collect()
    }

    /// Whether the typing in `buffer`, whose completions no server gives, opens the list by itself: there
    /// are snippets for it, and it is no prose.
    pub(super) fn own_opens_by_itself(&self, buffer: BufferId) -> bool {
        (self.editor.buffer(buffer)).is_some_and(|shown| {
            let mode = shown.mode();
            !matches!(mode, Mode::Markdown | Mode::Org | Mode::Fundamental)
                && self.servers.own.of(mode).next().is_some()
        })
    }

    /// Opens the list of the person's snippets alone at `at`, unless `quiet` by `C-M-i`. Whether there are
    /// any for the buffer; a list with none that matches says so to `C-M-i`.
    pub(super) fn complete_own(&mut self, at: AskAt, quiet: bool) -> bool {
        let items = self.own_items(at.buffer);
        if items.is_empty() {
            return false;
        }
        self.servers.serial += 1;
        let answer = CompletionPopupAnswer {
            serial: self.servers.serial,
            at,
            revision: at.revision,
            items,
            incomplete: false,
            invoked: !quiet,
        };
        if let Err(Some(why)) = self.editor.open_completion_popup(answer)
            && !quiet
        {
            self.editor.message(why);
        }
        self.request_redraw();
        true
    }
}
