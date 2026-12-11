//! The phase of the key benchmark that pages through CJK text: screens of ideographs paged
//! through once, as text never shown, then from the top again, as text the screen has shown
//! before. Each page's renderer work is reported from the frames' counts (`frame_work`): the
//! scene's time, the rows shaped, reused and restored from the store of rows shown before
//! (ADR 0274), the glyphs rasterized and the bytes uploaded.
//! Reported only: nothing here is gated.
//!
//! Must not depend on: anything but the harness's own pacing, from the module above, and the
//! files it writes.

use std::io::Write as _;
use std::path::Path;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::Value;

use super::{FRAME_TIMEOUT, LOAD_TIMEOUT, Lcg, SETTLE_TIMEOUT, Scale, log_step, us_to_ms};
use crate::app::App;
use crate::files::TempDir;
use crate::report::{Report, percentile};

/// The file's lines, each of [`PER_LINE`] ideographs: more than the pages paged through show.
const LINES: usize = 6000;
const PER_LINE: usize = 60;

/// The ideographs the text draws from, from U+4E00: so the first pass rasterizes glyphs for
/// many pages, as real text does.
const POOL: usize = 4000;

/// The numbers of each pass.
const PER_PASS: usize = 7;

/// Between pages: long enough that a page's frames, those that rasterize the glyphs left over
/// by the budget too, are done before the next key.
const PAGE_PACE: Duration = Duration::from_millis(250);

/// One pass's keys and frames.
#[derive(Default)]
struct Pass {
    latencies: Vec<f64>,
    /// Each frame's `frame_work`: the scene's microseconds, rows shaped, reused and restored,
    /// glyphs rasterized and bytes uploaded.
    frames: Vec<[f64; 6]>,
}

impl Pass {
    fn take(&mut self, timings: &Value) {
        let samples = timings["key_latency_us"].as_array().map(Vec::as_slice);
        (self.latencies).extend(samples.unwrap_or_default().iter().filter_map(us_to_ms));
        let frames = timings["frame_work"].as_array().map(Vec::as_slice);
        for frame in frames.unwrap_or_default() {
            let numbers: Vec<f64> = (frame.as_array().into_iter().flatten())
                .map(|value| value.as_u64().unwrap_or(0) as f64)
                .collect();
            let mut work = [0.0; 6];
            match numbers[..] {
                // A build from before the store counts no rows restored.
                [scene, shaped, reused, glyphs, bytes] => {
                    work = [scene, shaped, reused, 0.0, glyphs, bytes];
                }
                _ => work.iter_mut().zip(numbers).for_each(|(into, n)| *into = n),
            }
            self.frames.push(work);
        }
    }

    /// Over `pages` pages: the key p99 in milliseconds, then per page the scene's
    /// milliseconds, rows shaped, reused and restored, glyphs rasterized and KiB uploaded.
    fn numbers(&self, pages: usize) -> [f64; PER_PASS] {
        let sum = |index: usize| self.frames.iter().map(|work| work[index]).sum::<f64>();
        let per_page = |index: usize| sum(index) / pages.max(1) as f64;
        [
            percentile(&self.latencies, 99.0),
            per_page(0) / 1000.0,
            per_page(1),
            per_page(2),
            per_page(3),
            per_page(4),
            per_page(5) / 1024.0,
        ]
    }
}

