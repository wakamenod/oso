//! Breakpoints over a quit (ADR 0371): kept in a private file, found on their lines in a file that was changed
//! meanwhile, sent for a file that is not open, a ring where the line is gone, and taken away in the list.
//!
//! Must not depend on: the app's internals, or what the tests of the file and the editor check.

use std::os::unix::fs::PermissionsExt as _;

use super::*;

/// Starts oso at another file of the project, with what it kept.
pub(super) fn start_beside(flow: &Flow) -> App {
    let other = flow.scratch.write("proj-debug/other.txt", b"other\n");
    let set = [("OSO_DEV_LLDB_DAP", flow.at("fake/lldb-dap"))];
    let set: Vec<_> = set
        .iter()
        .map(|(name, at)| (*name, at.as_os_str()))
        .collect();
    let at = flow.scratch.path();
    let mut app = App::start_with_file_config_and_env(&other, at, &flow.config, &set);
    app.wait_until_ready();
    app.wait_for("the trusted project in the modeline", |state| {
        (state["modeline"].as_str()).is_some_and(|line| line.contains("  proj-debug  1:0"))
    });
    app
}

pub(super) fn quit(mut app: App) {
    let _ = app.exchange("exit", None);
    assert_eq!(app.wait_for_exit().code(), Some(0));
}

/// The lines of the breakpoints that the fake was sent last for the source, `None` if it was sent none.
fn sent(flow: &Flow) -> Option<Vec<u64>> {
    let source = fs::canonicalize(flow.root.join("main.txt")).unwrap();
    let asked = flow.asked("setBreakpoints");
    let last = (asked.iter().rev()).find(|asked| asked["source"]["path"] == json!(source))?;
    let lines = last["breakpoints"].as_array().unwrap().iter();
    Some(lines.map(|line| line["line"].as_u64().unwrap()).collect())
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn breakpoints_outlive_oso_in_files_open_or_not_and_go_with_their_lines() {
    let flow = Flow::new("debug-kept");
    // Set on the third line, `a += 1;`, and quit at once.
    quit(flow.start());
    let kept = flow.scratch.path().join("state");
    let kept = [kept.join("oso/breakpoints"), kept.join("breakpoints")];
    let kept = kept
        .iter()
        .find(|path| path.is_file())
        .expect("the file is kept");
    let text = fs::read_to_string(kept).unwrap();
    assert!(
        text.starts_with("{\"form\":1}\n") && !text.contains("a +="),
        "{text}"
    );
    assert_eq!(
        fs::metadata(kept).unwrap().permissions().mode() & 0o777,
        0o600
    );

    // Another program puts a line on top while oso is away. The file is not open as the program starts.
    let moved = [b"// new\n", SOURCE].concat();
    flow.scratch.write("proj-debug/main.txt", &moved);
    let mut app = start_beside(&flow);
    flow.debug(&mut app);
    assert_eq!(sent(&flow), Some(vec![4]));
    // The stop opened the file, whose breakpoint is still in the program.
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(sent(&flow), Some(vec![4]));
    quit(app);

    // The line is gone: a ring, and nothing is sent.
    let gone = b"int main(void) {\n  int a = 1;\n  b();\n  a += 2;\n  return a;\n}\n";
    flow.scratch.write("proj-debug/main.txt", gone);
    fs::remove_file(flow.at("asked")).unwrap();
    let mut app = start_beside(&flow);
    flow.debug(&mut app);
    assert_eq!(sent(&flow), None);
    // `d` in the list takes it away, for the next oso too.
    app.send_keys(&format!("M-x {} RET", typing("debug-list-breakpoints")));
    app.wait_for("the list", |state| {
        (state["buffer"]["name"].as_str()).is_some_and(|name| name.starts_with("*breakpoints: "))
    });
    std::thread::sleep(Duration::from_millis(500));
    app.send_keys("M-n d");
    std::thread::sleep(Duration::from_millis(300));
    quit(app);
    let text = fs::read_to_string(kept).unwrap();
    assert!(text.contains("\"lines\":[]"), "{text}");
}
