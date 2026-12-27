//! Which native sessions with no process here the new instance awaits: a send to one is queued
//! as to a process that starts ("A send while a session is being attached, as amended").
//!
//! Must not depend on: the app or a process; what the restart holds alone.

use super::Resuming;
use crate::carry::natives::NativeResume;

fn resume(id: &str) -> NativeResume {
    NativeResume {
        id: id.to_owned(),
        mode: None,
        model: None,
        effort: None,
        remote: None,
        driver: None,
    }
}

/// What the new instance holds once the record is read: no host is looked for.
fn read(resuming: Resuming) -> Resuming {
    #[cfg(unix)]
    let resuming = {
        let mut resuming = resuming;
        resuming.attaching.looks_for([]);
        resuming
    };
    resuming
}

/// A session the restart resumes is awaited until it is resumed; another is not. One being
/// taken over is too (`adopt`'s tests).
#[test]
fn a_session_the_restart_resumes_is_awaited() {
    let resuming = read(Resuming {
        resumes: vec![resume("a")],
        ..Resuming::default()
    });
    assert!(resuming.awaits(1, Some("a")));
    assert!(!resuming.awaits(3, Some("c")));
    assert!(!resuming.awaits(3, None));
    // Resumed: no longer the restart's.
    let resuming = Resuming {
        resumes: Vec::new(),
        ..resuming
    };
    assert!(!resuming.awaits(1, Some("a")));
}

/// What oso itself resumes does not wait for the look for hosts, from before the look begins until each such
/// resume has reported, one that was refused meanwhile too: its start asks the hosts. The person's
/// `session-resume` asks `awaits` first, which stays true.
#[cfg(unix)]
#[test]
fn the_look_for_hosts_holds_back_all_but_the_resumes_of_oso_itself() {
    let may = crate::sessions::stream::host::may_attach();
    let mut resuming = Resuming {
        asked: vec![1],
        ..Resuming::default()
    };
    // The look has not begun.
    assert_eq!(resuming.holds_back(2), may);
    assert!(!resuming.holds_back(1));
    resuming.attaching.looks_for([1, 2]);
    assert!(resuming.holds_back(2) && !resuming.holds_back(1));
    assert!(resuming.attaching.awaits(1));
    // All have reported.
    resuming.asked.clear();
    assert!(resuming.holds_back(1));
    resuming.attaching.looked();
    assert!(!resuming.holds_back(1) && !resuming.holds_back(2));
}

/// A state may name a session of a driver this oso does not know (ADR 0341).
#[test]
fn a_state_resumes_only_the_sessions_of_drivers_resumed_here() {
    let named = |id: &str, driver: serde_json::Value| NativeResume {
        driver: Some(driver),
        ..resume(id)
    };
    let resuming = Resuming::of(vec![
        resume("a"),
        named("b", "opencode".into()),
        named("c", "claude".into()),
        named("g", "unknown".into()),
        named("d", "Claude".into()),
        named("e", "".into()),
        named("f", 7.into()),
    ]);
    let ids: Vec<&str> = (resuming.resumes.iter())
        .map(|resume| resume.id.as_str())
        .collect();
    assert_eq!(ids, ["a", "b", "c"]);
    assert!(resuming.restarts("b"));
    assert!(!resuming.restarts("g"));
}

/// The record is read once, before the state came or after: a session whose host the look did not find is not awaited for
/// good.
#[cfg(unix)]
#[test]
fn a_state_that_comes_after_the_record_was_read_leaves_what_is_known_of_the_hosts() {
    let may = crate::sessions::stream::host::may_attach();
    let mut resuming = Resuming::default();
    assert_eq!(resuming.attaching.awaits(1), may, "the record is not read");
    resuming.attaching.looks_for([1]);
    resuming.carry(vec![resume("b")]);
    assert!(resuming.restarts("b"));
    assert!(resuming.attaching.awaits(1), "it is looked for still");
    resuming.attaching.looked();
    assert!(!resuming.awaits(1, Some("a")));
}

/// The instance before stays, with its hosts, and so may this one: no look ends then, so no session is noted as looked for,
/// whether the record was read before or is read after.
#[cfg(unix)]
#[test]
fn no_session_is_awaited_for_its_host_once_the_instance_before_stays() {
    for read_first in [true, false] {
        let mut resuming = Resuming::default();
        if read_first {
            resuming.attaching.looks_for([1]);
        }
        resuming.carry(vec![resume("a")]);
        resuming.resumes.clear();
        resuming.attaching.leave();
        if !read_first {
            resuming.attaching.looks_for([1]);
        }
        assert!(!resuming.awaits(1, Some("a")), "read first: {read_first}");
    }
}
