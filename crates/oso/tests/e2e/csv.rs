//! A TSV in the running app (ADR 0384): the header names its separator and the column at the cursor, `TAB` goes from field to field, `M-i` types
//! a tab, and a save
//! writes the text as it is, whatever `[save]` cleans.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test.

use super::config::{wait_for_file, with_config};
use super::harness::App;
use super::lsp::modeline_has;

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_tsv_typed_in_is_saved_as_it_is_with_trim_whitespace_all() {
    let (scratch, config) = with_config(
        "csv",
        b"[save]\ntrim-whitespace = \"all\"\nindent = \"all\"\n",
    );
    // Trailing tabs, which part empty fields, CRLF, and no end of the last line.
    let text = "品名\t数量\t備考\r\n 紅茶\t2\t\t\r\n\t\t\r\n緑茶\t1";
    let file = scratch.write("tea.tsv", text.as_bytes());
    // The same settings clean any other file.
    let notes = scratch.write("notes.txt", b"one  \ntwo");

    let mut app = App::start_with_config(Some(&notes), scratch.path(), &config);
    app.wait_until_ready();
    app.send_keys("M-> x C-x C-s");
    wait_for_file(&notes, b"one\ntwox\n");

    app.open_file(&file);
    app.wait_until_ready();
    modeline_has(
        &mut app,
        "the separator and the column",
        "CSV[tab] 品名 (1/3)",
    );
    app.send_keys("TAB TAB");
    modeline_has(&mut app, "the third column", "CSV[tab] 備考 (3/3)");
    app.send_keys("M-> M-i x M-i C-x C-s");
    wait_for_file(&file, format!("{text}\tx\t").as_bytes());
}