/// Paging down through CJK text for the first time, as `cjk_page_first_*`, and again from the
/// top, as `cjk_page_back_*`: each pass's key p99, and per page the scene's time, the rows
/// shaped, reused and restored, the glyphs rasterized and the KiB uploaded. In two new processes
/// at most.
pub(super) fn cjk_page(exe: &Path, scale: &Scale, report: &mut Report) -> Result<(), String> {
    log_step("paging through CJK text, then again");
    let dir = TempDir::new("cjk-page")
        .map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let path = dir.file("cjk.txt");
    write_cjk(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let pages = (scale.keys / 8).max(2);
    let mut numbers: [Vec<f64>; 2 * PER_PASS] = Default::default();
    for _ in 0..scale.key_runs.min(2) {
        let mut app = App::start(exe, Some(&path))?;
        let measured = both_passes(&mut app, pages);
        app.stop();
        for (numbers, number) in numbers.iter_mut().zip(measured?) {
            numbers.push(number);
        }
    }
    let names = [
        "cjk_page_first_p99_ms",
        "cjk_page_first_scene_ms",
        "cjk_page_first_rows_shaped",
        "cjk_page_first_rows_reused",
        "cjk_page_first_rows_restored",
        "cjk_page_first_glyphs",
        "cjk_page_first_kib",
        "cjk_page_back_p99_ms",
        "cjk_page_back_scene_ms",
        "cjk_page_back_rows_shaped",
        "cjk_page_back_rows_reused",
        "cjk_page_back_rows_restored",
        "cjk_page_back_glyphs",
        "cjk_page_back_kib",
    ];
    for (name, numbers) in names.into_iter().zip(numbers) {
        report.add(name, numbers);
    }
    Ok(())
}

/// One process's numbers, in the order [`cjk_page`] names them.
fn both_passes(app: &mut App, pages: usize) -> Result<[f64; 2 * PER_PASS], String> {
    app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
        t["load"]["done_us"].is_u64()
    })?;
    app.wait_until_judged(FRAME_TIMEOUT)?;
    // The first screen's frames are not the first pass's.
    thread::sleep(PAGE_PACE);
    app.timings()?;
    let first = paged(app, pages)?;
    if cursor(app)? == 0 {
        return Err("C-v did not move the cursor".to_owned());
    }
    app.send_keys("M-<")?;
    if cursor(app)? != 0 {
        return Err("M-< did not go to the top".to_owned());
    }
    thread::sleep(PAGE_PACE);
    app.timings()?;
    let back = paged(app, pages)?;
    let mut numbers = [0.0; 2 * PER_PASS];
    numbers[..PER_PASS].copy_from_slice(&first.numbers(pages));
    numbers[PER_PASS..].copy_from_slice(&back.numbers(pages));
    Ok(numbers)
}

/// Sends `pages` `C-v`s, one every [`PAGE_PACE`], and gathers their keys and frames until no
/// key waits for one and the frames after have come.
fn paged(app: &mut App, pages: usize) -> Result<Pass, String> {
    let mut pass = Pass::default();
    let mut rng = Lcg(pages as u64);
    for _ in 0..pages {
        app.send_keys("C-v")?;
        thread::sleep(PAGE_PACE + Duration::from_millis(rng.below(16) as u64));
        pass.take(&app.timings()?);
    }
    let started = Instant::now();
    loop {
        let timings = app.timings()?;
        pass.take(&timings);
        if timings["dropped_keys"] != 0 {
            return Err(format!("samples were dropped: {}", timings["dropped_keys"]));
        }
        if timings["keys_waiting"] == 0 {
            break;
        }
        if started.elapsed() > SETTLE_TIMEOUT {
            return Err(format!(
                "{} keys got no frame in {SETTLE_TIMEOUT:?}; is the window hidden?",
                timings["keys_waiting"]
            ));
        }
        thread::sleep(PAGE_PACE);
    }
    if pass.latencies.len() < pages {
        return Err(format!(
            "{} of {pages} pages drew a frame; is the window hidden?",
            pass.latencies.len()
        ));
    }
    Ok(pass)
}

/// The cursor's byte offset.
fn cursor(app: &mut App) -> Result<u64, String> {
    let state = app.call("get-state", None)?;
    (state["cursor"]["offset"].as_u64()).ok_or("no cursor in get-state".to_owned())
}

/// [`LINES`] lines of ideographs drawn from [`POOL`] of them, with a comma every 20 and a full
/// stop at the end.
fn write_cjk(path: &Path) -> std::io::Result<()> {
    let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut rng = Lcg(5);
    let mut line = String::new();
    for _ in 0..LINES {
        line.clear();
        for k in 0..PER_LINE {
            if k % 20 == 19 {
                line.push('、');
            }
            let at = 0x4E00 + u32::try_from(rng.below(POOL)).unwrap_or(0);
            line.push(char::from_u32(at).unwrap_or('字'));
        }
        line.push('。');
        writeln!(out, "{line}")?;
    }
    out.flush()
}
