//! The person's pages every agent may read unlent (ADR 0293): `[browser] agent_read_sites`
//! lets every connection the person let in read the text and the tree of the person's own
//! pages on the sites it lists, and take their pictures, but never act on them, open anything
//! in them or close them; lending (B6c) is still how an agent acts on one.
//!
//! Must not depend on: CEF's own types.
//!
//! - It applies from oso's start only, and only what the person said `y` to: a list wider than
//!   the one they said `y` to last (`remembered::READ_SITES`) asks them, once they are free,
//!   and until then only what they said `y` to before applies. A later look at `config.toml`
//!   applies at once only what narrows it, and says that what widens it waits for the next
//!   start. The record of the `y` is a file an agent that writes files as the person could
//!   write too: it spares the person a question at each start, and is no lock (ADR 0293).
//! - A listed site is a host with its subdomains, and only the port it names if it names one,
//!   at `https:`, or at `http:` only on the person's own machine. [`EVERY_SITE`] is every
//!   `https:` site but the person's own machine, whose services are named one by one.
//! - A page is read while it is the person's and shows such a site: not an agent's, not
//!   opened from text withheld from agents, not a file page, not the calendar. Its tree gives
//!   no field's value, as a lent page's; its picture shows what the page shows, what the
//!   person typed included, which the question says.
//! - Each read and picture is a row in `*Browser log*`, naming the agent.

use std::time::{Duration, Instant};

use oso_core::minibuffer::PromptId;

use super::super::super::App;
use super::super::pages::Page;
use oso_core::buffer::BufferId;

use super::lending::{self, lent_site};
use super::remembered::{self, Remembered};
use super::show::{is_numeric, on_this_machine};
use crate::channel::Connection;
use crate::config::EVERY_SITE;

/// The configuration file, as the person knows it.
const FILE_NAME: &str = "config.toml";

/// How long oso's window must have had the keyboard, with no key typed there, before the
/// question opens: as the install question's, so that what the person was typing elsewhere as
/// oso started answers nothing.
const IDLE: Duration = Duration::from_secs(3);

/// What `y` and `n` do to the question.
const VERBS: [&str; 2] = ["allow", "refuse"];

/// The command `y` to the question runs: it marks the answer, which the question's end reads.
const YES: &str = "agent-channel-allow";

/// `[browser] agent_read_sites`, as asked for, said `y` to and applied.
#[derive(Default)]
pub(super) struct ReadSites {
    /// What the launch's look asked for, narrowed by later looks, until it is settled against
    /// what the person said `y` to.
    wanted: Option<Vec<String>>,
    /// The sites whose pages of the person's agents may read now.
    applied: Vec<String>,
    /// What the person said `y` to last, kept in the state directory.
    confirmed: Remembered,
    /// The question, while it is open, and when it opened.
    asking: Option<(PromptId, Instant)>,
    /// The frame was too narrow to ask, which `*Messages*` said.
    narrow_said: bool,
    /// Since when oso's window has had the keyboard, while it has.
    keyboard_since: Option<Instant>,
    /// When the loop was last asked to wake for the question, so that it is asked once.
    woken_for: Option<Instant>,
}

impl ReadSites {
    /// None applied, with what the person said `y` to read from `directory`, the state
    /// directory's `browser/`.
    pub(super) fn new(directory: Option<std::path::PathBuf>) -> Self {
        Self {
            confirmed: Remembered::start(directory, &remembered::READ_SITES),
            ..Self::default()
        }
    }

    /// The sites whose pages of the person's agents may read now.
    pub(super) fn applied(&self) -> &[String] {
        &self.applied
    }
}

