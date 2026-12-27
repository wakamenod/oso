//! Inlay hints in the running app (ADR 0369), against the fake server: when it is asked. `*LSP*`
//! says each answer, read in one window while the other shows the file. The dev socket's keys
//! stand in for the person's.
//!
//! Must not depend on: the app's internals, or how a hint looks, which the grid snapshots and the
//! renderer's tests check.

use serde_json::json;

use super::lsp::{lsp_log_with, modeline_has, started};

/// What `*LSP*` says of each answer.
const ANSWERED: &str = "answered with 1 inlay hint";

/// Two keys handled in one turn of the loop, as a macro's are, switch hints off and on: the app
/// sees them on before and after, and still asks for those the buffer let go.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn hints_switched_off_and_on_at_once_are_asked_for_again() {
    let hint = json!({"position": {"line": 0, "character": 9}, "label": ": u8", "kind": 1});
    let (_scratch, _root, mut app) = started(
        "inlay-switch",
        &json!([
            {"method": "initialize", "do": [{"reply": {"capabilities": {
                "textDocumentSync": {"openClose": true, "change": 2},
                "inlayHintProvider": {},
            }}}]},
            {"method": "textDocument/inlayHint", "do": [{"reply": [hint]}]},
            {"method": "shutdown", "do": [{"reply": null}]},
        ]),
    );
    modeline_has(&mut app, "the server in the modeline", "lsp");
    app.send_keys("C-x 2 C-c t i");
    lsp_log_with(&mut app, "main.rs", ANSWERED, 1);
    app.send_keys("C-c t i C-c t i");
    lsp_log_with(&mut app, "main.rs", ANSWERED, 2);
}
