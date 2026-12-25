//! How the reader opens a conversation there is already (ADR 0341, step 7.1).
//!
//! Must not depend on: `app`, threads or a process.

use serde_json::{Value, json};

use super::{CHILD, ROOT, give, reader};
use crate::sessions::driver::acp::connection::Sent;
use crate::sessions::driver::acp::handshake;
use crate::sessions::driver::opencode::begin::Why;
use crate::sessions::driver::opencode::reader::{Own, Reader, Start, Told};

/// A reader that resumes, its `initialize` answered, and the line it then writes.
fn greeted() -> (Reader, Value) {
    let mut reader = reader();
    let hello = |id| handshake::initialize(id, "1", None);
    let (id, _) = reader.send(Sent::Initialize, hello).unwrap();
    let gave = give(
        &mut reader,
        &json!({ "id": id, "result": {
            "protocolVersion": 1, "agentInfo": { "name": "OpenCode", "version": "2.6.7" } } }),
    );
    assert_eq!(gave.reply.len(), 1, "{gave:?}");
    let line = serde_json::from_str(&gave.reply[0]).unwrap();
    (reader, line)
}

/// It asks for that conversation and no new one, and sends no message of its own.
#[test]
fn a_resume_opens_its_conversation_and_writes_nothing_more() {
    let (mut reader, line) = greeted();
    assert_eq!(line["method"], "session/resume");
    assert_eq!(line["params"]["sessionId"], ROOT);
    assert_eq!(line["params"]["cwd"], "/work");
    assert_eq!(reader.word(true), None);
    assert!(!reader.takes_messages(), "it is not open");
    let gave = give(&mut reader, &json!({ "id": line["id"], "result": {} }));
    assert_eq!(gave.reply, Vec::<String>::new());
    assert!(reader.takes_messages());
    let sent: Value = serde_json::from_str(&reader.message("go on").unwrap()).unwrap();
    assert_eq!(sent["params"]["sessionId"], ROOT);
}

/// An answer that names another conversation opens nothing, and leaves the session its own: a record of
/// the other would have the next resume open that one.
#[test]
fn a_resume_takes_no_other_conversation() {
    let (mut reader, line) = greeted();
    reader.word(true);
    let gave = give(
        &mut reader,
        &json!({ "id": line["id"], "result": { "sessionId": CHILD } }),
    );
    let failed = Told::Own(Own::Start(Start::Failed(Why::Unread)));
    assert!(gave.told.contains(&failed), "{gave:?}");
    let events = (gave.told.iter()).filter(|told| matches!(told, Told::Event(_)));
    assert_eq!(events.count(), 0, "it is not ready: {gave:?}");
    assert_eq!(reader.session.as_deref(), Some(ROOT));
    assert!(!reader.takes_messages());
}
