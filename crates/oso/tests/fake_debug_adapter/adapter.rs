//! oso's fake debug adapter, for tests only (ADR 0371): it reads requests on its standard input with
//! `oso-lsp`'s framing and answers as an adapter with a small program would, but where the script named
//! by its first argument says otherwise, misbehaviour included. It debugs nothing and starts nothing. A
//! binary of dev builds only, so it never ships (`just release-safety`).
//!
//! Must not depend on: the client it tests; its messages are written by hand, so a test of the client can check
//! the client.
//!
//! Run as `fake-debug-adapter <script.json>`, it speaks over its standard streams, and with
//! `--client-addr=unix:<path>` after the script over the connection that it makes there. A script it cannot read ends it with 64, a broken stream
//! with 2, and the end of its input with 0. A script is a list of rules:
//!
//! ```json
//! [{"on": "launch", "do": [{"event": "initialized"}, {"sleep_ms": 50}, {"reply": null}]},
//!  {"on": "disconnect", "do": []}]
//! ```
//!
//! The first rule for a request's command is used; with `"nth"`, only for the nth of them, from 1. An
//! empty `do` is no answer, ever. `"on": "start"` is done before the first request, and `"on": "end"`
//! at the end of the input, in place of ending. `"on": "connect"` is done before it connects. The actions:
//!
//! - `reply`: the answer's body; `fail`: no, with these words;
//! - `event`: the name of one, with `body` beside it, `times` times;
//! - `request`: asks the client for this command; `raw`: these characters as they are;
//! - `stderr` and `stdout`: this line there, the second only beside a connection; `sleep_ms`: a pause; `exit`: ends with this code.
//!
//! Each message it reads is a line on its standard error: `asked <command> <arguments>`, or `answered
//! <command> <success>` for the answer to a request of its own.

use std::io::{self, Read, Write};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use oso_lsp::framing::{Frame, Reader, encode};
use serde_json::{Value, json};

fn main() -> ExitCode {
    let script = std::env::args_os()
        .nth(1)
        .and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str::<Vec<Value>>(&text).ok());
    let Some(script) = script else {
        return ExitCode::from(64);
    };
    let mut fake = Fake {
        script,
        seen: Vec::new(),
        seq: 0,
        out: Box::new(io::stdout()),
    };
    let socket = std::env::args().nth(2);
    let path = socket
        .as_deref()
        .map(|argument| argument.strip_prefix("--client-addr=unix:"));
    let served = match path {
        None => fake.serve(io::stdin()),
        Some(Some(path)) => fake.serve_at(path),
        Some(None) => return ExitCode::from(64),
    };
    match served {
        Ok(code) => code,
        Err(_) => ExitCode::from(2),
    }
}

struct Fake {
    script: Vec<Value>,
    /// The commands read so far.
    seen: Vec<String>,
    seq: i64,
    /// Where its messages go.
    out: Box<dyn Write>,
}

