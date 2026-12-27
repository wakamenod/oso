//! The phase of the key benchmark that types beside a picture that moves (ADR 0357, step 2): a
//! made-up device in the other window, its frames as large as an iPhone's and drawn at every
//! second refresh, against the same window with a frame that stays. Run with `--only moving`: its
//! numbers decide whether the live picture is built so, and gate nothing yet.
//!
//! Must not depend on: anything but the harness's own pacing and settling, from the module
//! above, and its temporary directory, which is removed however the phase ends.

use std::ops::RangeInclusive;
use std::path::Path;
use std::thread;
use std::time::Duration;

use serde_json::json;

use super::{
    FRAME_TIMEOUT, LOAD_TIMEOUT, Lcg, MB, Scale, TYPING_KEYS, has_frame, log_step, settle, typing,
};
use crate::app::App;
use crate::files::{TempDir, write_mixed};
use crate::report::{Report, percentile};

/// An iPhone 17's screen, in pixels: 12.8 MB a frame.
const SIZE: (u32, u32) = (1206, 2622);

/// How long the frames are counted with no key typed.
const COUNTED: Duration = Duration::from_secs(1);

/// The frames the picture makes a second.
const MADE: u32 = 60;

/// How far the frames counted may be from the pace, in percent: the count's own ends, and a
/// refresh missed here and there. Fewer would flatter the keys, and more is not the rule.
const MARGIN: u64 = 10;

/// The most frames drawn in that time beside a picture that stays: the echo area's, at the most.
const STILL: u64 = 2;

/// Key press to presented frame of typing on a screen of mixed text, in new processes, beside a frame that stays and beside one that moves, in turn:
/// `beside_still_type_p99_ms`, `beside_moving_type_p99_ms`, the longest of each as `…_max_ms`,
/// and the moving picture's `moving_frames_per_s`.
pub(super) fn moving(exe: &Path, scale: &Scale, report: &mut Report) -> Result<(), String> {
    log_step("typing beside a picture that moves");
    let dir =
        TempDir::new("moving").map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let file = dir.file("mixed.txt");
    write_mixed(&file, MB).map_err(|e| format!("{}: {e}", file.display()))?;
    let mut measured: [Vec<f64>; 5] = Default::default();
    for run in 0..scale.key_runs {
        // Whichever is first finds the Mac colder: they take turns.
        let first = run % 2 == 1;
        for moves in [first, !first] {
            let [p99, max, frames] = beside(exe, &file, moves, (scale, run))?;
            let at = usize::from(moves);
            measured[at].push(p99);
            measured[2 + at].push(max);
            if moves {
                measured[4].push(frames);
            }
        }
    }
    let names = [
        "beside_still_type_p99_ms",
        "beside_moving_type_p99_ms",
        "beside_still_type_max_ms",
        "beside_moving_type_max_ms",
        "moving_frames_per_s",
    ];
    for (name, runs) in names.into_iter().zip(measured) {
        report.add(name, runs);
    }
    Ok(())
}

/// One process: the p99 and the longest of `count` keys, and the frames a second with none typed.
fn beside(
    exe: &Path,
    file: &Path,
    moves: bool,
    (scale, run): (&Scale, usize),
) -> Result<[f64; 3], String> {
    let mut app = App::start(exe, Some(file))?;
    // The picture's buffers are the window's GPU's. A small file may be loaded before it is there.
    app.wait_until("first frame", FRAME_TIMEOUT, has_frame)?;
    app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
        t["load"]["done_us"].is_u64()
    })?;
    let by = if scale.halved { 2 } else { 1 };
    let (width, height) = (SIZE.0 / by, SIZE.1 / by);
    let picture = json!({ "width": width, "height": height, "moves": moves });
    app.call("moving-picture", Some(picture))?;
    thread::sleep(COUNTED);
    settle(&mut app)?;
    let before = frames(&mut app)?;
    thread::sleep(COUNTED);
    let drawn = frames(&mut app)?.saturating_sub(before);
    let pace = if moves { pace(scale.hertz) } else { 0..=STILL };
    if !pace.contains(&drawn) {
        return Err(format!(
            "{drawn} frames a second beside a picture, moving: {moves}, and not {pace:?}; is the \
             window hidden, or the display not of {} Hz?",
            scale.hertz
        ));
    }
    app.only_in_front();
    let samples = typing(&mut app, &TYPING_KEYS, scale.keys, &mut Lcg(run as u64 + 1))?;
    app.stop();
    let longest = samples.iter().copied().fold(0.0, f64::max);
    Ok([percentile(&samples, 99.0), longest, drawn as f64])
}

/// The frames a second a moving picture draws on a display of `hertz`: one at every second
/// refresh, and no more than are made.
fn pace(hertz: u32) -> RangeInclusive<u64> {
    let pace = u64::from((hertz / 2).min(MADE));
    pace * (100 - MARGIN) / 100..=(pace * (100 + MARGIN)).div_ceil(100)
}

fn frames(app: &mut App) -> Result<u64, String> {
    (app.timings()?["frames"].as_u64()).ok_or_else(|| "no frames in take-timings".to_owned())
}
