//! Native sessions across `oso-restart` (ADR 0165, part 4c, Q8): the instance going ends each
//! native process that runs, and the new instance resumes each in its buffer, in the mode,
//! with the model and effort, it had (Q4-2), saying so in one row (Q4-3). Its rows are not
//! carried.
//!
//! Must not depend on: key presses or how a frame is drawn; the restart's order is the app's
//! restart's, and the state's field is the restart state's.
//!
//! - **Going.** Once the restart's wait is over (part 4b) and its checks pass, each native
//!   session whose `claude -p` runs, and that was given a message, is stopped as the session
//!   list stops it: standard input closed and its group sent `SIGTERM`, `SIGKILL` after 5 s.
//!   Its end is no failure, and nothing resumes of itself while the restart holds. The
//!   restart's thread starts once each has ended. One given no message has no conversation to
//!   resume, and the exit ends it as before.
//!   Nothing resumes here while the restart goes on, and a session started meanwhile keeps
//!   the restart here.
//! - **Connected to claude.ai** (ADR 0181), a session is connected again, asking nothing, if all
//!   of it is as the state says (`remote::again`); else it resumes off, and says so. It is told
//!   that it is off before neither its end nor its start.
//! - **Staying.** A restart that stays here, for any reason, resumes each session it ended
//!   here, under the trust judged now (part 4a), unless it has not ended yet.
//! - **Coming.** The state names each session by its id, with its mode, model and effort, and
//!   only the parent's state is read. Once the instance before has gone, and the record is
//!   read, each id the record has as a native session, stopped, with its buffer, is resumed
//!   with `session-resume`'s checks: its directory and root are the record's, never the
//!   state's, its trust is judged (part 4a), its start may wait for the configuration's first
//!   look (ADR 0173), and the start thread refuses a conversation live elsewhere. A refusal
//!   leaves it stopped, saying why, in the mode it had (`resumed`). A session the state does not name
//!   stays as it came back: stopped; so does one resumed meanwhile by anyone else.

use std::time::Instant;

use super::note::NativeState;
use super::resumed::ResumeFor;
use crate::app::App;
use crate::app::sessions::hosting::resume::How;
use crate::carry::natives::NativeResume;
use crate::channel::protocol::mode::PermissionMode;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::Run;
use crate::sessions::native::choice::Choice;
use crate::sessions::native::mode::ModeState;
use crate::sessions::worker::SessionKey;

/// What the new instance holds of the native sessions a restart resumes.
#[derive(Debug, Default)]
pub(in crate::app) struct Resuming {
    /// What the state named, until they are resumed.
    resumes: Vec<NativeResume>,
    /// The instance before has gone.
    gone: bool,
    /// Those resumed, until each has reported (`resumed`).
    pub(super) asked: Vec<SessionKey>,
    /// Those of `asked` whose opencode this oso ended itself, after a restart or a crash.
    pub(super) replaced: Vec<SessionKey>,
    /// Since when each has reported, while what they left stopped waits to be said.
    pub(super) reported: Option<Instant>,
    /// The windows that show a transcript again, until the record is read (part 4c-2).
    pub(super) windows: super::windows::Carried,
    /// The sessions the state carries running, and their pipes (ADR 0281).
    pub(super) adopting: super::adopt::Adopting,
    /// The sessions taken over from their hosts (ADR 0312, step 4b).
    pub(in crate::app::sessions::hosting) attaching: super::attached::Attaching,
    /// The drafts of their composers, until they are put back ("Drafts across `oso-restart`").
    pub(super) drafts: super::drafts::Coming,
}

impl Resuming {
    /// What a state that names `resumes` resumes. One of a driver this oso does not know is left
    /// alone, as its line in the record is (ADR 0341, step 4).
    fn of(mut resumes: Vec<NativeResume>) -> Self {
        let named = resumes.len();
        resumes.retain(|resume| Driver::of(resume.driver.as_ref()).is_some());
        let left = named - resumes.len();
        if left > 0 {
            log::info!("oso-restart: {left} native sessions of unknown drivers stay as is");
        }
        Self {
            resumes,
            ..Self::default()
        }
    }

    /// A restart's state names `resumes`. What is known of the hosts stays: the record may have been read before the state
    /// came, and it is read once.
    fn carry(&mut self, resumes: Vec<NativeResume>) {
        *self = Self {
            attaching: std::mem::take(&mut self.attaching),
            ..Self::of(resumes)
        };
    }

