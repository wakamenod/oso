//! A worker's report in the app (ADR 0352): `session_report` files one with what git says of the worker's files, and
//! `session_report_read` gives it, with oso's word on each command and what changed since.
//!
//! Must not depend on: key presses or how a frame is drawn. Nothing here touches the disk or runs git: the worktree jobs
//! do, and the reply waits for them.
//!
//! - **It is information:** nothing here starts, stops, answers or removes anything.
//! - A report is filed whatever git says. What oso could not see is "not known", with why.
//! - `page` shows it to the person, by the same reads (section 10).
//! - The rules are `sessions::tools::report`'s: this gives them the facts and carries out what they allow.

mod page;

use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use super::super::super::App;
use super::super::hosting::reports::{Last, started_by_another};
use super::reads::JOB_WITHIN;
use super::{Caller, Job, Pending};
use crate::channel::Connection;
use crate::channel::protocol::sessions::Call;
use crate::sessions::identity::SessionId;
use crate::sessions::report::record::Record;
use crate::sessions::report::reply::{self, Compared, Facts, Since, Tree};
use crate::sessions::report::{self, Claim, Report as Written, Words};
use crate::sessions::reports::Filed;
use crate::sessions::tools::Tool;
use crate::sessions::tools::report::{NO_WORKER, Part, Readable, readable};
use crate::sessions::worker::SessionKey;
use crate::sessions::worktree::jobs::{Read, Report};
use crate::sessions::worktree::seen::Seen;

pub(super) use page::Pages;

const NOT_TRUSTED: &str = "the project is not trusted";
const TOO_SLOW: &str = "git took too long";
const NOT_READ_YET: &str = "oso still reads the reports it kept; try again in a moment";

/// What waits for what git says.
#[derive(Debug)]
pub(super) struct Asked {
    /// The call to answer; `None` for the person, whose buffer is written.
    pending: Option<Pending>,
    /// The worker the report is of.
    of: Of,
    started: Instant,
    what: What,
}

#[derive(Clone, Debug)]
struct Of {
    key: SessionKey,
    id: SessionId,
    name: String,
}

#[derive(Debug)]
enum What {
    File(Words),
    /// The report as it was when the call came: what git compares is of that one.
    Read {
        filed: Box<Filed>,
        part: Part,
        before: Option<u64>,
    },
    /// For the person's buffer, at their look of this number.
    Show {
        filed: Box<Filed>,
        look: u64,
    },
}

impl Asked {
    pub(super) fn connection(&self) -> Option<Connection> {
        self.pending.as_ref().map(|pending| pending.connection)
    }

    pub(super) fn slow(&self) -> bool {
        self.started.elapsed() >= JOB_WITHIN
    }
}

impl App {
    /// Carries out `call` of `tool`, one of the two on a report, from `caller`.
    pub(super) fn carry_report(
        &mut self,
        pending: Pending,
        tool: &Tool,
        call: Call,
        caller: &Caller,
    ) {
        match call {
            Call::Report { fields } => self.tool_report(pending, tool, caller, &fields),
            Call::ReportRead { session, before } => {
                self.tool_report_read(pending, caller, &session, before);
            }
            _ => pending.answer(Err("the call is none on a report".into())),
        }
    }

    /// `session_report` of `fields` from `caller`.
    fn tool_report(
        &mut self,
        pending: Pending,
        tool: &Tool,
        caller: &Caller,
        fields: &Map<String, Value>,
    ) {
        let worker = (self.hosting.table().get(caller.key)).is_some_and(started_by_another);
        let words = (worker.then_some(()))
            .ok_or_else(|| NO_WORKER.to_owned())
            .and_then(|()| self.admit_tool(tool, caller, caller.id.as_str()))
            .and_then(|()| report::read(fields));
        let words = match words {
            Ok(_) if matches!(self.hosting.last_report(&caller.id), Last::NotRead) => {
                return pending.answer(Err(NOT_READ_YET.into()));
            }
            Ok(words) => words,
            Err(why) => return pending.answer(Err(why)),
        };
        let asked = Asked {
            pending: Some(pending),
            of: Of {
                key: caller.key,
                id: caller.id.clone(),
                name: caller.name.clone(),
            },
            started: Instant::now(),
            what: What::File(words),
        };
        match self.caller_trust(caller) {
            Ok(trust) => {
                let token = self.wait_for_files(asked);
                let directory = caller.runs_in.clone();
                self.worktree_jobs().see(token, trust, directory);
            }
            Err(_) => self.report_answered(asked, Err(self.trust_unread().unwrap_or(NOT_TRUSTED))),
        }
    }

