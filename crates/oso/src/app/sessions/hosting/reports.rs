//! The workers' reports as the app holds them, and the records of what they ran (ADR 0352): what a file kept is read
//! once for each worker, off the UI thread, and a new report goes to its file the same way.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk or runs git.
//!
//! - A report goes as its session is archived, from memory and from the disk.
//! - A report that came is there at once; only its file is written later.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::Receiver;

use super::Hosting;
use crate::app::{App, UserEvent};
use crate::sessions::hosted::Hosted;
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::report::record::Record;
use crate::sessions::reports::{Asked, Filed, Hears, Keeper};
use crate::sessions::worker::SessionKey;

/// The reports, by session.
#[derive(Debug, Default)]
pub(in crate::app) struct Reports {
    of: HashMap<SessionId, Known>,
    /// The sessions that were archived: nothing of them is written until they are brought back.
    away: HashSet<SessionId>,
    keeper: Keeper,
}

#[derive(Debug)]
enum Known {
    /// Its file is being read.
    Asked,
    Read(Option<Box<Filed>>),
}

/// What a session filed last.
#[derive(Debug)]
pub(in crate::app) enum Last<'a> {
    Filed(&'a Filed),
    None,
    /// Its file is still being read.
    NotRead,
}

impl Reports {
    /// The last report of session `id`.
    pub(in crate::app) fn last(&self, id: &SessionId) -> Last<'_> {
        match self.of.get(id) {
            Some(Known::Read(Some(filed))) => Last::Filed(filed),
            Some(Known::Asked) => Last::NotRead,
            Some(Known::Read(None)) | None => Last::None,
        }
    }
}

/// Whether another session started `session`: a session the person started is no worker, though it can have a parent.
pub(in crate::app) fn started_by_another(session: &Hosted) -> bool {
    session.parent.is_some() && session.origin != Origin::Person
}

impl Hosting {
    /// What `read` makes of the record of what worker `key` ran; `None` if oso has none.
    pub(in crate::app) fn with_record<T>(
        &self,
        key: SessionKey,
        read: impl FnOnce(&Record) -> T,
    ) -> Option<T> {
        match self.natives.record(key) {
            Some(record) => Some(read(record)),
            None => self.ran.workers().with(key, read),
        }
    }

    /// The last report of session `id`.
    pub(in crate::app) fn last_report(&self, id: &SessionId) -> Last<'_> {
        self.reports.last(id)
    }

    /// Keeps `filed` as the report of session `id`, also on disk unless it is archived.
    pub(in crate::app) fn keep_report(&mut self, id: &SessionId, filed: Filed) {
        if !self.reports.away.contains(id) && !self.archived(id) {
            self.write_report(id, &filed);
        }
        let known = Known::Read(Some(Box::new(filed)));
        self.reports.of.insert(id.clone(), known);
    }

    /// The number of session `id`'s report if nobody read it and no wake told of it.
    pub(in crate::app) fn new_report(&self, id: &SessionId) -> Option<u64> {
        match self.reports.last(id) {
            Last::Filed(filed) if !filed.told && !filed.report.read => Some(filed.report.number),
            _ => None,
        }
    }

    /// The number of session `id`'s report, for its row, until its orchestrator or the person has read it.
    pub(in crate::app) fn report_to_read(&self, id: &SessionId) -> Option<u64> {
        match self.reports.last(id) {
            Last::Filed(filed) if !filed.seen && !filed.report.read => Some(filed.report.number),
            _ => None,
        }
    }

    /// The person sees session `id`'s report. Its orchestrator is told of it all the same.
    pub(in crate::app) fn report_seen(&mut self, id: &SessionId) {
        if let Last::Filed(filed) = self.reports.last(id)
            && !filed.seen
        {
            let filed = Filed {
                seen: true,
                ..filed.clone()
            };
            self.keep_report(id, filed);
        }
    }

    /// A wake tells, or will tell, of session `id`'s report.
    pub(in crate::app) fn report_told(&mut self, id: &SessionId) {
        if let Last::Filed(filed) = self.reports.last(id) {
            let filed = Filed {
                told: true,
                ..filed.clone()
            };
            self.keep_report(id, filed);
        }
    }

    fn archived(&self, id: &SessionId) -> bool {
        (self.table.iter()).any(|session| session.id == *id && session.archived)
    }

    fn write_report(&mut self, id: &SessionId, filed: &Filed) {
        if let Some(state) = self.state_directory() {
            (self.reports.keeper).filed(state, id.clone(), filed.clone());
        }
    }

    /// Session `id` was archived, or its row went: so does its report.
    pub(in crate::app) fn drop_report(&mut self, id: &SessionId) {
        self.reports.of.remove(id);
        self.reports.away.insert(id.clone());
        self.ran.workers().archived(id, true);
        if let Some(state) = self.state_directory() {
            self.reports.keeper.remove(state, id.clone());
        }
    }

    /// Each session that was archived and is no more: what it filed and ran meanwhile is written from here on.
    fn bring_reports_back(&mut self) {
        // One that was archived before this oso started is away too.
        for session in self.table.iter().filter(|session| session.archived) {
            if started_by_another(session) && !self.reports.away.contains(&session.id) {
                self.reports.away.insert(session.id.clone());
            }
        }
        if self.reports.away.is_empty() {
            return;
        }
        let row = |id: &SessionId| self.table.iter().find(|session| session.id == *id);
        let gone = |id: &SessionId| row(id).is_none();
        let back: Vec<(SessionKey, SessionId)> = (self.reports.away.iter())
            .filter_map(row)
            .filter(|session| !session.archived)
            .map(|session| (session.key, session.id.clone()))
            .collect();
        let away = (self.reports.away.iter()).filter(|id| !gone(id));
        self.reports.away = away.cloned().collect();
        for (key, id) in back {
            self.reports.away.remove(&id);
            let workers = self.ran.workers().clone();
            workers.archived(&id, false);
            if workers.with(key, |_| ()).is_some()
                && let Some(hears) = self.hears()
            {
                hears.heard(id.clone(), move || workers.to_keep(key));
            }
            match self.reports.last(&id) {
                Last::Filed(filed) => {
                    let filed = filed.clone();
                    self.write_report(&id, &filed);
                }
                // Its file went as it was archived.
                Last::None | Last::NotRead => {
                    self.reports.of.insert(id, Known::Read(None));
                }
            }
        }
    }

    /// Has the reports' files written, as oso ends; tells once they are.
    pub(super) fn flush_reports(&self) -> Option<Receiver<()>> {
        self.reports.keeper.flush()
    }

    /// What tells the reports' file of the commands the hooks tell.
    pub(super) fn hears(&mut self) -> Option<Hears> {
        let state = self.state_directory()?;
        self.reports.keeper.hears(state)
    }
}

