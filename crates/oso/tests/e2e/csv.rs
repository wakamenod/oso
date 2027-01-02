//! A TSV in the running app (ADR 0384): the header names its separator and the column at the cursor, `TAB` goes from field to field, `M-i` types
//! a tab, and a save
//! writes the text as it is, whatever `[save]` cleans. Its columns are lined up once the app has measured it, and their names stay as it scrolls.
//! A field too wide for its column is cut until it is opened.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test.

use serde_json::Value;

use super::config::{wait_for_file, with_config};
use super::harness::{App, Scratch};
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

/// The widest field is far under what the window shows: the rows in view have its width only once the whole
/// text was measured, off the UI thread, and a frame was drawn of it.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_csv_is_lined_up_once_measured_and_its_names_stay_over_its_rows() {
    let scratch = Scratch::new("csv-table");
    let rows: String = (1..=100).map(|k| format!("tea {k},{k}\n")).collect();
    let file = scratch.write("tea.csv", format!("name,n\n{rows}").as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let lined_up = |state: &Value| {
        state["text"]["glyphs"][0] == "name   │  n" && state["text"]["glyphs"][1] == "tea 1  │  1"
    };
    app.wait_for("the columns, lined up", lined_up);

    app.send_keys("C-c C-c");
    let state = app.wait_for("the text as written", |state| {
        state["text"].get("glyphs").is_none()
    });
    assert_eq!(state["text"]["rows"][0], "name,n");
    app.send_keys("C-c C-c");
    let state = app.wait_for("the columns again", lined_up);
    assert!(state["text"].get("names").is_none());

    app.send_keys("C-v");
    let state = app.wait_for("the names over the rows", |state| {
        state["text"]["names"] == "name   │  n"
    });
    let top = state["text"]["rows"][0].as_str().unwrap_or_default();
    assert!(top.starts_with("tea ") && top != "tea 1,1", "{top}");
    app.send_keys("M-<");
    let state = app.wait_for("the names in the text", |state| {
        state["text"].get("names").is_none()
    });
    assert_eq!(state["text"]["rows"][0], "name,n");
}

/// A field of 50 cells is cut in a column of 40 until `RET`, a search or what is typed opens it, over two lines
/// of its column, and the rows after it make room.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_long_field_is_cut_and_opens_by_ret_a_search_and_typing() {
    let scratch = Scratch::new("csv-cut");
    let long = format!("{}needle", "x".repeat(44));
    let text = format!("n,name\n1,{long}\n2,short\n");
    let file = scratch.write("long.csv", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let cut = format!("1│{}…", "x".repeat(39));
    let is_cut = |state: &Value| {
        let text = &state["text"];
        text["glyphs"][1] == *cut && text["glyphs"][2] == "2│short" && text.get("field").is_none()
    };
    let open = |state: &Value, rest: &str| {
        let field = &state["text"]["field"];
        let rows = [&"x".repeat(39), rest];
        // The row it adds is between its line's and the next.
        let after = &state["text"]["glyphs"];
        (field["row"] == 1 && field["column"] == 2 && field["rows"] == serde_json::json!(rows))
            && after[1] == *cut
            && after[3] == "2│short"
    };
    app.send_keys("C-n C-f C-f");
    app.wait_for("the field, cut", is_cut);
    app.send_keys("RET");
    app.wait_for("the field, open", |state| open(state, "xxxxxneedle"));
    app.send_keys("C-n");
    app.wait_for("the field, left", is_cut);
    app.send_keys("C-r n e e d l e RET");
    app.wait_for("the field, found in", |state| open(state, "xxxxxneedle"));
    app.send_keys("RET");
    app.wait_for("the field, cut again", is_cut);
    app.send_keys("C-d C-x C-s");
    wait_for_file(&file, text.replace("needle", "eedle").as_bytes());
    app.wait_for("the field, written in", |state| open(state, "xxxxxeedle"));
}

/// `C-c '` opens a field's value without its quotes; written back, the file has the quotes the new value needs.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_field_edited_in_its_own_buffer_is_saved_with_its_quotes() {
    let scratch = Scratch::new("csv-edit");
    let file = scratch.write("tea.csv", b"name,note\ntea,hot\nmilk,\"a \"\"b\"\"\"\n");
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    app.send_keys("C-n TAB C-c '");
    modeline_has(&mut app, "the value's buffer", "*Field: tea.csv note (2)*");
    app.send_keys("M-> , SPC n o t RET \" s w e e t \" C-c '");
    modeline_has(&mut app, "the table again", "CSV note (2/2)");
    app.send_keys("C-x C-s");
    let saved = "name,note\ntea,\"hot, not\n\"\"sweet\"\"\"\nmilk,\"a \"\"b\"\"\"\n";
    wait_for_file(&file, saved.as_bytes());
}

/// `C-c ^` lists the rows by a column with the file's line numbers, `/` leaves some out, and `RET` goes to the
/// row in the file, which keeps its order.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn rows_are_sorted_and_filtered_in_a_list_that_leads_back() {
    let scratch = Scratch::new("csv-list");
    let text = "shop,sales\nKobe,300\nNara,45\nOsaka,1200\n";
    let file = scratch.write("sales.csv", text.as_bytes());
    let mut app = App::start(Some(&file), scratch.path());
    app.wait_until_ready();
    let rows = |state: &Value, rows: &[&str]| {
        let text = &state["text"]["rows"];
        text[0] == "shop,sales" && (rows.iter().enumerate()).all(|(at, row)| text[at + 1] == **row)
    };
    app.send_keys("C-n TAB C-c ^");
    let state = app.wait_for("the rows by their sales", |state| {
        rows(state, &["Nara,45", "Kobe,300", "Osaka,1200"])
    });
    let modeline = |state: &Value| state["modeline"].as_str().unwrap_or_default().to_owned();
    assert!(modeline(&state).contains("*Table: sales.csv*"));
    assert!(modeline(&state).contains("sales ↑ · 3 rows"));
    app.send_keys("s");
    app.wait_for("the other way round", |state| {
        rows(state, &["Osaka,1200", "Kobe,300", "Nara,45"])
    });
    app.send_keys("/ ! k o b e RET");
    modeline_has(&mut app, "two of them", "sales ↓ · !kobe · 2 of 3 rows");
    app.send_keys("M-< C-n RET");
    let state = app.wait_for("the file", |state| {
        rows(state, &["Kobe,300", "Nara,45", "Osaka,1200"])
    });
    assert!(modeline(&state).contains("4:"), "{}", modeline(&state));
    assert_eq!(std::fs::read(&file).unwrap(), text.as_bytes());
}
