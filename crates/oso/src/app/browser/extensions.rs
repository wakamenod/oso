//! The browser's extensions in the host (ADR 0206, "Extensions", B5): what the loading thread
//! got ready for this start of CEF is kept in the engine while CEF runs, and `browser-extension`
//! reads which of their pages to open, the popup or the settings, with them as its completion.
//! A page opens in a page buffer named after its extension. There is no toolbar: Alloy's pages
//! have none, and an extension's popup opened as a page does not know which page is the
//! person's (`tabs.query` finds none).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use std::sync::Arc;

use oso_browser::extensions::Loaded;
use oso_core::complete::Candidate;
use oso_core::editor::{BrowserRequest, CompletionStyle};

use super::super::App;
use super::Phase;
use crate::commands::browser::{EXTENSION_ANSWER, EXTENSION_HISTORY};

/// The scheme of an extension's own pages.
const SCHEME: &str = "chrome-extension://";

/// The address of the page at `path` of `loaded`.
fn address(loaded: &Loaded, path: &str) -> String {
    format!("{SCHEME}{}/{path}", loaded.id)
}

/// The row the prompt shows for the page `label` of `loaded`.
fn row(loaded: &Loaded, label: &str) -> String {
    format!("{}: {label}", loaded.title)
}

/// The ID of the extension whose page `address` is, if it is one's.
fn id_of(address: &str) -> Option<&str> {
    let rest = address.get(..SCHEME.len())?;
    if !rest.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    address[SCHEME.len()..].split(['/', '?', '#']).next()
}

impl App {
    /// What `browser-extension` asked.
    pub(super) fn extension_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::ExtensionPrompt => self.read_extension_page(),
            BrowserRequest::ExtensionPage(row) => self.open_extension_page(&row),
            _ => {}
        }
    }

    /// The pages of the extensions this start loaded: each row and its address.
    fn extension_pages(&self) -> Vec<(String, String)> {
        let engine = self.browser.engine.borrow();
        (engine.extensions.loaded.iter())
            .flat_map(|loaded| {
                (loaded.pages.iter())
                    .map(|page| (row(loaded, page.label), address(loaded, &page.path)))
            })
            .collect()
    }

    /// Opens the prompt over the loaded extensions' pages, or says why there are none.
    fn read_extension_page(&mut self) {
        let pages = self.extension_pages();
        if pages.is_empty() {
            let running = matches!(self.browser.engine.borrow().phase, Phase::Running);
            self.editor.echo(if running {
                "No extension is loaded: [browser] extensions in config.toml names them, and *Messages* says why one did not load"
            } else {
                "The extensions load with the browser: open a page first, as with browser-open"
            });
            return;
        }
        let items: Arc<[Candidate]> = (pages.iter())
            .map(|(row, _)| Candidate::new(row.as_str(), "", ""))
            .collect();
        let style = CompletionStyle {
            given_order: true,
            ..CompletionStyle::default()
        };
        self.dispatcher
            .read_for_host(&mut self.editor, EXTENSION_ANSWER, |editor| {
                editor.open_completion_as("Extension page: ", EXTENSION_HISTORY, items, style)
            });
        self.request_redraw();
    }

    /// Opens the page `row` names in a new page buffer, shown in the selected window.
    fn open_extension_page(&mut self, row: &str) {
        let Some((_, address)) = self.extension_pages().into_iter().find(|(r, _)| r == row) else {
            self.editor
                .echo("That is no page of an extension the browser loaded");
            return;
        };
        let buffer = self.open_page_buffer(address);
        self.editor.show(buffer);
        self.request_redraw();
    }

    /// The name of the loaded extension whose page `address` is, if it is one's: page buffers
    /// are named after it rather than its ID.
    pub(super) fn extension_title(&self, address: &str) -> Option<&'static str> {
        let id = id_of(address)?;
        let engine = self.browser.engine.borrow();
        (engine.extensions.loaded.iter())
            .find(|loaded| loaded.id.eq_ignore_ascii_case(id))
            .map(|loaded| loaded.title)
    }
}

#[cfg(test)]
mod tests {
    use super::id_of;

    #[test]
    fn an_extensions_page_names_its_id() {
        assert_eq!(
            id_of("chrome-extension://ddkjiahejlhfcafbddmgiahcphecmpfh/dashboard.html"),
            Some("ddkjiahejlhfcafbddmgiahcphecmpfh")
        );
        assert_eq!(id_of("Chrome-Extension://abc"), Some("abc"));
        assert_eq!(id_of("https://ddkj/"), None);
        assert_eq!(id_of("chrome-ext"), None);
    }
}
