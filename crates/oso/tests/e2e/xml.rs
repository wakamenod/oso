//! XML's server in the running app (ADR 0362, step 5): it starts for a trusted project alone, and
//! oso's settings of it come with the start and with each later answer.
//!
//! Must not depend on: a `lemminx` installed. The fake server stands in for it.

use std::fs;
use std::io::Write as _;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with, modeline_has};
use super::starts::{project, record_line};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn xml_s_server_starts_for_a_trusted_project_with_oso_s_settings() {
    let scratch = Scratch::new("xml-server");
    set_mode(scratch.path(), 0o700);
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "textDocument/didSave", "do": [
            {"request": {"method": "workspace/configuration", "params": {"items": [{"section": "xml"}]}}},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "lemminx", &rules);
    let mut file = fs::OpenOptions::new().append(true).open(&config).unwrap();
    writeln!(file, "options = {{ format = {{ maxLineWidth = 90 }} }}").unwrap();
    drop(file);
    let pom = scratch.write("proj-xml/pom.xml", b"<project>\n</project>\n");
    let far = scratch.write("proj-other/far.xml", b"<far/>\n");
    let root = project(&scratch, "proj-xml", &[]);
    project(&scratch, "proj-other", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_file_config_and_env(&far, scratch.path(), &config, &[]);
    app.wait_until_ready();
    modeline_has(
        &mut app,
        "the restricted project",
        "proj-other  restricted  ",
    );
    app.open_file(&pom);
    let log = lsp_log_with(&mut app, "pom.xml", "] initialized in ", 1);
    assert!(!log.contains("proj-other"), "{log}");

    // What the start brings, then what a server that asks again is told.
    app.send_keys("x C-x C-s");
    let log = lsp_log_with(&mut app, "pom.xml", "stderr: answer: ", 1);
    let brought = |what: &str| -> Value {
        let line = log.lines().find_map(|line| line.split_once(what));
        let (_, sent) = line.unwrap_or_else(|| panic!("no {what}: {log}"));
        serde_json::from_str(sent).unwrap_or_else(|why| panic!("{why}: {sent}"))
    };
    let settings = json!({
        "downloadExternalResources": {"enabled": false},
        "validation": {"resolveExternalEntities": false},
        "useCache": true,
        "format": {"maxLineWidth": 90},
    });
    let started = brought("stderr: initialize: ");
    assert_eq!(started["settings"]["xml"], settings, "{log}");
    let answered = brought("stderr: answer: ");
    assert_eq!(answered["result"], json!([settings]), "{log}");
}