impl App {
    /// A look at `config.toml` gave `sites` for `[browser] agent_read_sites`: the launch's
    /// waits for the person's `y`; a later one narrows what applies, and what it would widen
    /// waits for the next start. What to say.
    pub(in crate::app) fn read_sites_configured(
        &mut self,
        sites: &[String],
        launch: bool,
    ) -> Vec<String> {
        let work = &mut self.browser.agent.read_sites;
        if launch {
            work.wanted = Some(sites.to_vec());
            work.applied.clear();
            return Vec::new();
        }
        let before = work.applied.clone();
        work.applied = narrowed(&work.applied, sites);
        if let Some(wanted) = &mut work.wanted {
            *wanted = narrowed(wanted, sites);
        }
        if work.confirmed.is_read() {
            let confirmed = narrowed(work.confirmed.hosts(), sites);
            work.confirmed.replace(&confirmed);
        }
        let wider: Vec<&str> = (sites.iter())
            .filter(|site| {
                !covers(&work.applied, site)
                    && !(work.wanted.as_ref()).is_some_and(|wanted| covers(wanted, site))
            })
            .map(String::as_str)
            .collect();
        let mut said = Vec::new();
        if !wider.is_empty() {
            said.push(format!(
                "{FILE_NAME}: [browser] agent_read_sites {} applies from the next start, once you \
                 say y to it",
                wider.join(", ")
            ));
        }
        if work.applied != before {
            let applied = work.applied.clone();
            said.push(applied_line(&applied));
            self.read_sites_logged(&applied);
            self.agent_reads_narrowed();
        }
        said
    }

    /// After each event: settles what the launch asked for against what the person said `y`
    /// to, once that is read, and asks about the rest once they are free; takes the answer once
    /// the question has closed.
    pub(super) fn read_sites_due(&mut self) {
        let now = Instant::now();
        let focused = self.terminals.focused;
        let work = &mut self.browser.agent.read_sites;
        work.keyboard_since = focused.then(|| work.keyboard_since.unwrap_or(now));
        work.confirmed.take_read();
        if let Some((prompt, _)) = work.asking {
            if self.editor.prompts().iter().any(|open| open.id() == prompt) {
                return;
            }
            return self.read_sites_answered();
        }
        let Some(wanted) = work.wanted.clone() else {
            return;
        };
        if !work.confirmed.is_read() {
            return;
        }
        let confirmed = work.confirmed.hosts().to_vec();
        if wanted.iter().all(|site| covers(&confirmed, site)) {
            work.wanted = None;
            work.applied.clone_from(&wanted);
            // A narrower list is what the next start asks again past.
            work.confirmed.replace(&wanted);
            if !wanted.is_empty() {
                self.editor.message(applied_line(&wanted));
                self.read_sites_logged(&wanted);
                self.request_redraw();
            }
            return;
        }
        // Until the person says `y`, only what they said `y` to before.
        work.applied = narrowed(&confirmed, &wanted);
        // Once the window shows, so that the question is laid out in the frame as it is.
        if self.view.is_none() || !self.agent_question_may_open() {
            return;
        }
        let keyboard = self.browser.agent.read_sites.keyboard_since;
        let Some(free) = free_at(keyboard, self.agent_person_typed()) else {
            return;
        };
        if now < free {
            let work = &mut self.browser.agent.read_sites;
            if work.woken_for != Some(free) {
                work.woken_for = Some(free);
                self.wake_after(free - now);
            }
            return;
        }
        self.ask_about_read_sites(&wanted);
    }

    /// Asks whether every agent may read the person's pages on `wanted`: the whole list in
    /// `*Messages*` first, and in the question if it fits, else how many.
    fn ask_about_read_sites(&mut self, wanted: &[String]) {
        let mut label = question(wanted, false);
        if !self.editor.question_fits(&label, VERBS) {
            label = question(wanted, true);
        }
        if !self.editor.question_fits(&label, VERBS) {
            let work = &mut self.browser.agent.read_sites;
            if !std::mem::replace(&mut work.narrow_said, true) {
                self.editor.message(format!(
                    "{FILE_NAME}: [browser] agent_read_sites waits for your y: the window is too \
                     narrow to ask"
                ));
            }
            return;
        }
        self.editor.message(format!(
            "{FILE_NAME} asks that every agent may read your pages on {}",
            spelled(wanted)
        ));
        // The answer is this question's alone.
        let _ = self.editor.take_agent_allowed();
        match self.editor.ask_with(label, YES, VERBS) {
            Ok(prompt) => {
                self.browser.agent.read_sites.asking = Some((prompt, Instant::now()));
                self.request_redraw();
            }
            Err(why) => log::warn!("agent_read_sites could not ask: {why}"),
        }
    }

    /// The question closed: `y` applies what was asked and keeps it; anything else applies
    /// only what the person said `y` to before, and asks again at the next start.
    fn read_sites_answered(&mut self) {
        let allowed = self.editor.take_agent_allowed();
        let work = &mut self.browser.agent.read_sites;
        work.asking = None;
        let wanted = work.wanted.take().unwrap_or_default();
        if allowed {
            work.applied.clone_from(&wanted);
            work.confirmed.replace(&wanted);
            let line = applied_line(&wanted);
            self.editor.echo(line);
            self.read_sites_logged(&wanted);
        } else {
            let line = format!(
                "Agents read no more of your pages than before: {FILE_NAME}'s \
                 [browser] agent_read_sites asks again at the next start"
            );
            self.editor.echo(line);
        }
        self.request_redraw();
    }

