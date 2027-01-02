//! Which lines go to a terminal, what is remembered of them, and what a program there is given.
//!
//! Must not depend on: a process, a debugger or the editor.

use super::*;

fn of(line: &str) -> Result<(), &'static str> {
    let (named, line) = Line::of(line, Path::new("/w/shop"), 1).unwrap();
    can(&line, named.as_ref())
}

#[cfg(target_os = "macos")]
#[test]
fn a_program_of_lldb_s_can_run_in_a_terminal_and_no_test() {
    for line in ["target/debug/shop --port 0", "cargo run --bin shop"] {
        assert_eq!(of(line), Ok(()), "{line}");
    }
    for (line, why) in [
        ("cargo test --lib -- adds", "Tests"),
        ("go run ./cmd/shop", "Go"),
        ("go test ./cmd/shop", "Go"),
    ] {
        assert!(of(line).unwrap_err().starts_with(why), "{line}");
    }
}

#[cfg(unix)]
#[test]
fn a_python_program_can_on_every_unix_and_no_test() {
    for line in [
        "python main.py --port 0",
        "cd tools && python -m shop",
        "uv run main.py",
        "poetry run python main.py",
    ] {
        assert_eq!(of(line), Ok(()), "{line}");
    }
    for line in ["python -m pytest", "python -m unittest", "uv run pytest"] {
        assert!(of(line).unwrap_err().starts_with("Tests"), "{line}");
    }
}

#[test]
fn a_line_is_started_as_last_time_until_the_person_says_otherwise() {
    let (shop, bank) = (Path::new("/w/shop"), Path::new("/w/bank"));
    let mut lines = Lines::default();
    let mut place = |root, line: &str, place| lines.place((root, line), Ok(()), place).unwrap();
    use DebugPlace::{AsLast, Output, Terminal};
    assert_eq!(place(shop, "a 1", AsLast), (false, false));
    assert_eq!(place(shop, "a 1", Terminal), (true, false));
    assert_eq!(place(shop, " a 1 ", AsLast), (true, true));
    // That key never means anything else.
    assert_eq!(place(shop, "a 1", Terminal), (true, false));
    assert_eq!(place(shop, "a 2", AsLast), (false, false), "another line");
    assert_eq!(
        place(bank, "a 1", AsLast),
        (false, false),
        "another project"
    );
    assert_eq!(place(shop, "a 1", Output), (false, false));
    assert_eq!(place(shop, "a 1", AsLast), (false, false));
}

#[test]
fn what_cannot_run_there_is_not_remembered_and_the_lines_are_bounded() {
    let root = Path::new("/w");
    let mut lines = Lines::default();
    let refused = lines.place((root, "go run ."), Err("no"), DebugPlace::Terminal);
    assert_eq!(refused, Err("no"));
    // Without one it starts as ever.
    for place in [DebugPlace::AsLast, DebugPlace::Output] {
        let plain = lines.place((root, "go run ."), Err("no"), place);
        assert_eq!(plain, Ok((false, false)));
    }
    for at in 0..=MAX_LINES {
        let line = format!("a {at}");
        (lines.place((root, &line), Ok(()), DebugPlace::Terminal)).unwrap();
    }
    assert_eq!(lines.0.len(), MAX_LINES);
    let last = lines.place((root, "a 0"), Ok(()), DebugPlace::AsLast);
    assert_eq!(last, Ok((false, false)), "the oldest went");
}

#[test]
fn a_program_there_knows_its_terminal_and_gets_the_named_variables_and_no_shell() {
    let set = variables(&Command {
        program: "/w/shop".into(),
        args: Vec::new(),
        cwd: "/w".into(),
        env: vec![("URL".into(), "x=y".into())],
    });
    let of = |name: &str| {
        set.iter()
            .find(|(of, _)| of == name)
            .map(|(_, value)| value)
    };
    assert_eq!(of("TERM"), Some(&"xterm-256color".into()));
    assert_eq!(of("URL"), Some(&"x=y".into()));
    assert_eq!(of("SHELL"), None);
}

#[cfg(not(target_os = "macos"))]
#[test]
fn no_program_runs_in_a_terminal_elsewhere_yet() {
    assert!(
        of("target/debug/shop")
            .unwrap_err()
            .contains("on macOS only")
    );
    // So no line is ever remembered, and the plain key never thinks of a terminal.
    let (root, mut lines) = (Path::new("/w"), Lines::default());
    assert!(
        lines
            .place((root, "a"), of("a"), DebugPlace::Terminal)
            .is_err()
    );
    assert_eq!(
        lines.place((root, "a"), of("a"), DebugPlace::AsLast),
        Ok((false, false))
    );
}

#[test]
fn a_refusal_of_macos_s_is_said_in_words_that_name_the_cause() {
    let refused = "attach failed (Not allowed to attach to process.  Look in the console messages)";
    assert!(said_why("shop", refused).starts_with("macOS does not let shop be debugged"));
    let gone = said_why("shop", "no process found with process ID 42");
    assert_eq!(gone, "shop ended before the debugger had it");
    assert_eq!(said_why("shop", "no such file"), "no such file");
}
