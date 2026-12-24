//! No server is asked for completions in a Dockerfile's `FROM` (ADR 0349, step 8), as one may look the
//! image up on the network: not as the person types, nor when they ask. Elsewhere it is.
//!
//! Must not depend on: a Dockerfile's server installed; the fake server stands in for one, as an
//! entry of the person's. Which places are a `FROM`'s is the unit tests' to say.

use serde_json::json;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::lsp_log_with;
use super::starts::{project, record_line};

const WHY: &str = "No completion in a FROM: a server may look its image up on the network";

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn no_completion_is_asked_for_in_a_from_typed_or_by_command() {
    let scratch = Scratch::new("dockerfile-from");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"triggerCharacters": [":", "/"]},
        }}}]},
        {"method": "textDocument/completion", "do": [{"reply": []}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let script = scratch.write(
        "conf/fake-lsp.json",
        json!({"rules": rules, "log_positions": true})
            .to_string()
            .as_bytes(),
    );
    let toml = format!(
        "[lsp.servers.of-the-person]\nmodes = [\"dockerfile\"]\ncommand = [{:?}, {:?}]\n",
        super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")),
        script.to_str().unwrap(),
    );
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let file = scratch.write("proj-docker/Dockerfile", b"FROM \\\n  \nRUN b\n");
    let root = project(&scratch, "proj-docker", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "Dockerfile", "] initialized in ", 1);

    // The joined line of the `FROM`: trigger characters, then a word that rests.
    app.send_keys(&format!("C-n C-e {}", super::typing("team/app:latest")));
    std::thread::sleep(std::time::Duration::from_millis(600));
    app.send_keys("C-M-i");
    app.wait_for("why nothing comes", |state| state["echo"] == WHY);

    // The `RUN` after it, by a trigger character and by command.
    app.send_keys(&format!("C-n C-e {}", super::typing("a/")));
    lsp_log_with(
        &mut app,
        "Dockerfile",
        "asked textDocument/completion 2:7",
        1,
    );
    app.send_keys("C-M-i");
    let log = lsp_log_with(
        &mut app,
        "Dockerfile",
        "asked textDocument/completion 2:7",
        2,
    );
    for row in ["0:", "1:"] {
        let asked = format!("asked textDocument/completion {row}");
        assert!(!log.contains(&asked), "{log}");
    }
}
