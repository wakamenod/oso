//! What oso says of an agent's acts in pages (ADR 0206, "The agent", B6a): each a row of
//! `*Browser log*`, and what CEF refused an agent's page, which is its agent's to read, never
//! said in the echo area.
//!
//! Must not depend on: CEF's own types.

use oso_browser::{AgentRefusal, PageId};
use oso_core::buffer::BufferId;

use super::super::super::App;
use super::{MOST_REFUSED, fence};

impl App {
    /// CEF stopped an agent's page going to an address (`Event::AgentRefused`).
    pub(in crate::app::browser) fn agent_page_refused(&mut self, event: oso_browser::Event) {
        let oso_browser::Event::AgentRefused {
            page: id,
            address,
            refusal,
        } = event
        else {
            return;
        };
        let Some(buffer) = self.agent_buffer(id) else {
            return;
        };
        let what = match refusal {
            AgentRefusal::MainFrame => "the page",
            AgentRefusal::Frame => "a frame",
            AgentRefusal::Popup => "a new window",
        };
        let host = super::super::names::host_of(&address).unwrap_or_else(|| "an address".into());
        let said = if refusal == AgentRefusal::MainFrame {
            // Only `browser_open` asks the person (the author's choice).
            format!("{what} at {host}, which is not on the list: browser_open it to ask the person")
        } else {
            format!("{what} at {host}, which is not on the list")
        };
        self.agent_logged(buffer, &format!("refused {what}"), &address);
        self.agent_refusal_noted(buffer, &said);
        if refusal == AgentRefusal::MainFrame {
            self.agent_open_answered(buffer, Err(fence::line(&said)));
        }
    }

    /// `said`, cleaned, is what the page of `buffer` was refused, for its agent to read in
    /// `browser_pages`: at most [`MOST_REFUSED`] a page, the newest kept.
    pub(super) fn agent_refusal_noted(&mut self, buffer: BufferId, said: &str) {
        let work = &mut self.browser.agent;
        work.refused.push((buffer, work.noted, fence::line(said)));
        work.noted += 1;
        let refused = &mut work.refused;
        if refused
            .iter()
            .filter(|(page, _, _)| *page == buffer)
            .count()
            > MOST_REFUSED
            && let Some(oldest) = refused.iter().position(|(page, _, _)| *page == buffer)
        {
            refused.remove(oldest);
        }
    }

    /// What the page of `buffer` was refused, kept, from the refusal numbered `from` on.
    pub(super) fn agent_refused_since(&self, buffer: BufferId, from: u64) -> Vec<String> {
        (self.browser.agent.refused.iter())
            .filter(|(page, number, _)| *page == buffer && *number >= from)
            .map(|(_, _, what)| what.clone())
            .collect()
    }

    /// The number the page's next refusal will be noted with.
    pub(super) fn agent_refusals_noted(&self) -> u64 {
        self.browser.agent.noted
    }

    /// What a page was refused (B4d): said once a load in the echo area, but for an agent's
    /// page, whose refusals are its agent's, logged only (B6a). What a lent page was refused
    /// under its guard is also logged and told its agent (B6c).
    pub(in crate::app::browser) fn refused_told(
        &mut self,
        id: PageId,
        refusal: &oso_browser::Refusal,
    ) {
        match self.agent_buffer(id) {
            Some(buffer) => self.agent_logged(buffer, &format!("refused {refusal:?}"), ""),
            None => {
                if let oso_browser::Refusal::Guarded(what) = refusal {
                    self.lent_refused(id, what);
                }
                self.page_refused(id, refusal);
            }
        }
    }

    /// A row of `*Browser log*`: when, what, the page's buffer and the address without its query
    /// or fragment.
    pub(super) fn agent_logged(&mut self, buffer: BufferId, what: &str, address: &str) {
        let name = (self.editor.buffer(buffer))
            .map_or_else(|| "a page".to_owned(), |buffer| buffer.name().to_owned());
        let time = self.agent_log_time();
        let row = if address.is_empty() {
            format!("{time}  {name}  {what}")
        } else {
            format!("{time}  {name}  {what}  {}", logged(address))
        };
        self.editor.browser_log(&row);
    }
}

/// `address` as `*Browser log*` keeps it: without its query or its fragment, which may hold a
/// token, on one line, at most 300 characters.
fn logged(address: &str) -> String {
    let kept = address.split(['?', '#']).next().unwrap_or_default();
    fence::line(kept)
}

#[cfg(test)]
mod tests {
    use super::logged;

    #[test]
    fn the_log_keeps_no_query_or_fragment() {
        assert_eq!(
            logged("https://docs.rs/a/b?token=x#frag"),
            "https://docs.rs/a/b"
        );
        assert_eq!(logged("https://docs.rs/#?x"), "https://docs.rs/");
        assert_eq!(logged("https://docs.rs/a\u{202e}b"), "https://docs.rs/ab");
    }
}
