//! The rules of who answers a native worker's request where the person listed kinds of tools
//! (ADR 0341): which tools each kind allows, and what no kind does.
//!
//! Must not depend on: the app or the file system; these run on values alone.

use serde_json::{Value, json};

use super::tests::{directory, eligible, rules, under};
use super::{Held, Judged, Listed, PersonOnly, Rules};
use crate::channel::protocol::permission::Call;
use crate::sessions::driver::claude::wire::tools::kind;
use crate::sessions::driver::event::ask::Acts;
use crate::sessions::driver::event::call::Kind;

fn kinds(listed: &[Listed]) -> Rules {
    rules(&[]).with_kinds(listed)
}

fn judge(tool: &str, input: &Value, rules: &Rules) -> Result<(), PersonOnly> {
    eligible(tool, Some(input), Held::Rules, &directory(), rules)
}

/// An input that names a place of the worker's own by every field, and a harmless command.
fn harmless() -> Value {
    json!({
        "command": "cargo test",
        "file_path": under("a.rs"),
        "notebook_path": under("a.ipynb"),
        "path": under("src"),
        "pattern": "*.rs",
    })
}

/// Tools of every kind of Claude's, unheard-of ones and near names.
const TOOLS: [&str; 34] = [
    "Read",
    "Edit",
    "MultiEdit",
    "Write",
    "NotebookEdit",
    "Bash",
    "Grep",
    "Glob",
    "WebFetch",
    "WebSearch",
    "Agent",
    "Task",
    "AskUserQuestion",
    "ExitPlanMode",
    "EnterPlanMode",
    "TodoWrite",
    "TaskCreate",
    "TaskUpdate",
    "TaskList",
    "TaskGet",
    "Skill",
    "SendMessage",
    "SendUserFile",
    "BashOutput",
    "KillShell",
    "Unheard",
    "read",
    "edit",
    "kind:edit",
    "mcp__oso__open",
    "mcp__oso__Edit",
    "mcp__x__Edit",
    "mcp__x",
    "",
];

/// The tools each kind lets the orchestrator allow are held here: one that joins a kind widens what
/// a person allowed, so it needs the author's word.
#[test]
fn each_kind_allows_these_tools_and_no_other() {
    for (listed, tools) in [
        (Listed::Read, &["Read"][..]),
        (Listed::Search, &["Grep", "Glob"]),
        (
            Listed::Edit,
            &["Edit", "MultiEdit", "Write", "NotebookEdit"],
        ),
        (Listed::Run, &["Bash"]),
        (Listed::Fetch, &["WebFetch", "WebSearch"]),
    ] {
        let rules = kinds(&[listed]);
        for tool in TOOLS {
            let allowed = judge(tool, &harmless(), &rules).is_ok();
            assert_eq!(allowed, tools.contains(&tool), "{listed:?} {tool:?}");
        }
    }
}

/// The kinds no word is for, whatever tool's name a driver gives them to.
#[test]
fn no_other_kind_is_ever_allowed() {
    let rules = kinds(&Listed::ALL);
    let call = Call {
        tool_name: "Unheard".to_owned(),
        tool_use_id: "t1".to_owned(),
        input: Some(harmless()),
    };
    let acts = Acts::default();
    for kind in [
        Kind::Agent,
        Kind::Question,
        Kind::Plan,
        Kind::Todo,
        Kind::Channel,
        Kind::Other,
    ] {
        let request = Judged {
            call: &call,
            kind,
            acts: Some(&acts),
            held: Held::Rules,
        };
        let verdict = super::eligible(request, &directory(), &rules);
        assert_eq!(verdict, Err(PersonOnly::Tool), "{kind:?}");
    }
}

