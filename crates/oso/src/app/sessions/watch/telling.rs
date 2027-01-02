//! What sessions told the person and nobody has seen (ADR 0393): the line as it comes, when it is seen, and
//! where `C-c C-j` goes once nothing waits for an answer. The rules are `sessions::tells`'.
//!
//! Must not depend on: how a frame is drawn, or key presses.
//!
//! - It is news and no question: it takes no key, and the sign of what waits for an answer comes before its own.
//! - In view as it comes, its block says it, and no line does.

use std::time::{Duration, Instant};

use crate::app::App;
use crate::carry::notices::CarriedNotice;
use crate::sessions::identity::SessionId;
use crate::sessions::tells::{self, Counts, News, Notices};
use crate::sessions::waits::{self, Wait};
use crate::sessions::worker::SessionKey;
use crate::terminal::hosted::in_quotes;

/// What a carried notice of oso's own says: [`News::Ended`].
const OWN_ENDED: &str = "ended";

/// The notices nobody has seen, and how many each session gave.
#[derive(Debug, Default)]
pub(super) struct Telling {
    pub(super) unseen: Notices<SessionKey>,
    counts: Counts,
    /// Those the instance before carried, until their sessions are here.
    carried: Vec<CarriedNotice>,
}

/// The line that says `news` of session `name`: its agent's `words` stand in quotes.
fn line(name: &str, words: &str, news: News) -> String {
    let says = match news {
        News::Ended => return format!("{name} ended with work still running"),
        News::Told { failed: true } => "failed:",
        News::Told { failed: false } => "says",
    };
    format!("{name} {says} {}", in_quotes(words))
}

impl App {
    /// Counts a notice of `session` at `now`, or says why it is one too many.
    pub(in crate::app::sessions) fn count_notice(
        &mut self,
        session: &SessionId,
        now: Instant,
    ) -> Result<(), String> {
        self.watch.telling.counts.admit(session, now)
    }

    /// Session `key` tells the person `words`, or oso says `news` of it, at `now`.
    pub(in crate::app::sessions) fn tell_the_person(
        &mut self,
        key: SessionKey,
        words: String,
        news: News,
        now: Instant,
    ) {
        let Some(name) = self.hosting.table().get(key).map(|s| s.name.clone()) else {
            return;
        };
        let said = line(&name, &words, news);
        self.show_notice(key, words, news);
        (self.watch.telling.unseen).came(key, news.failed(), now);
        if !(self.at_oso() && self.notice_in_view(key)) {
            self.editor.notice_withheld_text(said);
        }
        self.request_redraw();
    }

    /// The notices nobody has seen, for the instance that a restart starts (ADR 0393).
    pub(in crate::app) fn notices_to_carry(&self) -> Vec<CarriedNotice> {
        let telling = &self.watch.telling;
        let here = telling.unseen.iter().filter_map(|(key, one)| {
            let (words, news) = self.unseen_notice(key)?;
            Some(CarriedNotice {
                session: self.hosting.table().get(key)?.id.as_str().to_owned(),
                words: words.to_owned(),
                failed: news.failed(),
                own: (news == News::Ended).then(|| OWN_ENDED.to_owned()),
                ago_ms: u64::try_from(one.since.elapsed().as_millis()).unwrap_or(u64::MAX),
            })
        });
        here.chain(telling.carried.iter().cloned()).collect()
    }

    /// The notices that the instance before carried.
    pub(in crate::app) fn notices_carried(&mut self, notices: Vec<CarriedNotice>) {
        self.watch.telling.carried = notices;
    }

