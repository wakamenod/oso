//! `browser-extensions` (ADR 0311): the browser's extensions, read-only in
//! `*Browser extensions*`. While CEF runs, those its start loaded, each one's version, ID, where
//! its package came from and, for the person's own, what it may reach; before, what would load.
//! Each own extension left out is listed with why.
//!
//! Must not depend on: CEF's own types; this only reads what the start got ready.

use oso_browser::extensions::{Loaded, Own, Source};

use super::super::App;
use super::Phase;
use crate::commands::help::show_internal;

/// The list's buffer.
const NAME: &str = "*Browser extensions*";

/// Where the browser is, as the list says it.
enum Now<'a> {
    /// Its start loaded these.
    Loaded(&'a [Loaded]),
    /// It has not started: oso's pinned ones `[browser] extensions` names would load.
    Before(&'a [String]),
    /// It did not load, and why.
    Failed(&'a str),
}

impl App {
    /// Shows `*Browser extensions*` in another window, and selects it.
    pub(super) fn list_extensions(&mut self) {
        let engine = self.browser.engine.borrow();
        let names = self.configuration.browser_extensions();
        let now = match &engine.phase {
            Phase::Running => Now::Loaded(&engine.extensions.loaded),
            Phase::Loaded(loaded) => Now::Loaded(&loaded.extensions.loaded),
            Phase::Failed(why) => Now::Failed(why),
            Phase::Off | Phase::Loading | Phase::Ended => Now::Before(names),
        };
        let (allowed, waiting, refused) = self.own_listed();
        let text = listing(&now, allowed, &waiting, refused);
        drop(engine);
        let mut kept = self.browser.own.list_buffer;
        if show_internal(&mut self.editor, &mut kept, (NAME, &text), false, true).is_none() {
            self.editor.message(format!("{NAME} could not be shown"));
        }
        self.browser.own.list_buffer = kept;
        self.request_redraw();
    }
}

/// The list's text: the browser's extensions as it is `now`, and of the person's own those
/// `allowed`, those `waiting` for their `y` and each one `refused`.
fn listing(now: &Now<'_>, allowed: &[Own], waiting: &[Own], refused: &[String]) -> String {
    let mut text = String::new();
    match now {
        Now::Loaded(loaded) => {
            text.push_str("The browser's extensions, as its start loaded them:\n");
            if loaded.is_empty() {
                text.push_str("\n  None.\n");
            }
            for one in *loaded {
                text.push_str(&loaded_entry(one));
            }
        }
        Now::Before(names) => {
            text.push_str("The browser has not started. Its start would load:\n");
            for name in *names {
                text.push_str(&format!("\n{name}\n  From the Chrome Web Store\n"));
            }
            for own in allowed {
                text.push_str(&own_entry(own, ""));
            }
            for own in waiting {
                text.push_str(&own_entry(own, ", once you say y to it"));
            }
            if names.is_empty() && allowed.is_empty() && waiting.is_empty() {
                text.push_str("\n  None.\n");
            }
        }
        Now::Failed(why) => text.push_str(&format!("The browser did not load: {why}\n")),
    }
    if !refused.is_empty() {
        text.push_str("\nYour own extensions left out:\n\n");
        for why in refused {
            text.push_str(&format!("  {why}\n"));
        }
    }
    text
}

/// What the list says of `one`, which the start loaded.
fn loaded_entry(one: &Loaded) -> String {
    match &one.source {
        Source::Pinned => format!(
            "\n{} {}\n  ID {}\n  From the Chrome Web Store, as oso pins it\n",
            one.title, one.version, one.id
        ),
        Source::Own {
            package,
            sha256,
            reach,
        } => {
            let hex: String = sha256.iter().map(|byte| format!("{byte:02x}")).collect();
            let reach = if reach.is_empty() {
                "nothing".to_owned()
            } else {
                reach.join(", ")
            };
            format!(
                "\n{} {} (own)\n  ID {}\n  From {}, signed with your key alone\n  SHA-256 {hex}\n  May reach {reach}\n",
                one.title,
                one.version,
                one.id,
                package.display()
            )
        }
    }
}

/// What the list says of the person's `own`, before the start, `when` it would load.
fn own_entry(own: &Own, when: &str) -> String {
    format!(
        "\n{} (own){when}\n  ID {}\n  From {}, signed with your key alone\n",
        own.name(),
        own.id(),
        own.package().display()
    )
}

#[cfg(test)]
#[path = "extension_list_tests.rs"]
mod tests;
