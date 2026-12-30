//! oso's fake ACP agent, for tests only (ADR 0341, step 5): it speaks the Agent Client Protocol's
//! JSON-RPC on its standard streams, a message a line, as `opencode acp` does, and does what its
//! script says, misbehaviour included. It has no model, reaches no network, starts no process and
//! writes no file, but for the plugin's and `beside`'s in the flow's directory. A binary of dev builds only, so it never ships (`just release-safety`). Not
//! `main.rs`, so that cargo does not take its directory for a test.
//!
//! Must not depend on: oso's reader of the protocol; its lines are written by the script, so a
//! test of the reader can check the reader.
//!
//! Run as `fake-acp-agent SCRIPT.json acp`, exactly; anything else, or a script it cannot read,
//! ends it with 64. `fake-acp-agent plug DIR` plays oso's plugin instead (`plug`), which connects to
//! the socket oso named and to nothing else. A copy of it in a flow's directory is started as opencode itself is,
//! with `--version` or `acp` alone: `beside` says what it does. The end of its input ends it with 0, and a line that is not JSON, or a broken
//! stream, with 2.

mod beside;
#[cfg(unix)]
mod plug;
mod script;

use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use script::{Action, Script};

/// How long a `wait_for` waits: longer than a flow's own waits, so that the flow fails first and
/// says why, and no agent is left behind.
const WAIT_LIMIT: Duration = Duration::from_secs(120);

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if let [alone] = &args[..] {
        return beside::play(alone);
    }
    let [path, command] = &args[..] else {
        return ExitCode::from(64);
    };
    #[cfg(unix)]
    if path == "plug" {
        return match plug::play(command.as_ref()) {
            Ok(()) => ExitCode::SUCCESS,
            Err(why) => {
                let _ = writeln!(io::stderr(), "fake-acp-agent: {why}");
                ExitCode::from(2)
            }
        };
    }
    let script = std::fs::read_to_string(path).map_err(|error| error.to_string());
    let mut script = match script.and_then(|text| Script::parse(&text)) {
        Ok(script) if command == "acp" => script,
        Ok(_) => return ExitCode::from(64),
        Err(why) => {
            let _ = writeln!(io::stderr(), "fake-acp-agent: {why}");
            return ExitCode::from(64);
        }
    };
    let dir = Path::new(path).parent().unwrap_or(Path::new(""));
    serve(&mut script, dir, &mut io::stderr())
}

/// Does what `script`, which is in `dir`, says for each message, with its standard error's lines to
/// `err`.
fn serve(script: &mut Script, dir: &Path, err: &mut dyn Write) -> ExitCode {
    if let Some(code) = perform(&script.start(), dir, err) {
        return code;
    }
    for line in io::stdin().lock().split(b'\n') {
        let message = line
            .ok()
            .and_then(|line| serde_json::from_slice(&line).ok());
        let Some(message) = message else {
            return ExitCode::from(2);
        };
        if let Some(code) = perform(&script.answer(&message), dir, err) {
            return code;
        }
    }
    ExitCode::SUCCESS
}

/// Carries out `actions`, and gives the code to end with if one ends the agent or a write fails.
fn perform(actions: &[Action], dir: &Path, err: &mut dyn Write) -> Option<ExitCode> {
    let mut out = io::stdout().lock();
    for action in actions {
        let written = match action {
            Action::Out(bytes) => out.write_all(bytes).and_then(|()| out.flush()),
            Action::Err(bytes) => err.write_all(bytes).and_then(|()| err.flush()),
            Action::Sleep(ms) => {
                std::thread::sleep(Duration::from_millis(*ms));
                Ok(())
            }
            Action::WaitFor(name) => {
                if !comes(&dir.join(name), WAIT_LIMIT) {
                    let _ = writeln!(err, "fake-acp-agent: no {name}");
                    return Some(ExitCode::from(3));
                }
                Ok(())
            }
            Action::Exit(code) => return Some(ExitCode::from(*code)),
        };
        if written.is_err() {
            return Some(ExitCode::from(2));
        }
    }
    None
}

/// Whether `file` comes within `limit`, while its directory is there.
fn comes(file: &Path, limit: Duration) -> bool {
    let limit = Instant::now() + limit;
    while !file.exists() {
        if Instant::now() > limit || !file.parent().is_some_and(Path::exists) {
            return false;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flow that never writes the file does not hang on it.
    #[test]
    fn a_wait_ends_with_its_file_its_directory_or_its_time() {
        let name = format!("oso-acp-agent-{}-wait", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir(&dir).unwrap();
        assert!(!comes(&dir.join("go"), Duration::from_millis(50)));
        std::fs::write(dir.join("go"), "").unwrap();
        assert!(comes(&dir.join("go"), Duration::ZERO));
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!comes(&dir.join("go"), WAIT_LIMIT));
    }
}
