//! The benchmark harness (ADR 0025, ADR 0046): starts the app, drives it over
//! the control socket, reads back its timings and compares the results with a
//! baseline. Run it through `just perf`, `just perf-compare` and
//! `just build-time`.
//!
//! Must not depend on: winit or the renderer; it sees the app only from
//! outside, through its process and the control socket. It runs the core
//! text structures itself only to time edits without a window.

// A tool that reports to stdout and stderr, not editor code (ADR 0038).
#![expect(clippy::disallowed_macros, reason = "the harness prints its results")]

mod app;
mod bench;
mod build_time;
mod compare;
mod files;
mod process;
mod report;

use std::path::Path;
use std::process::ExitCode;

const USAGE: &str = "\
usage:
  perf run --oso PATH [--out FILE] [--quick] [--only lsp|cjk_page|first_colour|moving|opening|composer]
           [--hertz N] [--halved]
  perf compare BASE NEW [--summary FILE]
  perf build-time [--runs N] [--out FILE]

run         benchmarks the app at PATH, an optimized build with the dev feature;
            --only lsp runs only the phase with a language server attached,
            --only cjk_page only the paging through CJK text,
            --only first_colour only the first screen with colour of large files,
            --only moving only the typing beside a picture that moves, on a display that
            refreshes N times a second (60), --halved with a quarter of its pixels,
            --only opening only the typing into M-x as its float opens,
            --only composer only the typing into a session's composer as it shows
compare     compares two results; a missing BASE passes with a note
build-time  times the incremental dev build of the tip crate, from the
            workspace root; it edits one source file and puts it back, so it
            refuses to run if that file has changes, and do not edit it meanwhile";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("run") => run(&args[1..]),
        Some("compare") => compare_results(&args[1..]),
        Some("build-time") => time_build(&args[1..]),
        _ => Err(USAGE.to_owned()),
    };
    match result {
        Ok(code) => code,
        Err(message) => {
            eprintln!("perf: {message}");
            ExitCode::from(2)
        }
    }
}

/// The value after `name` in `args`.
fn option<'a>(args: &'a [String], name: &str) -> Result<Option<&'a str>, String> {
    let Some(index) = args.iter().position(|arg| arg == name) else {
        return Ok(None);
    };
    let value = args.get(index + 1);
    value
        .map(|value| Some(value.as_str()))
        .ok_or_else(|| format!("{name} needs a value"))
}

fn write_out(report: &report::Report, out: Option<&str>) -> Result<(), String> {
    println!("{}", report.table());
    if let Some(out) = out {
        let out = Path::new(out);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(out, report.to_json()).map_err(|e| format!("{}: {e}", out.display()))?;
        println!("wrote {}", out.display());
    }
    Ok(())
}

fn run(args: &[String]) -> Result<ExitCode, String> {
    let exe = option(args, "--oso")?.ok_or("run needs --oso PATH")?;
    let exe = std::path::absolute(exe).map_err(|e| format!("{exe}: {e}"))?;
    let mut scale = if args.iter().any(|arg| arg == "--quick") {
        bench::Scale::QUICK
    } else {
        bench::Scale::FULL
    };
    scale.halved = args.iter().any(|arg| arg == "--halved");
    if let Some(hertz) = option(args, "--hertz")? {
        scale.hertz = hertz
            .parse()
            .map_err(|_| format!("not a number: {hertz}"))?;
    }
    let report = match option(args, "--only")? {
        None => bench::run_all(&exe, &scale)?,
        Some(phase) => bench::run_only(&exe, &scale, phase)?,
    };
    write_out(&report, option(args, "--out")?)?;
    Ok(ExitCode::SUCCESS)
}

fn compare_results(args: &[String]) -> Result<ExitCode, String> {
    let (Some(base), Some(new)) = (args.first(), args.get(1)) else {
        return Err("compare needs BASE and NEW".into());
    };
    let new = report::Report::read(Path::new(new))?;
    let base = match std::fs::read_to_string(base) {
        Ok(json) => report::Baseline::parse(&json).map_err(|e| format!("{base}: {e}"))?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => report::Baseline::None,
        Err(e) => return Err(format!("{base}: {e}")),
    };
    let comparison = compare::compare(&base, &new);
    let markdown = comparison.markdown(&new);
    println!("{markdown}");
    if let Some(summary) = option(args, "--summary")? {
        std::fs::write(summary, &markdown).map_err(|e| format!("{summary}: {e}"))?;
    }
    Ok(if comparison.failed() {
        ExitCode::FAILURE
    } else {
        ExitCode::SUCCESS
    })
}

fn time_build(args: &[String]) -> Result<ExitCode, String> {
    let runs = match option(args, "--runs")? {
        Some(runs) => runs.parse().map_err(|_| format!("not a number: {runs}"))?,
        None => build_time::RUNS,
    };
    let report = build_time::run(runs)?;
    write_out(&report, option(args, "--out")?)?;
    Ok(ExitCode::SUCCESS)
}
