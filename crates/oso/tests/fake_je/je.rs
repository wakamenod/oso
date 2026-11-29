//! oso's fake `je`, for tests only (ADR 0191): it answers `-V`, `config template_dir`, `info`,
//! `test`, `contests` and `prepare` as the competitive programming CLI does, but fetches nothing and asks no judge. A
//! binary of dev builds only, so it never ships (`just release-safety`). Not `main.rs`, so that
//! cargo does not take its directory for a test.
//!
//! Must not depend on: oso's jejeje client; its answers are written by hand, so a test of the
//! client can check the client.
//!
//! It starts a solution and its sleeper through the platform's process module, as every
//! program in the workspace does, both in fake-je's process group.
//!
//! - `test --command CMD --tle SECONDS` runs `CMD`, split on spaces as `je` splits it, on each
//!   `test/*.in` of the current directory in order, and compares what it wrote with the `.out`
//!   beside it, word by word: `NAME: AC (Nms)`, `WA` with the `Input`, `Expected` and `Actual`
//!   blocks, `TLE`, `RE`, or `SKIP` for an input with no `.out`; then `All N tests passed!` or
//!   `P / N passed`. The verdicts are coloured with SGR escapes whatever `NO_COLOR` says, as
//!   `je`'s are.
//! - A `fake-je.txt` in the current directory changes `test`: `flood BYTES` writes that many
//!   bytes of lines before the samples, and `hang` starts a child that sleeps in its process
//!   group and then sleeps itself, never ending, so that a test can see the whole group end.
//! - `contests --limit N JUDGE` lists at most `N` made-up contests of `JUDGE`, a header line
//!   first, as `je` does; for `aoj` it fails as a fetch that cannot reach the judge does.
//! - `prepare -- QUERY` makes, in the current directory, the contest's directory, named as the
//!   last part of `QUERY`, with its `.je-meta.json` and a task `a` with a sample; a `QUERY` of
//!   `broken` writes a few lines and fails as a query that names no contest does.
//! - `info` writes the contest's lines from the current directory's name; `-V` its version; `config
//!   template_dir` the value of a `template_dir` file beside the binary, if there is one.
//!
//! Anything else ends it with 2.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use oso_platform::process::{Child, Executable, Sink, Source, Spawn, spawn};
use std::time::{Duration, Instant};

/// Writes a line to standard output, as `je` does.
macro_rules! say {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}

