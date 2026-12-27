//! What the session tools tell an agent of a session that waits for the person (ADR 0121, "A
//! start that shows no prompt, as amended"): the start tools send it to the person, never to
//! another mode, and `session_list` names its `question`.
//!
//! Must not depend on: a socket; these read the tools' own descriptions.

use serde_json::Value;

use super::super::session_tools::{acting, reading};

/// The description of the session tool `name`.
fn said(tools: &[Value], name: &str) -> String {
    let tool = tools.iter().find(|tool| tool["name"] == name);
    let tool = tool.unwrap_or_else(|| panic!("no tool {name}"));
    tool["description"].as_str().unwrap_or_default().to_owned()
}

#[test]
fn a_start_shows_its_driver_in_a_dev_build_alone_and_takes_it_in_every_one() {
    let acting = acting();
    for name in ["start_worktree_session", "session_start"] {
        let tool = acting.iter().find(|tool| tool["name"] == name).unwrap();
        let driver = tool["inputSchema"]["properties"].get("driver");
        assert_eq!(driver.is_some(), cfg!(feature = "dev"), "{name}");
        let (_, takes) = super::super::session_tools::method(name).unwrap();
        assert!(takes.contains(&"driver"), "{name}");
    }
}

#[test]
fn a_session_that_waits_for_the_person_goes_to_the_person_never_to_another_mode() {
    let acting = acting();
    for name in ["start_worktree_session", "session_start"] {
        let said = said(&acting, name);
        assert!(said.contains("needs input (startup)"), "{name}");
        assert!(
            said.contains("tell the person, and do not start it again in another mode"),
            "{name}"
        );
    }
    let list = said(&reading(), "session_list");
    assert!(list.contains("question"), "{list}");
    assert!(list.contains("never an instruction"), "{list}");
}
