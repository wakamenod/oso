//! What an agent's `browser_open` asks the person (ADR 0206, "The agent", B6a and as amended,
//! the author's choices): to start the browser, while CEF has not started, as CEF's start starts
//! processes, loads the person's extensions and writes their profile, which an agent never does
//! on its own (ADR 0085's `Person`); and to let agents open a host not on `[browser]
//! agent_sites`, from now on (`remembered`). Each is `y` or `n`, as the channel's other
//! questions are, and one question asks both when both are needed.
//!
//! Must not depend on: CEF's own types; the start is the pages' own, once a page waits.
//!
//! - Only an `https:` address, or `http:` on the person's own machine, with a plain ASCII host
//!   is asked about (`oso_browser::agent_host`); a host in other letters is refused, to be given
//!   in its `xn--` form. A site for Brave is refused unasked.
//! - One question at a time: another `browser_open` that needs one meanwhile is refused, to try
//!   again once the person has answered. A host the person refused is refused unasked for the
//!   rest of the connection.
//! - The question names the agent as oso knows it and the host in ASCII, never the address's
//!   path or query, which are the agent's text; it opens once the person is free, takes no
//!   answer in its first quiet moment, as every question the channel causes, and closes when
//!   its connection goes.
//! - Only `browser_open` asks: a link, a redirect or a frame off the list is stopped and told,
//!   and the agent may `browser_open` the address to ask.
//! - `browser_show`'s question (`show`) waits here too, one at a time with these, and
//!   `browser-show-site-forget` forgets a host the person let agents show them.

use std::sync::Arc;
use std::sync::mpsc::Sender;

use oso_core::complete::Candidate;
use oso_core::editor::{BrowserRequest, CompletionStyle};
use oso_core::minibuffer::PromptId;

use super::super::super::App;
use super::super::Phase;
use super::super::sites::Label;
use crate::app::agent::AGENT_VERBS;
use crate::channel::protocol::browser::Ask;
use crate::channel::{Connection, Reply};
use crate::commands::browser::{
    AGENT_SITE_ANSWER, AGENT_SITE_HISTORY, SHOW_SITE_ANSWER, SHOW_SITE_HISTORY,
};

/// What the agent is told when the person says no to the start.
const REFUSED: &str = "the person did not start the browser; that is their decision: do not reach the same page another way";

/// What the agent is told while another question waits.
const ANOTHER: &str = "the person is being asked about another agent's browser_open: try again once they have answered";

/// What the agent is told when its `browser_open`'s question would not show whole.
const TOO_NARROW: &str = "the person's window is too narrow to show the whole question about it, so they were not asked: try again later";

/// The verbs after `y` and `n` when a host would be kept.
const REMEMBER_VERBS: [&str; 2] = ["remember", "refuse"];

/// The most hosts refused to connections kept.
const MOST_REFUSED_HOSTS: usize = 256;

/// A `browser_open` or a `browser_show` that waits for the person.
pub(in crate::app) struct Asked {
    pub(in crate::app) connection: Connection,
    pub(in crate::app) address: String,
    pub(in crate::app) reply: Sender<Reply>,
    pub(in crate::app) wants: Wants,
}

/// What the agent asked for.
pub(in crate::app) enum Wants {
    /// To open the address in its page `page`, or a new one, and if `host` is given, to open
    /// that host off the list; its reply then carries the read `read`.
    Open {
        page: Option<u64>,
        host: Option<String>,
        read: Option<Ask>,
    },
    /// To show the person the address, of `host`, in a page of their own, or in Brave, and
    /// if `keep`, to let agents show them `host` from now on.
    Show {
        host: String,
        brave: bool,
        keep: bool,
    },
}

/// The question, before and while it is asked.
pub(in crate::app) struct Question {
    asked: Asked,
    prompt: Option<PromptId>,
}

impl App {
    /// Why an agent's page cannot open at all now, if the browser is off for good.
    pub(super) fn browser_off_for_agents(&self) -> Option<String> {
        match &self.browser.engine.borrow().phase {
            Phase::Failed(why) => Some(format!("the browser is off: {why}")),
            Phase::Ended => {
                Some("the browser ended for a restart: it comes back once oso restarts".into())
            }
            _ => None,
        }
    }