    /// `session_report_read` of `session` from `caller`, with the commands before the number `before`.
    fn tool_report_read(
        &mut self,
        pending: Pending,
        caller: &Caller,
        session: &str,
        before: Option<u64>,
    ) {
        let found = match self.find_session(Some(caller), session) {
            Ok(found) => found,
            Err(why) => return pending.answer(Err(why)),
        };
        let of = Of {
            key: found.key,
            id: found.id.clone(),
            name: found.name.clone(),
        };
        let part = match readable(Readable {
            own: found.id == caller.id,
            worker: started_by_another(found),
            callers_child: found.parent.as_ref() == Some(&caller.id),
            callers_worker: caller.orchestrator()
                && (self.workers_space(found)).is_some_and(|at| caller.own_space() == Some(&at)),
        }) {
            Ok(part) => part,
            Err(why) => return pending.answer(Err(why.into())),
        };
        // git is run as the worker's own calls are: in its directory, by its project's trust.
        let worker = self.caller_of(found);
        let filed = match self.hosting.last_report(&of.id) {
            Last::NotRead => return pending.answer(Err(NOT_READ_YET.into())),
            Last::None => {
                let ran = self.ran_of(&of, part, before, &[]);
                return pending.answer(Ok(reply::reply(&of.name, None, ran.as_ref())));
            }
            Last::Filed(filed) => Box::new(filed.clone()),
        };
        let asked = Asked {
            pending: Some(pending),
            of,
            started: Instant::now(),
            what: What::Read {
                filed,
                part,
                before,
            },
        };
        self.compare_files(asked, &worker);
    }

    /// Asks git what changed since the report that `asked` shows was filed by `worker`.
    fn compare_files(&mut self, asked: Asked, worker: &Caller) {
        let (What::Read { filed, .. } | What::Show { filed, .. }) = &asked.what else {
            return;
        };
        let files = filed.files.clone();
        let unseen = filed.tree.as_ref().err().copied();
        match (files, self.caller_trust(worker)) {
            (Some(files), Ok(trust)) => {
                let token = self.wait_for_files(asked);
                (self.worktree_jobs()).since(token, trust, worker.runs_in.clone(), files);
            }
            (None, _) => {
                self.report_answered(asked, Err(unseen.unwrap_or("oso kept too little of it")))
            }
            (Some(_), Err(_)) => {
                self.report_answered(asked, Err(self.trust_unread().unwrap_or(NOT_TRUSTED)))
            }
        }
    }

    /// The token of the job that `asked` waits for.
    fn wait_for_files(&mut self, asked: Asked) -> u64 {
        let token = self.worktree_token();
        self.wake_after(JOB_WITHIN);
        (self.hosting.tools.jobs).insert(token, Job::Report(Box::new(asked)));
        token
    }

    /// The job that `asked` waits for said `report`.
    pub(super) fn tool_report_seen(&mut self, asked: Asked, report: Report) {
        let Report::Files { read, .. } = report else {
            return self.report_answered(asked, Err(TOO_SLOW));
        };
        self.report_answered(asked, Ok(read));
    }

    /// The job of the call `token` takes too long: it is answered without what git says.
    pub(super) fn end_slow_report(&mut self, token: u64) {
        if let Some(Job::Report(asked)) = self.hosting.tools.jobs.remove(&token) {
            self.report_answered(*asked, Err(TOO_SLOW));
        }
    }

    /// Answers `asked` with what git said, or why nothing is known.
    fn report_answered(&mut self, asked: Asked, read: Result<Read, &'static str>) {
        let Asked {
            pending, of, what, ..
        } = asked;
        let answer = match what {
            What::File(words) => {
                let seen = match read {
                    Ok(Read::Seen(seen)) => seen,
                    Ok(Read::Since(_)) => Err(TOO_SLOW),
                    Err(why) => Err(why),
                };
                self.file_report(&of, words, seen)
            }
            What::Read {
                filed,
                part,
                before,
            } => self.give_report(&of, &filed, compared(read), (part, before)),
            What::Show { filed, look } => {
                return self.write_report_page(&of, &filed, compared(read), look);
            }
        };
        if let Some(pending) = pending {
            pending.answer(Ok(answer));
        }
    }

