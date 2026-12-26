//! The native sessions' hosts the new oso could not attach (ADR 0312, "The hosts looked at
//! before a restart, as amended"): the restart's thread asks which hosts this instance has,
//! says what the new oso's look found, and says which it could not attach, the new oso stopped
//! and nothing handed over. Then only those sessions are waited for, ended, and resumed by the
//! second start, which takes the others over as they run.
//!
//! Must not depend on: the hosts' sockets or processes; the new oso looks, and a session ends
//! as any native session a restart ends.
//!
//! - A session is ended only for what this restart's own look found ([`HostLooks::ends`]). What
//!   the editor marks of a look outlasts the restart, until the session's process ends or a later
//!   look says that its host can be attached, and only words the next question.
//! - One whose background work no question named is not ended: the restart stays, at once or
//!   once such work started in the wait.
//! - A restart starts a new oso at most twice: what the second could not attach keeps
//!   everything here.

use oso_core::buffer::BufferId;
use oso_core::editor::Editor;
use oso_core::minibuffer::cells_of;
use serde_json::Value;

use super::super::App;
use crate::carry::host_looks::{self, HostAsked, Look};
use crate::commands::session::names;
use crate::sessions::worker::SessionKey;

/// What a restart keeps of the new oso's looks at the hosts.
#[derive(Debug, Default)]
pub(super) struct HostLooks {
    /// The sessions whose host the first start's new oso could not attach, and that host: this
    /// restart waits for them and ends them. One that ended since and runs again has another
    /// host, which the second start looks at.
    ends: Vec<(SessionKey, u32)>,
    /// The first start was stopped for them: the next is the second, and the last.
    again: bool,
}

impl HostLooks {
    /// Whether the restart had its second start, or waits for it.
    pub(super) fn started_again(&self) -> bool {
        self.again
    }
}

impl App {
    /// The hosts of the native sessions the export would leave to them, with the id of each
    /// one's session.
    pub(in crate::app) fn native_hosts(&self) -> Value {
        let hosts: Vec<HostAsked> = (self.natives_to_resume())
            .filter_map(|key| {
                Some(HostAsked {
                    pid: self.native_host(key)?,
                    session: self.hosting.table.get(key)?.id.as_str().to_owned(),
                })
            })
            .collect();
        host_looks::ask(&hosts)
    }

    /// What the new oso's look said of each host: kept on its session's buffer, for the next
    /// `oso-restart`'s question. A look that did not tell changes nothing, and one that told
    /// nothing of any host is said, as the restart goes on.
    pub(in crate::app) fn hosts_looked(&mut self, looks: &[(u32, Look)]) {
        if let Some(said) = untold(looks) {
            self.editor.message(said);
            self.request_redraw();
        }
        for (pid, look) in looks {
            let unattachable = match look {
                Look::Attaches => false,
                Look::Cannot => true,
                Look::Unknown => continue,
            };
            for buffer in self.hosts_buffers(&[*pid]) {
                (self.editor).set_session_unattachable(buffer, unattachable);
            }
        }
    }

    /// The new oso was stopped, as it could not attach `hosts`, and nothing was handed over.
    /// Their sessions are waited for and ended, and the restart starts once more, unless this
    /// was the second start or ending them would end background work no question named.
    pub(super) fn hosts_cannot_attach(&mut self, hosts: &[u32]) {
        if std::mem::replace(&mut self.restart.hosts.again, true) {
            let named = names(&self.editor, &self.hosts_buffers(hosts));
            return self.restart_stays(cannot_either(&named));
        }
        self.restart.hosts.ends = self.hosts_sessions(hosts);
        if let Some(why) = self.unattachable_work_unasked() {
            return self.restart_stays(why);
        }
        self.restart.under_way = false;
        if self.leaving.is_under_way() {
            return;
        }
        log::info!("oso-restart: the new oso cannot attach hosts {hosts:?}; their sessions end");
        self.resume_terminals();
        self.forget_export();
        self.restore_the_channel();
        self.start_the_channel_held_off();
        // Through the wait, though nothing may hold it: an agent's restart never begins while the
        // person types, and a prompt opened meanwhile refuses none.
        self.editor.set_restart_when_idle(true);
        self.say_restart_waits();
    }

    /// Why the restart stays, if a session it would end, as the new oso cannot attach its host,
    /// has background work that no question named.
    pub(super) fn unattachable_work_unasked(&self) -> Option<String> {
        let ends = self.ends_buffers();
        let work = (self.editor.background_sessions()).filter(|id| ends.contains(id));
        let unasked = super::wait::unagreed(&self.restart.agreed, work);
        (!unasked.is_empty())
            .then(|| cannot_end_work(&names(&self.editor, &unasked), unasked.len()))
    }

