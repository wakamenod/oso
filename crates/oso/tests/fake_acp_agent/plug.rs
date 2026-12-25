//! oso's plugin as the fake agent has it (ADR 0341, step 6.6): it reads oso's configuration from
//! `OPENCODE_CONFIG_CONTENT` as opencode does, connects to the socket named there, and says that
//! its hook stands, until the flow has it go.
//!
//! Must not depend on: oso's reader of the plugin's lines; its line is written here.
//!
//! In the directory it is given: the configuration goes to `config.json`; it waits for the file
//! `plug` before it connects, and closes once `unplug` is there; what oso answers goes to
//! `plugged`. Meanwhile it says the lines of `say-1`, `say-2` and so on, each once it is there, and
//! what oso tells it goes to `told`.

use std::io::{self, BufRead, BufReader, Write};
use std::path::Path;
use std::time::{Duration, Instant};

use oso_platform::control::{ControlDir, ControlStream, Socket};

/// How long it waits for a file: longer than any flow does.
const LIMIT: Duration = Duration::from_secs(300);

/// Plays the plugin with its files in `dir`.
pub fn play(dir: &Path) -> io::Result<()> {
    let config = std::env::var("OPENCODE_CONFIG_CONTENT").map_err(io::Error::other)?;
    let part = dir.join("config.part");
    std::fs::write(&part, &config)?;
    std::fs::rename(&part, dir.join("config.json"))?;
    let config: serde_json::Value = serde_json::from_str(&config)?;
    let options = &config["plugins"][0]["options"];
    wait_for(&dir.join("plug"))?;
    let mut oso = connect(options["socket"].as_str().unwrap_or_default())?;
    let here = std::env::current_dir()?;
    let hello =
        serde_json::json!({ "oso": 1, "hook": options["hook"], "directory": here, "running": [] });
    writeln!(oso, "{hello}")?;
    let mut heard = BufReader::new(oso.try_clone()?);
    oso.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut line = String::new();
    // A plugin that is taken hears nothing: the wait ends with the timeout. One refused is closed.
    let taken = !matches!(heard.read_line(&mut line), Ok(0));
    std::fs::write(dir.join("plugged"), format!("{taken} {line}"))?;
    talk(dir, &mut oso, &mut heard)
}

/// Says what the flow has it say, and notes what oso does, until it is to go.
fn talk(dir: &Path, oso: &mut ControlStream, heard: &mut impl BufRead) -> io::Result<()> {
    oso.set_read_timeout(Some(Duration::from_millis(50)))?;
    let limit = Instant::now() + LIMIT;
    let (mut next, mut told) = (1, String::new());
    while !dir.join("unplug").exists() {
        if Instant::now() > limit || !dir.exists() {
            return Err(io::Error::other("no unplug"));
        }
        if let Ok(lines) = std::fs::read_to_string(dir.join(format!("say-{next}"))) {
            oso.write_all(lines.as_bytes())?;
            next += 1;
        }
        match heard.read_line(&mut told) {
            Ok(0) => return Ok(()),
            Ok(_) => std::fs::write(dir.join("told"), &told)?,
            // Nothing for now; half a line stays in `told`.
            Err(_) => {}
        }
    }
    Ok(())
}

/// Connects to oso's `socket`, `DIR/PID-session.sock`.
fn connect(socket: &str) -> io::Result<ControlStream> {
    let named = socket.rsplit_once('/').and_then(|(dir, file)| {
        let pid = file.strip_suffix("-session.sock")?.parse().ok()?;
        Some((dir, pid))
    });
    let (dir, pid) = named.ok_or_else(|| io::Error::other("the socket named is not oso's"))?;
    Ok((ControlDir::at(dir)?.connect(Socket::Session, Some(pid))?).1)
}

/// Waits for `path`, up to [`LIMIT`] and while its directory is there: no flow that failed leaves
/// this process behind.
fn wait_for(path: &Path) -> io::Result<()> {
    let limit = Instant::now() + LIMIT;
    while !path.exists() {
        if Instant::now() > limit || !path.parent().is_some_and(Path::exists) {
            return Err(io::Error::other(format!("no {}", path.display())));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}