    /// Whether a key, as `y`, is dropped as the question just opened, or as a held key's
    /// repeat while it is open.
    pub(in crate::app) fn read_sites_question_drops(&self, repeat: bool) -> bool {
        let Some((prompt, at)) = self.browser.agent.read_sites.asking else {
            return false;
        };
        let shown = self.editor.prompt().is_some_and(|open| open.id() == prompt);
        shown && crate::app::browser_update::drops(at, Instant::now(), repeat)
    }

    /// `connection` reads the page of `buffer` by `what`: a row in `*Browser log*` naming the
    /// agent, if the page is the person's and not lent to it.
    pub(super) fn agent_read_unlent(
        &mut self,
        connection: Connection,
        buffer: BufferId,
        what: &str,
    ) {
        let address = {
            let engine = self.browser.engine.borrow();
            let page = (engine.pages.iter()).find(|page| page.buffer == buffer);
            match page {
                Some(page) if !lending::holds(page, connection) => page.address().to_owned(),
                _ => return,
            }
        };
        let name = self.agent_named(connection);
        self.agent_logged(buffer, &format!("{what} by {name}, unlent"), &address);
    }

    /// Whether agents may read the person's `page` unlent now, as its marks say.
    pub(in crate::app::browser) fn read_unlent(&self, page: &Page) -> bool {
        page.loan.is_none() && readable(page, self.browser.agent.read_sites.applied())
    }

    /// The buffer of the page `id`, if it is the person's and agents may read it unlent.
    pub(super) fn readable_buffer(&self, id: oso_browser::PageId) -> Option<BufferId> {
        let engine = self.browser.engine.borrow();
        let read_sites = self.browser.agent.read_sites.applied();
        (engine.pages.iter())
            .find(|page| page.id == Some(id) && readable(page, read_sites))
            .map(|page| page.buffer)
    }

    /// The sites agents may read the person's pages on now, a row in `*Browser log*`.
    fn read_sites_logged(&mut self, sites: &[String]) {
        let row = if sites.is_empty() {
            "agents may read none of the person's pages unlent".to_owned()
        } else {
            format!("agents may read the person's pages on {}", spelled(sites))
        };
        self.editor
            .browser_log(&format!("{}  {row}", self.agent_log_time()));
    }

    /// What applies narrowed: the readings of pages no agent may read any more end.
    fn agent_reads_narrowed(&mut self) {
        let live = self.agent_live_pages();
        self.forget_gone_agent_pages(&live);
    }
}

/// When the question may open: once [`IDLE`] has passed since oso's window took the keyboard,
/// at `keyboard`, and since the person's last key, at `typed`; never while it lacks it.
fn free_at(keyboard: Option<Instant>, typed: Option<Instant>) -> Option<Instant> {
    let since = keyboard?;
    Some(typed.map_or(since, |typed| typed.max(since)) + IDLE)
}

/// Whether the person's `page` may be read by agents with `sites` applied.
pub(super) fn readable(page: &Page, sites: &[String]) -> bool {
    !page.gone
        && !page.closing
        && page.agent.is_none()
        && !page.withheld
        && !page.calendar
        && page.file.is_none()
        && site_readable(page.address(), sites)
}

/// Whether a page at `address` shows a site `sites` list: `https:`, or `http:` on the
/// person's own machine, a plain host under a listed one, at the port it names if it names
/// one; [`EVERY_SITE`] for every `https:` one off the person's machine.
pub(super) fn site_readable(address: &str, sites: &[String]) -> bool {
    if sites.is_empty() {
        return false;
    }
    let Some(site) = lent_site(address) else {
        return false;
    };
    let secure = (address.get(..8)).is_some_and(|scheme| scheme.eq_ignore_ascii_case("https://"));
    let (host, port) = split(&site);
    let local = on_this_machine(host);
    if !secure && !local {
        return false;
    }
    sites.iter().any(|listed| {
        if listed == EVERY_SITE {
            return secure && !local;
        }
        let (listed_host, listed_port) = split(listed);
        under(host, listed_host) && listed_port.is_none_or(|listed| Some(listed) == port)
    })
}

