//! Whatever lines come, in whatever order, the common events of each block and call come in one
//! order, and each is given whole once (ADR 0341).
//!
//! Must not depend on: `app`, threads or a process; these tests drive the pure part only.
//!
//! For a long run: `PROPTEST_CASES=20000 cargo test -p oso --release reader::tests::order`.

use std::collections::{HashMap, HashSet};

use proptest::prelude::*;

use super::*;
use crate::sessions::driver::acp::fuzz_tests;

/// A step of a session: a line made of few names, so that they meet, or any line.
fn step() -> impl Strategy<Value = Vec<u8>> {
    let pick = |from: &'static [&'static str]| prop::sample::select(from);
    let message = prop::option::of(pick(&["a", "b"]));
    let kinds = pick(&["agent_message", "agent_thought", "user_message"]);
    let chunks =
        (any::<bool>(), kinds, message, "[a-z\n]{0,4}").prop_map(|(own_, kind, message, text)| {
            let update = chunk(kind, message, &text);
            if own_ { own(&update) } else { childs(&update) }
        });
    let statuses = pick(&["pending", "in_progress", "completed", "failed", "later"]);
    let calls = (any::<bool>(), pick(&["c", "d", "e"]), statuses).prop_map(|(own_, id, status)| {
        let update = call(id, status, &json!({ "rawInput": { "command": status } }));
        if own_ { own(&update) } else { childs(&update) }
    });
    let inputs = prop::sample::select(vec![json!({ "command": "x" }), json!(["x"]), Value::Null]);
    let asks = (pick(&["c", "d", "e"]), inputs).prop_map(|(id, input)| {
        json!({ "id": id, "method": "session/request_permission", "params": {
            "sessionId": ROOT,
            "toolCall": { "toolCallId": id, "name": "shell", "rawInput": input },
            "options": [{ "optionId": "o", "kind": "allow_once" }],
        }})
    });
    let ends = Just(json!({ "id": 1, "result": { "stopReason": "end_turn" } }));
    prop_oneof![
        4 => chunks.prop_map(|line| line.to_string().into_bytes()),
        4 => calls.prop_map(|line| line.to_string().into_bytes()),
        1 => asks.prop_map(|line| line.to_string().into_bytes()),
        1 => ends.prop_map(|line| line.to_string().into_bytes()),
        2 => fuzz_tests::line(),
    ]
}

proptest! {
    /// Whatever comes: a text block starts, grows, stops and is given whole as what it grew to,
    /// one at a time in a session; a call starts, is given its input, then its result, each once;
    /// and a request is allowed only with its own input.
    #[test]
    fn every_block_and_call_is_given_in_order_and_once(steps in prop::collection::vec(step(), 0..40)) {
        let mut reader = reader();
        reader.send(Sent::Prompt, |_| String::new());
        // By parent: the block under way, its text, and whether it stopped.
        let mut open: HashMap<Option<String>, (String, u64, String, bool)> = HashMap::new();
        let mut numbers = HashSet::new();
        // By parent and id: how much of a call was given.
        let mut calls: HashMap<(Option<String>, String), u8> = HashMap::new();
        for line in &steps {
            let gave = reader.read(line);
            if let Some(Own::Ask(name)) = rest(&gave) {
                prop_assert_eq!(reader.allow(name), None);
            }
            for event in events(&gave) {
                match event {
                    Event::Partial(Partial { message_id, parent, part }) => match part {
                        Part::Start { block: BlockKind::ToolUse(call), .. } => {
                            prop_assert!(!open.contains_key(&parent));
                            prop_assert_eq!(&message_id, &call.id);
                            prop_assert_eq!(calls.insert((parent, call.id), 1), None);
                        }
                        Part::Start { index, .. } => {
                            prop_assert!(numbers.insert(index));
                            let block = (message_id, index, String::new(), false);
                            prop_assert!(open.insert(parent, block).is_none());
                        }
                        Part::Delta { index, text } => {
                            let block = open.get_mut(&parent).expect("a block under way");
                            prop_assert_eq!((&block.0, block.1, block.3), (&message_id, index, false));
                            prop_assert!(!text.is_empty());
                            block.2.push_str(&text);
                        }
                        Part::Stop { index } => {
                            let block = open.get_mut(&parent).expect("a block under way");
                            prop_assert_eq!((&block.0, block.1, block.3), (&message_id, index, false));
                            block.3 = true;
                        }
                        Part::Message | Part::Other => prop_assert!(false),
                    },
                    Event::Message(message) => {
                        prop_assert_eq!(message.blocks.len(), 1);
                        match &message.blocks[0] {
                            Block::ToolUse { call, .. } => {
                                let given = calls.get_mut(&(message.parent, call.id.clone()));
                                prop_assert_eq!(given.map(|given| std::mem::replace(given, 2)), Some(1));
                            }
                            Block::Text(text) | Block::Thinking { text, .. } => {
                                let block = open.remove(&message.parent).expect("a block that stopped");
                                prop_assert_eq!((&block.0, &block.2, block.3), (&message.id, text, true));
                            }
                            Block::Other => prop_assert!(false),
                        }
                    }
                    Event::User { message, .. } => for result in message.results {
                        let given = calls.get_mut(&(message.parent.clone(), result.tool_use_id));
                        prop_assert_eq!(given.map(|given| std::mem::replace(given, 3)), Some(2));
                    },
                    // Its input was all in the request's own line; without it, it is never allowed.
                    Event::Request(request) => {
                        let ask::Request::Asked(asked) = *request else {
                            return Err(TestCaseError::fail("a request that cannot be read"));
                        };
                        let line: Value = serde_json::from_slice(line).expect("a request");
                        let given = &line["params"]["toolCall"]["rawInput"];
                        prop_assert!(reader.request(&asked.request_id).is_some());
                        if let ask::About::Ungiven(_) = asked.about {
                            prop_assert!(!given.is_object());
                            prop_assert_eq!((asked.call.input, asked.input), (None, Value::Null));
                            prop_assert_eq!(reader.allow(&asked.request_id), None);
                        } else {
                            prop_assert_eq!(given, &asked.input);
                            prop_assert_eq!(asked.call.input.as_ref(), Some(&asked.input));
                        }
                    }
                    Event::TurnEnded { .. } => prop_assert!(!open.contains_key(&None)),
                    _ => {}
                }
            }
        }
    }
}