/// Writes a line to standard error, as `je` does.
macro_rules! complain {
    ($($arg:tt)*) => {{
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words.as_slice() {
        ["-V"] => {
            say!("je 0.0.0-fake");
            ExitCode::SUCCESS
        }
        ["config", "template_dir"] => {
            let beside = std::env::current_exe()
                .ok()
                .and_then(|exe| std::fs::read_to_string(exe.with_file_name("template_dir")).ok());
            say!("template_dir = {}", beside.unwrap_or_default().trim());
            ExitCode::SUCCESS
        }
        ["info"] => info(),
        ["contests", "--limit", limit, judge] => match limit.parse() {
            Ok(limit) => contests(judge, limit),
            Err(_) => usage(),
        },
        ["prepare", "--", query] => prepare(query),
        ["test", "--command", command, "--tle", tle] => match tle.parse::<f64>() {
            Ok(tle) if tle > 0.0 => test(command, Duration::from_secs_f64(tle)),
            _ => usage(),
        },
        _ => usage(),
    }
}

fn usage() -> ExitCode {
    complain!("fake-je: not an invocation it knows");
    ExitCode::from(2)
}

fn info() -> ExitCode {
    let here = std::env::current_dir().unwrap_or_default();
    let name = here.file_name().unwrap_or_default().to_string_lossy();
    say!("Contest:  Fake Contest ({name})");
    say!("Judge:    fake");
    say!("Tasks:");
    say!("  [  a]  A - Fake  https://atcoder.jp/contests/fake/tasks/fake_a");
    ExitCode::SUCCESS
}

/// `je contests`: a few contests of `judge`, newest first, at most `limit`.
fn contests(judge: &str, limit: usize) -> ExitCode {
    say!("Fetching contest list for {judge}...");
    if judge == "aoj" {
        complain!("Error: HTTP request failed: error sending request for url (fake)");
        return ExitCode::FAILURE;
    }
    let made_up = [
        ("fake302", "Fake Beginner Contest 302"),
        ("fake301", "Fake Regular Contest (Div. 1) 301"),
        ("fake300", "Fake Beginner Contest 300"),
    ];
    for (id, name) in made_up.into_iter().take(limit) {
        say!("{id} \u{2014} {name} (https://atcoder.jp/contests/{id})");
    }
    ExitCode::SUCCESS
}

/// `je prepare`: the contest's directory, its `.je-meta.json` and one task with a sample.
fn prepare(query: &str) -> ExitCode {
    if query == "broken" {
        say!("Query 'broken' did not match direct patterns. Searching all judges...");
        complain!("Error: Failed to resolve contest query");
        complain!("Caused by: no contest matched 'broken'");
        return ExitCode::FAILURE;
    }
    let id = query
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(query);
    let url = format!("https://atcoder.jp/contests/{id}");
    let meta = format!(
        "{{\"judge\":\"atcoder\",\"contest_id\":\"{id}\",\"contest_name\":\"Fake\",\"url\":\"{url}\",\"tasks\":[{{\"id\":\"a\",\"name\":\"A\",\"url\":\"{url}/tasks/{id}_a\"}}]}}\n"
    );
    let task = Path::new(id).join("a");
    let made = std::fs::create_dir_all(task.join("test"))
        .and_then(|()| std::fs::write(task.join("test").join("1.in"), "1\n"))
        .and_then(|()| std::fs::write(task.join("test").join("1.out"), "1\n"))
        .and_then(|()| std::fs::write(Path::new(id).join(".je-meta.json"), meta));
    if let Err(e) = made {
        complain!("Error: Failed to create {id}: {e}");
        return ExitCode::FAILURE;
    }
    say!("Fetching contest info from {query}...");
    say!("Contest: Fake ({id})");
    say!("  [a] A \u{2014} {id}/a");
    ExitCode::SUCCESS
}

/// `je test`: each sample in turn, then the summary.
fn test(command: &str, tle: Duration) -> ExitCode {
    let options = std::fs::read_to_string("fake-je.txt").unwrap_or_default();
    let mut out = std::io::stdout().lock();
    for line in options.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            ["flood", bytes] => flood(&mut out, bytes.parse().unwrap_or(0)),
            ["hang"] => hang(),
            _ => {}
        }
    }
    let Ok(entries) = std::fs::read_dir("test") else {
        complain!("Error: Test directory 'test' not found. Run `je prepare` first.");
        return ExitCode::FAILURE;
    };
    let mut inputs: Vec<PathBuf> = (entries.flatten())
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|e| e == "in"))
        .collect();
    inputs.sort();
    let words: Vec<&str> = command.split_whitespace().collect();
    let Some((program, rest)) = words.split_first() else {
        complain!("Error: Empty command");
        return ExitCode::FAILURE;
    };
    let (mut passed, total) = (0, inputs.len());
    for input in &inputs {
        let label = input.file_stem().unwrap_or_default().to_string_lossy();
        let expected = input.with_extension("out");
        let Ok(expected) = std::fs::read_to_string(&expected) else {
            let _ = writeln!(out, "{label}: \u{1b}[2mSKIP\u{1b}[0m (no .out file)");
            continue;
        };
        let given = std::fs::read(input).unwrap_or_default();
        let (verdict, actual, took) = run(program, rest, &given, tle);
        let ms = took.as_millis();
        match verdict {
            "AC" if same(&actual, &expected) => {
                passed += 1;
                let _ = writeln!(out, "{label}: \u{1b}[1;32mAC\u{1b}[0m ({ms}ms)");
            }
            "AC" => {
                let _ = writeln!(out, "{label}: \u{1b}[1;31mWA\u{1b}[0m ({ms}ms)");
                block(&mut out, "Input", &String::from_utf8_lossy(&given));
                block(&mut out, "Expected", &expected);
                block(&mut out, "Actual", &actual);
            }
            "TLE" => {
                let limit = tle.as_millis();
                let _ = writeln!(out, "{label}: \u{1b}[1;33mTLE\u{1b}[0m (>{limit}ms)");
            }
            _ => {
                let _ = writeln!(out, "{label}: \u{1b}[1;91mRE\u{1b}[0m ({ms}ms)");
            }
        }
        let _ = out.flush();
    }
    let _ = writeln!(out);
    if passed == total {
        let _ = writeln!(out, "\u{1b}[1;32mAll {total} tests passed!\u{1b}[0m");
    } else {
        let _ = writeln!(
            out,
            "\u{1b}[1m{passed}\u{1b}[0m / \u{1b}[1m{total}\u{1b}[0m passed"
        );
    }
    ExitCode::SUCCESS
}