/// Whether `list` lets at least what `entry` does.
pub(super) fn covers(list: &[String], entry: &str) -> bool {
    list.iter().any(|held| {
        if held == entry {
            return true;
        }
        if entry == EVERY_SITE {
            return false;
        }
        let (host, port) = split(entry);
        if held == EVERY_SITE {
            return !on_this_machine(host);
        }
        let (held_host, held_port) = split(held);
        under(host, held_host) && held_port.is_none_or(|held| Some(held) == port)
    })
}

/// What lets no more than either `applied` or `wanted`: the entries of each that the other
/// covers, each once.
pub(super) fn narrowed(applied: &[String], wanted: &[String]) -> Vec<String> {
    let mut kept: Vec<String> = Vec::new();
    let of_applied = applied.iter().filter(|site| covers(wanted, site));
    let of_wanted = wanted.iter().filter(|site| covers(applied, site));
    for site in of_applied.chain(of_wanted) {
        if !kept.contains(site) {
            kept.push(site.clone());
        }
    }
    kept
}

/// A site's host and port, as `example.com:8443` or `[::1]:80`.
fn split(site: &str) -> (&str, Option<&str>) {
    if site.starts_with('[')
        && let Some(end) = site.find(']')
    {
        let (host, after) = site.split_at(end + 1);
        return (host, after.strip_prefix(':'));
    }
    match site.rsplit_once(':') {
        Some((host, port)) => (host, Some(port)),
        None => (site, None),
    }
}

/// Whether `host` is `listed` or a subdomain of it; an address only itself.
fn under(host: &str, listed: &str) -> bool {
    host == listed
        || (!is_numeric(listed)
            && !listed.starts_with('[')
            && host.len() > listed.len()
            && host.ends_with(listed)
            && host.as_bytes()[host.len() - listed.len() - 1] == b'.')
}

/// The sites as the person reads them.
fn spelled(sites: &[String]) -> String {
    if sites.iter().any(|site| site == EVERY_SITE) {
        "any https site but your own machine".to_owned()
    } else {
        format!("{} and their subdomains", sites.join(", "))
    }
}

/// What `*Messages*` and the echo area say of `sites` applied.
fn applied_line(sites: &[String]) -> String {
    if sites.is_empty() {
        return "Agents read none of your pages unlent".to_owned();
    }
    format!(
        "Agents may read your pages on {}, as {FILE_NAME} says: their text and pictures, \
         signed in as you (browser-lend-page lets one act)",
        spelled(sites)
    )
}

/// The question whether every agent may read the person's pages on `sites`, naming them, or
/// with `counted` only how many, as `*Messages*` lists them.
fn question(sites: &[String], counted: bool) -> String {
    let what = if sites.iter().any(|site| site == EVERY_SITE) {
        "every page of yours on any https site,".to_owned()
    } else if counted {
        format!(
            "your pages on {} sites, as *Messages* lists them,",
            sites.len()
        )
    } else {
        format!("your pages on {},", spelled(sites))
    };
    format!(
        "{FILE_NAME} lets every agent read {what} signed in as you, and take their pictures, \
         which show what you type. Allow it?"
    )
}

#[cfg(test)]
mod tests {
    use super::super::super::pages::Page;
    use super::{IDLE, covers, free_at, narrowed, question, readable, site_readable};
    use std::time::{Duration, Instant};

    fn list(sites: &[&str]) -> Vec<String> {
        sites.iter().map(|&site| site.to_owned()).collect()
    }

    #[test]
    fn the_question_waits_for_the_keyboard_and_a_quiet_moment_after_the_last_key() {
        let start = Instant::now();
        assert_eq!(free_at(None, None), None);
        assert_eq!(free_at(None, Some(start)), None);
        assert_eq!(free_at(Some(start), None), Some(start + IDLE));
        let typed = start + Duration::from_secs(5);
        assert_eq!(free_at(Some(start), Some(typed)), Some(typed + IDLE));
        // A key typed elsewhere before oso took the keyboard does not shorten the wait.
        let earlier = start.checked_sub(Duration::from_secs(10)).unwrap_or(start);
        assert_eq!(free_at(Some(start), Some(earlier)), Some(start + IDLE));
    }

