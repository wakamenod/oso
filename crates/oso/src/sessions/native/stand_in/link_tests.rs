//! The rules of who answers a request whose path is a link (ADR 0186, "Links").
//!
//! Must not depend on: the app or the file system; where a link leads is given.

use serde_json::{Value, json};

use super::tests::{all, directory, under};
use super::{Held, Judged, PersonOnly};
use crate::channel::protocol::permission::Call;
use crate::sessions::driver::claude::wire::{request::acts, tools::kind};
use crate::sessions::driver::event::ask::{Leads, Target};
use crate::sessions::native::asks::RequestId;

/// Whether an `Edit` of a file of the worker's own whose path leads as `leads` says is answerable, and what
/// its listing has as `input` and `leads_to`.
fn linked(leads: Leads) -> (Result<(), PersonOnly>, [Value; 2]) {
    let file = under("a.rs");
    let input = json!({ "file_path": file, "old_string": "a", "new_string": "b" });
    let call = Call {
        tool_name: "Edit".to_owned(),
        tool_use_id: "t1".to_owned(),
        input: Some(input.clone()),
    };
    let mut acts = acts("Edit", &input);
    acts.leads = vec![(file, leads)];
    let request = Judged {
        call: &call,
        kind: kind("Edit"),
        acts: Some(&acts),
        held: Held::Rules,
    };
    let (directory, rules) = (directory(), all());
    let listed = super::listing(RequestId::default(), request, 0, &directory, &rules);
    let verdict = super::eligible(request, &directory, &rules);
    assert_eq!(listed["answerable"], verdict.is_ok());
    (
        verdict,
        ["input", "leads_to"].map(|field| listed[field].clone()),
    )
}

/// A link is judged by where it leads too: out of the worker's directory, or into `.git`, only the person
/// allows, and the orchestrator is told where; one to a secret is listed with neither its input nor its target.
#[test]
fn a_link_that_leads_out_is_the_persons_to_allow() {
    let to = |path: &str, below: Option<&str>| Target {
        path: path.to_owned(),
        below: below.map(str::to_owned),
        project: below.map(str::to_owned),
    };
    let ours = to("/w/src/b.rs", Some("src/b.rs"));
    for leads in [Leads::To(ours.clone()), Leads::Nowhere(ours)] {
        let (verdict, [input, leads_to]) = linked(leads);
        assert_eq!(verdict, Ok(()));
        assert!(input.is_object());
        assert_eq!(leads_to, json!({ under("a.rs"): "/w/src/b.rs" }));
    }
    let hook = to("/w/.git/hooks/x", Some(".git/hooks/x"));
    for out in [to("/out/plan.md", None), hook] {
        for leads in [Leads::To(out.clone()), Leads::Nowhere(out.clone())] {
            let (verdict, [input, leads_to]) = linked(leads);
            assert_eq!(verdict, Err(PersonOnly::LeadsOutside));
            assert!(input.is_object());
            assert_eq!(leads_to, json!({ under("a.rs"): out.path }));
        }
    }
    let (verdict, [_, leads_to]) = linked(Leads::Unknown);
    assert_eq!(verdict, Err(PersonOnly::Unlooked));
    assert_eq!(leads_to, json!({ under("a.rs"): null }));
    for secret in [to("/home/.ssh/id_rsa", None), to("/w/.env", Some(".env"))] {
        let (verdict, withheld) = linked(Leads::To(secret));
        assert_eq!(verdict, Err(PersonOnly::Secret));
        assert_eq!(withheld, [Value::Null, Value::Null]);
    }
}
