//! oso's plugin as the fake agent has it (ADR 0341, step 6.6): it reads oso's configuration from
//! `OPENCODE_CONFIG_CONTENT` as opencode does, connects to the socket named there, and says that
//! its hook stands, until the flow has it go.
//!
//! Must not depend on: oso's reader of the plugin's lines; its line is written here.
//!
//! In the directory it is given: the configuration goes to `config.json`; it waits for the file
//! `plug` before it connects, and closes once `unplug` is there; what oso answers goes to
//! `plugged`. Meanwhile it says the lines of `say-1`, `say-2` and so on, each once it is there, and
//! what oso tells it goes to `told`. While the file `again` is there, a connection that closed is made again,
//! to the same path, as the real plugin's is, until its opencode has gone. Each time it says first that the
//! conversations of the file `running`, a JSON list, are at work.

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
    let socket = options["socket"].as_str().unwrap_or_default();
    let (opencode, mut next) = (std::os::unix::process::parent_id(), 1);
    let limit = Instant::now() + LIMIT;
    let mut played = once(dir, socket, &options["hook"], &mut next);
    while dir.join("again").exists() && !dir.join("unplug").exists() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(100));
        if std::os::unix::process::parent_id() != opencode {
            return Ok(());
        }
        played = once(dir, socket, &options["hook"], &mut next);
    }
    played
}

/// One connection, to its end.
fn once(dir: &Path, socket: &str, hook: &serde_json::Value, next: &mut usize) -> io::Result<()> {
    let mut oso = connect(socket)?;
    let here = std::env::current_dir()?;
    let running = std::fs::read_to_string(dir.join("running")).unwrap_or_else(|_| "[]".to_owned());
    let running: serde_json::Value = serde_json::from_str(&running)?;
    let hello =
        serde_json::json!({ "oso": 1, "hook": hook, "directory": here, "running": running });
    writeln!(oso, "{hello}")?;
    let mut heard = BufReader::new(oso.try_clone()?);
    oso.set_read_timeout(Some(Duration::from_millis(500)))?;
    let mut line = String::new();
    // A plugin that is taken hears nothing: the wait ends with the timeout. One refused is closed.
    let taken = !matches!(heard.read_line(&mut line), Ok(0));
    std::fs::write(dir.join("plugged"), format!("{taken} {line}"))?;
    talk(dir, &mut oso, &mut heard, next)
}

/// Says what the flow has it say, and notes what oso does, until it is to go.
fn talk(
    dir: &Path,
    oso: &mut ControlStream,
    heard: &mut impl BufRead,
    next: &mut usize,
) -> io::Result<()> {
    oso.set_read_timeout(Some(Duration::from_millis(50)))?;
    let limit = Instant::now() + LIMIT;
    let mut told = String::new();
    while !dir.join("unplug").exists() {
        if Instant::now() > limit || !dir.exists() {
            return Err(io::Error::other("no unplug"));
        }
        if let Ok(lines) = std::fs::read_to_string(dir.join(format!("say-{next}"))) {
            oso.write_all(lines.as_bytes())?;
            *next += 1;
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
