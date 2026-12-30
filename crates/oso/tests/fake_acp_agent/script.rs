//! The fake agent's script: what it does at its start and for each message it reads, as plain
//! values the I/O loop carries out.
//!
//! Must not depend on: the process's streams; `agent.rs` reads and writes them.
//!
//! A script is a JSON object:
//!
//! ```json
//! {
//!   "log": true,
//!   "start": [{"stderr": "starting"}],
//!   "rules": [
//!     {"method": "initialize", "do": [{"reply": {"protocolVersion": 1}}]},
//!     {"method": "session/prompt", "nth": 1, "do": [
//!       {"notify": {"method": "session/update", "params": {}}},
//!       {"request": {"method": "session/request_permission", "params": {}, "then": [
//!         {"answer": {"result": {"outcome": {"optionId": "once"}}},
//!          "do": [{"reply": {"stopReason": "end_turn"}}]},
//!         {"answer": {}, "do": [{"reply": {"stopReason": "cancelled"}}]}
//!       ]}}
//!     ]},
//!     {"method": "session/cancel", "do": [
//!       {"reply_to": {"method": "session/prompt", "result": {"stopReason": "cancelled"}}}
//!     ]}
//!   ]
//! }
//! ```
//!
//! A rule matches a method, and with `nth` only its nth message, from 1; the first rule that
//! matches is used. A request no rule matches is answered with `Method not found`, a notification
//! with nothing. A rule with no answer among its actions leaves its request open. With
//! `"log": true`, each message read goes to the standard error, `read: <JSON>` a line. The
//! actions:
//!
//! - `reply`: the result of the request the rule is for; `error`: its error;
//! - `reply_to`: `{"method", "result"}`, the result of the oldest request of that method still
//!   open, and nothing when none is;
//! - `notify`: `{"method", "params"}`, a message to the client;
//! - `request`: the same, under an id from 1 up, and `then`: once it is answered, the actions of
//!   the first whose `answer` is part of what came, `reply` still that of the rule's request;
//! - `raw`: these characters as they are, such as half a line;
//! - `oversized`: a well-formed notification of this many bytes, its line's end not counted;
//! - `wait_for`: goes on once a file of this name is beside the script, which the flow writes. With
//!   none after two minutes, or the directory gone, the agent says so and ends with 3;
//! - `sleep_ms`: a pause; `stderr`: a line on the standard error; `exit`: the agent ends with
//!   this code.

use serde_json::{Map, Value, json};

/// One thing the agent does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Writes these bytes to the standard output.
    Out(Vec<u8>),
    /// Writes these bytes to the standard error.
    Err(Vec<u8>),
    /// Waits this many milliseconds.
    Sleep(u64),
    /// Waits until a file of this name is beside the script.
    WaitFor(String),
    /// Ends the agent with this code.
    Exit(u8),
}

/// An action as the script names it, before a message gives it an id.
#[derive(Clone, Debug)]
enum Step {
    Reply(Value),
    Error(Value),
    ReplyTo { method: String, result: Value },
    Notify(Value),
    Request { message: Value, then: Vec<Branch> },
    Raw(String),
    Oversized(usize),
    Sleep(u64),
    WaitFor(String),
    Stderr(String),
    Exit(u8),
}

/// What is done for an answer that holds `answer`.
#[derive(Clone, Debug)]
struct Branch {
    answer: Value,
    steps: Vec<Step>,
}

#[derive(Debug)]
struct Rule {
    method: String,
    nth: Option<usize>,
    steps: Vec<Step>,
}

/// A request of the agent's that waits for its answer.
#[derive(Debug)]
struct Asked {
    id: u64,
    then: Vec<Branch>,
    /// The client's request its rule is for.
    during: Option<Value>,
}

/// A parsed script, and what it has seen and asked.
#[derive(Debug)]
pub struct Script {
    start: Vec<Step>,
    rules: Vec<Rule>,
    log: bool,
    /// The methods of the messages that came, in order.
    seen: Vec<String>,
    /// The client's requests that have no answer yet: their methods and ids, in order.
    open: Vec<(String, Value)>,
    asked: Vec<Asked>,
    last_id: u64,
}

impl Script {
    /// Reads a script.
    ///
    /// # Errors
    ///
    /// What is wrong with it, for the test that wrote it.
    pub fn parse(text: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
        let object = (value.as_object()).ok_or("a script is an object")?;
        only(object, &["log", "start", "rules"])?;
        Ok(Self {
            start: object.get("start").map_or(Ok(Vec::new()), steps)?,
            rules: object.get("rules").map_or(Ok(Vec::new()), |rules| {
                array(rules)?.iter().map(rule).collect()
            })?,
            log: object.get("log") == Some(&Value::Bool(true)),
            seen: Vec::new(),
            open: Vec::new(),
            asked: Vec::new(),
            last_id: 0,
        })
    }

