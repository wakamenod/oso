//! The phase of the key benchmark on a buffer folded to its headings (ADR 0229): 100,000
//! headings, each body a fold, moved through with keys that scroll and step over folds, typed
//! in, and every fold shown at once, without wrap and then wrapped, each in a new process.
//! Moving and typing are held to the keys' budget on a real GPU, and are compared with the
//! baseline only once runs on `main` have set their thresholds; folding and unfolding the
//! buffer are reported only.
//!
//! Must not depend on: anything but the harness's own pacing and settling, from the module
//! above, and the files it writes.

use std::path::Path;
use std::time::Instant;

use serde_json::{Value, json};

use super::{LOAD_TIMEOUT, Lcg, TYPING_KEYS, log_step, paced_keys, settle, typing};
use crate::app::App;
use crate::files::TempDir;
use crate::report::{Report, percentile};

/// The headings, as ADR 0229 sets them.
const HEADINGS: usize = 100_000;

/// The display lines one `next-line` goes down on the way to the middle heading.
const STEP: usize = 10_000;

/// The folds one `fold` request makes: a few requests fold the buffer.
const BATCH: usize = 20_000;

/// Moving through the folded headings: display lines over the folds, screens, and both ends.
/// They balance out, and each moves.
const FOLD_KEYS: [&str; 8] = ["C-n", "C-n", "C-v", "C-p", "M-v", "C-n", "M->", "M-<"];

/// A heading and its body; the body, from the end of the heading's line to the end of its
/// last line, is the fold, as Org's is.
fn heading(index: usize) -> (String, String) {
    (
        format!("* Heading {index:06}"),
        "\nSome text of the heading's body, on a line of its own.\nAnd a second line.".to_owned(),
    )
}

/// The file's text, and each fold's range.
fn text() -> (String, Vec<[usize; 2]>) {
    let mut text = String::new();
    let mut folds = Vec::with_capacity(HEADINGS);
    for index in 0..HEADINGS {
        let (title, body) = heading(index);
        text.push_str(&title);
        let start = text.len();
        text.push_str(&body);
        folds.push([start, text.len()]);
        text.push('\n');
    }
    (text, folds)
}

/// Moving and typing in a buffer folded to its headings, as `fold_keys_p99_ms` and
/// `fold_type_p99_ms`, then wrapped, as `fold_wrap_*`; and the time to fold the buffer and to
/// show it all again, from the requests to their answers, as `fold_all_ms`,
/// `fold_unfold_ms` and their `fold_wrap_*`.
pub(super) fn folds(
    exe: &Path,
    runs: usize,
    count: usize,
    report: &mut Report,
) -> Result<(), String> {
    log_step("keys in a buffer folded to its headings, then wrapped");
    let dir =
        TempDir::new("folds").map_err(|e| format!("cannot create a temporary directory: {e}"))?;
    let path = dir.file("headings.txt");
    let (text, folds) = text();
    std::fs::write(&path, &text).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut numbers: [Vec<f64>; 8] = Default::default();
    for run in 0..runs {
        let mut rng = Lcg(run as u64 + 1);
        for (wrapped, numbers) in [false, true].into_iter().zip(numbers.chunks_mut(4)) {
            let mut app = App::start(exe, Some(&path))?;
            let measured = folded_run(&mut app, &folds, wrapped, count, &mut rng);
            app.stop();
            for (numbers, number) in numbers.iter_mut().zip(measured?) {
                numbers.push(number);
            }
        }
    }
    let names = [
        "fold_keys_p99_ms",
        "fold_type_p99_ms",
        "fold_all_ms",
        "fold_unfold_ms",
        "fold_wrap_keys_p99_ms",
        "fold_wrap_type_p99_ms",
        "fold_wrap_all_ms",
        "fold_wrap_unfold_ms",
    ];
    for (name, numbers) in names.into_iter().zip(numbers) {
        report.add(name, numbers);
    }
    Ok(())
}

/// One process's numbers, in the order [`folds`] names them: the p99 of `count` keys and of
/// `count` typed keys, and the time to fold the buffer and to show it again, in milliseconds.
fn folded_run(
    app: &mut App,
    folds: &[[usize; 2]],
    wrapped: bool,
    count: usize,
    rng: &mut Lcg,
) -> Result<[f64; 4], String> {
    app.wait_until("loaded file", LOAD_TIMEOUT, |t| {
        t["load"]["done_us"].is_u64()
    })?;
    if wrapped {
        app.call(
            "run-command",
            Some(json!({ "name": "toggle-truncate-lines" })),
        )?;
        let state = app.call("get-state", None)?;
        if state["buffer"]["wrapped"] != true {
            return Err("the buffer should wrap".into());
        }
    }
    settle(app)?;
    let started = Instant::now();
    let mut folded = 0;
    for batch in folds.chunks(BATCH) {
        let answer = app.call("fold", Some(json!({ "ranges": batch })))?;
        folded += answer["folded"].as_u64().unwrap_or_default();
    }
    let fold_ms = started.elapsed().as_secs_f64() * 1000.0;
    settle(app)?;
    if folded != folds.len() as u64 {
        return Err(format!("{folded} of {} ranges folded", folds.len()));
    }
    paced_keys(app, &FOLD_KEYS, FOLD_KEYS.len() * 2, rng)?;
    let keys = paced_keys(app, &FOLD_KEYS, count, rng)?;
    middle_heading(app)?;
    let typed = typing(app, &TYPING_KEYS, count, rng)?;
    let state = app.call("get-state", None)?;
    if state["folds"]["shown"].as_array().is_none_or(Vec::is_empty) {
        return Err("the keys should leave the folds folded".into());
    }
    let bytes = state["buffer"]["bytes"].as_u64().unwrap_or_default();
    let started = Instant::now();
    let shown = app.call("unfold", Some(json!({ "start": 0, "end": bytes })))?;
    let unfold_ms = started.elapsed().as_secs_f64() * 1000.0;
    settle(app)?;
    if shown["unfolded"] != true || !no_folds(&app.call("get-state", None)?) {
        return Err("unfolding the buffer should show every fold".into());
    }
    Ok([
        percentile(&keys, 99.0),
        percentile(&typed, 99.0),
        fold_ms,
        unfold_ms,
    ])
}

/// The start of the middle heading, a display line of its own: typing there edits before
/// half the folds. Fails unless the cursor is there, on its buffer line.
fn middle_heading(app: &mut App) -> Result<(), String> {
    app.send_keys("M-<")?;
    // `run-command` takes a count of at most 10,000.
    for _ in 0..HEADINGS / 2 / STEP {
        let params = json!({ "name": "next-line", "arg": STEP });
        app.call("run-command", Some(params))?;
    }
    settle(app)?;
    let state = app.call("get-state", None)?;
    let (row, column) = (&state["cursor"]["row"], &state["cursor"]["column"]);
    let line = HEADINGS / 2 * 3;
    if *row != line || *column != 0 {
        return Err(format!(
            "next-line should go to line {line} over the folds: {row}:{column}"
        ));
    }
    Ok(())
}

fn no_folds(state: &Value) -> bool {
    state["folds"]["shown"]
        .as_array()
        .is_some_and(Vec::is_empty)
}
