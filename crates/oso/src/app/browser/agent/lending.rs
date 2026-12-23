//! Lending a person's page to an agent (ADR 0206, "The agent", B6c): `browser-lend-page`, `a`
//! on a page, lends the selected page to an agent the channel let in, once the person says
//! `y`. The agent then reads and acts on it as on a page of its own, but as the person: in the
//! person's request context, with their cookies.
//!
//! Must not depend on: CEF's own types.
//!
//! - A loan is of one site, the host and port the page showed when lent ([`lent_site`]): it
//!   ends when the page's main frame shows another, when the person ends it, when the page
//!   closes, when its agent leaves or the channel stops; a restart carries none. Each act and
//!   reading checks the site again.
//! - The question names the hosts of the page's frames too, those shown largest first, as many as
//!   it shows whole ([`MOST_NAMED`] at most): the agent reads and acts in frames at those and at
//!   the page's own only.
//! - The agent reads no field's value in the tree, types in no password or payment card field,
//!   opens no address in the page and never closes it: `browser_close` ends the loan.
//! - For [`GUARD`] after each of the agent's acts, CEF refuses the page's new windows,
//!   downloads, dialogs and file choosers, and oso its sites for Brave.
//! - The question names the agent as oso knows it, cleaned, and drops keys in its first
//!   moments, as the install's does (B7b).

use std::sync::Arc;
use std::time::{Duration, Instant};

use oso_browser::PageId;
use oso_core::buffer::BufferId;
use oso_core::complete::Candidate;
use oso_core::editor::{BrowserRequest, CompletionStyle, Editor};
use oso_core::minibuffer::PromptId;

use super::super::super::App;
use super::super::names::{host_of, one_line};
use super::super::pages::Page;
use super::super::sites::Label;
use super::lend_frames::Listing;
use crate::channel::Connection;
use crate::commands::browser::page::{LEND_ANSWER, LEND_YES};

/// Said as a lending question has no room for all it says.
const TOO_NARROW: &str =
    "The window is too narrow to ask the whole question: nothing was lent; widen it and lend again";

/// The most hosts of a page's frames a lending names.
const MOST_NAMED: usize = 4;

/// How long after an agent's act on a lent page its new windows, downloads, dialogs, file
/// choosers and sites for Brave are refused.
pub(super) const GUARD: Duration = Duration::from_secs(1);

/// A page's loan to an agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(in crate::app::browser) struct Loan {
    pub(in crate::app::browser) connection: Connection,
    /// The site it was lent at ([`lent_site`]).
    pub(in crate::app::browser) site: String,
    /// The other hosts, as `site` is written, whose frames in the page its question named.
    pub(in crate::app::browser) frames: Vec<String>,
}

/// A loan the person is being asked about.
pub(super) struct Lending {
    pub(super) buffer: BufferId,
    pub(super) site: String,
    pub(super) stage: Stage,
}

pub(super) enum Stage {
    /// The hosts of its frames are being listed, to name them in the question.
    Listing(Listing),
    /// Several agents are connected: the person chooses one of these rows.
    Choosing(Vec<(String, Connection)>),
    /// The question whether to lend to `connection`, called `name`, and when it opened.
    Asking {
        connection: Connection,
        name: String,
        frames: Vec<String>,
        prompt: PromptId,
        at: Instant,
    },
}

impl App {
    /// What a lending command asked.
    pub(in crate::app::browser) fn lend_request(&mut self, request: BrowserRequest) {
        match request {
            BrowserRequest::Lend(buffer) => self.lend_or_end(buffer),
            BrowserRequest::EndLoan(buffer) => {
                if !self.end_loan(buffer, "the person ended it") {
                    self.editor.echo("This page is not lent");
                }
            }
            BrowserRequest::LendTo(row) => self.lend_to(&row),
            BrowserRequest::LendConfirmed => self.lend_confirmed(),
            _ => {}
        }
        self.request_redraw();
    }

