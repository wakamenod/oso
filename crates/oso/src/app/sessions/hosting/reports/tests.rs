//! What becomes of a worker's report as its session is archived and brought back (ADR 0352, section 11).
//!
//! Must not depend on: a window or a process; the files are in a directory of the test's own.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::super::Hosting;
use super::Last;
use crate::sessions::driver::Driver;
use crate::sessions::hosted::{New, Run, TuiProcess};
use crate::sessions::identity::{Origin, SessionId};
use crate::sessions::ran::Worker;
use crate::sessions::report::{Report, Status, Words};
use crate::sessions::reports::{self, Filed, Kept};
use crate::sessions::worker::SessionKey;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(test: &str) -> Scratch {
    let name = format!("oso-hosted-reports-{test}-{}", std::process::id());
    let path = std::env::temp_dir().join(name);
    let _ = std::fs::remove_dir_all(&path);
    oso_platform::privacy::PrivateDir::open(&path).unwrap();
    Scratch(path)
}

fn filed(number: u64) -> Filed {
    Filed {
        report: Report {
            number,
            filed: "2026-12-28T04:02:11+09:00".to_owned(),
            read: false,
            words: Words {
                status: Status::Done,
                summary: "done".to_owned(),
                commands: Vec::new(),
                left: Vec::new(),
                stopped: None,
            },
        },
        tree: Err("oso could not read it as the report was filed"),
        files: None,
        told: false,
        seen: false,
    }
}

/// A worker in Claude Code's own interface that runs, with a record.
fn worker(hosting: &mut Hosting, id: &SessionId, archived: bool) -> SessionKey {
    let (key, _) = hosting.table.reserve(Path::new("/work"), "s");
    let new = New {
        native: false,
        driver: Driver::Claude,
        model: None,
        id: id.clone(),
        root: None,
        parent: Some(SessionId::from_random([1; 16])),
        origin: Origin::Unasked,
        unasked_brief: None,
        changed: 1,
    };
    let session = hosting.table.add(key, new).unwrap();
    session.run = Run::Running { child: Some(77) };
    session.archived = archived;
    let runs = Worker {
        key,
        id: id.clone(),
        process: TuiProcess {
            pid: 77,
            started: None,
        },
        home: "/work".to_owned(),
        whole: true,
        archived,
    };
    hosting.ran.workers().run(&[runs], |_| true);
    key
}

#[test]
fn what_a_worker_filed_while_archived_is_written_as_it_is_brought_back() {
    let state = scratch("back");
    let mut hosting = Hosting::new(Some(state.0.clone()));
    let id = SessionId::from_random([2; 16]);
    let key = worker(&mut hosting, &id, false);
    let kept = |hosting: &Hosting| -> Option<Kept> {
        let written = hosting.flush_reports().expect("it was asked something");
        written.recv_timeout(Duration::from_secs(20)).unwrap();
        reports::read(&state.0, &id).unwrap()
    };
    hosting.keep_report(&id, filed(1));
    assert_eq!(kept(&hosting).unwrap().filed, Some(filed(1)));

    hosting.table.get_mut(key).unwrap().archived = true;
    hosting.drop_report(&id);
    assert_eq!(kept(&hosting), None);
    // It still runs, and files another.
    hosting.keep_report(&id, filed(2));
    hosting.bring_reports_back();
    assert_eq!(kept(&hosting), None, "still archived");
    assert!(hosting.ran.workers().to_keep(key).is_none());

    hosting.table.get_mut(key).unwrap().archived = false;
    hosting.bring_reports_back();
    let now = kept(&hosting).unwrap();
    assert_eq!(now.filed, Some(filed(2)));
    assert!(now.commands.is_some(), "its commands are written again too");
    assert!(hosting.ran.workers().to_keep(key).is_some());
    hosting.keep_report(&id, filed(3));
    assert_eq!(kept(&hosting).unwrap().filed, Some(filed(3)));
    assert!(matches!(hosting.last_report(&id), Last::Filed(_)));
}

/// A restart takes over the process of a worker that is archived: the new oso has archived nothing itself.
#[test]
fn a_worker_archived_before_oso_started_has_nothing_written_until_it_is_brought_back() {
    let state = scratch("before");
    let mut hosting = Hosting::new(Some(state.0.clone()));
    let id = SessionId::from_random([2; 16]);
    let key = worker(&mut hosting, &id, true);
    let kept = |hosting: &Hosting| {
        if let Some(written) = hosting.flush_reports() {
            written.recv_timeout(Duration::from_secs(20)).unwrap();
        }
        reports::read(&state.0, &id).unwrap()
    };
    hosting.keep_report(&id, filed(1));
    assert_eq!(
        kept(&hosting),
        None,
        "also before the first look at the table"
    );
    hosting.bring_reports_back();
    hosting.keep_report(&id, filed(2));
    assert_eq!(kept(&hosting), None);
    assert!(hosting.ran.workers().to_keep(key).is_none());

    hosting.table.get_mut(key).unwrap().archived = false;
    hosting.bring_reports_back();
    let now = kept(&hosting).unwrap();
    assert_eq!(now.filed, Some(filed(2)));
    assert!(now.commands.is_some());
}

/// The person's look clears the row's word only: the turn's end still tells the orchestrator of the report.
#[test]
fn a_look_of_the_persons_is_not_the_orchestrators() {
    let mut hosting = Hosting::new(None);
    let id = SessionId::from_random([2; 16]);
    worker(&mut hosting, &id, false);
    hosting.keep_report(&id, filed(2));
    assert_eq!(hosting.report_to_read(&id), Some(2));
    hosting.report_seen(&id);
    assert_eq!(hosting.report_to_read(&id), None);
    assert_eq!(hosting.new_report(&id), Some(2), "a wake still tells of it");
    // The next one says so on the row again.
    hosting.keep_report(&id, filed(3));
    assert_eq!(hosting.report_to_read(&id), Some(3));
}
