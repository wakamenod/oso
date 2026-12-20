//! Tests of the look at the native sessions' hosts before the export (ADR 0312, "The hosts looked
//! at before a restart, as amended"), with the fakes of the restart's order.
//!
//! Must not depend on: processes or sockets.

use serde_json::{Value, json};

#[cfg(unix)]
use super::super::start::read_hello;
use super::{ANSWER_TIME, Ended, FakeHere, FakeThere, Hello, hello, run, state};
use crate::carry::host_looks::{self, HostAsked, Look};
use crate::carry::pair::LOOK_HOSTS;

/// This instance, with hosts 11 and 12, a new one that answers `looks` of them, and how the
/// restart ended.
fn looked(looks: Value, refuse: Option<&'static str>) -> (FakeHere, FakeThere, Ended) {
    let hosts = [11, 12].map(|pid| HostAsked {
        pid,
        session: format!("s{pid}"),
    });
    let mut here = FakeHere {
        state: state(&[], 0),
        hosts: hosts.to_vec(),
        ..FakeHere::default()
    };
    let mut there = FakeThere {
        hello: hello().map(|hello| Hello {
            session_hosts: true,
            host_looks: true,
            ..hello
        }),
        refuse,
        looks,
        ..FakeThere::default()
    };
    let ended = run(&mut here, &mut there);
    (here, there, ended)
}

/// Whether `here` was asked to export its state.
fn exported(here: &FakeHere) -> bool {
    here.log.iter().any(|line| line.contains("ExportState"))
}

#[test]
fn a_host_the_new_instance_cannot_attach_stops_it_before_the_export() {
    let looks = host_looks::answer(&[(11, Look::Attaches), (12, Look::Cannot)]);
    let (here, there, ended) = looked(looks, None);
    assert_eq!(ended, Ended::CannotAttach(vec![12]));
    assert!(!exported(&here), "{:?}", here.log);
    // The UI thread heard what the look said, and is told of the end by the caller.
    assert!(here.log.last().unwrap().contains("HostsLooked"));
    let patience = ANSWER_TIME.as_secs();
    assert_eq!(
        there.log,
        [
            format!("there look-hosts within {patience}s"),
            "there stopped".into()
        ]
    );
}

/// Every host can be attached, or cannot be told: the restart goes on.
#[test]
fn only_a_clear_no_stops_the_restart() {
    for looks in [
        host_looks::answer(&[(11, Look::Attaches), (12, Look::Attaches)]),
        host_looks::answer(&[(11, Look::Unknown)]),
        json!({ "looks": [{ "pid": 12, "look": "perhaps" }, { "pid": 99, "look": "cannot" }] }),
    ] {
        let (here, _, ended) = looked(looks.clone(), None);
        assert_eq!(ended, Ended::Replaced, "{looks}");
        assert!(exported(&here));
    }
}

/// A new instance that ends, is silent or answers with nothing that reads is stopped, and
/// everything stays.
#[test]
fn a_look_not_answered_or_not_read_keeps_everything_here() {
    for (looks, refuse) in [
        (Value::Null, Some(LOOK_HOSTS)),
        (Value::Null, None),
        (json!({ "looks": "all" }), None),
    ] {
        let (here, there, ended) = looked(looks, refuse);
        let Ended::Stopped(why) = ended else {
            panic!("not stopped");
        };
        assert!(why.contains("did not look at the sessions' hosts"), "{why}");
        assert!(!exported(&here));
        assert!(here.log.last().unwrap().starts_with("here stays"));
        assert_eq!(there.log.last().unwrap(), "there stopped");
    }
}

/// An older build, one that attaches no host, and an instance with no host: nothing is asked.
#[test]
fn a_new_instance_is_asked_to_look_only_if_it_said_so_and_there_are_hosts() {
    for (session_hosts, host_looks, hosts) in [
        (true, false, vec![11]),
        (false, true, vec![11]),
        (true, true, vec![]),
    ] {
        let mut here = FakeHere {
            state: state(&[], 0),
            hosts: (hosts.into_iter())
                .map(|pid| HostAsked {
                    pid,
                    session: "s".into(),
                })
                .collect(),
            ..FakeHere::default()
        };
        let mut there = FakeThere {
            hello: hello().map(|hello| Hello {
                session_hosts,
                host_looks,
                ..hello
            }),
            ..FakeThere::default()
        };
        assert_eq!(run(&mut here, &mut there), Ended::Replaced);
        assert!(!there.log.iter().any(|line| line.contains(LOOK_HOSTS)));
    }
}

/// Only `host_looks: 1` says so, which this build does where it attaches hosts.
#[cfg(unix)]
#[test]
fn only_host_looks_1_says_that_the_new_instance_looks() {
    for hosts in [false, true] {
        let Value::Object(mut fields) = crate::carry::coming::hello(hosts) else {
            panic!("an object");
        };
        let hello = read_hello(&fields).unwrap();
        assert_eq!(hello.host_looks, hosts);
        for (said, read) in [(json!(1), true), (json!(true), false), (json!(2), false)] {
            fields.insert("host_looks".into(), said.clone());
            let hello = read_hello(&fields).unwrap();
            assert_eq!(hello.host_looks, read, "{said}");
        }
    }
}