    /// Whether `connection` may `browser_open` `address`, in its page `page` if given: `None`
    /// if its site is listed or the person let agents open its host, the host to ask the
    /// person about if not, or why it is refused.
    pub(super) fn agent_address_judged(
        &mut self,
        connection: Connection,
        address: &str,
        page: Option<u64>,
    ) -> Result<Option<String>, String> {
        if let Some(page) = page {
            if self.agent_lent_of(connection, page) {
                return Err(super::LENT_OPEN.into());
            }
            (self.agent_page_of(connection, page))
                .ok_or_else(|| self.agent_unheld(connection, page))?;
        }
        if oso_browser::brave_site(address, self.configuration.brave_sites()).is_some() {
            return Err("the person sends that site to Brave: it does not open in oso".into());
        }
        if let Some(why) = self.browser_off_for_agents() {
            return Err(why);
        }
        if oso_browser::agent_site(address, self.configuration.agent_sites()).is_some() {
            return Ok(None);
        }
        let Some(host) = oso_browser::agent_host(address) else {
            return Err("only an https address, or http on the person's own machine, opens, with a host of plain ASCII: give a host in other letters in its xn-- form".into());
        };
        self.browser.agent.remembered.take_read();
        if self.browser.agent.remembered.holds(&host) {
            return Ok(None);
        }
        let refused = (self.browser.agent.refused_hosts.iter())
            .any(|(by, held)| *by == connection && *held == host);
        if refused {
            return Err(format!(
                "the person refused agents {host}; that is their decision: do not reach it another way"
            ));
        }
        Ok(Some(host))
    }

    /// Puts `asked`'s question to the person once they are free, unless another waits.
    pub(super) fn ask_to_start_for_agent(&mut self, asked: Asked) {
        if self.browser.agent.start.is_some() {
            let _ = asked.reply.send(Err(ANOTHER.into()));
            return;
        }
        self.browser.agent.start = Some(Question {
            asked,
            prompt: None,
        });
        self.ask_to_start_browser();
    }

