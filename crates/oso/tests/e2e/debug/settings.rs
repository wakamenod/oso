//! The person's `[debug]` in the running app (ADR 0371): their own adapter starts the program and no other in its
//! place, the program alone gets the variables named for its project, and what is chosen is said with no value. The program
//! is one that loads the runtime of Objective-C, and so LLDB is given oso's formatter for what its lists hold.
//!
//! Must not depend on: the app's internals, or what the tests of the configuration check.

use super::*;

/// The start of a program's file of macOS that loads the runtime of Objective-C.
fn links_objc() -> Vec<u8> {
    let head: [u32; 8] = [0xfeed_facf, 0x0100_000c, 0, 2, 1, 56, 0, 0];
    let entry: [u32; 6] = [0xc, 56, 24, 0, 0, 0];
    let mut file: Vec<u8> = (head.iter().chain(&entry))
        .flat_map(|number| number.to_le_bytes())
        .collect();
    file.extend(b"/usr/lib/libobjc.A.dylib");
    file.resize(32 + 56, 0);
    file
}

/// The start `launch` loads oso's formatter for the items of Objective-C's lists on a Mac, which is there and not empty;
/// elsewhere nothing. `env` is what the adapter got.
fn shows_objc_items(launch: &Value, env: &str) {
    let commands = loaded(launch);
    if !cfg!(target_os = "macos") {
        return assert_eq!(commands, [""; 0]);
    }
    assert_eq!(commands.len(), 1, "{commands:?}");
    let own = commands[0].strip_prefix("command script import \"");
    let own = Path::new(own.unwrap().strip_suffix('"').unwrap());
    assert!(own.ends_with("debug/objc/oso_objc_items.py"), "{own:?}");
    let text = fs::read_to_string(own).unwrap();
    assert!(text.contains("def __lldb_init_module("));
    assert!(env.contains("PYTHONDONTWRITEBYTECODE=1"), "{env}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn the_person_s_own_adapter_and_variables_are_taken_for_their_project() {
    let flow = Flow::new("debug-settings");
    let program = flow.scratch.write("proj-debug/prog", &links_objc());
    set_mode(&program, 0o755);
    let script = flow.read("fake/lldb-dap").replace("/env'", "/own-env'");
    let own = flow.scratch.write("own/lldb-dap", script.as_bytes());
    set_mode(&own, 0o755);
    start_once(&own);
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
    shows_objc_items(launch, &flow.read("own-env"));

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
