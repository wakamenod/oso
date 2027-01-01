//! What the servers of step 5b to 5d send for a completed call, put in in the running app (ADR
//! 0379): labels, a closure with stops of its own, a keyword with its block, a function to write, an
//! attribute's line added above, a call in a Blade template's echo, and a message of Objective-C.
//!
//! Must not depend on: a real server. The items are as the real ones sent them, from the fake one.

use std::path::PathBuf;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with};
use super::starts::{project, record_line};

/// The app at the empty line 2 of `file`, in a trusted project whose server `name` offers `items`.
fn offered(name: &str, file: (&str, &str), items: &Value) -> (Scratch, App) {
    offered_and_resolved(name, file, items, &[])
}

/// As [`offered`], the server's resolves answered by the rules `resolves`, if it has any.
fn offered_and_resolved(
    name: &str,
    (file, text): (&str, &str),
    items: &Value,
    resolves: &[Value],
) -> (Scratch, App) {
    let scratch = Scratch::new("snippets");
    set_mode(scratch.path(), 0o700);
    let mut rules = vec![
        json!({"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"resolveProvider": !resolves.is_empty()},
        }}}]}),
        json!({"method": "textDocument/completion", "do": [
            {"reply": {"isIncomplete": false, "items": items}},
        ]}),
        json!({"method": "shutdown", "do": [{"reply": null}]}),
    ];
    rules.extend_from_slice(resolves);
    let config = fake_as(&scratch, name, &json!(rules));
    scratch.write(&format!("proj/{file}"), text.as_bytes());
    let root: PathBuf = project(&scratch, "proj", &[]);
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let mut app =
        App::start_with_file_config_and_env(&root.join(file), scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, file, "stderr: doc ", 1);
    app.send_keys("M-< C-n TAB");
    (scratch, app)
}

