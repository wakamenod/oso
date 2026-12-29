//! Tests of `space_new`'s rules (ADR 0265): the limits, the description, and what the
//! question, the echo and the reply say.
//!
//! Must not depend on: the app, threads or the disk.

use std::time::{Duration, Instant};

use super::{
    MOST_OPEN, Made, Room, SPACES_AN_HOUR, WINDOW, description_ok, made_note, makeable,
    new_space_question, new_space_said,
};
use crate::sessions::driver::Driver;
use crate::sessions::identity::SessionId;

fn id(n: u8) -> SessionId {
    SessionId::parse(&format!("00000000-0000-4000-8000-{n:012x}")).unwrap()
}

/// One more space is made only below both limits and while the file keeps more (Q4).
#[test]
fn a_space_is_made_only_below_the_limits() {
    assert!(makeable(Room::default()).is_ok());
    let full = Room {
        full: true,
        ..Room::default()
    };
    assert!(makeable(full).unwrap_err().contains("no more spaces"));
    let open = Room {
        open_made: MOST_OPEN,
        ..Room::default()
    };
    assert!(makeable(open).unwrap_err().contains("closed first"));
    let below = Room {
        open_made: MOST_OPEN - 1,
        ..Room::default()
    };
    assert!(makeable(below).is_ok());
    let waits = Room {
        wait: Some(Duration::from_secs(61)),
        ..Room::default()
    };
    let why = makeable(waits).unwrap_err();
    assert!(why.contains("wait 2 min"), "{why}");
    assert!(why.contains("another way"), "{why}");
}

/// Each session makes at most two spaces in any hour, its own window apart from others'.
#[test]
fn each_session_makes_two_spaces_an_hour() {
    let mut made = Made::default();
    let start = Instant::now();
    let (a, b) = (id(1), id(2));
    assert_eq!(made.wait(&a, start), None);
    for _ in 0..SPACES_AN_HOUR {
        made.made(&a, start);
    }
    assert_eq!(made.wait(&a, start), Some(WINDOW));
    assert_eq!(made.wait(&b, start), None, "another session's own");
    let later = start + Duration::from_secs(600);
    assert_eq!(
        made.wait(&a, later),
        Some(WINDOW - Duration::from_secs(600))
    );
    assert_eq!(made.wait(&a, start + WINDOW), None, "the window slid");
    made.made(&a, start + WINDOW);
    assert_eq!(made.wait(&a, start + WINDOW), None, "one in the window");
}

/// A description is plain text on one line: a control, invisible or line-break character,
/// which the cleaning would drop unseen, is refused, and so is a blank one.
#[test]
fn a_description_is_plain_text() {
    assert!(description_ok("Reports for the team, 月次 🔧").is_ok());
    assert!(description_ok("   ").is_err());
    assert!(description_ok("a\nb").is_err());
    assert!(description_ok("a\u{202e}b").is_err());
    assert!(description_ok("a\u{200b}b").is_err());
}

/// The question names the caller, the space and the repository, and an untrusted one joins
/// restricted; the echo says whether it was asked.
#[test]
fn the_question_and_the_echo_name_the_caller_space_and_repository() {
    let asked = new_space_question("oso-2", "Reports", "/src/reports", true);
    assert_eq!(
        asked,
        "let session \"oso-2\" make space \"Reports\" over repository \"/src/reports\" and start \
         its orchestrator there?"
    );
    let untrusted = new_space_question("oso-2", "Reports", "/src/reports", false);
    assert!(untrusted.ends_with("until you trust it."), "{untrusted}");
    let said = new_space_said("oso-2", "Reports", "/src/reports", true);
    assert!(
        said.contains(", without asking; its orchestrator starts"),
        "{said}"
    );
    let said = new_space_said("oso-2", "Reports", "/src/reports", false);
    assert!(!said.contains("without asking"), "{said}");
    let quoted = new_space_question("a\"b", "x\u{202e}", "/p", true);
    assert!(
        quoted.contains("\\\"") && quoted.contains("\\u{202e}"),
        "{quoted}"
    );
}

/// The reply says whom to hand over to, and that an untrusted repository waits for the
/// person.
#[test]
fn the_reply_says_whom_to_hand_over_to() {
    let note = made_note("reports", Driver::Claude, true);
    assert!(note.contains("SendMessage to reports"), "{note}");
    assert!(!note.contains("trust-project"), "{note}");
    let opencode = made_note("reports", Driver::Opencode, true);
    assert!(
        opencode.contains("session_message to reports"),
        "{opencode}"
    );
    assert!(made_note("reports", Driver::Claude, false).contains("trust-project"));
}