    /// What the agent does as it starts.
    pub fn start(&mut self) -> Vec<Action> {
        let steps = self.start.clone();
        self.run(&steps, None)
    }

    /// What the agent does for `message`, a message it read.
    pub fn answer(&mut self, message: &Value) -> Vec<Action> {
        let mut actions = Vec::new();
        if self.log {
            actions.push(Action::Err(format!("read: {message}\n").into_bytes()));
        }
        let Some(method) = message.get("method").and_then(Value::as_str) else {
            actions.extend(self.answered(message));
            return actions;
        };
        let id = message.get("id").cloned();
        if let Some(id) = &id {
            self.open.push((method.to_owned(), id.clone()));
        }
        self.seen.push(method.to_owned());
        let nth = self.seen.iter().filter(|seen| *seen == method).count();
        let rule = (self.rules.iter())
            .find(|rule| rule.method == method && rule.nth.is_none_or(|which| which == nth));
        let steps = rule.map(|rule| rule.steps.clone()).unwrap_or_else(|| {
            let error = json!({ "code": -32601, "message": format!("Method not found: {method}") });
            (id.iter().map(|_| Step::Error(error.clone()))).collect()
        });
        actions.extend(self.run(&steps, id.as_ref()));
        actions
    }

    /// The client answered a request of the agent's.
    fn answered(&mut self, message: &Value) -> Vec<Action> {
        let id = message.get("id").and_then(Value::as_u64);
        let Some(at) = self.asked.iter().position(|asked| Some(asked.id) == id) else {
            return vec![Action::Err(b"an answer to nothing asked\n".to_vec())];
        };
        let asked = self.asked.remove(at);
        let branch = (asked.then.iter()).find(|branch| holds(message, &branch.answer));
        branch.map_or_else(Vec::new, |branch| {
            self.run(&branch.steps, asked.during.as_ref())
        })
    }

    /// The actions of `steps`, for the client's request `id`, if they are for one.
    fn run(&mut self, steps: &[Step], id: Option<&Value>) -> Vec<Action> {
        let mut actions = Vec::new();
        for step in steps {
            actions.push(match step {
                Step::Reply(result) => self.close(id, "result", result),
                Step::Error(error) => self.close(id, "error", error),
                Step::ReplyTo { method, result } => {
                    let open = self.open.iter().find(|(of, _)| of == method);
                    let Some(id) = open.map(|(_, id)| id.clone()) else {
                        continue;
                    };
                    self.close(Some(&id), "result", result)
                }
                Step::Notify(message) => line(message),
                Step::Request { message, then } => {
                    self.last_id += 1;
                    self.asked.push(Asked {
                        id: self.last_id,
                        then: then.clone(),
                        during: id.cloned(),
                    });
                    let mut message = message.clone();
                    message["id"] = self.last_id.into();
                    line(&message)
                }
                Step::Raw(text) => Action::Out(text.clone().into_bytes()),
                Step::Oversized(bytes) => Action::Out(oversized(*bytes)),
                Step::Sleep(ms) => Action::Sleep(*ms),
                Step::WaitFor(name) => Action::WaitFor(name.clone()),
                Step::Stderr(text) => Action::Err(format!("{text}\n").into_bytes()),
                Step::Exit(code) => Action::Exit(*code),
            });
        }
        actions
    }

    /// Answers the client's request `id` with `value` as its `key`. An answer to a request that
    /// has one, or to a notification, is a mistake of the script's, said on the standard error.
    fn close(&mut self, id: Option<&Value>, key: &str, value: &Value) -> Action {
        let open = (self.open.iter()).position(|(_, open)| Some(open) == id);
        let Some(at) = open else {
            return Action::Err(b"a reply to no open request\n".to_vec());
        };
        let (_, id) = self.open.remove(at);
        let mut message = json!({ "jsonrpc": "2.0", "id": id });
        message[key] = value.clone();
        line(&message)
    }
}

fn line(message: &Value) -> Action {
    Action::Out(format!("{message}\n").into_bytes())
}

/// A notification of `bytes` bytes, spaces after it, and its line's end.
fn oversized(bytes: usize) -> Vec<u8> {
    let mut line = json!({ "jsonrpc": "2.0", "method": "fake/oversized" })
        .to_string()
        .into_bytes();
    line.resize(bytes.max(line.len()), b' ');
    line.push(b'\n');
    line
}

/// Whether `value` holds `part`: an object each of its fields, any other value itself.
fn holds(value: &Value, part: &Value) -> bool {
    match (value, part) {
        (Value::Object(value), Value::Object(part)) => {
            (part.iter()).all(|(key, part)| value.get(key).is_some_and(|value| holds(value, part)))
        }
        _ => value == part,
    }
}