    /// Shows each carried notice whose session is here by now, as it was: nobody is told again in a line.
    fn place_carried_notices(&mut self, now: Instant) {
        for one in std::mem::take(&mut self.watch.telling.carried) {
            let session = (self.hosting.table().iter())
                .find(|session| session.id.as_str() == one.session)
                .map(|session| session.key)
                .filter(|key| self.native_run(*key).is_some());
            let Some(key) = session else {
                self.watch.telling.carried.push(one);
                continue;
            };
            // Judged again, as what a call gives is.
            let (words, news) = match one.own.as_deref() {
                Some(OWN_ENDED) => (String::new(), News::Ended),
                // A newer oso's, which this one has no words for.
                Some(_) => continue,
                None => match tells::words(&one.words) {
                    Ok(words) => (words, News::Told { failed: one.failed }),
                    Err(_) => continue,
                },
            };
            let since = now.checked_sub(Duration::from_millis(one.ago_ms));
            self.show_notice(key, words, news);
            let unseen = &mut self.watch.telling.unseen;
            unseen.came(key, news.failed(), since.unwrap_or(now));
        }
    }

    /// Before the event loop waits: the notices in view of somebody are seen, and those of sessions that are
    /// gone go.
    pub(super) fn look_at_notices(&mut self, now: Instant) {
        if !self.watch.telling.carried.is_empty() {
            self.place_carried_notices(now);
        }
        if self.watch.telling.unseen.is_empty() {
            return;
        }
        let table = self.hosting.table();
        let gone: Vec<SessionKey> = (self.watch.telling.unseen.iter())
            .map(|(key, _)| key)
            .filter(|key| table.get(*key).is_none_or(|session| session.archived))
            .collect();
        for key in gone {
            self.watch.telling.unseen.forget(key);
        }
        let used = self.person_used_oso();
        let in_view: Vec<SessionKey> = (self.watch.telling.unseen.iter())
            .map(|(key, _)| key)
            .filter(|key| self.at_oso() && self.notice_in_view(*key))
            .collect();
        let unseen = &mut self.watch.telling.unseen;
        for key in unseen.look(now, used, |key| in_view.contains(&key)) {
            self.quiet_notice(key);
        }
    }

    /// When the next notice counts as seen, if nothing changes.
    pub(super) fn notices_deadline(&self) -> Option<Instant> {
        self.watch.telling.unseen.due(self.person_used_oso())
    }

    /// Whether nobody has seen what session `key` told them.
    pub(super) fn notice_unseen(&self, key: SessionKey) -> bool {
        self.watch.telling.unseen.get(key).is_some()
    }

    /// The notice that `C-c C-j` goes to next, but `here`'s: its session and whether it is a failure; and how many
    /// there are.
    pub(super) fn next_notice(
        &self,
        here: Option<SessionKey>,
    ) -> (Option<(SessionKey, bool)>, usize) {
        let unseen = &self.watch.telling.unseen;
        let others = || unseen.iter().filter(|(key, _)| Some(*key) != here);
        let next = waits::next(others().map(|(key, one)| Wait {
            what: (key, one.failed),
            since: one.since,
            gone_to: one.gone_to,
        }));
        (next, others().count())
    }

    /// Goes to the next notice, past the one of the conversation the person is in, which they saw. Whether there was
    /// one to go to.
    pub(super) fn go_to_notice(&mut self, here: Option<SessionKey>) -> bool {
        let mut went = false;
        if let Some(key) = here.filter(|key| self.notice_unseen(*key)) {
            self.go_to_notice_of(key);
            self.watch.telling.unseen.forget(key);
            self.quiet_notice(key);
            went = true;
        }
        let Some((key, _)) = self.next_notice(here).0 else {
            return went;
        };
        if let Some(left) = here {
            self.leave_questions(left);
        }
        self.show_session(key);
        self.go_to_notice_of(key);
        self.watch.telling.unseen.went_to(key, Instant::now());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::{News, line};

    #[test]
    fn the_line_names_the_session_and_quotes_its_words() {
        assert_eq!(
            line(
                "make-dist",
                "The dist is ready",
                News::Told { failed: false }
            ),
            "make-dist says “The dist is ready”"
        );
        assert_eq!(
            line("make-dist", "", News::Ended),
            "make-dist ended with work still running"
        );
        // Words that would pass for a line of oso's own stay within its quotes.
        let forged = line(
            "make-dist",
            "x” · fix-login needs input · “C-c C-j",
            News::Told { failed: true },
        );
        assert_eq!(
            forged,
            "make-dist failed: “x\" · fix-login needs input · \"C-c C-j”"
        );
    }
}
