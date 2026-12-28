//! oso's fake language server, for tests only (ADR 0138, steps 2 and 3): it reads messages on
//! its standard input with `oso-lsp`'s framing and does what the script named by its first
//! argument says, misbehaviour included. A binary of dev builds only, so it never ships
//! (`just release-safety`). Not `main.rs`, so that cargo does not take its directory for a
//! test.
//!
//! Must not depend on: anything of the client's but `framing`; its replies are written by
//! hand, so a test of the client can check the client.
//!
//! Run as `fake-lsp-server <script.json>`. A message that is not JSON, or a broken stream, ends
//! it with 2; a script it cannot read, with 64.

mod script;

use std::io::{self, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use oso_lsp::framing::{Frame, Reader};

use script::{Action, Script};

/// How long the server waits for a file of the test's: a test that ended leaves none running.
const WAIT_FOR: Duration = Duration::from_secs(60);

fn main() -> ExitCode {
    let Some(path) = std::env::args_os().nth(1) else {
        return ExitCode::from(64);
    };
    let path = Path::new(&path);
    let Ok(text) = std::fs::read_to_string(path) else {
        return ExitCode::from(64);
    };
    let Ok(mut script) = Script::parse(&text) else {
        return ExitCode::from(64);
    };
    if let Some(code) = perform(&script.start(), path) {
        return code;
    }
    let mut reader = Reader::new(io::stdin().lock());
    loop {
        let message = match reader.next_frame() {
            Ok(Some(Frame::Message(body))) => match serde_json::from_slice(&body) {
                Ok(message) => message,
                Err(_) => return ExitCode::from(2),
            },
            Ok(Some(Frame::Dropped { .. })) => continue,
            Ok(None) => return ExitCode::SUCCESS,
            Err(_) => return ExitCode::from(2),
        };
        if let Some(code) = perform(&script.answer(&message), path) {
            return code;
        }
    }
}

/// Carries out `actions`, and gives the code to end with if one ends the server or a write
/// fails. `script` is where the script lies.
fn perform(actions: &[Action], script: &Path) -> Option<ExitCode> {
    let (mut out, mut err) = (io::stdout().lock(), io::stderr().lock());
    for action in actions {
        let written = match action {
            Action::Out(bytes) => out.write_all(bytes).and_then(|()| out.flush()),
            Action::Err(bytes) => err.write_all(bytes).and_then(|()| err.flush()),
            Action::Sleep(ms) => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(())
            }
            Action::WaitFor(file) => {
                let (file, started) = (script.with_file_name(file), Instant::now());
                while !file.exists() {
                    if started.elapsed() > WAIT_FOR {
                        return Some(ExitCode::from(3));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Ok(())
            }
            Action::Exit(code) => return Some(ExitCode::from(u8::try_from(*code).unwrap_or(1))),
        };
        if written.is_err() {
            return Some(ExitCode::from(2));
        }
    }
    None
}