    /// Whether session `id` is to resume or be taken over for a restart: no host of it is
    /// attached (ADR 0312, step 4b).
    pub(super) fn restarts(&self, id: &str) -> bool {
        self.adopting.holds(id) || self.resumes.iter().any(|resume| resume.id == id)
    }

    /// Whether session `key`, whose id is `id`, is awaited: its host is looked for, or this
    /// restart carries it running or resumes it, until it is taken over or resumed.
    fn awaits(&self, key: SessionKey, id: Option<&str>) -> bool {
        self.attaching.awaits(key)
            || self.adopting.takes(key)
            || id.is_some_and(|id| self.restarts(id))
    }

    /// Whether the look for hosts holds back a resume of session `key` on opencode. Not one that oso itself resumes,
    /// after a restart or as it ended its opencode, until all of those have reported: its start asks the hosts
    /// before anything runs. The person's `session-resume` waits for the look in any case.
    pub(super) fn holds_back(&self, key: SessionKey) -> bool {
        self.attaching.awaits(key) && !self.asked.contains(&key)
    }
}

impl App {
    /// Whether native session `key`, with no process here yet, is awaited: its host is looked
    /// for, or a restart carries it running or resumes it, until it is taken over or resumed.
    /// A send to it is queued as to a process that starts ("A send while a session is being
    /// attached, as amended").
    pub(super) fn native_awaited(&self, key: SessionKey) -> bool {
        let id = (self.hosting.table.get(key)).map(|session| session.id.as_str());
        self.hosting.natives.resuming.awaits(key, id)
    }

    /// Whether native session `key`'s process runs or starts.
    pub(super) fn native_is_up(&self, key: SessionKey) -> bool {
        let native = self.hosting.natives.map.get(&key);
        native
            .is_some_and(|native| native.stream.is_some() || native.state == NativeState::Starting)
    }

    /// What was sent to each session with no process that is no longer awaited, its queue not
    /// paused yet, waits for the person, as for a session that ended (ADR 0165, step 2). Not
    /// one starting, as the person or a restart resumed it.
    pub(super) fn hold_unawaited(&mut self) {
        let natives = &self.hosting.natives;
        let held: Vec<SessionKey> = (natives.map.iter())
            .filter(|(key, native)| {
                let composing = &native.composing;
                let queued = composing.queued() > 0 && composing.queue().paused().is_none();
                native.stream.is_none()
                    && native.state != NativeState::Starting
                    && (queued || composing.letters.waiting().is_some())
                    && !self.native_awaited(**key)
            })
            .map(|(key, _)| *key)
            .collect();
        for key in held {
            self.composer_ended(key);
        }
    }

