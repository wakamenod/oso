//! Tests of what a sent `/model`, `/effort` or `/clear` comes to where the backend says its options (ADR
//! 0341, step 8.1), and of what completion offers.
//!
//! Must not depend on: `app`, a backend's lines or a process; these tests drive the value only.

use super::{Offered, Typed, Unsent, first_line, typed};
use crate::sessions::driver::event::Event;
use crate::sessions::driver::event::options::{Choice, Command, Of, Options, Setting};

fn setting(now: &str, values: &[&str]) -> Setting {
    let choice = |value: &&str| Choice {
        value: (*value).to_owned(),
        name: value.to_uppercase(),
        description: String::new(),
    };
    Setting {
        now: Some(now.to_owned()),
        choices: values.iter().map(choice).collect(),
    }
}

fn options(model: &str, effort: Option<&str>) -> Event {
    Event::Options(Box::new(Options {
        model: Some(setting(model, &["p/one", "p/two"])),
        effort: effort.map(|now| setting(now, &["low", "high", "default"])),
        agent: None,
    }))
}

fn commands(names: &[&str]) -> Event {
    let command = |name: &&str| Command {
        name: (*name).to_owned(),
        description: format!("does {name}\nand more"),
        hint: String::new(),
    };
    Event::Commands(names.iter().map(command).collect())
}

fn offered() -> Offered {
    let mut offered = Offered::default();
    offered.event(&options("p/one", Some("high")));
    offered.event(&commands(&["compact", "model"]));
    offered
}

fn wanted(offered: &Offered, text: &str) -> Result<String, String> {
    offered.wanted(typed(text).unwrap())
}

#[test]
fn only_a_model_or_an_effort_is_osos() {
    let of = |of, value| Some(Typed { of, value });
    assert_eq!(typed("/model p/two"), of(Of::Model, Some("p/two")));
    assert_eq!(typed("/effort \n high \n"), of(Of::Effort, Some("high")));
    assert_eq!(typed("/model"), of(Of::Model, None));
    for text in [
        "/models x",
        "model x",
        " /model x",
        "/",
        "/compact",
        "see /model",
    ] {
        assert_eq!(typed(text), None, "{text:?}");
    }
}

#[test]
fn only_a_listed_value_is_asked_for() {
    let offered = offered();
    assert_eq!(wanted(&offered, "/model p/two").as_deref(), Ok("p/two"));
    let refused = [
        ("/model two", "opencode lists no model two"),
        ("/model P/TWO", "opencode lists no model P/TWO"),
        ("/model p/two now", "opencode lists no model p/two now"),
        ("/effort max", "opencode lists no effort max for this model"),
        ("/model", "The model is p/one: C-c / lists the others"),
        ("/effort", "The effort is high: C-c / lists the others"),
    ];
    for (text, why) in refused {
        assert_eq!(wanted(&offered, text), Err(why.to_owned()), "{text}");
    }
}

#[test]
fn a_model_without_levels_says_so() {
    let mut offered = offered();
    offered.event(&options("p/two", None));
    let why = "This model has no effort levels".to_owned();
    assert_eq!(wanted(&offered, "/effort high"), Err(why));
    assert_eq!(offered.effort(), None);
}

/// What is said once a change that was asked is over, after what it lists.
fn said(change: Of, then: Option<&Event>, refused: Option<&str>) -> Option<String> {
    let mut offered = offered();
    offered.asked(change);
    assert_eq!(then.and_then(|event| offered.event(event)), None);
    let over = Event::WasSet {
        refused: refused.map(str::to_owned),
    };
    let said = offered.event(&over);
    assert_eq!(offered.event(&over), None, "it is over once");
    said
}

#[test]
fn a_change_is_said_once_the_backend_made_it() {
    let model = |effort| options("p/two", effort);
    let cases = [
        (Of::Model, model(Some("high")), "The model is now p/two"),
        (
            Of::Model,
            model(Some("default")),
            "The model is now p/two, with the effort default",
        ),
        (
            Of::Model,
            model(None),
            "The model is now p/two, which has no effort levels",
        ),
        (
            Of::Effort,
            options("p/one", Some("low")),
            "The effort is now low",
        ),
    ];
    for (of, then, words) in cases {
        assert_eq!(said(of, Some(&then), None).as_deref(), Some(words));
    }
}

#[test]
fn a_refused_change_says_why_and_changes_nothing() {
    let why = said(Of::Model, None, Some("gone\u{1b}[2J")).unwrap();
    assert!(
        why.starts_with("opencode did not change the model: gone"),
        "{why}"
    );
    assert!(!why.contains('\u{1b}'), "{why}");
    assert_eq!(
        said(Of::Effort, None, Some("")).as_deref(),
        Some("opencode did not change the effort")
    );
}

/// As after the oso before asked for it.
#[test]
fn a_change_nobody_here_asked_is_shown_and_not_said() {
    let mut offered = offered();
    assert_eq!(offered.event(&options("p/two", Some("low"))), None);
    assert_eq!(offered.event(&Event::WasSet { refused: None }), None);
    assert_eq!(offered.effort(), Some("low"));
}