/// Runs the solution on `given` within `tle`: its verdict so far, what it wrote, and how long it
/// took.
fn run(
    program: &str,
    args: &[&str],
    given: &[u8],
    tle: Duration,
) -> (&'static str, String, Duration) {
    let start = Instant::now();
    let args: Vec<std::ffi::OsString> = args.iter().map(Into::into).collect();
    let child = start_child(program, &args, Source::Piped, Sink::Piped);
    let Ok(mut child) = child else {
        return ("RE", String::new(), start.elapsed());
    };
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(given);
    }
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut actual = String::new();
                if let Some(mut stdout) = child.stdout.take() {
                    let _ = std::io::Read::read_to_string(&mut stdout, &mut actual);
                }
                let verdict = if status.success() { "AC" } else { "RE" };
                return (verdict, actual, start.elapsed());
            }
            Ok(None) if start.elapsed() > tle => {
                let _ = child.kill();
                let _ = child.wait();
                return ("TLE", String::new(), start.elapsed());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(_) => return ("RE", String::new(), start.elapsed()),
        }
    }
}

/// Starts `program`, an absolute path or a name on `PATH`, in this process's group, as `je`
/// starts a solution.
fn start_child(
    program: &str,
    args: &[std::ffi::OsString],
    stdin: Source,
    stdout: Sink,
) -> std::io::Result<Child> {
    let executable = if Path::new(program).is_absolute() {
        Executable::absolute(program)?
    } else {
        Executable::from_path(program, None)?
    };
    spawn(&Spawn {
        executable: &executable,
        args,
        cwd: None,
        project: None,
        inherit: &[],
        stdin,
        stdout,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[],
        terminal: None,
        pass_fd: None,
        args_logged: false,
    })
}

/// Whether `actual` and `expected` hold the same words.
fn same(actual: &str, expected: &str) -> bool {
    actual.split_whitespace().eq(expected.split_whitespace())
}

/// A wrong answer's block, as `je` writes it.
fn block(out: &mut impl Write, label: &str, text: &str) {
    let _ = writeln!(out, "  \u{1b}[2m{label}\u{1b}[0m :");
    for line in text.lines() {
        let _ = writeln!(out, "    {line}");
    }
}

/// Writes `bytes` bytes of numbered lines.
fn flood(out: &mut impl Write, bytes: usize) {
    let mut written = 0;
    let mut n = 0;
    while written < bytes {
        let line = format!("flood line {n} {}\n", "x".repeat(60));
        let _ = out.write_all(line.as_bytes());
        written += line.len();
        n += 1;
    }
    let _ = out.flush();
}

/// Starts a sleeping child in this process's group, writes its ID to `fake-je.pid`, and
/// sleeps for ever.
fn hang() -> ! {
    let child = start_child("sleep", &["600".into()], Source::Closed, Sink::Null);
    if let Ok(child) = child {
        let _ = std::fs::write(Path::new("fake-je.pid"), child.id().to_string());
    }
    say!("hanging");
    let _ = std::io::stdout().flush();
    loop {
        std::thread::sleep(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::same;

    #[test]
    fn answers_are_compared_word_by_word() {
        assert!(same("4\n", "4"));
        assert!(same("1 2\n3", "1  2 3\n"));
        assert!(!same("4", "5"));
    }
}
