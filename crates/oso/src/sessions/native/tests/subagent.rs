//! Whose call a call is: a subagent's by its message's parent, and the task by the call that started it.
//!
//! Must not depend on: `app`, threads or a process; the recorded session has a subagent.

use super::*;
use crate::sessions::native::request::Subagent;

#[test]
fn a_subagents_call_is_told_by_its_parent_and_the_task_by_the_parents_call() {
    let rows = recorded();
    let calls = (rows.rows().iter()).flat_map(|row| match &row.kind {
        Kind::Tools(tools) => tools.iter().map(|tool| (row.depth, tool)).collect(),
        _ => Vec::new(),
    });
    let mut its = 0;
    for (depth, call) in calls {
        let subagent = rows.subagent_of(call);
        assert_eq!(subagent.is_some(), depth > 0, "{}", call.id);
        if let Some(subagent) = subagent {
            assert_eq!(subagent.task.as_deref(), Some("Count lines in notes.txt"));
            its += 1;
        }
    }
    assert!(its > 0);
}

/// Where the call that started it is not here, or starts no agent, only that there is one is known.
#[test]
fn a_task_no_agents_call_has_is_not_said() {
    let mut rows = Rows::new(PathBuf::from("/w"));
    let call = |id: &str, name: &str, parent: &str| {
        format!(
            r#"{{"type":"assistant","parent_tool_use_id":{parent},"message":{{"id":"m-{id}","content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{{"command":"ls","description":"List"}}}}]}}}}"#
        )
    };
    read(&mut rows, &call("a", "Bash", "null"));
    read(&mut rows, &call("b", "Bash", r#""gone""#));
    read(&mut rows, &call("c", "Bash", r#""a""#));
    let of = |id: &str| rows.subagent_of(rows.call(id).unwrap());
    assert_eq!(of("a"), None);
    assert_eq!(of("b"), Some(Subagent::default()));
    assert_eq!(of("c"), Some(Subagent::default()));
}