    /// `browser-lend-page`: ends the page's loan if it is lent; else asks whom to lend it to,
    /// when several agents are connected, and whether to.
    fn lend_or_end(&mut self, buffer: BufferId) {
        if self.end_loan(buffer, "the person ended it") {
            return;
        }
        let site = {
            let engine = self.browser.engine.borrow();
            match (engine.pages.iter()).find(|page| page.buffer == buffer && !page.gone) {
                None => Err("This page is not open"),
                Some(page) if page.agent.is_some() => Err("An agent's own page is not lent"),
                // It holds the person's schedule (ADR 0253).
                Some(page) if page.calendar => Err("The calendar is not lent"),
                Some(page) if page.id.is_none() => {
                    Err("The page has not opened: lend it once it has")
                }
                Some(page) => lent_site(page.address())
                    .ok_or("Only an http or https page with a plain host is lent"),
            }
        };
        let site = match site {
            Ok(site) => site,
            Err(why) => return self.editor.echo(why),
        };
        let agents = self.agents_to_lend_to();
        match agents.as_slice() {
            [] => self
                .editor
                .echo("No agent is connected: agent-channel-start lets one connect"),
            [(name, connection)] => {
                let (name, connection) = (name.clone(), *connection);
                self.ask_to_lend(buffer, site, connection, name);
            }
            _ => {
                let items: Arc<[Candidate]> = (agents.iter())
                    .map(|(name, _)| Candidate::new(name.as_str(), "", ""))
                    .collect();
                let style = CompletionStyle {
                    given_order: true,
                    ..CompletionStyle::default()
                };
                self.dispatcher
                    .read_for_host(&mut self.editor, LEND_ANSWER, |editor| {
                        editor.open_completion_as("Lend to agent: ", "", items, style)
                    });
                self.browser.agent.lending = Some(Lending {
                    buffer,
                    site,
                    stage: Stage::Choosing(agents),
                });
            }
        }
    }

    /// The name the person knows `connection` by, on one plain line, as a lending names it.
    pub(super) fn agent_named(&self, connection: Connection) -> String {
        (self.agents_to_lend_to().into_iter())
            .find(|(_, held)| *held == connection)
            .map_or_else(|| "an agent".to_owned(), |(name, _)| name)
    }

    /// The agents let in, each with a name unlike the others', on one plain line.
    fn agents_to_lend_to(&self) -> Vec<(String, Connection)> {
        let mut named: Vec<(String, Connection)> = Vec::new();
        for (name, connection) in self.agents_named() {
            let mut name = one_line(&name);
            if named.iter().any(|(taken, _)| *taken == name) {
                name = format!("{name} <{}>", connection.number);
            }
            named.push((name, connection));
        }
        named
    }

    /// The person chose the agent `row` names.
    fn lend_to(&mut self, row: &str) {
        let chosen = match &self.browser.agent.lending {
            Some(Lending {
                stage: Stage::Choosing(rows),
                ..
            }) => rows.iter().find(|(name, _)| name == row).cloned(),
            _ => {
                return self
                    .editor
                    .echo("Nothing is being lent: browser-lend-page lends the selected page");
            }
        };
        let Some(lending) = self.browser.agent.lending.take() else {
            return;
        };
        match chosen {
            Some((name, connection)) => {
                self.ask_to_lend(lending.buffer, lending.site, connection, name);
            }
            None => self
                .editor
                .echo("No agent connected has that name: nothing was lent"),
        }
    }

    /// Asks the person whether to lend `buffer`'s page, at `site`, to `connection`, `name`, with
    /// its frames at `frames`.
    pub(super) fn ask_to_lend_with(
        &mut self,
        buffer: BufferId,
        site: String,
        (connection, name): (Connection, String),
        mut frames: Vec<String>,
    ) {
        let page = (self.editor.buffer(buffer))
            .map_or_else(|| "the page".to_owned(), |buffer| buffer.name().to_owned());
        // As many of the frames' hosts as the question shows whole: only those are lent.
        let fits = |editor: &Editor, named: &[String]| {
            let question = question(&page, &name, &site, named);
            editor.question_fits(&question, oso_core::minibuffer::VERBS)
        };
        frames.truncate(MOST_NAMED);
        while !frames.is_empty() && !fits(&self.editor, &frames) {
            frames.pop();
        }
        let question = question(&page, &name, &site, &frames);
        // A question cut with `…` could hide the site the agent would act on as the person
        // (the author, 2026-12-05).
        if !(self.editor).question_fits(&question, oso_core::minibuffer::VERBS) {
            return self.editor.echo(TOO_NARROW);
        }
        match self.editor.ask(question, LEND_YES) {
            Ok(prompt) => {
                self.browser.agent.lending = Some(Lending {
                    buffer,
                    site,
                    stage: Stage::Asking {
                        connection,
                        name,
                        frames,
                        prompt,
                        at: Instant::now(),
                    },
                });
            }
            Err(why) => self.editor.echo(why.to_string()),
        }
    }

