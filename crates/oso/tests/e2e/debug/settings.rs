//! The person's `[debug]` in the running app (ADR 0371): their own adapter starts the program and no other in its
//! place, the program alone gets the variables named for its project, and what is chosen is said with no value.
//!
//! Must not depend on: the app's internals, or what the tests of the configuration check.

use super::*;

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_person_s_own_adapter_and_variables_are_taken_for_their_project() {
    let flow = Flow::new("debug-settings");
    let own = flow.at("own/lldb-dap");
    let script = flow.read("fake/lldb-dap").replace("/env'", "/own-env'");
    set_mode(
        &flow.scratch.write("own/lldb-dap", script.as_bytes()),
        0o755,
    );
    let settings = format!(
        "[debug]\nlldb-dap = {:?}\n[debug.projects.{:?}]\n\
         env = [\"DATABASE_URL\", \"OSO_UNSET\"]\nreal-types = true\n",
        own, flow.root
    );
    fs::write(&flow.config, settings).unwrap();
    let mut app = flow.start();
    flow.debug(&mut app);

    // The own one ran, and not the one that oso would find.
    assert!(flow.at("own-env").is_file() && !flow.at("env").exists());
    assert!(
        !flow.read("own-env").contains("DATABASE_URL"),
        "not the adapter's"
    );
    let launch = &flow.asked("launch")[0];
    assert_eq!(launch["env"], json!(["DATABASE_URL=seen-shell"]));
    assert!(
        !launch["initCommands"].to_string().contains("dynamic"),
        "{launch}"
    );

    app.send_keys(&format!("M-x {} RET", typing("debug-show-output")));
    output_opens(&mut app);
    app.send_keys("C-x o M-<");
    let text = app.call("get-text", Some(json!({ "start_row": 0, "rows": 6 })))["rows"].to_string();
    for said in [
        "own/lldb-dap",
        "passed to it: DATABASE_URL",
        "does not have them: OSO_UNSET",
        "leave the program hanging",
    ] {
        assert!(text.contains(said), "{said}: {text}");
    }
    let log = app.stop_and_read_log();
    assert!(!text.contains("seen-shell") && !log.contains("seen-shell"));

    // One that cannot be run starts nothing, and no other takes its place.
    set_mode(&own, 0o644);
    fs::remove_file(flow.at("own-env")).unwrap();
    let mut app = flow.start();
    app.send_keys(&format!("M-x {} RET", typing("debug")));
    prompt(&mut app, "Debug");
    app.send_keys(&format!("{} RET", typing("prog")));
    prompt(&mut app, "Build first");
    app.send_keys(&format!("{} SPC {} RET", typing("touch"), typing("built")));
    // What is said holds a path, so it is withheld: no start waits any more, and the build did not run either.
    std::thread::sleep(Duration::from_secs(1));
    app.send_keys(&format!("M-x {} RET", typing("debug-quit")));
    app.wait_for("nothing to end", |state| {
        state["echo"] == "No program is debugged here"
    });
    assert!(!flow.at("own-env").exists() && !flow.at("env").exists());
    assert!(!flow.root.join("built").exists());
}
