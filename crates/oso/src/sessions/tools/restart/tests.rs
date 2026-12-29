//! `restart`'s rules: when it asks, and what it says (ADR 0230).
//!
//! Must not depend on: the app or threads.

use super::{
    Decision, Found, Goes, Host, QUESTION_WAITS, Standing, decide, ending_refused, goes, question,
    restarted_said, said,
};
use crate::sessions::identity::Origin;

fn standing(changed: &[String]) -> Standing<'_> {
    Standing {
        allowed: true,
        caller: Origin::Person,
        new_binary: true,
        changed,
        ending: None,
        left: None,
    }
}

#[test]
fn it_goes_unasked_only_when_every_rule_holds() {
    let none: [String; 0] = [];
    let all = standing(&none);
    assert_eq!(goes(&all), Goes::Unasked);
    assert_eq!(
        goes(&Standing {
            caller: Origin::Answered,
            ..all
        }),
        Goes::Unasked,
        "a session started on the person's y"
    );
    for (rule, one) in [
        (
            "the setting, or agent-restarts-ask",
            Standing {
                allowed: false,
                ..all
            },
        ),
        (
            "a session started without asking",
            Standing {
                caller: Origin::Unasked,
                ..all
            },
        ),
        (
            "a session whose start is not known",
            Standing {
                caller: Origin::Unknown,
                ..all
            },
        ),
        (
            "no new build",
            Standing {
                new_binary: false,
                ..all
            },
        ),
    ] {
        assert_eq!(goes(&one), Goes::Asks, "{rule}");
    }
    let changed = ["[sessions] agents_start_without_asking = true".to_owned()];
    assert_eq!(goes(&standing(&changed)), Goes::Asks, "a changed setting");
}

#[test]
fn work_it_would_end_asks_or_refuses_but_never_goes_unasked() {
    let none: [String; 0] = [];
    let ending = Standing {
        ending: Some("background work in *claude: a*"),
        ..standing(&none)
    };
    assert_eq!(goes(&ending), Goes::Refused);
    assert_eq!(
        goes(&Standing {
            allowed: false,
            ..ending
        }),
        Goes::Asks
    );
    assert_eq!(
        ending_refused("git's run in *magit: x*"),
        "the restart would end git's run in *magit: x*, and one without asking ends nothing no \
         one agreed to: call again once it has ended"
    );
}

#[test]
fn the_question_names_the_build_what_ends_and_what_applies_and_quotes_the_caller() {
    let none: [String; 0] = [];
    assert_eq!(
        question("oso-2", &standing(&none)),
        "let session \"oso-2\" restart oso into the build installed in its place?"
    );
    let changed = [
        "[agent-channel] start = true".to_owned(),
        "[sessions] agents_restart_without_asking = true".to_owned(),
    ];
    let all = Standing {
        new_binary: false,
        ending: Some("background work in *claude: a*"),
        left: Some("1 output that may hold a secret in *claude: b* is not kept"),
        ..standing(&changed)
    };
    assert_eq!(
        question("a\u{202e}b", &all),
        "let session \"a\\u{202e}b\" restart oso with no new build installed? It ends \
         background work in *claude: a*. 1 output that may hold a secret in *claude: b* is \
         not kept. It applies config.toml's [agent-channel] start = \
         true, [sessions] agents_restart_without_asking = true."
    );
}

#[test]
fn the_echo_area_says_who_restarts_and_how_to_stop_it() {
    assert_eq!(
        said("oso-2", false),
        "session \"oso-2\" restarts oso once nothing holds it; C-g cancels"
    );
    assert_eq!(
        said("oso-2", true),
        "session \"oso-2\" restarts oso once nothing holds it, without asking \
         (agent-restarts-ask stops that); C-g cancels"
    );
    assert_eq!(
        restarted_said("oso-2"),
        "Agent: restarted at session \"oso-2\"'s request"
    );
}

/// A host that answers as it is told.
#[derive(Default)]
struct FakeHost {
    refused: Option<String>,
    would_end: Option<String>,
    would_leave: Option<String>,
    busy: Option<String>,
    question_waits: bool,
}

impl Host for FakeHost {
    fn refused(&self) -> Option<String> {
        self.refused.clone()
    }

    fn would_end(&self) -> Option<String> {
        self.would_end.clone()
    }

