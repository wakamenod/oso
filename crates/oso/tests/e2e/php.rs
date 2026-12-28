//! PHP's server in the running app (ADR 0366, step 5): it starts for a trusted project alone, as it runs
//! the project's own tools, and is told of the trust and given `XDG_CONFIG_HOME`, where the person's
//! settings of it are. In a Blade template oso leaves its `unknown_variable` out (ADR 0372, step 4).
//!
//! Must not depend on: a `phpantom_lsp` or PHP installed. A script stands in for it, which writes down
//! the names of its variables and what it is sent, and hands the rest to the fake server.

use std::fs;

use serde_json::json;

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{lsp_log_with, modeline_has};
use super::starts::{project, record_line};

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn php_s_server_starts_for_a_trusted_project_alone_and_is_told_so() {
    let scratch = Scratch::new("php-server");
    set_mode(scratch.path(), 0o700);
    let rules = json!({"rules": [
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
        }}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]});
    let script = scratch.write("conf/fake-lsp.json", rules.to_string().as_bytes());
    let (names, sent) = (scratch.path().join("names"), scratch.path().join("sent"));
    let server = scratch.write(
        "bin/phpantom_lsp",
        format!(
            "#!/bin/sh\n/usr/bin/env | /usr/bin/cut -d= -f1 >> '{}'\n\
             /usr/bin/tee -a '{}' | '{}' '{}'\n",
            names.display(),
            sent.display(),
            super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server")).display(),
            script.display(),
        )
        .as_bytes(),
    );
    set_mode(&server, 0o755);
    let toml = format!("[lsp.servers.phpantom_lsp]\ncommand = [{server:?}]\n");
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let file = scratch.write("proj-php/index.php", b"<?php\n$a = 1;\n");
    let other = scratch.write("proj-other/other.php", b"<?php\n$b = 1;\n");
    let root = project(&scratch, "proj-php", &[]);
    project(&scratch, "proj-other", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let settings = scratch.path().join("settings");
    let mut app = App::start_with_file_config_and_env(
        &other,
        scratch.path(),
        &config,
        &[("XDG_CONFIG_HOME", settings.as_os_str())],
    );
    app.wait_until_ready();
    modeline_has(
        &mut app,
        "the restricted project",
        "proj-other  restricted  ",
    );
    assert!(!names.exists(), "nothing starts for it");

    app.open_file(&file);
    let log = lsp_log_with(&mut app, "index.php", "] initialized in ", 1);
    assert!(!log.contains("[phpantom_lsp proj-other]"), "{log}");
    let sent = fs::read_to_string(&sent).unwrap();
    assert!(sent.contains(r#""workspaceTrusted":true"#), "{sent}");
    assert!(!sent.contains("proj-other"), "{sent}");
    let names = fs::read_to_string(&names).unwrap();
    assert_eq!(
        names
            .lines()
            .filter(|name| *name == "XDG_CONFIG_HOME")
            .count(),
        1,
        "{names}"
    );
}

/// ADR 0372, step 4: the server follows a Blade template too, and a variable it does not know is
/// counted in a PHP file and not in a template.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_blade_template_has_php_s_server_without_its_unknown_variables() {
    let scratch = Scratch::new("blade-server");
    set_mode(scratch.path(), 0o700);
    let coded = |start: u32, code: &str| {
        json!({"code": code, "message": code, "severity": 1, "range": {
            "start": {"line": 0, "character": start}, "end": {"line": 0, "character": start + 1},
        }})
    };
    let rules = json!({"rules": [
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "diagnosticProvider": {},
        }}}]},
        {"method": "textDocument/diagnostic", "do": [{"reply": {"kind": "full", "items": [
            coded(0, "unknown_variable"), coded(1, "unknown_variable"), coded(2, "unknown_member"),
        ]}}]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]});
    let script = scratch.write("conf/fake-lsp.json", rules.to_string().as_bytes());
    let fake = super::harness::bin(env!("CARGO_BIN_EXE_fake-lsp-server"));
    let toml = format!("[lsp.servers.phpantom_lsp]\ncommand = [{fake:?}, {script:?}]\n");
    let config = scratch.write("conf/config.toml", toml.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let file = scratch.write("proj-blade/index.php", b"<?php\n$a = 1;\n");
    let template = scratch.write("proj-blade/show.blade.php", b"{{ $a }}\n");
    let root = project(&scratch, "proj-blade", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app = App::start_with_config(Some(&file), scratch.path(), &config);
    app.wait_until_ready();
    modeline_has(&mut app, "the PHP file's counts", "lsp E3");
    app.open_file(&template);
    modeline_has(&mut app, "the template's counts", "lsp E1");
    lsp_log_with(
        &mut app,
        "show.blade.php",
        "leaves out in Blade: unknown_variable",
        1,
    );
}