    /// Whether the next restart carries native session `key` running: not one whose host the
    /// new oso cannot attach, nor one on opencode with no host (ADR 0341).
    pub(in crate::app) fn restart_carries(&self, key: SessionKey) -> bool {
        let on_opencode = self.opencodes_with_no_host().any(|on| on == key);
        self.restart_carries_next() && !self.cannot_be_attached(key) && !on_opencode
    }

    /// Whether native session `key` runs through a host this restart's first start could not
    /// attach.
    fn cannot_be_attached(&self, key: SessionKey) -> bool {
        (self.restart.hosts.ends.iter())
            .any(|&(ends, pid)| ends == key && self.native_host(key) == Some(pid))
    }

    /// The sessions this restart ends before its second start, as the new oso cannot attach
    /// their hosts.
    pub(super) fn unattachable_natives(&self) -> Vec<SessionKey> {
        (self.restart.hosts.ends.iter())
            .map(|(key, _)| *key)
            .filter(|key| self.cannot_be_attached(*key))
            .collect()
    }

    /// What the echo area says of the sessions the restart ends, as the new oso cannot attach
    /// their hosts: nothing once each has ended.
    pub(super) fn unattachable_end(&self) -> String {
        let ends = self.ends_buffers();
        match ends.len() {
            0 => "Restarting…".to_owned(),
            count => ends_and_resumes(&names(&self.editor, &ends), count) + self.browser_off(),
        }
    }

    /// What the echo area says while `ended`, which the restart ends, end: by name where one is on
    /// opencode with no host, which no new oso takes over running (ADR 0341).
    pub(super) fn ending_said(&self, ended: &[SessionKey]) -> String {
        if !(self.opencodes_with_no_host()).any(|key| ended.contains(&key)) {
            return self.unattachable_end();
        }
        let ends = self.buffers_of(ended.iter().copied());
        end_and_resume(&self.editor, &ends) + self.browser_off()
    }

    /// What the echo area says while the restart waits for the buffers `holding`, some of which
    /// the new oso cannot attach, `waits` being what it says of them; `None` if it can attach
    /// each.
    pub(super) fn unattachable_wait(&self, holding: &[BufferId], waits: &str) -> Option<String> {
        let ends = self.ends_buffers();
        if ends.is_empty() {
            return None;
        }
        let only = !holding.is_empty()
            && !self.others_starting()
            && holding.iter().all(|id| ends.contains(id));
        let said = match only {
            true => waits_to_end(&names(&self.editor, holding), holding.len()),
            false => format!(
                "the new oso cannot attach {}: {waits}",
                names(&self.editor, &ends)
            ),
        };
        Some(said + self.browser_off())
    }

    /// The buffers of the sessions this restart ends, as the new oso cannot attach their hosts,
    /// that run still.
    fn ends_buffers(&self) -> Vec<BufferId> {
        self.buffers_of(self.unattachable_natives().into_iter())
    }

    /// The sessions that run here still through one of `hosts`, each with its host.
    fn hosts_sessions(&self, hosts: &[u32]) -> Vec<(SessionKey, u32)> {
        (self.natives_to_resume())
            .filter_map(|key| Some((key, self.native_host(key)?)))
            .filter(|(_, pid)| hosts.contains(pid))
            .collect()
    }

    /// The buffers of [`Self::hosts_sessions`], in the order they were made.
    fn hosts_buffers(&self, hosts: &[u32]) -> Vec<BufferId> {
        self.buffers_of(self.hosts_sessions(hosts).into_iter().map(|(key, _)| key))
    }

    fn buffers_of(&self, keys: impl Iterator<Item = SessionKey>) -> Vec<BufferId> {
        let mut buffers: Vec<BufferId> = keys
            .filter_map(|key| self.running_native_buffer(key))
            .collect();
        buffers.sort_unstable();
        buffers
    }

    /// What the echo area adds when the first start ended the browser, to swap a build of it in,
    /// and the swap was undone.
    fn browser_off(&self) -> &'static str {
        #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
        if self.browser_ended_for_restart() {
            return "; the browser is off until the restart is done";
        }
        ""
    }
}

/// `one` for one session, `more` for several.
fn of<'a>(count: usize, one: &'a str, more: &'a str) -> &'a str {
    if count == 1 { one } else { more }
}

fn ends_and_resumes(named: &str, count: usize) -> String {
    let ends = of(count, "it ends and resumes", "they end and resume");
    format!("oso-restart: the new oso cannot attach {named}, so {ends} there")
}

/// The cells the echo area of an 800 pixel window has, by the default font.
const ECHO_CELLS: usize = 96;

/// The author's words (2026-12-25), naming as many of the sessions `ids` as fit
/// [`ECHO_CELLS`], but at least one, and counting the rest.
fn end_and_resume(editor: &Editor, ids: &[BufferId]) -> String {
    let end = of(ids.len(), "ends and resumes", "end and resume");
    let said = |named: String| format!("Restarting: {named} {end} in the new oso…");
    let all = said(names(editor, ids));
    if cells_of(&all) <= ECHO_CELLS {
        return all;
    }
    let first = |shown: usize| match ids.len() - shown {
        0 => names(editor, ids),
        more => format!("{} and {more} more", names(editor, &ids[..shown])),
    };
    let two = said(first(ids.len().min(2)));
    match cells_of(&two) <= ECHO_CELLS {
        true => two,
        false => said(first(ids.len().min(1))),
    }
}