/// An MCP tool is the person's by its name, though a driver said that it edits.
#[test]
fn an_mcp_tool_is_the_persons_whatever_kind_it_is_said_to_be() {
    for name in ["mcp__x__Edit", "mcp__x"] {
        let call = Call {
            tool_name: name.to_owned(),
            tool_use_id: "t1".to_owned(),
            input: Some(harmless()),
        };
        let acts = crate::sessions::driver::claude::wire::request::acts("Edit", &harmless());
        let request = Judged {
            call: &call,
            kind: Kind::Edit,
            acts: Some(&acts),
            held: Held::Rules,
        };
        for rules in [kinds(&Listed::ALL), rules(&[name]).with_kinds(&Listed::ALL)] {
            let verdict = super::eligible(request, &directory(), &rules);
            assert_eq!(verdict, Err(PersonOnly::Tool), "{name}");
        }
    }
}

/// A name goes on meaning that one tool, with a kind listed beside it or none.
#[test]
fn a_listed_name_never_allows_another_tool_of_its_kind() {
    for named in TOOLS.into_iter().filter(|name| !name.is_empty()) {
        for beside in [&[][..], &[Listed::Fetch]] {
            let rules = rules(&[named]).with_kinds(beside);
            for tool in TOOLS.into_iter().filter(|&tool| tool != named) {
                let allowed = judge(tool, &harmless(), &rules).is_ok();
                let fetches = !beside.is_empty() && kind(tool) == Kind::Fetch;
                assert_eq!(allowed, fetches, "{named} listed, {tool} asked");
            }
        }
    }
}

/// Every check a listed name meets, a kind meets too.
#[test]
fn a_kinds_call_meets_every_other_rule() {
    let all = kinds(&Listed::ALL);
    let judge = |tool, input: Value| judge(tool, &input, &all);
    for (tool, input, why) in [
        ("Bash", json!({"command": "git push"}), PersonOnly::Denied),
        ("Bash", json!({"command": "cat .env"}), PersonOnly::Secret),
        ("Bash", json!({"command": 1}), PersonOnly::NotShown),
        (
            "Write",
            json!({"file_path": "/etc/hosts"}),
            PersonOnly::Outside,
        ),
        (
            "Write",
            json!({"file_path": under(".git/config")}),
            PersonOnly::Outside,
        ),
        ("Edit", json!({"file_path": 3}), PersonOnly::Outside),
        (
            "Read",
            json!({"file_path": under(".env")}),
            PersonOnly::Secret,
        ),
        ("Glob", json!({"pattern": "*.rs"}), PersonOnly::Outside),
        ("AskUserQuestion", json!({}), PersonOnly::Card),
        ("ExitPlanMode", json!({}), PersonOnly::Card),
    ] {
        assert_eq!(judge(tool, input.clone()), Err(why), "{tool} {input}");
    }
    let marked = eligible("Edit", Some(&harmless()), Held::Marked, &directory(), &all);
    assert_eq!(marked, Err(PersonOnly::Marked));
}

/// Allowed by its kind alone, a call must name where it acts; a listed name's need not, as before.
#[test]
fn a_call_that_names_no_place_is_allowed_by_its_name_and_not_by_its_kind() {
    let nothing = json!({"content": "x"});
    for tool in ["Read", "Edit", "MultiEdit", "Write", "NotebookEdit"] {
        let by_kind = kinds(&Listed::ALL);
        assert_eq!(
            judge(tool, &nothing, &by_kind),
            Err(PersonOnly::Unsaid),
            "{tool}"
        );
        let by_name = rules(&[tool]).with_kinds(&Listed::ALL);
        assert_eq!(judge(tool, &nothing, &by_name), Ok(()), "{tool}");
    }
}

/// A call whose driver read nothing of its input is the person's, by its name or its kind.
#[test]
fn a_call_its_driver_did_not_read_is_the_persons() {
    let call = Call {
        tool_name: "Edit".to_owned(),
        tool_use_id: "t1".to_owned(),
        input: Some(harmless()),
    };
    let request = Judged {
        call: &call,
        kind: Kind::Edit,
        acts: None,
        held: Held::Rules,
    };
    for rules in [rules(&["Edit"]), kinds(&Listed::ALL)] {
        let verdict = super::eligible(request, &directory(), &rules);
        assert_eq!(verdict, Err(PersonOnly::NotShown));
    }
}