fn rule(rule: &Value) -> Result<Rule, String> {
    let object = rule.as_object().ok_or("a rule is an object")?;
    only(object, &["method", "nth", "do"])?;
    let nth = match object.get("nth") {
        Some(nth) => Some(
            count(nth)
                .filter(|nth| *nth > 0)
                .ok_or("`nth` counts from 1")?,
        ),
        None => None,
    };
    Ok(Rule {
        method: string(object, "method")?,
        nth,
        steps: steps(object.get("do").ok_or("a rule has no `do`")?)?,
    })
}

fn branch(branch: &Value) -> Result<Branch, String> {
    let object = branch.as_object().ok_or("a branch is an object")?;
    only(object, &["answer", "do"])?;
    Ok(Branch {
        answer: (object.get("answer").cloned()).ok_or("a branch has no `answer`")?,
        steps: steps(object.get("do").ok_or("a branch has no `do`")?)?,
    })
}

fn steps(steps: &Value) -> Result<Vec<Step>, String> {
    array(steps)?.iter().map(step).collect()
}

fn step(step: &Value) -> Result<Step, String> {
    let object = step.as_object().filter(|object| object.len() == 1);
    let (name, value) = (object.and_then(|object| object.iter().next()))
        .ok_or("an action is an object of one key")?;
    let text = || (value.as_str().map(str::to_owned)).ok_or(format!("`{name}` is a string"));
    let number = || value.as_u64().ok_or(format!("`{name}` is a count"));
    let object = || value.as_object().ok_or(format!("`{name}` is an object"));
    Ok(match name.as_str() {
        "reply" => Step::Reply(value.clone()),
        "error" => Step::Error(value.clone()),
        "reply_to" => {
            let object = object()?;
            only(object, &["method", "result"])?;
            Step::ReplyTo {
                method: string(object, "method")?,
                result: object.get("result").cloned().unwrap_or_default(),
            }
        }
        "notify" => {
            only(object()?, &["method", "params"])?;
            Step::Notify(message(object()?)?)
        }
        "request" => {
            only(object()?, &["method", "params", "then"])?;
            let then = object()?.get("then");
            Step::Request {
                message: message(object()?)?,
                then: then.map_or(Ok(Vec::new()), |then| {
                    array(then)?.iter().map(branch).collect()
                })?,
            }
        }
        "raw" => Step::Raw(text()?),
        "oversized" => Step::Oversized(count(value).ok_or("`oversized` is a count")?),
        "sleep_ms" => Step::Sleep(number()?),
        "wait_for" => Step::WaitFor(text()?),
        "stderr" => Step::Stderr(text()?),
        "exit" => Step::Exit(u8::try_from(number()?).map_err(|_| "`exit` is a code")?),
        _ => return Err(format!("no action `{name}`")),
    })
}

/// The message with the `method` and `params` of `object`.
fn message(object: &Map<String, Value>) -> Result<Value, String> {
    let params = object.get("params").cloned().unwrap_or_else(|| json!({}));
    Ok(json!({ "jsonrpc": "2.0", "method": string(object, "method")?, "params": params }))
}

/// A key misspelt would otherwise make a script that does less than its test thinks.
fn only(object: &Map<String, Value>, keys: &[&str]) -> Result<(), String> {
    match object.keys().find(|key| !keys.contains(&key.as_str())) {
        Some(key) => Err(format!("no key `{key}` here")),
        None => Ok(()),
    }
}

fn array(value: &Value) -> Result<&Vec<Value>, String> {
    value.as_array().ok_or_else(|| format!("no array: {value}"))
}

fn string(object: &Map<String, Value>, key: &str) -> Result<String, String> {
    let text = object.get(key).and_then(Value::as_str);
    text.map(str::to_owned)
        .ok_or_else(|| format!("no string `{key}`"))
}