impl App {
    /// After each event, before the hooks' socket is: what was kept of each worker new here is read.
    pub(super) fn sync_reports(&mut self) {
        let hosting = &mut self.hosting;
        hosting.bring_reports_back();
        let of = &mut hosting.reports.of;
        let new: Vec<(SessionKey, SessionId, String)> = (hosting.table.iter())
            .filter(|session| started_by_another(session) && !session.archived)
            .filter(|session| !of.contains_key(&session.id))
            .map(|session| {
                let home = session.directory.to_string_lossy().into_owned();
                (session.key, session.id.clone(), home)
            })
            .collect();
        if new.is_empty() {
            return;
        }
        let asked = hosting.directory.clone().map(|state| Asked {
            state,
            ids: new.iter().map(|(_, id, _)| id.clone()).collect(),
        });
        let (workers, waker) = (hosting.ran.workers().clone(), self.waker.clone());
        let ids: Vec<SessionId> = new.iter().map(|(_, id, _)| id.clone()).collect();
        let reads = asked.is_some_and(|asked| {
            hosting.reports.keeper.read(asked, move |kept| {
                let mut filed = Vec::new();
                for ((key, id, home), (_, kept)) in new.into_iter().zip(kept) {
                    let kept = kept.unwrap_or_default();
                    // Here, so that it is there before a later line is written.
                    if let Some(earlier) =
                        kept.commands.and_then(|value| Record::again(&value, home))
                    {
                        workers.earlier(key, &id, earlier);
                    }
                    filed.push((id, kept.filed));
                }
                waker.send(UserEvent::ReportsRead(filed));
            })
        });
        for id in ids {
            let known = if reads {
                Known::Asked
            } else {
                Known::Read(None)
            };
            hosting.reports.of.insert(id, known);
        }
    }

    /// What was kept of these sessions was read.
    pub(in crate::app) fn reports_read(&mut self, read: Vec<(SessionId, Option<Filed>)>) {
        for (id, filed) in read {
            // One archived meanwhile, or that filed a new one, has no use for it.
            if let Some(known @ Known::Asked) = self.hosting.reports.of.get_mut(&id) {
                *known = Known::Read(filed.map(Box::new));
            }
        }
    }

    /// Report `number` of session `id` was read, if it is still the last.
    pub(in crate::app) fn report_was_read(&mut self, id: &SessionId, number: u64) {
        let Last::Filed(filed) = self.hosting.reports.last(id) else {
            return;
        };
        if filed.report.number == number && !filed.report.read {
            let mut filed = filed.clone();
            filed.report.read = true;
            self.hosting.keep_report(id, filed);
        }
    }
}

#[cfg(test)]
mod tests;
