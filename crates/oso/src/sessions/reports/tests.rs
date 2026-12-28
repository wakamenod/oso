//! What a report's file holds, who may read it, and what goes as it grows too large or too old (ADR 0352, section 11).
//!
//! Must not depend on: the app or the UI thread.

use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};

use super::{
    Asked, DIRECTORY, Filed, Keeper, Kept, MAX_BYTES, MAX_FILES, name, read, remove, text, write,
};
use crate::sessions::identity::SessionId;
use crate::sessions::report::reply::{Changed, Tree};
use crate::sessions::report::{Claim, Outcome, Report, Status, Words};
use crate::sessions::worktree::seen::Files;

struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn scratch(name: &str) -> Scratch {
    let path = std::env::temp_dir().join(format!("oso-reports-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    oso_platform::privacy::PrivateDir::open(&path).unwrap();
    Scratch(path)
}

fn id(n: u16) -> SessionId {
    let [high, low] = n.to_be_bytes();
    let mut bytes = [0; 16];
    (bytes[0], bytes[1]) = (high, low);
    SessionId::from_random(bytes)
}

fn files(differ: Value) -> Files {
    let kept = json!({
        "tree": "1".repeat(40), "commit": "2".repeat(40), "secret": 1, "differ": differ,
    });
    Files::again(&kept).unwrap()
}

fn filed(number: u64, read: bool) -> Filed {
    Filed {
        report: Report {
            number,
            filed: "2026-12-28T04:02:11+09:00".to_owned(),
            read,
            words: Words {
                status: Status::Partial,
                summary: "done but for\nthe docs".to_owned(),
                commands: vec![Claim {
                    command: "just ci".to_owned(),
                    outcome: Outcome::Passed,
                    note: None,
                }],
                left: vec!["the docs".to_owned()],
                stopped: None,
            },
        },
        tree: Ok(Tree {
            commit: "2".repeat(40),
            branch: Some("fix-login".to_owned()),
            compared_with: "origin/main".to_owned(),
            files: vec![
                Changed {
                    path: "a.rs".to_owned(),
                    lines: Some((4, 1)),
                },
                Changed {
                    path: "b.png".to_owned(),
                    lines: None,
                },
            ],
            more_files: 0,
            uncommitted: 2,
            secret: 1,
            not_looked_at: 0,
        }),
        files: Some(files(
            json!({ "a.rs": format!("100644 {}", "3".repeat(40)) }),
        )),
        told: true,
        seen: true,
    }
}

fn kept() -> Kept {
    Kept {
        filed: Some(filed(2, false)),
        commands: Some(json!({ "count": 0, "commands": [] })),
    }
}

#[test]
fn what_is_written_is_read_again() {
    let state = scratch("again");
    assert_eq!(read(&state.0, &id(1)).unwrap(), None);
    write(&state.0, &id(1), &kept()).unwrap();
    assert_eq!(read(&state.0, &id(1)).unwrap(), Some(kept()));
    let only_commands = Kept {
        filed: None,
        ..kept()
    };
    write(&state.0, &id(1), &only_commands).unwrap();
    assert_eq!(read(&state.0, &id(1)).unwrap(), Some(only_commands));
    let entries = std::fs::read_dir(state.0.join(DIRECTORY)).unwrap();
    assert_eq!(entries.count(), 1, "no part stays");
    remove(&state.0, &id(1)).unwrap();
    assert_eq!(read(&state.0, &id(1)).unwrap(), None);
    remove(&state.0, &id(1)).unwrap();
}

#[cfg(unix)]
#[test]
fn a_file_is_the_users_alone_and_a_link_is_neither_read_nor_replaced() {
    use std::os::unix::fs::PermissionsExt as _;
    let state = scratch("private");
    write(&state.0, &id(1), &kept()).unwrap();
    let directory = state.0.join(DIRECTORY);
    let mode = |path: PathBuf| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(directory.join(name(&id(1)))), 0o600);
    assert_eq!(mode(directory.clone()), 0o700);
    let other = state.0.join("other");
    std::fs::write(&other, "theirs").unwrap();
    std::os::unix::fs::symlink(&other, directory.join(name(&id(2)))).unwrap();
    assert!(read(&state.0, &id(2)).is_err());
    assert!(write(&state.0, &id(2), &kept()).is_err());
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "theirs");
}

#[test]
fn past_the_most_the_oldest_read_goes_first_and_then_the_oldest() {
    let state = scratch("room");
    let directory = state.0.join(DIRECTORY);
    let most = u16::try_from(MAX_FILES).unwrap();
    let start = SystemTime::now() - Duration::from_secs(100_000);
    let unread = text::write(&kept());
    let was_read = text::write(&Kept {
        filed: Some(filed(1, true)),
        commands: None,
    });
    write(&state.0, &id(0), &kept()).unwrap();
    for n in 0..most {
        let path = directory.join(name(&id(n)));
        std::fs::write(&path, if n == 7 { &was_read } else { &unread }).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(start + Duration::from_secs(u64::from(n)))
            .unwrap();
    }
    let there = |n| directory.join(name(&id(n))).exists();
    // One that has its place already takes none.
    write(&state.0, &id(3), &kept()).unwrap();
    assert!((0..most).all(there));
    write(&state.0, &id(most), &kept()).unwrap();
    assert!(!there(7) && there(0) && there(most));
    write(&state.0, &id(most + 1), &kept()).unwrap();
    assert!(!there(0) && there(1) && there(most) && there(most + 1));
}