/// Sends `keys`, and waits until the lines from the second on read `lines`.
fn reads(app: &mut App, keys: &str, lines: &[&str]) -> Value {
    app.send_keys(keys);
    app.wait_for(&format!("{lines:?} after {keys}"), |state| {
        lines.iter().enumerate().all(|(at, line)| {
            state["text"]["rows"][at + 1]
                .as_str()
                .is_some_and(|row| row.trim_end() == *line)
        })
    })
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_swift_call_has_its_labels_and_a_closure_its_own_stops() {
    let item = |kind: u8, label: &str, filter: &str, text: &str| {
        json!({
            "label": label, "filterText": filter, "kind": kind,
            "insertTextFormat": 2, "insertText": text,
        })
    };
    let items = json!([
        item(
            2,
            "add(price: Int, count: Int)",
            "add(price:count:)",
            "add(price: ${1:Int}, count: ${2:Int})",
        ),
        item(
            2,
            "mapAll(change: (Int) -> Int)",
            "mapAll(:)",
            "mapAll(${1:{ ${2:Int} in ${3:Int} \\}})",
        ),
        item(14, "if", "if", "if ${1:condition} {\n    ${0:body}\n}"),
        item(
            2,
            "kind(scale: Int) -> Int",
            "kind(scale:)",
            "func kind(scale: Int) -> Int {\n${1:code}\n}",
        ),
    ]);
    let text = "struct Cart {\n\n}\n";
    let (_scratch, mut app) = offered("sourcekit-lsp", ("main.swift", text), &items);
    reads(&mut app, "a d C-M-i", &["    add(price: Int, count: Int)"]);
    let state = reads(&mut app, "1 TAB 2 )", &["    add(price: 1, count: 2)"]);
    assert_eq!(state["cursor"]["column"], 27, "{state}");
    // The closure is a stop, and so are its parts.
    reads(
        &mut app,
        "C-a C-k TAB m a p C-M-i",
        &["    mapAll({ Int in Int })"],
    );
    reads(&mut app, "TAB n TAB 5", &["    mapAll({ n in 5 })"]);
    // Typed over whole, its parts are gone.
    reads(
        &mut app,
        "C-g C-a C-k TAB m a p C-M-i",
        &["    mapAll({ Int in Int })"],
    );
    let state = reads(&mut app, "f TAB", &["    mapAll(f)"]);
    assert_eq!(state["cursor"]["column"], 13, "{state}");
    // A keyword's block, its body the last stop.
    reads(
        &mut app,
        "C-a C-k TAB i f C-M-i",
        &["    if condition {", "        body", "    }"],
    );
    reads(
        &mut app,
        "o k TAB x",
        &["    if ok {", "        x", "    }"],
    );
    // A function to write, whose body the server does not indent.
    reads(
        &mut app,
        "C-/ C-/ M-< C-n C-SPC M-> C-w TAB k i n d C-M-i",
        &[
            "    func kind(scale: Int) -> Int {",
            "        code",
            "    }",
        ],
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_php_call_has_its_arguments_and_a_method_to_write_its_attribute() {
    let above = json!({"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 0}});
    let items = json!([
        {
            "label": "add($price, $count, $gift = ...)", "filterText": "add", "kind": 2,
            "insertTextFormat": 2, "insertText": "add(${1:\\$price}, ${2:\\$count})$0",
        },
        {
            "label": "str_replace", "filterText": "str_replace", "kind": 3,
            "insertTextFormat": 2, "insertText": "str_replace()$0",
        },
        {
            "label": "kind(int $scale): int", "filterText": "kind", "kind": 2, "insertTextFormat": 2,
            "insertText": "public function kind(int \\$scale): int\n{\n    $0\n}",
            "additionalTextEdits": [{"range": above, "newText": "    #[\\Override]\n"}],
        },
    ]);
    let text = "<?php class Box {\n\n}\n";
    let (_scratch, mut app) = offered("phpantom_lsp", ("main.php", text), &items);
    reads(&mut app, "a d C-M-i", &["    add($price, $count)"]);
    let state = reads(&mut app, "$ a TAB 2 )", &["    add($a, 2)"]);
    assert_eq!(state["cursor"]["column"], 14, "{state}");
    let state = reads(&mut app, "C-a C-k TAB s t r C-M-i", &["    str_replace()"]);
    assert_eq!(state["cursor"]["column"], 17, "{state}");
    let head = [
        "    #[\\Override]",
        "    public function kind(int $scale): int",
        "    {",
    ];
    reads(&mut app, "C-a C-k TAB k i n d C-M-i", &head);
    let whole = [&head[..], &["        x", "    }"]].concat();
    reads(&mut app, "x", &whole);
}

/// sourcekit-lsp hands Objective-C to clangd: a message goes in with its parts, before its closer.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_objective_c_message_has_all_its_parts() {
    let items = json!([{
        "label": " addPrice:(int) count:(int)", "filterText": "addPrice:count:", "kind": 2,
        "insertTextFormat": 2, "insertText": "addPrice:${1:(int)} count:${2:(int)}",
    }]);
    let (_scratch, mut app) = offered("sourcekit-lsp", ("b.m", "// A box.\n\n"), &items);
    let parts = ["[box addPrice:(int) count:(int)]"];
    reads(&mut app, "[ b o x SPC a d C-M-i", &parts);
    let state = reads(&mut app, "1 TAB 2", &["[box addPrice:1 count:2]"]);
    assert_eq!(state["cursor"]["column"], 23, "before the closer: {state}");
    let state = reads(&mut app, "TAB ] ;", &["[box addPrice:1 count:2];"]);
    assert_eq!(state["cursor"]["column"], 25, "{state}");
}

/// phpantom_lsp serves Blade's templates too: a call in an echo is filled in, and its closer stays.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_call_in_a_blade_echo_has_its_arguments_and_the_echo_stays_closed() {
    let items = json!([{
        "label": "add($price, $count, $gift = ...)", "filterText": "add", "kind": 2,
        "insertTextFormat": 2, "insertText": "add(${1:\\$price}, ${2:\\$count})$0",
    }]);
    let text = "{{-- A box. --}}\n{{ $box-> }}\n";
    let (_scratch, mut app) = offered("phpantom_lsp", ("show.blade.php", text), &items);
    let state = reads(
        &mut app,
        "C-e C-b C-b C-b a d C-M-i",
        &["{{ $box->add($price, $count) }}"],
    );
    assert_eq!(state["cursor"]["column"], 19, "after the first: {state}");
    reads(&mut app, "$ a", &["{{ $box->add($a, $count) }}"]);
    let state = reads(&mut app, "TAB 2 )", &["{{ $box->add($a, 2) }}"]);
    assert_eq!(state["cursor"]["column"], 19, "before the closer: {state}");
}

/// Dart's server indents a template's lines itself, and says so.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dart_call_has_its_arguments_and_a_template_goes_in_as_it_is() {
    let items = json!([
        {
            "label": "fill(…)", "filterText": "fill", "kind": 2, "insertTextFormat": 2,
            "insertText": "fill(${1:price}, unit: ${2:unit})",
        },
        {
            "label": "only(…)", "filterText": "only", "kind": 2, "insertTextFormat": 2,
            "insertText": "only(${0:price})",
        },
        {
            "label": "while", "kind": 15, "insertTextFormat": 2, "insertTextMode": 1,
            "insertText": "while (${1:condition}) {\n    $0\n  }",
        },
    ]);
    let text = "void main() {\n\n}\n";
    let (_scratch, mut app) = offered("dart", ("main.dart", text), &items);
    reads(&mut app, "f i C-M-i", &["  fill(price, unit: unit)"]);
    let state = reads(&mut app, "1 TAB 2 )", &["  fill(1, unit: 2)"]);
    assert_eq!(state["cursor"]["column"], 18, "{state}");
    // The one argument is the last stop.
    reads(&mut app, "C-a C-k TAB o n C-M-i", &["  only(price)"]);
    let state = reads(&mut app, "5 )", &["  only(5)"]);
    assert_eq!(state["cursor"]["column"], 9, "{state}");
    let lines = ["  while (condition) {", "", "  }"];
    reads(&mut app, "C-a C-k TAB w h C-M-i", &lines);
    reads(&mut app, "a TAB x", &["  while (a) {", "    x", "  }"]);
}

/// Java's server gives a call's snippet to match by, so that `co` would find `add` by its `count`.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_java_call_is_found_by_its_name_and_not_by_its_arguments() {
    let item = |label: &str, text: &str| {
        json!({
            "label": label, "filterText": text, "kind": 2,
            "insertTextFormat": 2, "insertText": text,
        })
    };
    let items = json!([
        item(
            "add(int price, int count) : int",
            "add(${1:price}, ${2:count})",
        ),
        item("countAll(int from) : int", "countAll(${1:from})"),
        item("clear() : void", "clear();"),
    ]);
    let text = "class Main {\n\n}\n";
    let (_scratch, mut app) = offered("jdtls", ("Main.java", text), &items);
    // The only match goes in at once.
    reads(&mut app, "c o C-M-i", &["    countAll(from)"]);
    reads(
        &mut app,
        "C-a C-k TAB a d C-M-i",
        &["    add(price, count)"],
    );
    let state = reads(&mut app, "1 TAB 2 )", &["    add(1, 2)"]);
    assert_eq!(state["cursor"]["column"], 13, "{state}");
    reads(&mut app, "C-a C-k TAB c l C-M-i", &["    clear();"]);
}

/// An element with the attribute it must have, whose values are picked from the list; its text starts at
/// the `<`, before the word.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_xml_element_has_its_attribute_picked_from_its_values() {
    let range = json!({"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 3}});
    let text = "<item kind=\"${1|small,large|}\">$2</item>$0";
    let items = json!([{
        "label": "item", "filterText": "<item", "kind": 10, "insertTextFormat": 2,
        "textEdit": {"range": range, "newText": text},
    }]);
    let (_scratch, mut app) = offered("lemminx", ("a.xml", "<!-- a -->\n\n"), &items);
    app.send_keys("C-a C-k < i t C-M-i");
    app.wait_for("the values", |state| state["popup"]["count"] == 2);
    let state = reads(
        &mut app,
        "C-n TAB x TAB",
        &["<item kind=\"large\">x</item>"],
    );
    assert_eq!(state["cursor"]["column"], 27, "{state}");
}

/// A template of Bash's server comes with no range, and a `-` in its name.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_bash_template_takes_the_place_of_all_that_is_typed_of_its_name() {
    let items = json!([{
        "label": "if-else", "kind": 15, "insertTextFormat": 2,
        "insertText": "if ${1:condition}; then\n\t${2:command ...}\nelse\n\t${3:command ...}\nfi",
    }]);
    let (_scratch, mut app) = offered(
        "bash-language-server",
        ("a.sh", "#!/bin/bash\n\nif true; then\n  :\nfi\n"),
        &items,
    );
    let lines = [
        "if condition; then",
        "  command ...",
        "else",
        "  command ...",
        "fi",
    ];
    reads(&mut app, "i f - e C-M-i", &lines);
    let lines = ["if a; then", "  b", "else", "  c", "fi"];
    reads(&mut app, "a TAB b TAB c", &lines);
}

/// Docker's server sends an instruction with its arguments, just's a function whose last argument need
/// not be given: its comma is in the stop, so that one key takes both away.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_dockerfile_s_instruction_and_a_justfile_s_function_have_their_arguments() {
    let range = json!({"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 2}});
    let items = json!([{
        "label": "COPY source dest", "kind": 14, "insertTextFormat": 2,
        "textEdit": {"range": range, "newText": "COPY ${1:source} ${2:dest}"},
    }]);
    let text = "FROM scratch\n\n";
    let (_scratch, mut app) = offered("docker-langserver", ("Dockerfile", text), &items);
    reads(&mut app, "c o C-M-i", &["COPY source dest"]);
    reads(&mut app, "a TAB b", &["COPY a b"]);
    drop(app);
    let items = json!([{
        "label": "join", "kind": 3, "insertTextFormat": 2,
        "insertText": "join(${1:a:string}, ${2:b:string}${3:, more:string...})",
    }]);
    let (_scratch, mut app) = offered("just-lsp", ("justfile", "a := \"1\"\n\n"), &items);
    let whole = "b := join(a:string, b:string, more:string...)";
    reads(&mut app, "b SPC : = SPC j o C-M-i", &[whole]);
    let state = reads(&mut app, "a TAB a TAB DEL TAB", &["b := join(a, a)"]);
    assert_eq!(state["cursor"]["column"], 15, "{state}");
}

/// The author, 2026-12-31: with the list open over an argument, `TAB` leaves what is typed and goes to
/// the next one, until the person moves in the list.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn tab_leaves_what_is_typed_in_an_argument_until_the_person_moves_in_the_list() {
    let item = |text: &str| {
        let name = text.split('(').next();
        json!({
            "label": name, "filterText": name, "kind": 3,
            "insertTextFormat": 2, "insertText": text,
        })
    };
    let items = json!([
        item("add(${1:one}, ${2:two})"),
        item("total"),
        item("totals"),
    ]);
    let text = "package cart\n\n";
    let (_scratch, mut app) = offered("gopls", ("cart.go", text), &items);
    let list = |app: &mut App| {
        app.wait_for("the list", |state| state["popup"]["count"] == 2);
    };
    reads(&mut app, "a d C-M-i", &["add(one, two)"]);
    app.send_keys("t o t");
    list(&mut app);
    let state = reads(&mut app, "TAB 2 )", &["add(tot, 2)"]);
    assert_eq!(state["cursor"]["column"], 11, "{state}");
    // The second row, moved to, goes in; the cursor stays in the argument.
    reads(&mut app, "C-a C-k a d C-M-i", &["add(one, two)"]);
    app.send_keys("t o t");
    list(&mut app);
    reads(&mut app, "C-n TAB", &["add(totals, two)"]);
    reads(&mut app, "TAB 2 )", &["add(totals, 2)"]);
}

/// A server that says an item's `use` line only once its first argument is typed: each line still
/// goes in, also where a call was put in over that argument meanwhile, and the arguments go on. The
/// last call brings a `;` where one is, which stays one.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn use_lines_that_come_while_an_argument_is_typed_all_go_in() {
    let names = ["one", "two", "three", "four", "five"];
    let items = names.map(|name| {
        json!({
            "label": name, "kind": 3, "insertTextFormat": 2,
            "insertText": format!("{name}(${{1:a}}, ${{2:b}}){}$0", if name == "two" { "" } else { ";" }),
        })
    });
    let start = json!({"line": 0, "character": 0});
    let mut resolves: Vec<Value> = (names.iter().enumerate())
        .map(|(at, name)| {
            json!({"method": "completionItem/resolve", "nth": at + 1, "do": [
                {"hold": {"label": name, "additionalTextEdits": [
                    {"range": {"start": start, "end": start}, "newText": format!("use {name};\n")},
                ]}},
            ]})
        })
        .collect();
    // Each answer is kept back until the file is saved.
    resolves.push(json!({"method": "textDocument/didSave", "do": [{"release": true}]}));
    let (_scratch, mut app) = offered_and_resolved(
        "rust-analyzer",
        ("main.rs", "fn main() {\n\n}\n"),
        &json!(items),
        &resolves,
    );
    let rows = |state: &Value| -> Vec<String> {
        let rows = state["text"]["rows"].as_array().into_iter().flatten();
        rows.filter_map(|row| Some(row.as_str()?.trim().to_owned()))
            .collect()
    };
    let has = |app: &mut App, keys: &str, line: &str| {
        app.send_keys(keys);
        app.wait_for(&format!("{line} after {keys}"), |state| {
            rows(state).iter().any(|row| row == line)
        });
    };
    let answered = |app: &mut App, name: &str| {
        app.send_keys("C-x C-s");
        app.wait_for(&format!("the line of {name}"), |state| {
            rows(state)[0] == format!("use {name};")
        });
    };
    // A call over the argument of another, whose line has not come.
    has(&mut app, "o n C-M-i", "one(a, b);");
    has(&mut app, "t w C-M-i", "one(two(a, b), b);");
    has(&mut app, "7", "one(two(7, b), b);");
    answered(&mut app, "one");
    answered(&mut app, "two");
    has(&mut app, "8 TAB 9 TAB TAB 1 TAB", "one(two(78, 9), 1);");
    for name in &names[2..4] {
        // Two letters, as three would ask by themselves, and for a resolve of their own.
        let keys = format!("RET {} {} C-M-i", &name[..1], &name[1..2]);
        has(&mut app, &keys, &format!("{name}(a, b);"));
        has(&mut app, "1", &format!("{name}(1, b);"));
        answered(&mut app, name);
        has(&mut app, "2 TAB 3 TAB", &format!("{name}(12, 3);"));
    }
    has(&mut app, "RET ; C-b f i C-M-i", "five(a, b);");
    has(&mut app, "1", "five(1, b);");
    answered(&mut app, "five");
    has(&mut app, "TAB 2 TAB", "five(1, 2);");
    let state = app.state();
    let lines = rows(&state);
    let uses = lines.iter().filter(|row| row.starts_with("use ")).count();
    assert_eq!(uses, names.len(), "{lines:?}");
}