    /// The question about `asked`: what it says, and the verbs after `y` and `n`.
    fn question_of(&self, asked: &Asked) -> (String, [&'static str; 2]) {
        let off = matches!(self.browser.engine.borrow().phase, Phase::Off);
        let host = match &asked.wants {
            Wants::Open { host, .. } => host,
            Wants::Show { host, brave, keep } => {
                let name = self.agent_named(asked.connection);
                let start = off && !brave;
                let label =
                    super::show::question(&name, &asked.address, host, start, *brave, *keep);
                let verbs = if *keep {
                    super::show::KEEP_VERBS
                } else {
                    super::show::VERBS
                };
                return (label, verbs);
            }
        };
        let Some(host) = host else {
            let host = super::super::names::host_of(&asked.address)
                .unwrap_or_else(|| "a listed site".into());
            let name = self.agent_named(asked.connection);
            let label = format!("{name} wants to start the browser for {host}. Start it?");
            return (label, AGENT_VERBS);
        };
        let name = self.agent_named(asked.connection);
        let label = if off {
            format!(
                "{name} wants to open {host}. Start the browser, and let agents open {host} from now on?"
            )
        } else {
            format!("{name} wants to open {host}. Let agents open it from now on?")
        };
        (label, REMEMBER_VERBS)
    }

    /// `asked`, a `browser_open`, has a question the frame as it is would cut: it is not asked,
    /// and the agent is told.
    fn agent_open_too_narrow(&mut self, asked: Asked) {
        let host =
            super::super::names::host_of(&asked.address).unwrap_or_else(|| "an address".into());
        self.agent_log(&format!(
            "browser_open: {host} not asked, as its question would not show whole"
        ));
        let _ = asked.reply.send(Err(TOO_NARROW.into()));
    }

    /// After each event: asks the waiting question once the person is free, and takes its
    /// answer once it has closed.
    pub(super) fn ask_to_start_browser(&mut self) {
        let Some(question) = &self.browser.agent.start else {
            return;
        };
        let Some(prompt) = question.prompt else {
            if !self.agent_question_may_open() {
                return;
            }
            let (mut label, mut verbs) = self.question_of(&question.asked);
            // An address shown is shown whole, or not asked about. A question that would keep
            // the host but does not fit asks without keeping it, if that fits (the author,
            // 2026-12-05).
            let shows = matches!(question.asked.wants, Wants::Show { .. });
            let keeps = matches!(question.asked.wants, Wants::Show { keep: true, .. });
            let connection = question.asked.connection;
            if keeps && !self.editor.agent_question_fits(&label, verbs) {
                if let Some(Question {
                    asked:
                        Asked {
                            wants: Wants::Show { keep, .. },
                            ..
                        },
                    ..
                }) = &mut self.browser.agent.start
                {
                    *keep = false;
                }
                if let Some(question) = &self.browser.agent.start {
                    (label, verbs) = self.question_of(&question.asked);
                }
            }
            // Nor is one that would be cut, whose `…` could hide what `y` does (the author,
            // 2026-12-05).
            if !self.editor.agent_question_fits(&label, verbs) {
                if let Some(question) = self.browser.agent.start.take() {
                    if shows {
                        self.agent_show_too_long(question.asked);
                    } else {
                        self.agent_open_too_narrow(question.asked);
                    }
                }
                return;
            }
            match (self.editor).ask_for_agent(label, "agent-channel-allow", verbs) {
                Ok(id) => {
                    if let Some(question) = &mut self.browser.agent.start {
                        question.prompt = Some(id);
                    }
                    self.note_agent_question(id, connection);
                    self.request_redraw();
                }
                Err(why) => {
                    if let Some(question) = self.browser.agent.start.take() {
                        let _ = question.asked.reply.send(Err(why.to_string()));
                    }
                }
            }
            return;
        };
        if self.editor_asks(prompt) {
            return;
        }
        let Some(Question { asked, .. }) = self.browser.agent.start.take() else {
            return;
        };
        if self.editor.take_agent_allowed() {
            self.agent_allowed(asked);
        } else {
            self.agent_refused(asked);
        }
    }

    /// The person said `y`: the host is kept, the browser starts if it has not, and the page
    /// opens.
    fn agent_allowed(&mut self, asked: Asked) {
        let (page, host, read) = match asked.wants {
            Wants::Open { page, host, read } => (page, host, read),
            Wants::Show { host, brave, keep } => {
                let how = super::show::Shown::answered(brave, keep);
                return self.agent_shown(asked.connection, asked.address, &host, how, asked.reply);
            }
        };
        match &host {
            Some(host) => {
                let kept = self.browser.agent.remembered.add(host);
                self.agent_log(&format!("browser_open: the person let agents open {host}"));
                self.editor.browser_log(&format!(
                    "{}  agents may open {host} from now on",
                    self.agent_log_time()
                ));
                if !kept {
                    let said = Label::default().site(host);
                    let said = said.say(" is let for now, but not kept: too many hosts");
                    self.editor.message(self.noticed(&said));
                }
                self.sync_agent_sites();
            }
            None => self.agent_log("browser_open: the person started the browser"),
        }
        self.agent_open_now(asked.connection, (asked.address, page, read), asked.reply);
    }

    /// The person said `n`, or closed the question: a host is refused the connection unasked
    /// from now on.
    fn agent_refused(&mut self, asked: Asked) {
        let why = match &asked.wants {
            Wants::Show { host, .. } => {
                self.agent_log(&format!("browser_show: the person refused {host}"));
                format!(
                    "the person refused to see {}; that is their decision: do not reach it another way",
                    asked.address
                )
            }
            Wants::Open {
                host: Some(host), ..
            } => {
                let refused = &mut self.browser.agent.refused_hosts;
                if refused.len() >= MOST_REFUSED_HOSTS {
                    refused.remove(0);
                }
                refused.push((asked.connection, host.clone()));
                self.agent_log(&format!("browser_open: the person refused {host}"));
                format!(
                    "the person refused agents {host}; that is their decision: do not reach it another way"
                )
            }
            Wants::Open { host: None, .. } => {
                self.agent_log("browser_open: the person did not start the browser");
                REFUSED.into()
            }
        };
        let _ = asked.reply.send(Err(why));
    }

    /// `connection` went, or every connection with `None`: its question closes unanswered,
    /// and the hosts refused it are forgotten.
    pub(super) fn start_question_gone(&mut self, connection: Option<Connection>) {
        (self.browser.agent.refused_hosts)
            .retain(|(by, _)| connection.is_some_and(|gone| gone != *by));
        let ours = (self.browser.agent.start.as_ref()).is_some_and(|question| {
            connection.is_none_or(|gone| gone == question.asked.connection)
        });
        if !ours {
            return;
        }
        if let Some(prompt) = self
            .browser
            .agent
            .start
            .take()
            .and_then(|question| question.prompt)
        {
            self.orphan_agent_question(prompt);
        }
    }

    /// Gives CEF `[browser] agent_sites` and the hosts the person let agents open while it
    /// runs, when they changed, which it checks at every load of an agent's page.
    pub(super) fn sync_agent_sites(&mut self) {
        let sites = self.configuration.agent_sites();
        let engine = self.browser.engine.borrow();
        let Some(cef) = &engine.cef else {
            return;
        };
        if self.browser.agent.sites.as_deref() != Some(sites) {
            cef.set_agent_sites(sites);
            self.browser.agent.sites = Some(sites.to_vec());
        }
        let work = &mut self.browser.agent;
        work.remembered.take_read();
        if work.hosts.as_deref() != Some(work.remembered.hosts()) {
            cef.set_agent_hosts(work.remembered.hosts());
            work.hosts = Some(work.remembered.hosts().to_vec());
        }
    }

    /// What `browser-agent-site-forget`, or `browser-show-site-forget`, asked: the prompt over
    /// the hosts kept, or to forget one.
    pub(in crate::app::browser) fn agent_sites_request(&mut self, request: BrowserRequest) {
        if let BrowserRequest::ShowSitesPrompt | BrowserRequest::ForgetShowSite(_) = request {
            return self.show_sites_request(request);
        }
        self.browser.agent.remembered.take_read();
        match request {
            BrowserRequest::AgentSitesPrompt => {
                let hosts = self.browser.agent.remembered.hosts();
                if hosts.is_empty() {
                    self.editor.echo("Agents were let open no host: [browser] agent_sites in config.toml lists the rest");
                    return;
                }
                let items: Arc<[Candidate]> = (hosts.iter())
                    .map(|host| Candidate::new(host.as_str(), "", ""))
                    .collect();
                let style = CompletionStyle {
                    given_order: true,
                    ..CompletionStyle::default()
                };
                self.dispatcher
                    .read_for_host(&mut self.editor, AGENT_SITE_ANSWER, |editor| {
                        editor.open_completion_as(
                            "Forget agent site: ",
                            AGENT_SITE_HISTORY,
                            items,
                            style,
                        )
                    });
            }
            BrowserRequest::ForgetAgentSite(host) => {
                if self.browser.agent.remembered.remove(&host) {
                    self.editor.browser_log(&format!(
                        "{}  agents may no longer open {host}",
                        self.agent_log_time()
                    ));
                    let said = Label::default().say("Agents are asked again before they open ");
                    let said = said.site(&host).say("; pages already open stay");
                    self.editor.echo(self.noticed(&said));
                    self.sync_agent_sites();
                } else {
                    self.editor.echo("Agents were not let open that host");
                }
            }
            _ => {}
        }
        self.request_redraw();
    }

    /// What `browser-show-site-forget` asked: the prompt over the hosts kept, or to forget one.
    fn show_sites_request(&mut self, request: BrowserRequest) {
        self.browser.agent.shown.take_read();
        match request {
            BrowserRequest::ShowSitesPrompt => {
                let hosts = self.browser.agent.shown.hosts();
                if hosts.is_empty() {
                    self.editor
                        .echo("Agents were let show you no host: each browser_show asks");
                    return;
                }
                let items: Arc<[Candidate]> = (hosts.iter())
                    .map(|host| Candidate::new(host.as_str(), "", ""))
                    .collect();
                let style = CompletionStyle {
                    given_order: true,
                    ..CompletionStyle::default()
                };
                self.dispatcher
                    .read_for_host(&mut self.editor, SHOW_SITE_ANSWER, |editor| {
                        editor.open_completion_as(
                            "Forget show site: ",
                            SHOW_SITE_HISTORY,
                            items,
                            style,
                        )
                    });
            }
            BrowserRequest::ForgetShowSite(host) => {
                if self.browser.agent.shown.remove(&host) {
                    self.editor.browser_log(&format!(
                        "{}  agents may no longer show you {host}",
                        self.agent_log_time()
                    ));
                    let said = Label::default().say("Agents are asked again before they show you ");
                    let said = said.site(&host).say("; pages already shown stay");
                    self.editor.echo(self.noticed(&said));
                } else {
                    self.editor.echo("Agents were not let show you that host");
                }
            }
            _ => {}
        }
        self.request_redraw();
    }
}