    /// The lending question closes if the window is now too small for all of it: a part of the
    /// site it names could read as another's.
    fn lending_question_still_whole(&mut self) {
        let asking = match &self.browser.agent.lending {
            Some(Lending {
                stage: Stage::Asking { prompt, .. },
                ..
            }) => *prompt,
            _ => return,
        };
        let in_front = |editor: &Editor| editor.prompt().is_some_and(|open| open.id() == asking);
        let cut = (self.editor.prompt_layout()).is_some_and(|layout| layout.label_cut);
        if cut && in_front(&self.editor) {
            self.browser.agent.lending = None;
            while in_front(&self.editor) {
                self.editor.quit();
            }
            self.editor.echo(TOO_NARROW);
            self.request_redraw();
        }
    }

    /// The person said yes: the page is lent, if its agent is still connected and the page
    /// still shows the site it was asked about.
    fn lend_confirmed(&mut self) {
        let Some(Lending {
            buffer,
            site,
            stage:
                Stage::Asking {
                    connection,
                    name,
                    frames,
                    ..
                },
        }) = self.browser.agent.lending.take()
        else {
            return self
                .editor
                .echo("Nothing was asked: browser-lend-page asks");
        };
        let lent = self.agent_connected(connection) && {
            let mut engine = self.browser.engine.borrow_mut();
            let page = (engine.pages.iter_mut()).find(|page| {
                page.buffer == buffer
                    && !page.gone
                    && page.id.is_some()
                    && page.agent.is_none()
                    && lent_site(page.address()).as_deref() == Some(site.as_str())
            });
            let frames = frames.clone();
            page.map(|page| {
                page.loan = Some(Loan {
                    connection,
                    site,
                    frames,
                });
            })
            .is_some()
        };
        if lent {
            let within = if frames.is_empty() {
                String::new()
            } else {
                format!(", with its frames from {}", frames.join(", "))
            };
            self.agent_logged(buffer, &format!("lent to {name}{within}"), "");
            self.editor.echo(format!(
                "Lent to {name}: a, or browser-end-loan, ends the loan"
            ));
        } else {
            self.editor
                .echo("Nothing was lent: the agent left, or the page moved or closed");
        }
    }

    /// Whether a key, as `y`, is dropped as the lending question just opened, or as a held
    /// key's repeat while it is open.
    pub(in crate::app) fn lend_question_drops(&self, repeat: bool) -> bool {
        let Some(Lending {
            stage: Stage::Asking { prompt, at, .. },
            ..
        }) = &self.browser.agent.lending
        else {
            return false;
        };
        let shown = self
            .editor
            .prompt()
            .is_some_and(|open| open.id() == *prompt);
        shown && crate::app::browser_update::drops(*at, Instant::now(), repeat)
    }

    /// Ends the loan of `buffer`'s page for `why`, said and logged, if it is lent: true if so.
    /// What its agent was reading or doing in it ends; its modeline says so after the event,
    /// as this runs inside the pages' own work too.
    pub(super) fn end_loan(&mut self, buffer: BufferId, why: &str) -> bool {
        let ended = {
            let mut engine = self.browser.engine.borrow_mut();
            let engine = &mut *engine;
            let page = (engine.pages.iter_mut()).find(|page| page.buffer == buffer);
            let Some(page) = page else {
                return false;
            };
            let ended = page.loan.take();
            // Shown in no window, it now stops drawing, as any page of the person's.
            if ended.is_some()
                && page.window().is_none()
                && let (Some(id), Some(cef)) = (page.id, &engine.cef)
            {
                cef.set_hidden(id, true);
                page.hidden_since = Some(Instant::now());
            }
            ended
        };
        if ended.is_none() {
            return false;
        }
        self.agent_logged(buffer, &format!("loan ended: {why}"), "");
        self.loan_reads_gone(buffer);
        let name = (self.editor.buffer(buffer))
            .map_or_else(|| "the page".to_owned(), |buffer| buffer.name().to_owned());
        let said = (Label::default().say("The loan of ").site(&name))
            .say(&format!(" to the agent ended: {why}"));
        self.editor.echo(self.noticed(&said));
        let live = self.agent_live_pages();
        self.forget_gone_agent_pages(&live);
        self.request_redraw();
        true
    }

