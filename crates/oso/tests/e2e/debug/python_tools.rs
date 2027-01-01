//! `uv run` and `poetry run` in the running app (ADR 0371): stand-ins for the two tools are asked for a Python, and
//! debugpy's stand-in starts the program with the one they say; a file with its own list of packages; and a tool that
//! fails, after which nothing starts. No uv, no Poetry, no Python and no debugpy is started.
//!
//! Must not depend on: the app's internals, or what the tests of the line and the run check.

use super::python::stand_ins;
use super::*;

const SAYS: &str = "python -I -c import sys; print(sys.executable)";

/// Writes the stand-in `bin/NAME` for a tool, which notes what it is asked, and says the project's Python; but fails
/// if the file `fails` is there.
fn tool(flow: &Flow, name: &str) -> PathBuf {
    let at = flow.scratch.path().display();
    let python = flow.root.join(".venv/bin/python");
    write_script(
        &flow.scratch,
        &format!("bin/{name}"),
        &format!(
            "echo \"{name} $(/bin/pwd) $*\" >> '{at}/tools'\n/usr/bin/env > '{at}/tool-env'\n\
             echo 'Resolved 2 packages' >&2\n[ -e '{at}/fails' ] && echo 'error: the lock is old' && exit 2\n\
             [ \"$1\" = sync ] || echo '{}'\n",
            python.display()
        ),
    )
}

/// Ends the program, and gives what its adapter was started with.
fn ends(flow: &Flow, app: &mut App) -> Value {
    let launch = flow.asked("launch").pop().unwrap();
    let adapter = flow.adapter();
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    is_gone(adapter);
    launch
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn uv_and_poetry_make_the_environment_ready_and_their_python_runs_the_program() {
    let flow = Flow::new("debug-python-tools");
    (flow.scratch).write("proj-debug/tools/x/main.py", b"print(1)\n");
    let list = b"# /// script\n# dependencies = []\n# ///\nprint(1)\n";
    (flow.scratch).write("proj-debug/alone.py", list);
    let debugpy = stand_ins(&flow);
    let (uv, poetry) = (tool(&flow, "uv"), tool(&flow, "poetry"));
    fs::write(&flow.config, "[lsp]\nstart = \"manual\"\n").unwrap();
    let mut app = flow.start_with(&[
        ("OSO_DEV_DEBUGPY", debugpy.as_os_str()),
        ("OSO_DEV_UV", uv.as_os_str()),
        ("OSO_DEV_POETRY", poetry.as_os_str()),
        ("VIRTUAL_ENV", "/seen-environment".as_ref()),
    ]);
    let root = fs::canonicalize(&flow.root).unwrap();

    debug_line(&mut app, "uv run --with rich main.py");
    app.wait_for("the flag refused", |state| {
        state["prompts"].as_array().is_none_or(Vec::is_empty) && state.get("echo").is_none()
    });
    assert!(!flow.at("tools").exists());

    debug_line(&mut app, "cd tools/x && uv run --locked main.py --port 80");
    starts(&flow, 1);
    let place = root.join("tools/x");
    let asked = format!("uv {} run --locked {SAYS}\n", place.display());
    assert_eq!(flow.read("tools"), asked);
    for env in [flow.read("tool-env"), flow.read("env")] {
        assert!(!env.is_empty() && !env.contains("seen-"), "{env}");
    }
    let launch = ends(&flow, &mut app);
    let environment = root.join(".venv");
    assert_eq!(launch["python"], json!([environment.join("bin/python")]));
    assert_eq!(launch["program"], json!(place.join("main.py")));
    assert_eq!(launch["args"], json!(["--port", "80"]));
    assert_eq!(launch["env"]["VIRTUAL_ENV"], json!(environment));
    let path = launch["env"]["PATH"].as_str().unwrap();
    let first = format!("{}:", environment.join("bin").display());
    assert!(path.starts_with(&first), "{path}");

    // A file with its own list has its own environment.
    debug_line(&mut app, "uv run alone.py");
    starts(&flow, 2);
    let asked = flow.read("tools");
    let asked: Vec<&str> = asked.lines().skip(1).collect();
    let at = root.display();
    let wanted = [
        format!("uv {at} sync --inexact --script alone.py"),
        format!("uv {at} python find --no-python-downloads --script alone.py"),
    ];
    assert_eq!(asked, wanted);
    ends(&flow, &mut app);

    debug_line(&mut app, "poetry run python -m shop");
    starts(&flow, 3);
    let asked = flow.read("tools");
    assert_eq!(
        asked.lines().last(),
        Some(&*format!("poetry {at} run {SAYS}"))
    );
    assert_eq!(ends(&flow, &mut app)["module"], "shop");

    // One that fails starts nothing, and its words show.
    flow.scratch.write("fails", b"");
    debug_line(&mut app, "uv run alone.py");
    let started = Instant::now();
    while flow.read("tools").lines().count() < 5 {
        assert!(started.elapsed() < Duration::from_secs(20), "not asked");
        std::thread::sleep(Duration::from_millis(50));
    }
    app.send_keys("C-x o");
    app.wait_for("the tool's words", |state| {
        let mut rows = state["text"]["rows"].as_array().into_iter().flatten();
        rows.any(|row| row == "error: the lock is old")
    });
    assert_eq!(flow.asked("launch").len(), 3);
    assert_eq!(flow.read("tools").lines().count(), 5, "uv is asked no more");
}
