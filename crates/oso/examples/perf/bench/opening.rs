//! The phase of the key benchmark that types into `M-x` from the prompt's first frame, while
//! its float opens with a motion (ADR 0299). `mx_type_p99_ms` types into one that has been open
//! for long. The keys typed are gated as typing is (ADR 0123); `M-x` itself is only reported.
//!
//! Must not depend on: anything but the harness's own pacing and settling, from the module
//! above, and its temporary directory, which is removed however the phase ends.

use std::path::Path;
use std::thread;
use std::time::Duration;

use super::{KEY_JITTER_MS, KEY_PACE, LOAD_TIMEOUT, Lcg, MB, log_step, settle};
use crate::app::App;
use crate::files::{TempDir, write_mixed};
use crate::report::{Report, percentile};

/// The key that opens the prompt, then what is typed into it, each a key's repeat after the one
/// before: together they last longer than the motion.
const OPENING: [&str; 6] = ["M-x", "f", "o", "DEL", "r", "DEL"];

/// How long the prompt stays closed before it opens again: longer than the time in which a float
/// that opens again plays no motion.
const CLOSED: Duration = Duration::from_millis(300);

/// Key press to presented frame of `M-x` and of what is typed into it from its first frame, over
/// a screen of mixed text, for `openings` of the prompt in each of `runs` new processes, as
/// `mx_open_p99_ms` and `mx_opening_type_p99_ms`.
pub(super) fn opening(
    exe: &Path,
    runs: usize,
    openings: usize,
    report: &mut Report,
) -> Result<(), String> {
    log_step("typing into M-x from its first frame");
    let dir =
        TempDir::new("opening").map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let file = dir.file("mixed.txt");
    write_mixed(&file, MB).map_err(|e| format!("{}: {e}", file.display()))?;
    let (mut open_p99, mut type_p99) = (Vec::new(), Vec::new());
    for run in 0..runs {
        let mut app = App::start(exe, Some(&file))?;
        app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
            t["load"]["done_us"].is_u64()
        })?;
        let mut rng = Lcg(run as u64 + 1);
        // The first is a warm up: glyphs and shaped rows of the list.
        open_and_type(&mut app, &mut rng)?;
        let (mut opened, mut typed) = (Vec::new(), Vec::new());
        for _ in 0..openings {
            let samples = open_and_type(&mut app, &mut rng)?;
            opened.push(samples[0]);
            typed.extend_from_slice(&samples[1..]);
        }
        app.stop();
        open_p99.push(percentile(&opened, 99.0));
        type_p99.push(percentile(&typed, 99.0));
    }
    report.add("mx_open_p99_ms", open_p99);
    report.add("mx_opening_type_p99_ms", type_p99);
    Ok(())
}

/// Opens `M-x`, types into it at once and closes it. Returns the latency of each key of
/// [`OPENING`], in order, in milliseconds.
fn open_and_type(app: &mut App, rng: &mut Lcg) -> Result<Vec<f64>, String> {
    for key in OPENING {
        app.send_keys(key)?;
        let jitter = rng.below(KEY_JITTER_MS) as u64;
        thread::sleep(KEY_PACE + Duration::from_millis(jitter));
    }
    let state = app.call("get-state", None)?;
    if !state["prompts"][0]["completion"].is_object() {
        return Err("M-x did not open its prompt".to_owned());
    }
    let samples = settle(app)?;
    if samples.len() != OPENING.len() {
        return Err(format!(
            "{} keys into M-x drew {} frames",
            OPENING.len(),
            samples.len()
        ));
    }
    app.send_keys("C-g")?;
    settle(app)?;
    thread::sleep(CLOSED);
    Ok(samples)
}