    fn would_leave(&self) -> Option<String> {
        self.would_leave.clone()
    }

    fn busy(&self) -> Option<String> {
        self.busy.clone()
    }

    fn question_waits(&self) -> bool {
        self.question_waits
    }
}

/// What a look found of a new build, with nothing changed.
fn new_build() -> Found<'static> {
    Found {
        binary_refused: None,
        new_binary: true,
        changed: &[],
    }
}

/// Every refusal `oso-restart` gives reaches the agent in its own words, asked or not.
#[test]
fn the_host_s_refusals_reach_the_agent_word_for_word() {
    for why in [
        "cannot hand over while a buffer that may hold secrets is shown",
        "cannot hand over while a program reads a password",
        "cannot hand over: a terminal is starting",
        "cannot hand over more than 64 running terminals",
        "a restart is under way",
        "a restart already waits; C-g in oso cancels it",
        "this instance cannot restart",
    ] {
        let host = FakeHost {
            refused: Some(why.to_owned()),
            ..FakeHost::default()
        };
        for allowed in [false, true] {
            assert_eq!(
                decide(&host, ("oso-2", Origin::Person), allowed, new_build()),
                Decision::Refused(why.to_owned()),
                "{why}"
            );
        }
    }
    // The binary's checks come first, as `oso-restart` would refuse to start it.
    let refused = Found {
        binary_refused: Some("someone else can change /opt/oso"),
        ..new_build()
    };
    assert_eq!(
        decide(
            &FakeHost::default(),
            ("oso-2", Origin::Person),
            true,
            refused
        ),
        Decision::Refused("oso-restart would refuse it: someone else can change /opt/oso".into())
    );
}

#[test]
fn it_asks_goes_unasked_or_waits_for_the_person_as_the_host_stands() {
    let free = FakeHost::default();
    let caller = ("oso-2", Origin::Person);
    assert_eq!(
        decide(&free, caller, false, new_build()),
        Decision::Asks(
            "let session \"oso-2\" restart oso into the build installed in its place?".into()
        )
    );
    assert_eq!(decide(&free, caller, true, new_build()), Decision::Unasked);
    // A busy person holds one that would go unasked; a question that waits, one that asks.
    let busy = FakeHost {
        busy: Some("the person is typing".into()),
        ..FakeHost::default()
    };
    assert_eq!(
        decide(&busy, caller, true, new_build()),
        Decision::Refused("the person is typing".into())
    );
    let waits = FakeHost {
        question_waits: true,
        ..FakeHost::default()
    };
    assert_eq!(
        decide(&waits, caller, false, new_build()),
        Decision::Refused(QUESTION_WAITS.into())
    );
    assert_eq!(decide(&waits, caller, true, new_build()), Decision::Unasked);
    // What it would end is asked about, or refuses one that would go unasked.
    let ending = FakeHost {
        would_end: Some("git's runs in *magit: x*".into()),
        ..FakeHost::default()
    };
    let Decision::Asks(asked) = decide(&ending, caller, false, new_build()) else {
        panic!("it asks");
    };
    assert!(
        asked.ends_with("It ends git's runs in *magit: x*."),
        "{asked}"
    );
    assert_eq!(
        decide(&ending, caller, true, new_build()),
        Decision::Refused(ending_refused("git's runs in *magit: x*"))
    );
    // What it would not keep is said where it asks anyway, and neither asks nor refuses by itself.
    let leaving = FakeHost {
        would_leave: Some("2 outputs that may hold a secret in *claude: b* are not kept".into()),
        ..FakeHost::default()
    };
    assert_eq!(
        decide(&leaving, caller, false, new_build()),
        Decision::Asks(
            "let session \"oso-2\" restart oso into the build installed in its place? 2 outputs \
             that may hold a secret in *claude: b* are not kept."
                .into()
        )
    );
    assert_eq!(
        decide(&leaving, caller, true, new_build()),
        Decision::Unasked
    );
    // A changed setting asks, and the question names it.
    let changed = ["[agent-channel] start = true".to_owned()];
    let found = Found {
        changed: &changed,
        ..new_build()
    };
    let Decision::Asks(asked) = decide(&free, caller, true, found) else {
        panic!("it asks");
    };
    assert!(asked.ends_with("[agent-channel] start = true."), "{asked}");
}
