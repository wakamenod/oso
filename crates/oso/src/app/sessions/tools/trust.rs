//! The trust a session's tools act under (ADR 0121, ADR 0132, ADR 0135): that of an open buffer
//! of its project, its own transcript among them (ADR 0165), else what its session started
//! under.
//!
//! Must not depend on: the disk; the editor's projects and what the app keeps say it.

use super::Caller;
use crate::app::App;
use crate::git::TrustedRoot;
use crate::sessions::start::trust::TrustRecord;
use crate::sessions::worktree::jobs::Trust;

/// What an agent's call is told at once while oso still reads the record of trusted projects, as it does when it
/// starts: until then no project counts as trusted, which would not be why.
const NOT_READ_YET: &str = "oso still reads which projects are trusted; ask again in a moment";

/// What a call refused for trust is told instead while `record` is not read yet: nothing of one that is, or that
/// cannot be.
fn not_read_yet(record: TrustRecord<'_>) -> Option<&'static str> {
    matches!(record, TrustRecord::Unread).then_some(NOT_READ_YET)
}

/// The trust a session's tools act under: as an open buffer of its project has it, trusted or
/// not, else what is kept of its start. Where both are of one directory, the kept one, whose
/// revocation takes it back from what holds it once it holds no more.
pub(in crate::app) fn tool_trust(
    open: Option<Option<TrustedRoot>>,
    kept: Option<&TrustedRoot>,
) -> Option<TrustedRoot> {
    let Some(now) = open else {
        return kept.cloned();
    };
    let now = now?;
    let same = |kept: &&TrustedRoot| {
        !kept.revoked() && kept.path() == now.path() && kept.identity() == now.identity()
    };
    Some(kept.filter(same).cloned().unwrap_or(now))
}

impl App {
    /// The trust `caller`'s worktree jobs run under: that of an open project whose root is the
    /// session's, as it is now, else the one the session started with.
    pub(super) fn caller_trust(&self, caller: &Caller) -> Result<Trust, String> {
        let root = match self.caller_root(caller) {
            Some(root) => root,
            // No project, which trust would not help (ADR 0223).
            None if caller.root.is_none() => return Err(self.no_project(caller)),
            None => {
                return Err(self.not_trusted_for(
                    "your session's project is not trusted; the person trusts it with \
                     trust-project"
                        .to_owned(),
                ));
            }
        };
        Ok(Trust {
            root,
            trusted: self.trusted_list(),
        })
    }

    /// What an agent's call that is refused for trust is told while that is not known yet.
    pub(super) fn trust_unread(&self) -> Option<&'static str> {
        not_read_yet(self.trust_record())
    }

    /// Why an agent's call is refused for trust now: `refused`, unless that is not known yet.
    pub(super) fn not_trusted_for(&self, refused: String) -> String {
        self.trust_unread().map_or(refused, str::to_owned)
    }

    /// The trusted root of `caller`'s project: an open project's whose root is the session's,
    /// looked up now so that the person's later trust or distrust counts, else the one the
    /// session started with (a worktree just made, whose transcript's project is not found yet), while it holds.
    pub(super) fn caller_root(&self, caller: &Caller) -> Option<TrustedRoot> {
        if let Some(at) = &caller.acting_at {
            return Some(at.clone());
        }
        let kept = self.hosting.trusts.get(&caller.key);
        tool_trust(self.open_caller_root(caller), kept)
    }

    /// The trust a start in `caller`'s own directory is given, for its baseline: as its tools',
    /// but none a transcript alone gives, as a start given one is judged native otherwise than
    /// one given none, and no transcript decides that (ADR 0165).
    pub(super) fn caller_start_root(&self, caller: &Caller) -> Option<TrustedRoot> {
        let root = self.caller_root(caller)?;
        if caller.acting_at.is_some() {
            return Some(root);
        }
        let open = (caller.root.as_deref()).and_then(|root| self.open_root_trust(root));
        tool_trust(open, self.hosting.trusts.get(&caller.key))
    }

    /// The trust of the caller's project as an open buffer of it has it now: `None` when no
    /// buffer has it open, `Some(None)` when it is not trusted.
    fn open_caller_root(&self, caller: &Caller) -> Option<Option<TrustedRoot>> {
        caller
            .root
            .as_deref()
            .and_then(|root| self.open_trust_at(root))
    }

    /// Whether the caller's project is trusted now, by an open buffer of it, the session's own
    /// among them: never by the trust the session began with, which the person may have taken
    /// back since (ADR 0135).
    pub(super) fn caller_trusted_now(&self, caller: &Caller) -> bool {
        if let Some(at) = &caller.acting_at {
            return self.still_trusted(at);
        }
        self.open_caller_root(caller)
            .flatten()
            .is_some_and(|root| !root.revoked())
    }
}

#[cfg(test)]
mod tests {
    use oso_core::project::TrustList;

    use super::not_read_yet;
    use crate::sessions::start::trust::TrustRecord;

    #[test]
    fn an_agent_is_told_to_ask_again_only_while_the_record_is_unread() {
        let told = |record| not_read_yet(record).unwrap_or("not trusted");
        let unread = "oso still reads which projects are trusted; ask again in a moment";
        assert_eq!(told(TrustRecord::Unread), unread);
        let without_it = TrustList::default();
        assert_eq!(told(TrustRecord::Read(&without_it)), "not trusted");
        assert_eq!(told(TrustRecord::Refused), "not trusted");
    }
}