    /// The loans of `connection`'s, or every one with `None`, end, as their agent left.
    pub(super) fn loans_gone(&mut self, connection: Option<Connection>) {
        let lent: Vec<BufferId> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| {
                    (page.loan.as_ref())
                        .is_some_and(|loan| connection.is_none_or(|gone| gone == loan.connection))
                })
                .map(|page| page.buffer)
                .collect()
        };
        for buffer in lent {
            self.end_loan(buffer, "its agent left");
        }
    }

    /// After each event: the loans of pages that closed end, and the lending question that
    /// closed with no `y` is forgotten.
    pub(super) fn loans_due(&mut self) {
        let closed: Vec<BufferId> = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .filter(|page| page.gone && page.loan.is_some())
                .map(|page| page.buffer)
                .collect()
        };
        for buffer in closed {
            self.end_loan(buffer, "the page closed");
        }
        let unanswered = match &self.browser.agent.lending {
            Some(Lending {
                stage: Stage::Asking { prompt, .. },
                ..
            }) => !self
                .editor
                .prompts()
                .iter()
                .any(|open| open.id() == *prompt),
            _ => false,
        };
        if unanswered {
            self.browser.agent.lending = None;
        }
        self.lending_question_still_whole();
    }

    /// The main frame of `id` shows `address`: a page lent at another site is lent no more.
    pub(in crate::app::browser) fn loan_moved(&mut self, id: PageId, address: &str) {
        let moved = {
            let engine = self.browser.engine.borrow();
            (engine.pages.iter())
                .find(|page| page.id == Some(id))
                .filter(|page| {
                    (page.loan.as_ref()).is_some_and(|loan| {
                        lent_site(address).as_deref() != Some(loan.site.as_str())
                    })
                })
                .map(|page| page.buffer)
        };
        if let Some(buffer) = moved {
            self.end_loan(buffer, "the page went to another site");
        }
    }

    /// The buffer of the page `id`, if it is lent.
    pub(in crate::app::browser) fn lent_buffer(&self, id: PageId) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        (engine.pages.iter())
            .find(|page| page.id == Some(id) && page.loan.is_some())
            .map(|page| page.buffer)
    }

    /// Guards the lent page `id` until `until`, in CEF and in oso, as its agent acts on it.
    pub(super) fn guard_lent(&mut self, id: PageId, until: Instant) {
        if let Some(cef) = &self.browser.engine.borrow().cef {
            cef.guard_page(id, until);
        }
        let now = Instant::now();
        let guarded = &mut self.browser.agent.guarded;
        guarded.retain(|(page, ends)| *page != id && *ends > now);
        guarded.push((id, until));
    }

    /// Whether the page `id` is lent and under its guard, an act of its agent's just done.
    pub(in crate::app::browser) fn page_guarded(&self, id: PageId) -> bool {
        let now = Instant::now();
        (self.browser.agent.guarded.iter()).any(|(page, ends)| *page == id && *ends > now)
    }

    /// A lent page under its guard was refused `what`: logged, and told its agent.
    pub(in crate::app::browser) fn lent_refused(&mut self, id: PageId, what: &str) {
        let Some(buffer) = self.lent_buffer(id) else {
            return;
        };
        self.agent_logged(
            buffer,
            &format!("refused {what} just after the agent's act"),
            "",
        );
        self.agent_refusal_noted(buffer, &format!("{what}, just after your act"));
    }
}

/// The question whether to lend `page` to `name`, which acts at `site` and in the frames at
/// `frames`: it names every host the loan is of.
fn question(page: &str, name: &str, site: &str, frames: &[String]) -> String {
    if frames.is_empty() {
        return format!(
            "Lend {page} to {name}? It acts as you on {site} and sees what the page shows."
        );
    }
    format!(
        "Lend {page} to {name}? It acts as you on {site} and in the page's frames from {}, and \
         sees what the page shows.",
        frames.join(", ")
    )
}