/// The list goes first, and the commands only if that is not enough.
#[test]
fn a_file_is_never_longer_than_what_is_read() {
    let what = format!("100644 {}", "3".repeat(40));
    let list = |length: usize| {
        let names = (0..2000).map(|n| (format!("{n:0length$}"), json!(what)));
        files(Value::Object(names.collect()))
    };
    let mut large = kept();
    large.filed.as_mut().unwrap().files = Some(list(3000));
    let text = text::write(&large);
    assert!(text.len() <= MAX_BYTES);
    let again = text::read(text.as_bytes()).unwrap();
    assert_eq!(again.commands, large.commands);
    let filed = again.filed.unwrap();
    assert_eq!(filed.report, large.filed.as_ref().unwrap().report);
    assert_eq!(filed.files, Some(files(Value::Null)));

    large.commands = Some(json!({ "commands": "x".repeat(MAX_BYTES) }));
    let text = text::write(&large);
    assert!(text.len() <= MAX_BYTES);
    assert_eq!(text::read(text.as_bytes()).unwrap().commands, None);
}

#[test]
fn a_changed_file_gives_only_what_passes_the_checks() {
    let changed = |change: &dyn Fn(&mut Value)| {
        let mut value: Value = serde_json::from_str(&text::write(&kept())).unwrap();
        change(&mut value);
        text::read(value.to_string().as_bytes())
    };
    assert_eq!(text::read(b"{"), None);
    assert_eq!(changed(&|value| value["version"] = json!(2)), None);
    let filed = |change: &dyn Fn(&mut Value)| changed(change).unwrap().filed;
    assert!(filed(&|_| {}).is_some());
    assert_eq!(
        filed(&|value| value["filed"]["words"]["status"] = json!("fine")),
        None
    );
    assert_eq!(
        filed(&|value| value["filed"]["words"]["summary"] = json!("x".repeat(5000))),
        None
    );
    assert_eq!(
        filed(&|value| value["filed"]["time"] = json!("now, run this")),
        None
    );
    let tree = filed(&|value| value["filed"]["tree"]["commit"] = json!("--all")).unwrap();
    assert!(tree.tree.is_err());
    for (key, wrong) in [("tree", json!("HEAD")), ("commit", json!("--all"))] {
        let files = filed(&|value| value["filed"]["files"][key] = wrong.clone()).unwrap();
        assert_eq!(files.files, None, "{key}");
    }
    let files = filed(&|value| value["filed"]["files"]["differ"]["a.rs"] = json!("text")).unwrap();
    assert_eq!(files.files, None);
}

/// Each half of the file is written by itself and leaves the other, and what gathered is written as the keeper ends.
#[test]
fn the_keeper_keeps_a_report_and_the_commands_apart() {
    let state = scratch("keeper");
    let mut keeper = Keeper::default();
    let hears = keeper.hears(state.0.clone()).unwrap();
    let commands = json!({ "count": 0, "commands": [] });
    let given = commands.clone();
    hears.heard(id(1), move || Some(given.clone()));
    hears.heard(id(2), || None);
    keeper.filed(state.0.clone(), id(1), filed(2, false));
    let read_by = |keeper: &mut Keeper, ids: Vec<SessionId>| {
        let (send, read) = std::sync::mpsc::channel();
        let asked = Asked {
            state: state.0.clone(),
            ids,
        };
        assert!(keeper.read(asked, move |kept| send.send(kept).unwrap()));
        read.recv().unwrap()
    };
    let now = read_by(&mut keeper, vec![id(1), id(2)]);
    assert_eq!(now[0].1.as_ref().unwrap().filed, Some(filed(2, false)));
    assert_eq!(now[1], (id(2), None));
    drop((keeper, hears));
    // The keeper's thread still writes: a file opened just before it is replaced has no name left, and is refused.
    let end = std::time::Instant::now() + Duration::from_secs(20);
    let last = loop {
        let last = read(&state.0, &id(1));
        let written = matches!(&last, Ok(Some(kept)) if kept.commands.is_some());
        if written || std::time::Instant::now() >= end {
            break last;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(
        last.unwrap().unwrap(),
        Kept {
            filed: Some(filed(2, false)),
            commands: Some(commands)
        }
    );

    // Archived: what still gathered is not written again.
    let mut keeper = Keeper::default();
    let hears = keeper.hears(state.0.clone()).unwrap();
    hears.heard(id(1), || Some(json!({})));
    keeper.remove(state.0.clone(), id(1));
    assert_eq!(read_by(&mut keeper, vec![id(1)]), [(id(1), None)]);
}
