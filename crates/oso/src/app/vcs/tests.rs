//! When a status is read: what the person does reads it, what an agent does only marks it
//! stale, and the person's next key in it reads it then (ADR 0127, ADR 0085); and which widths lay
//! it out again (ADR 0355).
//!
//! Must not depend on: winit or the window; these are the decision's own tests.

use super::columns::still_fits;
use super::{Decision, Seen};
use crate::vcs::layout::Numbers;

fn seen() -> Seen {
    Seen {
        was_shown: false,
        shown: true,
        stale: false,
        agent_stale: false,
        keyed: false,
        agent: false,
    }
}

#[test]
fn a_status_the_person_shows_is_read() {
    assert_eq!(seen().decide(), Decision::Read);
    let waited = Seen {
        was_shown: true,
        stale: true,
        ..seen()
    };
    assert_eq!(waited.decide(), Decision::Read);
    let hidden = Seen {
        shown: false,
        ..seen()
    };
    assert_eq!(hidden.decide(), Decision::Nothing);
}

#[test]
fn a_status_an_agent_shows_is_only_marked_stale() {
    let agent = Seen {
        agent: true,
        ..seen()
    };
    assert_eq!(agent.decide(), Decision::Stale);
    let waited = Seen {
        was_shown: true,
        stale: true,
        ..agent
    };
    assert_eq!(waited.decide(), Decision::Stale);
}

#[test]
fn a_stale_status_is_read_on_the_persons_key_in_it_only() {
    let stale = Seen {
        was_shown: true,
        agent_stale: true,
        ..seen()
    };
    assert_eq!(stale.decide(), Decision::Nothing);
    let keyed = Seen {
        keyed: true,
        ..stale
    };
    assert_eq!(keyed.decide(), Decision::Read);
    // An agent's command in it is no key of the person's.
    let by_agent = Seen {
        agent: true,
        ..keyed
    };
    assert_eq!(by_agent.decide(), Decision::Nothing);
}

#[test]
fn a_width_lays_a_status_out_again_only_where_its_counts_would_move() {
    let numbers = Some(Numbers {
        column: 20,
        added: 3,
        removed: 3,
        ..Numbers::default()
    });
    // They end at column 27.
    assert!(still_fits(numbers, Some(80), Some(27)));
    assert!(!still_fits(numbers, Some(80), Some(26)));
    assert!(still_fits(numbers, Some(80), None), "no window shows it");
    // One file stands apart, until a line is wide enough for it too.
    let apart = numbers.map(|numbers| Numbers {
        next: Some(50),
        ..numbers
    });
    assert!(still_fits(apart, Some(30), Some(49)));
    assert!(!still_fits(apart, Some(30), Some(50)));
    // Where all follow their paths, only a wider line may give them their column.
    assert!(still_fits(None, Some(26), Some(20)));
    assert!(!still_fits(None, Some(26), Some(40)));
    assert!(still_fits(None, Some(26), Some(26)));
}
