//! The browser's extensions in the host (ADR 0206, "Extensions", B5): what the loading thread
//! got ready for this start of CEF is kept in the engine while CEF runs, and `browser-extension`
//! reads which of their pages to open, the popup or the settings, with them as its completion.
//! A page opens in a page buffer named after its extension. A tab or a window an extension
//! opens is closed by CEF, and what it would have loaded opens here, if it may (B5b). There is no toolbar: Alloy's pages
//! have none, and an extension's popup opened as a page does not know which page is the
//! person's (`tabs.query` finds none).
//!
//! Must not depend on: how a frame is drawn, or CEF's own types.

use std::sync::Arc;

use oso_browser::extensions::{Loaded, Source};
use oso_core::complete::Candidate;
use oso_core::editor::{BrowserRequest, CompletionStyle};

use super::super::App;
use super::Phase;
use super::sites::Label;
use crate::commands::browser::{EXTENSION_ANSWER, EXTENSION_HISTORY};

/// The scheme of an extension's own pages.
const SCHEME: &str = "chrome-extension://";

/// The address of the page at `path` of `loaded`.
fn address(loaded: &Loaded, path: &str) -> String {
    format!("{SCHEME}{}/{path}", loaded.id)
}

/// The row the prompt shows for the page `label` of `loaded`: the person's own marked so
/// (ADR 0311).
fn row(loaded: &Loaded, label: &str) -> String {
    match loaded.source {
        Source::Own { .. } => format!("{} (own): {label}", loaded.title),
        Source::Pinned => format!("{}: {label}", loaded.title),
    }
}

/// The ID of the extension whose page `address` is, if it is one's.
fn id_of(address: &str) -> Option<&str> {
    let rest = address.get(..SCHEME.len())?;
    if !rest.eq_ignore_ascii_case(SCHEME) {
        return None;
    }
    address[SCHEME.len()..].split(['/', '?', '#']).next()
}

/// What comes of `address`, which an extension's own window would have loaded, `title` the
/// loaded extension's whose page it is, if any: what the echo area says as it opens, or why it
/// is refused. Only an extension's title, a host or a plain scheme is named.
fn judged(address: &str, title: Option<&str>) -> Result<Label, String> {
    let fits = address.len() <= super::history::MAX_ADDRESS;
    let web = address.starts_with("http://") || address.starts_with("https://");
    if fits && let Some(title) = title {
        return Ok(Label::default().say(&format!("{title} opened one of its pages")));
    }
    if fits && web && super::address::page_address(address) {
        return Ok(match super::names::host_of(address) {
            Some(host) => Label::default().say("An extension opened ").site(&host),
            None => Label::default().say("An extension opened a page"),
        });
    }
    let scheme = address
        .split_once(':')
        .map(|(scheme, _)| scheme)
        .filter(|scheme| {
            !scheme.is_empty()
                && scheme.len() <= 32
                && scheme
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
        });
    Err(match scheme {
        Some(scheme) => format!("An extension tried to open a {scheme}: address: refused"),
        None => "An extension tried to open an address of another kind: refused".to_owned(),
    })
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
        let buffer = self.open_page_buffer(address, false);
        self.editor.show(buffer);
        self.request_redraw();
    }

    /// A browser oso did not make, as an extension's new tab or window, would have loaded
    /// `address`; CEF closes it (B5b). A page of a loaded extension, or an `http:` or `https:`
    /// page, opens in a new page buffer in the browser area (ADR 0234), the selection staying,
    /// and the echo area says an
    /// extension opened it (the author's choice D1); any other address is refused and its
    /// scheme said. The address is an extension's text: the echo area names only an
    /// extension's title or a host.
    pub(super) fn extension_opened(&mut self, address: String) {
        let title = self.extension_title(&address);
        match judged(&address, title.as_deref()) {
            Err(refused) => {
                self.editor.echo(refused);
                self.request_redraw();
            }
            Ok(said) => {
                let buffer = self.open_page_buffer(address, false);
                let mut echo = super::Echo::Shown;
                let placed = self.place_in_area(buffer, &mut echo);
                let note = placed.map_or_else(Label::default, |(_, note)| note);
                self.echo_as(echo, self.noticed(&said.then(&note)));
                self.request_redraw();
            }
        }
    }

    /// The name of the loaded extension whose page `address` is, if it is one's: page buffers
    /// are named after it rather than its ID.
    pub(super) fn extension_title(&self, address: &str) -> Option<String> {
        let id = id_of(address)?;
        let engine = self.browser.engine.borrow();
        (engine.extensions.loaded.iter())
            .find(|loaded| loaded.id.eq_ignore_ascii_case(id))
            .map(|loaded| loaded.title.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{id_of, judged};

    #[test]
    fn an_extensions_own_page_and_the_web_open_and_the_rest_is_refused() {
        assert_eq!(
            judged("chrome-extension://abc/page.html", Some("oso probe")).map(|said| said.text),
            Ok("oso probe opened one of its pages".to_owned())
        );
        assert_eq!(
            judged("https://Example.com/a", None).map(|said| said.text),
            Ok("An extension opened example.com".to_owned())
        );
        assert_eq!(
            judged("chrome-extension://other/page.html", None).map(|said| said.text),
            Err("An extension tried to open a chrome-extension: address: refused".to_owned())
        );
        assert_eq!(
            judged("file:///etc/hosts", None).map(|said| said.text),
            Err("An extension tried to open a file: address: refused".to_owned())
        );
        assert_eq!(
            judged("\u{202e}evil:x", None).map(|said| said.text),
            Err("An extension tried to open an address of another kind: refused".to_owned())
        );
        let long = format!("https://example.com/{}", "a".repeat(3000));
        assert!(judged(&long, None).is_err());
    }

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