    #[test]
    fn a_site_takes_its_subdomains_and_its_port_and_https_only_off_the_person_s_machine() {
        let sites = list(&["github.com", "127.0.0.1:8765", "localhost", "10.0.0.1"]);
        for readable in [
            "https://github.com/o/r",
            "https://GIST.github.com/x",
            "https://github.com:8443/",
            "http://127.0.0.1:8765/a",
            "https://127.0.0.1:8765/a",
            "http://localhost:3000/",
            "http://app.localhost/",
            "https://10.0.0.1/",
        ] {
            assert!(site_readable(readable, &sites), "{readable}");
        }
        for unread in [
            "http://github.com/",
            "https://notgithub.com/",
            "https://github.com.evil.test/",
            "https://user@github.com/",
            "http://127.0.0.1:9000/",
            "http://127.0.0.1/",
            "http://10.0.0.1/",
            "https://0.10.0.0.1/",
            "file:///etc/hosts",
            "chrome-extension://abc/popup.html",
            "about:blank",
        ] {
            assert!(!site_readable(unread, &sites), "{unread}");
        }
        assert!(!site_readable("https://github.com/", &[]));
    }

    #[test]
    fn only_the_person_s_own_pages_that_nothing_withholds_are_read() {
        let mut editor = oso_core::editor::Editor::default();
        let sites = list(&["github.com"]);
        let mut page = |change: fn(&mut Page)| {
            let buffer = editor.add_page_buffer("*web*");
            let mut page = Page::new(buffer, "https://github.com/o/r".into(), "R".into());
            change(&mut page);
            readable(&page, &sites)
        };
        assert!(page(|_| {}));
        assert!(!page(
            |page| page.agent = Some(crate::channel::Connection { run: 1, number: 1 })
        ));
        assert!(!page(|page| page.withheld = true));
        assert!(!page(|page| page.calendar = true));
        assert!(!page(|page| page.file = Some("file:///tmp/a.html".into())));
        assert!(!page(|page| page.gone = true));
        assert!(!page(|page| page.closing = true));
        assert!(!page(
            |page| *page = Page::new(page.buffer, "https://docs.rs/".into(), "D".into())
        ));
    }

    #[test]
    fn every_site_is_every_https_one_off_the_person_s_machine() {
        let every = list(&["*"]);
        assert!(site_readable("https://example.com/", &every));
        assert!(site_readable("https://mail.example.com:8443/", &every));
        for unread in [
            "http://example.com/",
            "https://localhost/",
            "http://localhost:3000/",
            "https://127.0.0.1/",
            "https://127.1/",
            "https://[::1]/",
        ] {
            assert!(!site_readable(unread, &every), "{unread}");
        }
    }

    #[test]
    fn a_list_covers_what_lets_no_more_and_narrowing_keeps_what_both_let() {
        let every = list(&["*"]);
        assert!(covers(&every, "github.com") && covers(&every, "a.test:8443"));
        assert!(!covers(&every, "localhost") && !covers(&every, "127.0.0.1:8765"));
        let hosts = list(&["github.com", "127.0.0.1"]);
        assert!(covers(&hosts, "gist.github.com"));
        assert!(covers(&hosts, "github.com:443"));
        assert!(covers(&hosts, "127.0.0.1:8765"));
        assert!(!covers(&hosts, "*"));
        assert!(!covers(&hosts, "docs.rs"));
        assert!(!covers(&list(&["github.com:443"]), "github.com"));
        assert!(!covers(&list(&["0.0.1"]), "127.0.0.1"));
        assert_eq!(narrowed(&every, &hosts), ["github.com"]);
        assert_eq!(narrowed(&hosts, &every), ["github.com"]);
        assert_eq!(
            narrowed(&hosts, &list(&["gist.github.com", "docs.rs"])),
            ["gist.github.com"]
        );
        assert!(narrowed(&hosts, &[]).is_empty());
    }

    #[test]
    fn the_question_names_the_sites_and_what_a_picture_shows() {
        let asked = question(&list(&["github.com", "docs.rs"]), false);
        assert!(
            asked.contains("github.com, docs.rs and their subdomains, signed in as you"),
            "{asked}"
        );
        assert!(
            asked.contains("which show what you type. Allow it?"),
            "{asked}"
        );
        assert!(question(&list(&["*"]), false).contains("every page of yours on any https site"));
        assert!(question(&list(&["a", "b", "c"]), true).contains("on 3 sites, as *Messages*"));
    }
}