fn waits_to_end(named: &str, count: usize) -> String {
    let it = of(count, "it", "them");
    format!(
        "oso-restart waits for {named} to be idle, as the new oso cannot attach {it}; C-g cancels"
    )
}

/// What the echo area says as the restart goes on, if the `looks` at the hosts asked about told
/// nothing of any: the new oso has no host's program beside it, say.
fn untold(looks: &[(u32, Look)]) -> Option<&'static str> {
    (looks.iter().all(|(_, look)| *look == Look::Unknown)).then_some(
        "Restarting… The new oso could not check the sessions' hosts, and may not attach them",
    )
}

/// Why the restart stays: [`App::restart_stays`] says it.
fn cannot_end_work(named: &str, count: usize) -> String {
    let (it, its) = (of(count, "it", "them"), of(count, "its", "their"));
    format!("the new oso cannot attach {named}, and ending {it} would end {its} background work")
}

/// Why the restart stays after its second start; `named` is empty if each has ended since.
fn cannot_either(named: &str) -> String {
    match named {
        "" => "the new oso cannot attach another session either".to_owned(),
        named => format!("the new oso cannot attach {named} either"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Look, cannot_either, cannot_end_work, end_and_resume, ends_and_resumes, untold,
        waits_to_end,
    };

    #[test]
    fn looks_that_told_nothing_of_any_host_are_said_and_one_that_told_is_enough() {
        assert!(untold(&[]).is_some());
        assert!(untold(&[(1, Look::Unknown), (2, Look::Unknown)]).is_some());
        assert_eq!(untold(&[(1, Look::Unknown), (2, Look::Attaches)]), None);
        assert_eq!(untold(&[(1, Look::Cannot)]), None);
    }

    /// Past three sessions on opencode, the rest are counted.
    #[test]
    fn the_sessions_that_end_and_resume_are_named_or_counted() {
        let mut editor = oso_core::editor::Editor::default();
        let ids: Vec<_> = ["a", "b", "c", "d", "e", "f"]
            .map(|name| editor.add_native_session_buffer(format!("*claude: {name}*")))
            .into();
        let said = |count: usize| end_and_resume(&editor, &ids[..count]);
        assert_eq!(
            said(1),
            "Restarting: *claude: a* ends and resumes in the new oso…"
        );
        assert_eq!(
            said(2),
            "Restarting: *claude: a*, *claude: b* end and resume in the new oso…"
        );
        assert_eq!(
            said(6),
            "Restarting: *claude: a*, *claude: b*, *claude: c* and 3 more end and resume in the \
             new oso…"
        );
        // As many names as the line has room for, and one at least.
        let ids: Vec<_> = ["proj-4", "proj-5", "proj-6", "proj-7"]
            .map(|name| editor.add_native_session_buffer(format!("*claude: {name}*")))
            .into();
        assert_eq!(
            end_and_resume(&editor, &ids),
            "Restarting: *claude: proj-4*, *claude: proj-5* and 2 more end and resume in the new oso…"
        );
        let long = "a-long-name-of-a-worktree-and-its-branch";
        let ids = [1, 2].map(|n| editor.add_native_session_buffer(format!("*claude: {long}-{n}*")));
        assert_eq!(
            end_and_resume(&editor, &ids),
            format!("Restarting: *claude: {long}-1* and 1 more end and resume in the new oso…")
        );
    }

    #[test]
    fn the_echo_says_what_becomes_of_each_session_and_why() {
        assert_eq!(
            ends_and_resumes("*claude: a*", 1),
            "oso-restart: the new oso cannot attach *claude: a*, so it ends and resumes there"
        );
        assert_eq!(
            ends_and_resumes("*claude: a*, *claude: b*", 2),
            "oso-restart: the new oso cannot attach *claude: a*, *claude: b*, so they end and \
             resume there"
        );
        assert_eq!(
            waits_to_end("*claude: a*", 1),
            "oso-restart waits for *claude: a* to be idle, as the new oso cannot attach it; C-g \
             cancels"
        );
        assert_eq!(
            cannot_end_work("*claude: a*", 1),
            "the new oso cannot attach *claude: a*, and ending it would end its background work"
        );
        assert_eq!(
            cannot_end_work("*claude: a*, *claude: b*", 2),
            "the new oso cannot attach *claude: a*, *claude: b*, and ending them would end their \
             background work"
        );
        assert_eq!(
            cannot_either("*claude: b*"),
            "the new oso cannot attach *claude: b* either"
        );
        assert_eq!(
            cannot_either(""),
            "the new oso cannot attach another session either"
        );
    }
}