#[test]
fn completion_offers_osos_two_and_the_backends_once() {
    let offered = offered();
    let names: Vec<String> = offered
        .commands()
        .map(|(name, _)| name.to_owned())
        .collect();
    assert_eq!(names, ["model", "effort", "compact"]);
    let last = offered.commands().last().unwrap().1;
    assert_eq!(last, "does compact…", "its second line is left out");
    assert_eq!(
        Offered::default().commands().count(),
        0,
        "a `/` stays a `/`"
    );
}

#[test]
fn what_is_left_out_of_a_description_is_marked() {
    let cases = [
        ("short", "short"),
        ("  short \n", "short"),
        ("one\ntwo", "one…"),
        // Cut before it is escaped, and shorter than a row once the spaces are gone.
        (&format!("a{}b", " ".repeat(200)), "a…"),
    ];
    for (text, row) in cases {
        assert_eq!(first_line(text), row, "{text:?}");
    }
    let long = first_line(&"long ".repeat(4000));
    assert!(long.ends_with('…') && long.len() < 110, "{long}");
}

#[test]
fn a_value_that_cannot_be_typed_as_it_is_is_not_offered() {
    let mut offered = Offered::default();
    let odd = ["p/one", "two words", "bidi\u{202e}x", "", "bell\u{7}"];
    offered.event(&Event::Options(Box::new(Options {
        model: Some(setting("p/one", &odd)),
        ..Options::default()
    })));
    let values: Vec<&str> = offered.values(Of::Model).map(|(value, _)| value).collect();
    assert_eq!(values, ["p/one"]);
    offered.event(&commands(&["ok", "not ok", "\u{202e}ko"]));
    let names: Vec<&str> = offered.commands().map(|(name, _)| name).collect();
    assert_eq!(names, ["model", "effort", "ok"]);
}

/// Only a list that changed has completion's rows made again.
#[test]
fn a_new_value_alone_is_no_new_list() {
    let mut offered = offered();
    let before = offered.version();
    offered.event(&options("p/two", Some("low")));
    assert_eq!(offered.version(), before);
    offered.event(&options("p/two", None));
    assert_eq!(offered.version(), before + 1);
}

#[test]
fn a_clear_goes_only_where_it_is_listed() {
    let mut offered = Offered::default();
    assert_eq!(offered.unsent("/clear"), Some(Unsent::Unknown));
    assert_eq!(offered.unsent("/compact"), None);
    offered.event(&commands(&["compact", "new"]));
    assert_eq!(offered.unsent("/new"), None);
    assert_eq!(
        offered.unsent("/clear now"),
        Some(Unsent::Unlisted("clear"))
    );
    assert_eq!(offered.unsent("/reset"), Some(Unsent::Unlisted("reset")));
    for text in ["/clearly", "clear", " /clear", "/nosuch"] {
        assert_eq!(offered.unsent(text), None, "{text:?}");
    }
}

/// A session whose agents are `agents`, `now` in force.
fn agents(now: &str, agents: &[&str]) -> Offered {
    let mut offered = Offered::default();
    offered.event(&Event::Options(Box::new(Options {
        agent: Some(setting(now, agents)),
        ..Options::default()
    })));
    offered
}

#[test]
fn the_next_agent_is_the_one_after_and_round() {
    let three = ["build", "plan", "my own"];
    for (now, next) in [
        ("build", "plan"),
        ("plan", "my own"),
        ("my own", "build"),
        // One that it does not list.
        ("hidden", "build"),
    ] {
        assert_eq!(agents(now, &three).next_agent().as_deref(), Ok(next));
    }
    assert_eq!(
        agents("build", &["build"]).next_agent(),
        Err("opencode lists no other agent".into())
    );
    assert_eq!(
        agents("build", &["build"]).agent(),
        Some(("build".into(), false))
    );
    assert_eq!(
        Offered::default().next_agent(),
        Err("opencode has not said its agents".into())
    );
    assert_eq!(Offered::default().agent(), None);
}

/// Until opencode lists its commands, any `/word` may be one, and it trims what comes before.
#[test]
fn a_command_is_one_opencode_lists() {
    let mut offered = Offered::default();
    assert!(offered.runs("/fix it") && !offered.runs("fix it"));
    offered.event(&commands(&["init"]));
    assert!(offered.runs("/init") && offered.runs(" \n/init now"));
    assert!(!offered.runs("/fix it") && !offered.runs("about /init"));
}

#[test]
fn an_agent_is_said_once_it_answers_and_its_name_escaped() {
    let mut offered = agents("build", &["build", "plan"]);
    offered.asked(Of::Agent);
    assert_eq!(offered.agent(), Some(("build".into(), true)));
    offered.event(&Event::Options(Box::new(Options {
        agent: Some(setting("plan", &["build", "plan"])),
        ..Options::default()
    })));
    let said = offered.event(&Event::WasSet { refused: None });
    assert_eq!(said.as_deref(), Some("The agent is now plan"));
    offered.asked(Of::Agent);
    let refused = Some("no\nway".to_owned());
    let said = offered.event(&Event::WasSet { refused }).unwrap();
    assert!(
        said.starts_with("opencode did not change the agent: no") && !said.contains('\n'),
        "{said}"
    );
    let (name, _) = agents("a\u{202e}b\n", &["build"]).agent().unwrap();
    assert!(!name.contains(['\u{202e}', '\n']), "{name}");
}