fn count(value: &Value) -> Option<usize> {
    value.as_u64().and_then(|count| usize::try_from(count).ok())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{Action, Script};

    fn script(value: &Value) -> Script {
        Script::parse(&value.to_string()).expect("a script")
    }

    /// The messages among `actions`, which must be nothing else.
    fn sent(actions: &[Action]) -> Vec<Value> {
        let sent = actions.iter().map(|action| match action {
            Action::Out(bytes) => {
                assert_eq!(
                    bytes.iter().position(|b| *b == b'\n'),
                    Some(bytes.len() - 1)
                );
                serde_json::from_slice(bytes).expect("a message")
            }
            other => panic!("no message: {other:?}"),
        });
        sent.collect()
    }

    #[test]
    fn the_first_rule_that_matches_is_used() {
        let mut script = script(&json!({ "rules": [
            { "method": "m", "nth": 2, "do": [{ "error": { "code": 1 } }] },
            { "method": "m", "do": [{ "reply": { "a": 1 } }] },
        ]}));
        let mut ask = |id: Value| sent(&script.answer(&json!({ "id": id, "method": "m" })));
        let first = json!({ "jsonrpc": "2.0", "id": "x", "result": { "a": 1 } });
        assert_eq!(ask(json!("x")), [first]);
        assert_eq!(ask(json!(2))[0]["error"]["code"], 1);
        assert_eq!(ask(json!(3))[0]["result"]["a"], 1);
        let other = script.answer(&json!({ "id": 4, "method": "n" }));
        assert_eq!(sent(&other)[0]["error"]["code"], -32601);
        assert_eq!(script.answer(&json!({ "method": "n" })), []);
    }

    #[test]
    fn what_follows_a_request_goes_by_its_answer() {
        let rules = json!({ "rules": [{ "method": "p", "do": [
            { "request": { "method": "ask", "params": { "q": 1 }, "then": [
                { "answer": { "result": { "a": "once" } }, "do": [{ "reply": "ran" }] },
                { "answer": {}, "do": [{ "reply": "not" }] },
            ]}},
        ]}]});
        for (answer, came) in [("once", "ran"), ("no", "not")] {
            let mut script = script(&rules);
            let asked = sent(&script.answer(&json!({ "id": 9, "method": "p" })));
            let ask = json!({ "jsonrpc": "2.0", "id": 1, "method": "ask", "params": { "q": 1 } });
            assert_eq!(asked, [ask]);
            let answer = json!({ "id": 1, "result": { "a": answer, "b": 2 } });
            let end = sent(&script.answer(&answer));
            assert_eq!(
                (&end[0]["id"], &end[0]["result"]),
                (&json!(9), &json!(came))
            );
            // Asked once, answered once.
            assert!(matches!(&script.answer(&answer)[..], [Action::Err(_)]));
        }
    }

    #[test]
    fn a_later_message_can_end_an_open_request() {
        let mut script = script(&json!({ "rules": [
            { "method": "prompt", "do": [] },
            { "method": "cancel", "do": [{ "reply_to": { "method": "prompt", "result": 0 } }] },
        ]}));
        let cancel = json!({ "method": "cancel" });
        assert_eq!(script.answer(&cancel), []);
        assert_eq!(script.answer(&json!({ "id": 5, "method": "prompt" })), []);
        assert_eq!(sent(&script.answer(&cancel))[0]["id"], 5);
        assert_eq!(script.answer(&cancel), []);
    }

    #[test]
    fn a_reply_with_no_open_request_is_said_and_not_sent() {
        let mut script = script(&json!({ "rules": [
            { "method": "m", "do": [{ "reply": 1 }, { "reply": 2 }] },
        ]}));
        assert!(matches!(
            &script.answer(&json!({ "method": "m" }))[..],
            [Action::Err(_), Action::Err(_)]
        ));
        let twice = script.answer(&json!({ "id": 1, "method": "m" }));
        assert!(matches!(&twice[..], [Action::Out(_), Action::Err(_)]));
    }

    #[test]
    fn it_misbehaves_on_cue() {
        let mut script = script(&json!({ "log": true, "start": [
            { "raw": "{\"half" }, { "oversized": 100 }, { "sleep_ms": 5 },
            { "wait_for": "go" },
            { "stderr": "words" }, { "exit": 3 },
        ]}));
        let actions = script.start();
        let [Action::Out(raw), Action::Out(long), rest @ ..] = &actions[..] else {
            panic!("{actions:?}");
        };
        assert_eq!((&raw[..], long.len()), (&b"{\"half"[..], 101));
        assert!(serde_json::from_slice::<Value>(long).is_ok());
        let words = Action::Err(b"words\n".to_vec());
        assert_eq!(
            rest,
            [
                Action::Sleep(5),
                Action::WaitFor("go".into()),
                words,
                Action::Exit(3)
            ]
        );
        let read = Action::Err(b"read: {\"method\":\"m\"}\n".to_vec());
        assert_eq!(script.answer(&json!({ "method": "m" })), [read]);
    }

    #[test]
    fn a_script_that_is_wrong_is_refused() {
        for wrong in [
            json!([]),
            json!({ "rule": [] }),
            json!({ "start": {} }),
            json!({ "start": [{ "hang": true }] }),
            json!({ "start": [{ "raw": "a", "exit": 1 }] }),
            json!({ "start": [{ "exit": 256 }] }),
            json!({ "start": [{ "notify": { "params": {} } }] }),
            json!({ "start": [{ "request": { "method": "m", "than": [] } }] }),
            json!({ "rules": [{ "method": "m" }] }),
            json!({ "rules": [{ "method": "m", "nth": 0, "do": [] }] }),
        ] {
            assert!(Script::parse(&wrong.to_string()).is_err(), "{wrong}");
        }
    }
}
