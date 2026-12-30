//! The phase of the key benchmark that types into a native session's composer from its first frame,
//! as the person shows it again (ADR 0308, "Called and put away, as amended"). What is typed is gated
//! as typing is (ADR 0123).
//!
//! Must not depend on: anything but the harness's own pacing and settling, from the module above,
//! and its temporary directory, which is removed however the phase ends.
//!
//! - The session gets no message, so no `claude` starts: the configured one is a script that would do
//!   nothing.
//! - The key that shows the composer leaves no sample: it is handled before the app carries out what it
//!   asks, and only that asks for the frame.
//! - A window of mixed text is beside it, so that each frame has a screen's worth to draw.
//! - Unix only, as its project is in the record of trusted ones.

use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::lsp::{record_line, utf8};
use super::{KEY_JITTER_MS, KEY_PACE, LOAD_TIMEOUT, Lcg, MB, log_step, settle};
use crate::app::App;
use crate::files::{TempDir, write_mixed};
use crate::report::{Report, percentile};

/// The key that shows the composer, then what is typed into it, each a key's repeat after the one
/// before. They leave the composer empty.
const SHOWING: [&str; 7] = ["a", "f", "o", "DEL", "DEL", "r", "DEL"];

/// The project's directory, by whose name the mode line has it.
const PROJECT: &str = "proj-composer";

/// How long the composer stays hidden before it shows again: longer than the time in which one that
/// shows again has no light round it.
const HIDDEN: Duration = Duration::from_millis(250);

/// How often a process shows it, at most: 102 keys typed, the fewest showings with which one slow key
/// is not yet their p99.
const SHOWINGS: usize = 17;

/// How long the project may take to be found, and the session to show its composer.
const WITHIN: Duration = Duration::from_secs(30);

/// Key press to presented frame of what is typed into the composer from its first frame, for `showings`
/// of it, [`SHOWINGS`] at most, in each of `runs` new processes, as `composer_showing_type_p99_ms`. A
/// build whose `C-g` does not hide it measures nothing.
pub(super) fn composer(
    exe: &Path,
    runs: usize,
    showings: usize,
    report: &mut Report,
) -> Result<(), String> {
    log_step("typing into a composer from its first frame");
    let dir = TempDir::new("composer")
        .map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let root = dir.file(PROJECT);
    repository(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let root = std::fs::canonicalize(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let file = root.join("mixed.txt");
    write_mixed(&file, MB).map_err(|e| format!("{}: {e}", file.display()))?;
    let config = configuration(&dir)?;
    let record = record_line(&root)?;
    let files: [(&str, &[u8]); 1] = [("trusted-projects", record.as_bytes())];
    let mut type_p99 = Vec::new();
    for run in 0..runs {
        let mut app = App::start_with_files(exe, Some(&file), Some(&config), &files)?;
        app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
            t["load"]["done_us"].is_u64()
        })?;
        wait_for_trust(&mut app)?;
        app.send_keys("C-x 3")?;
        app.call("run-command", Some(json!({ "name": "claude" })))?;
        wait_for_composer(&mut app)?;
        app.send_keys("C-g")?;
        settle(&mut app)?;
        if in_composer(&app.call("get-state", None)?) {
            app.stop();
            log_step("skipped: C-g does not hide the composer in this build");
            return Ok(());
        }
        thread::sleep(HIDDEN);
        let mut rng = Lcg(run as u64 + 1);
        // The first is a warm up.
        show_and_type(&mut app, &mut rng)?;
        let mut typed = Vec::new();
        for _ in 0..showings.min(SHOWINGS) {
            typed.extend(show_and_type(&mut app, &mut rng)?);
        }
        app.stop();
        type_p99.push(percentile(&typed, 99.0));
    }
    report.add("composer_showing_type_p99_ms", type_p99);
    Ok(())
}

/// Makes `root` an empty repository, with no more than git needs to list its worktrees. While a session
/// runs, oso asks for that listing, and one that fails may have it draw meanwhile, which keys wait for.
fn repository(root: &Path) -> std::io::Result<()> {
    let git = root.join(".git");
    for directory in ["objects", "refs"] {
        std::fs::create_dir_all(git.join(directory))?;
    }
    std::fs::write(git.join("HEAD"), "ref: refs/heads/main\n")
}

/// Writes a configuration whose `claude` is a script that reads its input and says nothing, and
/// gives its path.
fn configuration(dir: &TempDir) -> Result<std::path::PathBuf, String> {
    let fake = dir.file("fake-claude");
    let wrote = std::fs::write(&fake, "#!/bin/sh\nexec cat > /dev/null\n");
    wrote.map_err(|e| format!("{}: {e}", fake.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o700))
            .map_err(|e| format!("{}: {e}", fake.display()))?;
    }
    let config = dir.file("config.toml");
    let text = format!(
        "[sessions]\nclaude = {:?}\nmode = \"native\"\n",
        utf8(&fake)?
    );
    std::fs::write(&config, text).map_err(|e| format!("{}: {e}", config.display()))?;
    Ok(config)
}

/// Whether the keys go to a session's composer.
fn in_composer(state: &Value) -> bool {
    let windows = state["windows"].as_array();
    (windows.into_iter().flatten())
        .any(|window| window["selected"] == true && window["docked"]["slot"] == "composer")
}

/// Waits until the mode line names the file's project as a trusted one. A session started before the
/// project is found runs in a terminal, which has no composer (ADR 0165).
fn wait_for_trust(app: &mut App) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let state = app.call("get-state", None)?;
        let modeline = state["modeline"].as_str().unwrap_or_default();
        if modeline.contains(PROJECT) && !modeline.contains("restricted") {
            return Ok(());
        }
        if started.elapsed() > WITHIN {
            return Err(format!("no trusted project within {WITHIN:?}: {modeline}"));
        }
        thread::sleep(KEY_PACE);
    }
}

/// Waits until the session runs and the keys go to its composer.
fn wait_for_composer(app: &mut App) -> Result<(), String> {
    let started = Instant::now();
    loop {
        let state = app.call("get-state", None)?;
        // It is listed once it has started.
        let listed = state["sessions"]["sessions"].as_array();
        if in_composer(&state) && listed.is_some_and(|sessions| !sessions.is_empty()) {
            return Ok(());
        }
        if started.elapsed() > WITHIN {
            return Err(format!("no composer within {WITHIN:?}: {}", state["echo"]));
        }
        thread::sleep(KEY_PACE);
    }
}

/// Shows the composer, types into it at once and hides it. Returns the latency of each key
/// typed, those of [`SHOWING`] after the first, in milliseconds.
fn show_and_type(app: &mut App, rng: &mut Lcg) -> Result<Vec<f64>, String> {
    for key in SHOWING {
        app.send_keys(key)?;
        let jitter = rng.below(KEY_JITTER_MS) as u64;
        thread::sleep(KEY_PACE + Duration::from_millis(jitter));
    }
    let state = app.call("get-state", None)?;
    if !in_composer(&state) || state["buffer"]["bytes"] != 0 {
        return Err(format!(
            "the composer did not show, or did not take what was typed: {} of {} bytes, {}",
            state["buffer"]["name"], state["buffer"]["bytes"], state["echo"]
        ));
    }
    let samples = settle(app)?;
    if samples.len() != SHOWING.len() - 1 {
        return Err(format!(
            "{} keys typed into the composer left {} samples",
            SHOWING.len() - 1,
            samples.len()
        ));
    }
    app.send_keys("C-g")?;
    settle(app)?;
    thread::sleep(HIDDEN);
    Ok(samples)
}