impl Fake {
    #[cfg(unix)]
    #[expect(
        clippy::disallowed_types,
        reason = "it plays the program at the other end"
    )]
    fn serve_at(&mut self, path: &str) -> io::Result<ExitCode> {
        if let Some(code) = self.perform("connect", &Value::Null, &json!([]))? {
            return Ok(code);
        }
        let line = std::os::unix::net::UnixStream::connect(path)?;
        self.out = Box::new(line.try_clone()?);
        self.serve(line)
    }

    #[cfg(not(unix))]
    fn serve_at(&mut self, _path: &str) -> io::Result<ExitCode> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn serve(&mut self, input: impl Read) -> io::Result<ExitCode> {
        if let Some(code) = self.perform("start", &Value::Null, &json!([]))? {
            return Ok(code);
        }
        let mut reader = Reader::new(input);
        loop {
            let body = match reader.next_frame() {
                Ok(Some(Frame::Message(body))) => body,
                Ok(Some(Frame::Dropped { .. })) => continue,
                Ok(None) => {
                    let ends = json!([{"exit": 0}]);
                    if let Some(code) = self.perform("end", &Value::Null, &ends)? {
                        return Ok(code);
                    }
                    // Stays, as an adapter that does not notice.
                    thread::sleep(Duration::from_secs(60));
                    return Ok(ExitCode::from(3));
                }
                Err(_) => return Ok(ExitCode::from(2)),
            };
            let message: Value = serde_json::from_slice(&body)?;
            let command = message["command"].as_str().unwrap_or_default().to_owned();
            if message["type"] == "response" {
                writeln!(io::stderr(), "answered {command} {}", message["success"])?;
                continue;
            }
            writeln!(io::stderr(), "asked {command} {}", message["arguments"])?;
            let usual = usual(&command, &message["arguments"]);
            if let Some(code) = self.perform(&command, &message["seq"], &usual)? {
                return Ok(code);
            }
        }
    }

    /// Does what the script says for `command`, or else `usual`. Gives the code to end with, if one of
    /// the actions ends it.
    fn perform(
        &mut self,
        command: &str,
        seq: &Value,
        usual: &Value,
    ) -> io::Result<Option<ExitCode>> {
        self.seen.push(command.to_owned());
        let nth = self.seen.iter().filter(|seen| *seen == command).count();
        let rule = self.script.iter().find(|rule| {
            rule["on"] == command && rule["nth"].as_u64().is_none_or(|want| want == nth as u64)
        });
        let actions = rule.map_or(usual, |rule| &rule["do"]).clone();
        for action in actions.as_array().into_iter().flatten() {
            if let Some(code) = action["exit"].as_u64() {
                return Ok(Some(ExitCode::from(u8::try_from(code).unwrap_or(1))));
            }
            self.act(command, seq, action)?;
        }
        Ok(None)
    }

    fn act(&mut self, command: &str, seq: &Value, action: &Value) -> io::Result<()> {
        if let Some(ms) = action["sleep_ms"].as_u64() {
            thread::sleep(Duration::from_millis(ms));
        } else if let Some(line) = action["stderr"].as_str() {
            writeln!(io::stderr(), "{line}")?;
        } else if let Some(raw) = action["raw"].as_str() {
            self.out.write_all(raw.as_bytes())?;
            self.out.flush()?;
        } else if let Some(line) = action["stdout"].as_str() {
            writeln!(io::stdout(), "{line}")?;
        } else if let Some(event) = action["event"].as_str() {
            for _ in 0..action["times"].as_u64().unwrap_or(1) {
                self.send(json!({"type": "event", "event": event, "body": action["body"]}))?;
            }
        } else if let Some(asked) = action["request"].as_str() {
            self.send(json!({"type": "request", "command": asked, "arguments": {}}))?;
        } else {
            let failed = action["fail"].as_str();
            self.send(json!({
                "type": "response",
                "request_seq": seq,
                "command": command,
                "success": failed.is_none(),
                "message": failed,
                "body": action["reply"],
            }))?;
        }
        Ok(())
    }

    fn send(&mut self, mut message: Value) -> io::Result<()> {
        self.seq += 1;
        message["seq"] = json!(self.seq);
        self.out
            .write_all(&encode(message.to_string().as_bytes()))?;
        self.out.flush()
    }
}

/// What a well-behaved adapter does for `command`: its program runs until it is ended.
fn usual(command: &str, arguments: &Value) -> Value {
    match command {
        "initialize" => json!([{"reply": {"supportsConfigurationDoneRequest": true}}]),
        "launch" => json!([{"reply": null}, {"event": "initialized"}]),
        "setBreakpoints" => {
            let placed: Vec<Value> = (arguments["breakpoints"].as_array().into_iter().flatten())
                .map(|asked| json!({"verified": true, "line": asked["line"]}))
                .collect();
            json!([{"reply": {"breakpoints": placed}}])
        }
        "threads" => json!([{"reply": {"threads": [{"id": 1, "name": "main"}]}}]),
        "pause" => json!([
            {"reply": null},
            {"event": "stopped", "body": {"reason": "pause", "threadId": 1}}
        ]),
        "disconnect" => json!([{"reply": null}, {"exit": 0}]),
        _ => json!([{"reply": null}]),
    }
}
