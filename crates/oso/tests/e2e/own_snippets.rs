//! A person's own snippets in the running app (ADR 0383): beside a server's rows and first, with no
//! server at all, in prose by `C-M-i` alone, and one saved in oso there a moment later.
//!
//! Must not depend on: a real server or the person's files. The snippets are beside the flow's own
//! `config.toml`.

use std::path::Path;

use serde_json::{Value, json};

use super::config::set_mode;
use super::harness::{App, Scratch};
use super::lsp::{fake_as, lsp_log_with};
use super::starts::{project, record_line};

const TEST: &[u8] = b"description = \"A test\"\n---\n#[test]\nfn ${1:name}() {\n    $0\n}\n";

/// The words of the list's rows, none with no list.
fn rows(state: &Value) -> Vec<String> {
    (state["popup"]["rows"].as_array().into_iter().flatten())
        .filter_map(|row| row.as_str().map(str::to_owned))
        .collect()
}

/// Visits `path`, and waits until it is read: what is typed before goes nowhere.
fn visit(app: &mut App, path: &Path) {
    app.open_file(path);
    let name = path.file_name().unwrap().to_str().unwrap();
    app.wait_for(name, |state| {
        state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
    });
}

fn line(state: &Value, at: usize) -> String {
    let row = state["text"]["rows"][at].as_str().unwrap_or("");
    row.trim_end().to_owned()
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn own_snippets_lead_a_server_s_rows_and_are_filled_in() {
    let scratch = Scratch::new("own-snippets");
    set_mode(scratch.path(), 0o700);
    let item =
        |name: &str| json!({"label": name, "filterText": name, "kind": 3, "insertText": name});
    let rules = json!([
        {"method": "initialize", "do": [{"reply": {"capabilities": {
            "positionEncoding": "utf-8",
            "textDocumentSync": {"openClose": true, "change": 2, "save": true},
            "completionProvider": {"triggerCharacters": ["."]},
        }}}]},
        {"method": "textDocument/completion", "do": [
            {"reply": {"isIncomplete": false, "items": [item("tf_all"), item("tf_of")]}},
        ]},
        {"method": "shutdown", "do": [{"reply": null}]},
    ]);
    let config = fake_as(&scratch, "rust-analyzer", &rules);
    scratch.write("conf/snippets/rust/tfn", TEST);
    let root = project(&scratch, "proj", &["main.rs"]);
    scratch.write("proj/src/main.rs", b"mod tests {\n\n}\n");
    let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
    set_mode(&record, 0o600);
    let file = root.join("src/main.rs");
    let mut app = App::start_with_file_config_and_env(&file, scratch.path(), &config, &[]);
    app.wait_until_ready();
    lsp_log_with(&mut app, "main.rs", "stderr: doc ", 1);
    app.send_keys("C-n TAB t f C-M-i");
    let state = app.wait_for("the list", |state| rows(state).len() == 3);
    assert_eq!(rows(&state), ["tfn", "tf_all", "tf_of"], "{state}");
    app.send_keys("RET o n e TAB x");
    app.wait_for("the test", |state| {
        line(state, 1) == "    #[test]"
            && line(state, 2) == "    fn one() {"
            && line(state, 3) == "        x"
            && line(state, 4) == "    }"
    });
    // A member's list is the server's alone.
    app.send_keys("; RET a .");
    let state = app.wait_for("the server's rows", |state| !rows(state).is_empty());
    assert_eq!(rows(&state), ["tf_all", "tf_of"], "{state}");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn own_snippets_are_there_with_no_server_and_in_prose_when_asked() {
    let scratch = Scratch::new("own-snippets-alone");
    set_mode(scratch.path(), 0o700);
    // No server of the person's Mac answers here.
    let config = scratch.write(
        "conf/config.toml",
        b"[lsp.servers.bash-language-server]\nenabled = false\n",
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    scratch.write(
        "conf/snippets/bash/each",
        b"for ${1:f} in $2; do\n\t$0\ndone\n",
    );
    scratch.write("conf/snippets/sign", b"-- ${1:me}\n");
    let script = scratch.write("run.sh", b"");
    let note = scratch.write("note.md", b"");
    let mut app = App::start_with_config(Some(&script), scratch.path(), &config);
    app.wait_until_ready();
    app.send_keys("e a c");
    app.wait_for("the list by itself", |state| rows(state) == ["each"]);
    app.send_keys("RET x TAB * TAB y");
    app.wait_for("the loop", |state| {
        line(state, 0) == "for x in *; do"
            && line(state, 1).trim() == "y"
            && line(state, 2) == "done"
    });
    // In prose only when asked. A key after a rest shows that none opened.
    visit(&mut app, &note);
    app.send_keys("s i g");
    std::thread::sleep(std::time::Duration::from_millis(600));
    assert_eq!(rows(&app.state()), Vec::<String>::new());
    app.send_keys("C-M-i");
    app.wait_for("the signature", |state| line(state, 0) == "-- me");
    // One saved in oso is there a moment later.
    let new = scratch.path().join("conf/snippets/markdown");
    std::fs::create_dir(&new).unwrap();
    visit(
        &mut app,
        &scratch.write("conf/snippets/markdown/todo", b"x"),
    );
    app.send_keys("C-k - SPC [ SPC ] SPC C-x C-s");
    visit(&mut app, &note);
    app.send_keys("C-e RET t o d");
    ask_until(&mut app, 1, "- [ ]");
}

/// Presses `C-M-i` until line `at` is `text`: a file saved counts a moment later.
fn ask_until(app: &mut App, at: usize, text: &str) {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        app.send_keys("C-M-i");
        std::thread::sleep(std::time::Duration::from_millis(300));
        if line(&app.state(), at) == text {
            break;
        }
        assert!(std::time::Instant::now() < until, "{}", app.state());
    }
}

/// Starts oso with a shell script that has `text`, and no snippets beside its `config.toml`.
fn with_a_script(scratch: &Scratch, text: &[u8]) -> App {
    set_mode(scratch.path(), 0o700);
    let config = scratch.write(
        "conf/config.toml",
        b"[lsp.servers.bash-language-server]\nenabled = false\n",
    );
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let script = scratch.write("run.sh", text);
    let mut app = App::start_with_config(Some(&script), scratch.path(), &config);
    app.wait_until_ready();
    app
}

/// Runs `new-snippet` and answers `word`.
fn new_snippet(app: &mut App, word: &str) {
    app.send_keys("M-x n e w - s n i p p e t RET");
    app.wait_for("the prompt", |state| {
        state["prompts"][0]["prompt"] == "Word for a new snippet: "
    });
    app.send_keys(&format!("{word} RET"));
}

fn says(app: &mut App, words: &str) {
    app.wait_for(words, |state| {
        state["echo"]
            .as_str()
            .is_some_and(|said| said.contains(words))
    });
}

/// Waits for the buffer `name`, then saves it until `file` is there: in a folder not there yet, oso cannot
/// tell where a file leads, so it tells the channel nothing else of its buffer (ADR 0044).
fn save_unseen(app: &mut App, name: &str, file: &Path) {
    app.wait_for(name, |state| state["buffer"]["name"] == name);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(20);
    while !file.is_file() {
        assert!(std::time::Instant::now() < until, "{}", app.state());
        app.send_keys("C-x C-s");
        std::thread::sleep(std::time::Duration::from_millis(300));
    }
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_new_snippet_has_the_selected_text_and_is_there_once_saved() {
    let scratch = Scratch::new("new-snippet");
    let text = b"  if x; then\n    echo \"$HOME\"\n  fi\n";
    let mut app = with_a_script(&scratch, text);
    app.send_keys("C-x h");
    new_snippet(&mut app, "i f f");
    app.wait_for("the new file", |state| state["buffer"]["name"] == "iff");
    let all = scratch.path().join("conf/snippets");
    assert!(!all.exists(), "nothing is written before the save");
    let file = all.join("bash/iff");
    save_unseen(&mut app, "iff", &file);
    let kept = std::fs::read_to_string(&file).unwrap();
    assert_eq!(kept, "if x; then\n  echo \"\\$HOME\"\nfi\n");
    visit(&mut app, &scratch.path().join("run.sh"));
    app.send_keys("C-g M-> i f f");
    ask_until(&mut app, 4, "  echo \"$HOME\"");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn new_snippet_says_what_it_does_and_opens_the_one_there() {
    let scratch = Scratch::new("new-snippet-says");
    scratch.write("conf/snippets/bash/two", b"two\n");
    let mut app = with_a_script(&scratch, b"\techo $x\n");
    new_snippet(&mut app, "- >");
    says(&mut app, "word = ");
    app.send_keys("C-x h");
    new_snippet(&mut app, "o n e");
    says(&mut app, "New snippet bash/one");
    assert_eq!(line(&app.state(), 0), "echo \\$x");
    // The one there opens as it is, and the selected text stays out of it.
    visit(&mut app, &scratch.path().join("run.sh"));
    app.send_keys("C-x h");
    new_snippet(&mut app, "t w o");
    says(&mut app, "bash/two is there already");
    assert_eq!(line(&app.state(), 0), "two");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_new_snippet_with_text_of_a_secret_file_is_withheld_too() {
    let scratch = Scratch::new("new-snippet-secret");
    // Both are there, so that only the text's origin tells the new files apart.
    scratch.write("conf/snippets/bash/two", b"two\n");
    scratch.write("conf/snippets/fundamental/two", b"two\n");
    let mut app = with_a_script(&scratch, b"echo\n");
    app.send_keys("C-x h");
    new_snippet(&mut app, "o n e");
    // While it loads, any file counts as one that may hold secrets.
    let read = |state: &Value, name: &str| {
        state["buffer"]["name"] == name && state["buffer"]["loading"].is_null()
    };
    let state = app.wait_for("the plain one", |state| read(state, "one"));
    assert_eq!(state["buffer"]["secret"], false, "{state}");
    app.open_file(&scratch.write("credentials", b"token\n"));
    app.wait_for("the secret file", |state| read(state, "credentials"));
    // Its prompt and messages are withheld from the channel, so no word of them is waited for.
    std::thread::sleep(std::time::Duration::from_millis(500));
    app.send_keys("C-x h M-x n e w - s n i p p e t RET s e c RET");
    let state = app.wait_for("the new file", |state| read(state, "sec"));
    assert_eq!(state["buffer"]["secret"], true, "{state}");
    save_unseen(
        &mut app,
        "sec",
        &scratch.path().join("conf/snippets/fundamental/sec"),
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_new_snippet_is_not_saved_through_a_link_to_nowhere_and_is_once_it_is_mended() {
    let scratch = Scratch::new("new-snippet-link");
    let mut app = with_a_script(&scratch, b"echo\n");
    let gone = scratch.path().join("gone");
    std::os::unix::fs::symlink(&gone, scratch.path().join("conf/snippets")).unwrap();
    app.send_keys("C-x h");
    new_snippet(&mut app, "o n e");
    app.wait_for("the new file", |state| state["buffer"]["name"] == "one");
    app.send_keys("C-x C-s");
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert!(!gone.exists());
    std::fs::create_dir(&gone).unwrap();
    let file = gone.join("bash/one");
    save_unseen(&mut app, "one", &file);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "echo\n");
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_choice_opens_the_list_of_its_values() {
    let scratch = Scratch::new("own-snippets-choice");
    scratch.write(
        "conf/snippets/bash/opt",
        b"set ${1|-e,-u,-o pipefail|} # ${2:why} $1\n",
    );
    let mut app = with_a_script(&scratch, b"");
    app.send_keys("o p t");
    app.wait_for("the list", |state| rows(state) == ["opt"]);
    app.send_keys("RET");
    let values = ["-e", "-u", "-o pipefail"];
    app.wait_for("the values", |state| rows(state) == values);
    // Kept, and back to it.
    app.send_keys("TAB");
    app.wait_for("the next place", |state| rows(state).is_empty());
    app.send_keys("S-TAB");
    app.wait_for("the values again", |state| rows(state) == values);
    app.send_keys("C-n C-n TAB n o w");
    app.wait_for("the value at both places", |state| {
        line(state, 0) == "set -o pipefail # now -o pipefail" && rows(state).is_empty()
    });
}