    /// Files `words` as the report of `of`, whose files are as `seen`, and says so to it.
    fn file_report(&mut self, of: &Of, words: Words, seen: Result<Seen, &'static str>) -> Value {
        let (tree, files) = match seen {
            Ok(Seen { tree, files }) => (Ok(tree), Some(files)),
            Err(why) => (Err(why), None),
        };
        let last = match self.hosting.last_report(&of.id) {
            Last::Filed(filed) => Some(&filed.report),
            Last::None | Last::NotRead => None,
        };
        let now = (SystemTime::now().duration_since(UNIX_EPOCH)).map_or(0, |since| since.as_secs());
        let now = i64::try_from(now).unwrap_or(i64::MAX);
        let time = report::time(now, self.editor.utc_offset().unwrap_or(0));
        let (written, replaced_unread) = Written::after(last, words, time);
        let since = match (&tree, &files) {
            (Err(why), _) => not_known(why),
            (Ok(_), files) => Compared {
                since: Since::Unchanged,
                secret: files.as_ref().map_or(0, |files| files.secret()),
            },
        };
        let facts = self.report_facts(of, &written.words.commands, since, tree.clone());
        let answer = reply::filed(
            written.number,
            (replaced_unread, self.report_wakes(of.key)),
            &facts,
        );
        let filed = Filed {
            report: written,
            tree,
            files,
            told: false,
            seen: false,
        };
        self.hosting.keep_report(&of.id, filed);
        answer
    }

    /// The report `filed` of `of` as its reader has it. Read by another, it is read.
    fn give_report(
        &mut self,
        of: &Of,
        filed: &Filed,
        since: Compared,
        (part, before): (Part, Option<u64>),
    ) -> Value {
        let claims = &filed.report.words.commands;
        let facts = self.report_facts(of, claims, since, filed.tree.clone());
        let ran = self.ran_of(of, part, before, claims);
        if part == Part::All {
            self.report_was_read(&of.id, filed.report.number);
        }
        reply::reply(&of.name, Some((&filed.report, &facts)), ran.as_ref())
    }

    /// What oso sees of `of` now, beside `since` and `tree`: its record's word on `claims`, the buffers not saved, and
    /// whether another session runs where it does.
    fn report_facts(
        &self,
        of: &Of,
        claims: &[Claim],
        since: Compared,
        tree: Result<Tree, &'static str>,
    ) -> Facts {
        let table = self.hosting.table();
        let directory = table.get(of.key).map(|session| session.directory.clone());
        let shared = directory.as_deref().is_some_and(|directory| {
            (table.iter()).any(|other| {
                other.key != of.key && other.runs() && other.directory.as_path() == directory
            })
        });
        Facts {
            since,
            tree,
            unsaved: directory.map_or(0, |directory| self.held_at(&directory).unsaved),
            shared,
            commands: self.with_record_of(of, |record| record.check(claims)),
        }
    }

    /// The commands `of` ran, for who may read them.
    fn ran_of(
        &self,
        of: &Of,
        part: Part,
        before: Option<u64>,
        claims: &[Claim],
    ) -> Option<reply::Ran> {
        (part == Part::All).then(|| self.with_record_of(of, |record| record.ran(before, claims)))
    }

    /// What `read` makes of `of`'s record; of an empty one with a gap where oso has none.
    fn with_record_of<T>(&self, of: &Of, read: impl Fn(&Record) -> T) -> T {
        (self.hosting.with_record(of.key, &read)).unwrap_or_else(|| read(&Record::default()))
    }
}

fn compared(read: Result<Read, &'static str>) -> Compared {
    match read {
        Ok(Read::Since(since)) => since,
        Ok(Read::Seen(_)) => not_known(TOO_SLOW),
        Err(why) => not_known(why),
    }
}

fn not_known(why: &'static str) -> Compared {
    Compared {
        since: Since::NotKnown(why),
        secret: 0,
    }
}
