//! Tests of what the log of an opencode session's host is told to keep (ADR 0341, step 7.4).
//!
//! Must not depend on: `app`, threads or a host; these tests drive the value only.

use super::Holding;
use crate::sessions::driver::acp::parse;

const HELLO: &str = r#"{"id":1,"method":"initialize","params":{}}"#;
const NEW: &str = r#"{"id":2,"method":"session/new","params":{"cwd":"/w"}}"#;

/// The log's lines, given to `holding` in turn.
#[derive(Default)]
struct Log {
    holding: Holding,
    last: u64,
}

impl Log {
    fn oso(&mut self, line: &str) -> u64 {
        self.last += 1;
        self.holding.wrote(self.last, line.as_bytes());
        self.last
    }

    fn opencode(&mut self, line: &str) -> u64 {
        self.last += 1;
        self.holding.read(self.last, &parse(line.as_bytes()));
        self.last
    }
}

fn answer(id: u64) -> String {
    format!(r#"{{"id":{id},"result":{{}}}}"#)
}

fn prompt(id: u64) -> String {
    let text = r#"[{"type":"text","text":"hello"}]"#;
    format!(
        r#"{{"id":{id},"method":"session/prompt","params":{{"sessionId":"s","prompt":{text}}}}}"#
    )
}

fn ask(id: u64) -> String {
    let options = r#"[{"optionId":"once","kind":"allow_once","name":"Allow"}]"#;
    let call = format!(r#"{{"toolCallId":"c{id}","title":"ls","kind":"execute"}}"#);
    let params = format!(r#"{{"sessionId":"s","toolCall":{call},"options":{options}}}"#);
    format!(r#"{{"id":{id},"method":"session/request_permission","params":{params}}}"#)
}

fn child(name: &str, status: &str) -> String {
    let ids = format!(r#""rootSessionId":"s","childSessionId":"{name}","parentSessionId":"s""#);
    let params = format!(r#"{{{ids},"type":"status","status":"{status}"}}"#);
    format!(r#"{{"method":"opencode/session/child_update","params":{params}}}"#)
}

/// A session open: lines 1 to 4.
fn open() -> Log {
    let mut log = Log::default();
    log.oso(HELLO);
    log.opencode(&answer(1));
    log.oso(NEW);
    log.opencode(&answer(2));
    log
}

/// The start's requests and their answers are held, and the floor is where it was over.
#[test]
fn the_start_is_held() {
    let log = open();
    assert_eq!(log.holding.pins(), [1, 2, 3, 4]);
    assert_eq!(log.holding.floor(), 4);
}

/// The floor is at each prompt, and does not go when its answer comes.
#[test]
fn the_floor_is_at_the_last_prompt() {
    let mut log = open();
    let first = log.oso(&prompt(3));
    assert_eq!(log.holding.floor(), first);
    log.opencode(&answer(3));
    assert_eq!(log.holding.floor(), first);
    let second = log.oso(&prompt(4));
    assert_eq!(log.holding.floor(), second);
}

/// The last prompt, its first cancel and its answer are held until the next.
#[test]
fn the_last_prompt_is_held_with_its_cancel_and_answer() {
    let cancel = r#"{"method":"session/cancel","params":{"sessionId":"s"}}"#;
    let mut log = open();
    log.oso(cancel);
    assert_eq!(log.holding.pins(), [1, 2, 3, 4], "no turn runs");
    let first = log.oso(&prompt(3));
    let cancelled = log.oso(cancel);
    log.oso(cancel);
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, first, cancelled]);
    let answered = log.opencode(&answer(3));
    let held = [1, 2, 3, 4, first, cancelled, answered];
    assert_eq!(log.holding.pins(), held);
    log.oso(cancel);
    assert_eq!(log.holding.pins(), held, "its turn is over");
    let second = log.oso(&prompt(4));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, second]);
}

/// A request is held until it is answered or withdrawn.
#[test]
fn an_open_request_is_held() {
    let mut log = open();
    let turn = log.oso(&prompt(3));
    let answered = log.opencode(&ask(0));
    let withdrawn = log.opencode(&ask(1));
    let open = log.opencode(&ask(2));
    assert!(
        [answered, withdrawn, open]
            .iter()
            .all(|seq| log.holding.pins().contains(seq))
    );
    log.oso(r#"{"id":0,"result":{"outcome":{"outcome":"selected","optionId":"once"}}}"#);
    log.opencode(r#"{"method":"$/cancel_request","params":{"requestId":1}}"#);
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn, open]);
}

/// A subagent is held while it runs, by its last word.
#[test]
fn a_running_subagent_is_held() {
    let mut log = open();
    log.opencode(&child("a", "running"));
    let last = log.opencode(&child("a", "running"));
    let other = log.opencode(&child("b", "running"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, last, other]);
    log.opencode(&child("a", "completed"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, other]);
}

fn set(id: u64) -> String {
    let params = r#"{"sessionId":"s","configId":"model","value":"m"}"#;
    format!(r#"{{"id":{id},"method":"session/set_config_option","params":{params}}}"#)
}

fn update(kind: &str, list: &str) -> String {
    let update = format!(r#"{{"sessionUpdate":"{kind}","{list}":[]}}"#);
    format!(r#"{{"method":"session/update","params":{{"sessionId":"s","update":{update}}}}}"#)
}

/// A set is held until its answer, and then with it, as the last options; one refused is let go.
#[test]
fn a_set_is_held_with_its_answer() {
    let mut log = open();
    let said = log.opencode(&update("config_option_update", "configOptions"));
    let commands = log.opencode(&update("available_commands_update", "availableCommands"));
    let first = log.oso(&set(3));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, said, commands, first]);
    let answered = log.opencode(&answer(3));
    let held = [1, 2, 3, 4, commands, first, answered];
    assert_eq!(log.holding.pins(), held);
    log.oso(&set(4));
    log.opencode(r#"{"id":4,"error":{"code":-32602,"message":"no"}}"#);
    assert_eq!(log.holding.pins(), held);
    let said = log.opencode(&update("config_option_update", "configOptions"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, commands, said]);
}

fn steer(id: u64) -> String {
    let text = r#"[{"type":"text","text":"wait"}]"#;
    format!(
        r#"{{"id":{id},"method":"_session/steering","params":{{"sessionId":"s","prompt":{text}}}}}"#
    )
}

fn steered(id: u64, outcome: &str) -> String {
    format!(r#"{{"id":{id},"result":{{"outcome":"{outcome}"}}}}"#)
}

fn reply(message: &str) -> String {
    let content = r#"{"type":"text","text":"x"}"#;
    let update = format!(
        r#"{{"sessionUpdate":"agent_message_chunk","messageId":"{message}","content":{content}}}"#
    );
    format!(r#"{{"method":"session/update","params":{{"sessionId":"s","update":{update}}}}}"#)
}

/// A message sent into a turn is held with its answer until a new message reads it; one that no turn took is
/// let go, and the next takes the place of the last.
#[test]
fn a_message_sent_into_a_turn_is_held_until_it_is_read() {
    let mut log = open();
    let turn = log.oso(&prompt(3));
    log.opencode(&reply("m1"));
    let first = log.oso(&steer(4));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn, first]);
    let joined = log.opencode(&steered(4, "injected"));
    log.opencode(&reply("m1"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn, first, joined]);
    let second = log.oso(&steer(5));
    let also = log.opencode(&steered(5, "injected"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn, second, also]);
    log.opencode(&reply("m2"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn]);
    log.oso(&steer(6));
    log.opencode(&steered(6, "promptRequired"));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn]);
}

/// An empty prompt is of the last one's turn: it is not held, and that one stays so.
#[test]
fn an_empty_prompt_is_not_held() {
    let mut log = open();
    let turn = log.oso(&prompt(3));
    let answered = log.opencode(&answer(3));
    log.oso(
        r#"{"id":1000000004,"method":"session/prompt","params":{"sessionId":"s","prompt":[]}}"#,
    );
    log.opencode(&answer(1_000_000_004));
    assert_eq!(log.holding.pins(), [1, 2, 3, 4, turn, answered]);
    assert_eq!(log.holding.floor(), turn);
}

/// Every kind of line held at once: a step that adds one is to change this number, with the host's limit in
/// sight.
#[test]
fn the_most_held_is_61_of_the_hosts_64() {
    let mut log = open();
    log.opencode(&update("available_commands_update", "availableCommands"));
    log.oso(&set(3));
    log.opencode(&answer(3));
    log.oso(&set(4));
    log.oso(&prompt(5));
    for id in 0..200 {
        log.opencode(&ask(id));
        log.opencode(&child(&format!("c{id}"), "running"));
    }
    log.oso(r#"{"method":"session/cancel","params":{"sessionId":"s"}}"#);
    log.oso(&steer(6));
    log.opencode(&steered(6, "injected"));
    log.opencode(&answer(5));
    assert_eq!(log.holding.pins().len(), 61);
    assert_eq!(super::MAX_HELD, 61);
    assert_eq!(oso_session_host::limits::MAX_PINS, 64);
}

/// However many ask and run, the host can pin them all.
#[test]
fn never_more_than_the_host_pins() {
    let mut log = open();
    for id in 0..200 {
        log.opencode(&ask(id));
        log.opencode(&child(&format!("c{id}"), "running"));
    }
    log.oso(&prompt(3));
    log.oso(r#"{"method":"session/cancel","params":{"sessionId":"s"}}"#);
    log.opencode(&answer(3));
    assert!(log.holding.pins().len() <= super::MAX_HELD);
}