/// Whether `connection` may read and act on `page`: its own page, or one lent to it that still
/// shows the site it was lent at.
pub(super) fn holds(page: &Page, connection: Connection) -> bool {
    !page.gone
        && (page.agent == Some(connection)
            || (page.loan.as_ref()).is_some_and(|loan| {
                loan.connection == connection
                    && lent_site(page.address()).as_deref() == Some(loan.site.as_str())
            }))
}

/// The site a loan of a page at `address` is of: its host in ASCII, lowercased, and its port
/// if it names one, as `127.0.0.1:8765`; `None` for an address that is not `http:` or `https:`,
/// has a user or a password, or a host or a port that is not plain.
pub(super) fn lent_site(address: &str) -> Option<String> {
    let (scheme, rest) = address.split_once("://")?;
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https")) {
        return None;
    }
    let authority = rest.split(['/', '?', '#', '\\']).next()?;
    if authority.contains('@') {
        return None;
    }
    let host = host_of(address)?;
    let port = match authority.rsplit_once(']') {
        Some((_, after)) => after.strip_prefix(':'),
        None => authority.split_once(':').map(|(_, port)| port),
    };
    match port {
        None | Some("") => Some(host),
        Some(port) if port.len() <= 5 && port.bytes().all(|b| b.is_ascii_digit()) => {
            Some(format!("{host}:{port}"))
        }
        Some(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use oso_core::editor::Editor;

    use super::super::super::pages::Page;
    use super::{Loan, holds, lent_site, question};
    use crate::channel::Connection;

    #[test]
    fn a_lent_page_is_its_agent_s_alone_while_at_the_site_it_was_lent_at() {
        let buffer = Editor::default().window().buffer();
        let agent = Connection { run: 1, number: 1 };
        let other = Connection { run: 1, number: 2 };
        let mut page = Page::new(buffer, "http://127.0.0.1:8765/set".into(), String::new());
        assert!(!holds(&page, agent), "a person's page");
        page.loan = Some(Loan {
            connection: agent,
            site: "127.0.0.1:8765".into(),
            frames: Vec::new(),
        });
        assert!(holds(&page, agent));
        assert!(!holds(&page, other), "another agent's");
        page.aim("http://127.0.0.1:9000/".into());
        assert!(!holds(&page, agent), "at another port");
        page.aim("http://127.0.0.1:8765/other".into());
        assert!(holds(&page, agent));
        page.gone = true;
        assert!(!holds(&page, agent), "closed");
    }

    #[test]
    fn a_lending_names_every_host_it_is_of() {
        assert_eq!(
            question("*web: a.test*", "claude", "a.test", &[]),
            "Lend *web: a.test* to claude? It acts as you on a.test and sees what the page shows."
        );
        let said = question(
            "*web: a.test*",
            "claude",
            "a.test",
            &["doc.test".into(), "pay.test:8443".into()],
        );
        assert!(
            said.contains("on a.test and in the page's frames from doc.test, pay.test:8443, and"),
            "{said}"
        );
    }

    #[test]
    fn a_loan_is_of_a_host_and_its_port_exactly() {
        assert_eq!(
            lent_site("https://Example.COM/a?b").as_deref(),
            Some("example.com")
        );
        assert_eq!(
            lent_site("http://127.0.0.1:8765/set").as_deref(),
            Some("127.0.0.1:8765")
        );
        assert_eq!(lent_site("http://[::1]:80/").as_deref(), Some("[::1]:80"));
        assert_eq!(lent_site("https://[::1]/").as_deref(), Some("[::1]"));
        assert_eq!(
            lent_site("https://xn--bcher-kva.example/").as_deref(),
            Some("xn--bcher-kva.example")
        );
        // Another port, or a subdomain, is another site.
        assert_ne!(
            lent_site("http://127.0.0.1:9000/"),
            lent_site("http://127.0.0.1:8765/")
        );
        assert_ne!(
            lent_site("https://a.example.com/"),
            lent_site("https://example.com/")
        );
        for refused in [
            "data:text/html,x",
            "about:blank",
            "chrome-extension://abc/popup.html",
            "https://user:pw@example.com/",
            "https://bücher.example/",
            "http://127.0.0.1:x/",
            "http://127.0.0.1:123456/",
        ] {
            assert_eq!(lent_site(refused), None, "{refused}");
        }
    }
}
