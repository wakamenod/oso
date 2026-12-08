//! The page buffers an `oso-restart` carries (ADR 0206, B2c, the author's V4): each as its
//! buffer's name, its page's address and its title, whether it is withheld (ADR 0198), its
//! sides and whether it is the calendar's (ADR 0253), added to the state's buffers once the
//! state is exported, and made again in the new instance, where a page loads when its buffer is
//! shown, once the instance before has gone. Nothing else of a page is carried, and the state
//! goes only over the restart's pair or the dev socket, never to disk.
//!
//! Must not depend on: the pages' views or CEF; the new instance opens them as `pages` does.

use oso_core::buffer::BufferId;
use serde_json::{Value, json};

use super::super::App;
use super::pages::Page;
use crate::carry::PageEntry;
use crate::sessions::spaces::AreaSide;

impl App {
    /// Adds each page buffer to the exported `state`'s buffers: to the stand-in a window that
    /// shows it already has, else as a buffer of its own, which no window shows.
    pub(in crate::app) fn carry_pages(&self, state: &mut Value) {
        let pages: Vec<(BufferId, Value)> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                // An agent's page stays: it is its connection's, which a restart ends (B6a). So
                // does a file page, by its mark (ADR 0206, "A listed file in a page: `W`").
                .filter(|page| !page.gone && page.agent.is_none() && page.file.is_none())
                .filter_map(|page| {
                    let name = self.editor.buffer(page.buffer)?.name();
                    let (address, title) = page.carried();
                    let owners: Vec<&str> = page.owners.iter().map(AreaSide::key).collect();
                    let entry = json!({
                        "name": name,
                        "address": address,
                        "title": title,
                        "withheld": page.withheld,
                        "owners": owners,
                        "calendar": page.calendar,
                    });
                    Some((page.buffer, entry))
                })
                .collect()
        };
        let Some(buffers) = state.get_mut("buffers").and_then(Value::as_array_mut) else {
            return;
        };
        for (buffer, page) in pages {
            let id = buffer.get();
            let stand_in = (buffers.iter_mut())
                .find(|entry| entry["id"].as_u64() == Some(id) && entry["path"].is_null());
            match stand_in {
                Some(entry) => entry["page"] = page,
                None => buffers.push(json!({ "id": id, "path": null, "page": page })),
            }
        }
    }

    /// A page buffer the instance before held, made again here under the name it had, its
    /// page to load once shown; none for a `file:` address, which no state may give a page
    /// (ADR 0206, "A listed file in a page: `W`").
    pub(in crate::app) fn page_handed_over(
        &mut self,
        entry: PageEntry,
        added: &mut Vec<BufferId>,
    ) -> Option<BufferId> {
        if a_file(&entry.address) {
            return None;
        }
        let buffer = self.editor.add_page_buffer(&entry.name);
        added.push(buffer);
        let mut page = Page::new(buffer, entry.address, entry.title);
        page.withheld = entry.withheld;
        page.calendar = entry.calendar;
        // Its sides (ADR 0253); one that names none is left out, and a page with none left is
        // the side in front's once the restart's windows are in.
        page.owners = (entry.owners.iter())
            .filter_map(|key| AreaSide::parse(key))
            .collect();
        self.browser.engine.borrow_mut().pages.push(page);
        Some(buffer)
    }
}

/// Whether `address` is a `file:` one, whatever its case or the spaces before it.
fn a_file(address: &str) -> bool {
    let start = address.trim_start().as_bytes();
    start.len() >= 5 && start[..5].eq_ignore_ascii_case(b"file:")
}

#[cfg(test)]
mod tests {
    use super::a_file;

    #[test]
    fn no_state_gives_a_page_a_file() {
        for address in ["file:///etc/passwd", "FILE:///x", "  file:x", "File:"] {
            assert!(a_file(address), "{address}");
        }
        for address in ["https://example.com/file:", "about:blank", "fil", ""] {
            assert!(!a_file(address), "{address}");
        }
    }
}