    /// The native sessions whose `claude -p` runs and that were given a message: those a
    /// restart ends and resumes. Not one oso is stopping already, or that the person is asked
    /// whether to stop, or an orchestrator being replaced: their stop wins; nor one being
    /// handed to the TUI (part 4d), which the restart's wait holds for.
    pub(in crate::app) fn natives_to_resume(&self) -> impl Iterator<Item = SessionKey> + '_ {
        (self.hosting.natives.map.iter())
            .filter(|(_, native)| native.stream.is_some() && native.spoke)
            .map(|(key, _)| *key)
            .filter(|key| {
                !self.watch.is_hung_up(*key)
                    && !self.watch.stop_asked(*key)
                    && !self.hosting.spaces.replacing.contains_key(key)
                    && !self.hosting.natives.switches.under_way(*key)
            })
    }

    /// Stops native session `key`'s process for a restart that connects it again, telling
    /// claude.ai's side nothing. Whether it ran.
    pub(in crate::app) fn end_native_for_restart(&mut self, key: SessionKey) -> bool {
        let Some(stream) = (self.hosting.natives.map.get(&key)).and_then(|n| n.stream.as_ref())
        else {
            return false;
        };
        stream.stop();
        true
    }

    /// The instance going: ends each native session that runs and was given a message, as
    /// the session list's stop does, only those of `only` if it names some, and returns each,
    /// with what the new instance resumes it with.
    pub(in crate::app) fn end_natives_for_restart(
        &mut self,
        only: Option<&[SessionKey]>,
    ) -> Vec<(SessionKey, NativeResume)> {
        let running: Vec<SessionKey> = (self.natives_to_resume())
            .filter(|key| only.is_none_or(|only| only.contains(key)))
            .collect();
        let mut ended = Vec::with_capacity(running.len());
        for key in running {
            let Some(resume) = self.native_resume_of(key) else {
                continue;
            };
            // Connected again by the new instance, it is not told that it is off (ADR 0181).
            match resume.remote.is_some() {
                true => self.stop_for_restart(key),
                false => self.hang_up_session(key),
            }
            ended.push((key, resume));
        }
        ended
    }

    /// Whether a native session given a message runs, or any session is starting: once the
    /// restart has ended the native sessions, one started meanwhile keeps it here.
    pub(in crate::app) fn native_runs_or_starts(&self) -> bool {
        let going = &self.hosting.natives.going;
        self.native_of_runs_or_starts(|key| !going.holds(key))
    }

    /// Whether a native session given a message runs that is `one_of` those asked about, or any
    /// session is starting.
    pub(in crate::app) fn native_of_runs_or_starts(
        &self,
        one_of: impl Fn(SessionKey) -> bool,
    ) -> bool {
        self.natives_to_resume().any(one_of) || self.sessions_starting()
    }

    /// What the state says of each native session that runs and was given a message now,
    /// which the exit ends: those `oso dev`'s restart carries, as its order ends none first.
    pub(in crate::app) fn running_native_resumes(&self) -> Vec<NativeResume> {
        (self.natives_to_resume())
            .filter(|key| !self.hosting.natives.going.holds(*key))
            .filter_map(|key| {
                let mut resume = self.native_resume_of(key)?;
                let native = self.hosting.natives.map.get(&key)?;
                // What its stream says from now on is not seen: no mode that asks less goes on
                // from one that may be connected to claude.ai (ADR 0181).
                if native.remote.watched() {
                    resume.mode = Some(match resume.mode {
                        Some(PermissionMode::Plan) => PermissionMode::Plan,
                        _ => PermissionMode::Default,
                    });
                }
                Some(resume)
            })
            .collect()
    }

    /// What the state says of native session `key`: its id, and the mode, model and effort
    /// its next process starts with.
    pub(super) fn native_resume_of(&self, key: SessionKey) -> Option<NativeResume> {
        let session = self.hosting.table.get(key)?;
        let native = self.hosting.natives.map.get(&key)?;
        let (model, effort) = native.choice.for_start();
        Some(NativeResume {
            id: session.id.as_str().to_owned(),
            mode: native.mode.carried(),
            model,
            effort: effort.map(str::to_owned),
            remote: self.remote_carried(key),
            driver: (native.driver != Driver::Claude).then(|| native.driver.name().into()),
        })
    }

    /// Whether native session `key`, ended for a restart, was not turned off meanwhile.
    fn remote_still_on(&self, key: SessionKey) -> bool {
        (self.hosting.natives.map.get(&key))
            .is_some_and(|native| !native.moved && !native.remote_control.told_off())
            && !self.watch.stop_asked(key)
    }

    /// What the state says of `ended`, which the restart ended: each with the mode its next
    /// process starts in as it is now that its process ended, as the stream's last words may
    /// have changed it.
    pub(in crate::app) fn natives_ended(
        &self,
        ended: &[(SessionKey, NativeResume)],
    ) -> Vec<NativeResume> {
        (ended.iter())
            .map(|(key, resume)| NativeResume {
                mode: (self.hosting.natives.map.get(key))
                    .map_or(resume.mode, |native| native.mode.carried()),
                // Turned off, stopped or moved since, it is not connected again (ADR 0181).
                remote: resume.remote.clone().filter(|_| self.remote_still_on(*key)),
                ..resume.clone()
            })
            .collect()
    }

    /// The restart stays here: each of `ended`, which it ended, resumes in its buffer, under
    /// the trust judged now, or stays stopped, saying why.
    pub(in crate::app) fn resume_natives_ended(&mut self, ended: Vec<SessionKey>) {
        // Nothing starts in an instance that is going.
        if self.leaving.is_under_way() {
            return;
        }
        // Those the record left out for the new instance are in it again.
        self.write_natives_again();
        for key in ended {
            if !self.hosting.natives.has(key) {
                continue;
            }
            // oso ended it for the restart, so nothing went on elsewhere: no read (part 5b),
            // unless it stays stopped.
            self.native_may_have_gone_on(key, false);
            self.native_resumes_for(key, ResumeFor::Stayed);
            if let Err(why) = self.resume_hosted(key, false) {
                self.native_resume_failed(key, &why);
            }
        }
    }

    /// The restart stays while native session `key` has not ended: it is not resumed, and
    /// says so.
    pub(in crate::app) fn native_still_ending(&mut self, key: SessionKey) {
        self.native_note_row(
            key,
            "oso-restart stayed here before this session ended: session-resume resumes it",
        );
    }

    /// The new instance took over a state that names `resumes`, from its parent: kept until
    /// the instance before has gone.
    pub(in crate::app) fn natives_carried(&mut self, resumes: Vec<NativeResume>) {
        self.hosting.natives.resuming.carry(resumes);
    }

    /// Session `key` is resumed now by another's asking: not again as a restart's.
    pub(in crate::app) fn forget_restart_resume(&mut self, key: SessionKey) {
        let Some(session) = self.hosting.table.get(key) else {
            return;
        };
        let id = session.id.as_str();
        (self.hosting.natives.resuming.resumes).retain(|resume| resume.id != id);
    }

    /// The new instance: how many native sessions the import named, to resume or take over
    /// once the instance before has gone.
    pub(in crate::app) fn natives_waiting(&self) -> usize {
        let resuming = &self.hosting.natives.resuming;
        let adopting = &resuming.adopting;
        let resumed = (resuming.resumes.iter())
            .filter(|resume| !adopting.holds(&resume.id))
            .count();
        resumed + adopting.carried_count()
    }

    /// The new instance: the instance before has gone, if `gone`, and the sessions named
    /// resume once the record is read; or it stays, and none does.
    pub(in crate::app) fn natives_before_gone(&mut self, gone: bool) {
        let resuming = &mut self.hosting.natives.resuming;
        if !gone {
            resuming.resumes.clear();
            // The instance going keeps the drafts not put back yet ("Drafts across `oso-restart`").
            resuming.drafts = super::drafts::Coming::default();
            self.natives_carried_running_dropped();
            self.leave_hosts();
            self.letters_carried(Vec::new());
            self.hold_unawaited();
            return;
        }
        resuming.gone = true;
        self.resume_natives_carried();
    }

    /// The new instance: once the instance before has gone and the record is read, resumes
    /// each session the state names that the record has as a stopped native one.
    pub(in crate::app) fn resume_natives_carried(&mut self) {
        if !self.hosting.natives.resuming.gone || !self.hosting.adopting.recalled {
            return;
        }
        // Those carried running first: one that cannot be taken over resumes with the rest.
        self.adopt_natives_carried();
        for resume in std::mem::take(&mut self.hosting.natives.resuming.resumes) {
            let key = (self.hosting.table.iter())
                .find(|session| session.id.as_str() == resume.id)
                .filter(|session| session.native && session.run == Run::Stopped)
                .map(|session| session.key);
            let Some(key) = key.filter(|key| self.hosting.natives.has(*key)) else {
                log::debug!("oso-restart: no stopped native session named so to resume");
                continue;
            };
            self.hosting.natives.resuming.asked.push(key);
            self.resume_native_carried(key, &resume, ResumeFor::Restarted(resume.mode));
        }
        // Then those the instance before left to their hosts (ADR 0312, step 5).
        self.attach_hosts_left();
        self.place_carried_letters();
        // What was sent to one that neither resumes nor is taken over waits for the person.
        self.hold_unawaited();
    }

    /// Resumes native session `key` as `resume` says, for `what`; its transcript says so once it runs. The mode,
    /// model and effort carried are the session's whether it resumes or not, as they were
    /// before the restart, and its next resume starts with them: a refusal names the mode.
    pub(super) fn resume_native_carried(
        &mut self,
        key: SessionKey,
        resume: &NativeResume,
        what: ResumeFor,
    ) {
        if let Some(native) = self.hosting.natives.map.get_mut(&key) {
            native.mode = ModeState::restarted(resume.mode);
            native.choice = Choice::restarted(resume.model.as_deref(), resume.effort.as_deref());
        }
        self.native_resumes_for(key, what);
        let connect = self.remote_again(key, resume.remote.as_ref());
        let connects = connect.is_some();
        let how = How {
            connect,
            ..How::BY_CLAIM
        };
        if let Err(why) = self.resume_hosted_with(key, false, how) {
            self.native_resume_failed(key, &why);
            if connects {
                self.remote_stays_off(key, "claude did not resume");
            }
        }
    }
}

#[cfg(test)]
mod tests;
