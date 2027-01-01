//! Drawing a Kotlin file's previews (ADR 0360, step 5): the question before a project's first
//! drawing, the picture below the list, one more after the person's save, what a change on disk
//! does, a failed build, a stop, and a project that is not trusted.
//!
//! Must not depend on: Google's `android`, Gradle or an SDK, or logic a lower layer can test. The
//! program is a shell script this flow writes, which copies a picture and answers as `android`
//! does: it builds nothing and reaches nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::Value;

use super::config::set_mode;
use super::harness::{App, Scratch, output_of, process_exists};
use super::images::{PICTURES, bmp};
use super::png::{PICTURE_LEVELS, near};
use super::starts::{project, record_line};

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
pub(super) const SIZE: (u32, u32) = (60, 40);

const CODE: &str =
    "package a\n\n@Preview\n@Composable\nfun Card() {}\n\n@Preview\n@Composable\nfun Other() {}\n";

/// `android`: a line in `log` for each start, then what `mode` says: a slow one, a build that
/// fails, the two pictures of `@PreviewLightDark`, or a picture, blue once the code says so. With no
/// argument it does nothing.
const ANDROID: &str = r#"#!/bin/sh
[ $# = 0 ] && exit
here=$(dirname "$0"); while [ $# -gt 0 ]; do case $1 in --fqn) of=$2;; --output) out=$2;; esac; shift; done
echo "$of $$" >> "$here/log"
case $(cat "$here/mode") in
slow) sleep 60; echo late >> "$here/log";;
broken) echo "e: file:///x/Card.kt:5:1 Unresolved reference"; echo '{"success": false, "globalError": "exit code 1", "results": []}'; exit 1;;
both) cp "$here/red.bmp" "$here/blue.bmp" "$out"
result() { echo "{\"methodFqn\": \"$of\", \"previewId\": \"${of}_$1\", \"imagePath\": \"$out/$2.bmp\"}"; }
echo "{\"success\": true, \"results\": [$(result Dark_d19fbf1f blue), $(result Light_b29dc7a7 red)]}"; exit;;
esac
colour=red; grep -q blue app/src/Card.kt && colour=blue
cp "$here/$colour.bmp" "$out/$of.bmp"
echo "{\"success\": true, \"results\": [{\"methodFqn\": \"$of\", \"previewId\": \"$of\", \"imagePath\": \"$out/$of.bmp\"}]}"
"#;

struct Flow {
    scratch: Scratch,
    file: PathBuf,
    config: PathBuf,
}

impl Flow {
    fn new(name: &str, trusted: bool) -> Self {
        let scratch = Scratch::new(name);
        set_mode(scratch.path(), 0o700);
        let android = scratch.write("tool/android", ANDROID.as_bytes());
        set_mode(&android, 0o755);
        started_once(&android);
        scratch.write("tool/mode", b"draws");
        scratch.write("tool/red.bmp", &bmp(SIZE, RED));
        scratch.write("tool/blue.bmp", &bmp(SIZE, BLUE));
        let file = scratch.write("proj-compose/app/src/Card.kt", CODE.as_bytes());
        scratch.write("proj-compose/settings.gradle.kts", b"");
        scratch.write("proj-compose/app/build.gradle.kts", b"");
        let root = project(&scratch, "proj-compose", &[]);
        // A picture keeps its colours in a window that is not selected too.
        let config = b"[lsp]\nstart = \"manual\"\n[ui]\ninactive_dim = 0.0\n";
        let config = scratch.write("conf/config.toml", config);
        set_mode(&scratch.path().join("conf"), 0o700);
        set_mode(&config, 0o644);
        if trusted {
            let record = scratch.write("conf/trusted-projects", record_line(&root).as_bytes());
            set_mode(&record, 0o600);
        }
        Self {
            scratch,
            file,
            config,
        }
    }

    fn start(&self, modeline: &str) -> App {
        let android = self.scratch.path().join("tool/android");
        let state = self.scratch.path().join("state");
        let env = [
            ("OSO_DEV_ANDROID", android.as_os_str()),
            ("OSO_STATE_DIR", state.as_os_str()),
        ];
        let mut app = App::start_with_file_config_and_env(
            &self.file,
            self.scratch.path(),
            &self.config,
            &env,
        );
        // First, so that the file is judged: what a command says before is withheld, and hides the
        // modeline from the state until the next key.
        app.wait_until_ready();
        app.visual_aids_off();
        app.wait_for("the project", |state| {
            (state["modeline"].as_str()).is_some_and(|line| line.contains(modeline))
        });
        app
    }

    fn mode(&self, mode: &str) {
        fs::write(self.scratch.path().join("tool/mode"), mode).unwrap();
    }

    /// What was drawn, oldest first, each with the process that did.
    fn log(&self) -> Vec<String> {
        let log = fs::read_to_string(self.scratch.path().join("tool/log")).unwrap_or_default();
        log.lines().map(str::to_owned).collect()
    }

    fn wait_for_starts(&self, count: usize) -> String {
        let until = Instant::now() + Duration::from_secs(10);
        while self.log().len() < count && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        let log = self.log();
        assert_eq!(log.len(), count, "{log:?}");
        log[count - 1].clone()
    }
}

/// Starts the stand-in at `path` once with no argument, before oso does: macOS checks a new file as it
/// first runs, which took 9 s once and may take longer than a flow waits for a picture.
pub(super) fn started_once(path: &Path) {
    let path = path.to_str().expect("the scratch folder's name is text");
    output_of("sh", &["-c", "\"$0\"", path]).expect("the stand-in does nothing");
}

/// The list is shown, and says `words`. It is the selected window's buffer.
pub(super) fn list_says(app: &mut App, words: &str) -> Value {
    app.wait_for(words, |state| {
        state["buffer"]["name"] == "*previews*" && state["text"].to_string().contains(words)
    })
}

pub(super) fn has_picture(state: &Value) -> bool {
    (state["text"]["rows"].as_array().into_iter().flatten())
        .any(|row| row["block"].as_u64().is_some_and(|height| height > 0))
}

/// Waits until the window shows a picture of `colour`, at its full strength.
pub(super) fn wait_for_colour(app: &mut App, colour: [u8; 3]) {
    if !PICTURES {
        return;
    }
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        let shot = app.screenshot();
        let count = (shot.rgba.chunks_exact(4))
            .filter(|pixel| near(pixel, colour, PICTURE_LEVELS))
            .count();
        // At its own size in the window's pixels.
        if count == (SIZE.0 * SIZE.1) as usize {
            return;
        }
        if Instant::now() >= until {
            panic!("{count} pixels of {colour:?}: {}", app.state()["text"]);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Whether the process `log` names still runs.
fn runs(log: &str) -> bool {
    let pid = log.split_whitespace().last().unwrap();
    process_exists(pid.parse().unwrap())
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_compose_preview_is_drawn_after_a_question_and_after_the_persons_saves() {
    let flow = Flow::new("previews-compose", true);
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    // No answer yet: nothing runs, and a save starts nothing.
    let state = app.state();
    let question = state["prompts"][0]["prompt"].as_str().unwrap_or_default();
    assert!(
        question.starts_with("Draw proj-compose's previews?"),
        "{state}"
    );
    app.send_keys("n C-x o");
    list_says(&mut app, "Not drawn yet · g draws it");
    assert!(flow.log().is_empty());

    app.send_keys("g");
    // Keys sent together come before the question they lead to.
    app.wait_for("the question", |state| {
        state["prompts"]
            .as_array()
            .is_some_and(|open| !open.is_empty())
    });
    app.send_keys("y");
    let first = flow.wait_for_starts(1);
    assert!(first.starts_with("a.CardKt.Card "), "{first}");
    app.wait_for("the picture", |state| !PICTURES || has_picture(state));
    wait_for_colour(&mut app, RED);

    // Another preview, once: the second look finds it drawn.
    app.send_keys("n");
    assert!(flow.wait_for_starts(2).starts_with("a.CardKt.Other "));
    wait_for_colour(&mut app, RED);
    app.send_keys("p");
    wait_for_colour(&mut app, RED);
    assert_eq!(flow.log().len(), 2, "drawn since the last save");

    // The person's save draws; the code says blue now.
    app.send_keys("C-x o M-> / / SPC b l u e C-x C-s");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    assert!(flow.wait_for_starts(3).starts_with("a.CardKt."));
    wait_for_colour(&mut app, BLUE);

    // A change on disk only makes it old.
    fs::write(&flow.file, format!("{CODE}// blue, again\n")).unwrap();
    app.wait_for("the reload", |state| {
        state["text"].to_string().contains("blue, again")
    });
    app.send_keys("C-x o");
    list_says(&mut app, "old: the code changed · g draws it");
    assert_eq!(flow.log().len(), 3);

    flow.mode("broken");
    app.send_keys("g");
    let state = list_says(&mut app, "Card.kt:5:1");
    assert!(state["text"].to_string().contains("Not drawn"));
    // The state has the words at once, and the old picture's rows until the next frame, which takes them
    // away before it draws.
    app.wait_for("the old picture to go", |state| !has_picture(state));

    // C-g ends one that is under way.
    flow.mode("slow");
    app.send_keys("g");
    let slow = flow.wait_for_starts(5);
    assert!(runs(&slow));
    app.send_keys("C-g");
    let until = Instant::now() + Duration::from_secs(10);
    while runs(&slow) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!runs(&slow));

    // And so does oso's exit, which takes its folder along.
    app.send_keys("g");
    let slow = flow.wait_for_starts(6);
    let _ = app.exchange("exit", None);
    app.wait_for_exit();
    let until = Instant::now() + Duration::from_secs(5);
    while runs(&slow) && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!runs(&slow));
    let left = fs::read_dir(flow.scratch.path().join("state/previews/compose")).unwrap();
    assert_eq!(left.count(), 0);
    assert!(!flow.log().contains(&"late".to_owned()));
}

#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_project_that_is_not_trusted_draws_nothing_and_asks_nothing() {
    let flow = Flow::new("previews-restricted", false);
    let mut app = flow.start("  proj-compose  restricted  ");
    app.run_command("preview-open", None).unwrap();
    assert!(app.state()["prompts"].as_array().is_none_or(Vec::is_empty));
    app.send_keys("C-x o");
    list_says(&mut app, "Not drawn: the project is not trusted");
    app.send_keys("d");
    app.wait_for("the annotation", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("@PreviewLightDark"))
    });
    app.send_keys("z");
    app.wait_for("the refusal", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.contains("at its own size"))
    });
    app.send_keys("g");
    let state = app.state();
    assert!(state["prompts"].as_array().is_none_or(Vec::is_empty));
    app.send_keys("C-x o C-x C-s C-x o n");
    std::thread::sleep(Duration::from_millis(600));
    assert!(flow.log().is_empty());
}

/// `@PreviewLightDark` is two rows, with one picture at a time. Both are drawn at once, so that the
/// second one needs no start of its own.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn the_light_and_the_dark_preview_are_two_rows_drawn_at_once() {
    let flow = Flow::new("previews-light-dark", true);
    let code = "package a\n\n@PreviewLightDark\n@Composable\nfun Card() {}\n";
    fs::write(&flow.file, code).unwrap();
    flow.mode("both");
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    app.send_keys("y C-x o");
    let state = list_says(&mut app, "Card · Light");
    assert!(state["text"].to_string().contains("Card · Dark"), "{state}");
    assert!(flow.wait_for_starts(1).starts_with("a.CardKt.Card "));
    wait_for_colour(&mut app, RED);
    app.send_keys("n");
    wait_for_colour(&mut app, BLUE);
    app.send_keys("p");
    wait_for_colour(&mut app, RED);
    assert_eq!(flow.log().len(), 1);
}

/// The project's own annotation, defined in another file, is a row for each preview it stands for.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_projects_own_annotation_is_two_rows_drawn_at_once() {
    let flow = Flow::new("previews-own", true);
    let code = "package a\n\nimport a.look.Themes\n\n@Themes\n@Composable\nfun Card() {}\n";
    fs::write(&flow.file, code).unwrap();
    let themes = "package a.look\n\n@Preview(name = \"Light\")\n@Preview(name = \"Dark\")\nannotation class Themes\n";
    flow.scratch
        .write("proj-compose/app/src/Themes.kt", themes.as_bytes());
    flow.mode("both");
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    app.send_keys("y C-x o");
    let state = list_says(&mut app, "Card · Light");
    assert!(state["text"].to_string().contains("Card · Dark"), "{state}");
    wait_for_colour(&mut app, RED);
    app.send_keys("n");
    wait_for_colour(&mut app, BLUE);
    assert_eq!(flow.log().len(), 1);
}

/// In a project that is not trusted the own annotations are found too, a changed one after `g`, and
/// nothing is started.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn own_annotations_are_listed_in_a_project_that_is_not_trusted() {
    let flow = Flow::new("previews-own-restricted", false);
    let code = "package a\n\n@Themes\n@Composable\nfun Card() {}\n";
    fs::write(&flow.file, code).unwrap();
    let themes = |name: &str| {
        let text = format!("package a\n\n@Preview(name = \"{name}\")\nannotation class Themes\n");
        (flow.scratch).write("proj-compose/app/src/Themes.kt", text.as_bytes());
    };
    themes("Day");
    let mut app = flow.start("  proj-compose  restricted  ");
    app.run_command("preview-open", None).unwrap();
    app.send_keys("C-x o");
    list_says(&mut app, "Card · Day");
    themes("Night");
    app.send_keys("g");
    list_says(&mut app, "Card · Night");
    assert!(flow.log().is_empty());
}

/// A library's annotation is one row by its name until the function is drawn, and then a row for each
/// picture that the drawing gave.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_librarys_annotation_is_one_row_until_a_drawing_names_its_previews() {
    let flow = Flow::new("previews-library", true);
    let code =
        "package a\n\nimport lib.BrandPreviews\n\n@BrandPreviews\n@Composable\nfun Card() {}\n";
    fs::write(&flow.file, code).unwrap();
    flow.mode("both");
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    app.send_keys("n C-x o");
    list_says(&mut app, "Card · @BrandPreviews");
    list_says(&mut app, "Its previews are known once it is drawn");
    app.send_keys("g");
    agree(&mut app);
    let state = list_says(&mut app, "Card · Dark");
    let text = state["text"].to_string();
    assert!(text.contains("Card · Light"), "{state}");
    assert!(!text.contains("@BrandPreviews"), "{state}");
    wait_for_colour(&mut app, BLUE);
    app.send_keys("n");
    wait_for_colour(&mut app, RED);
    // Drawn again, each row keeps its place.
    app.send_keys("g");
    flow.wait_for_starts(2);
    wait_for_colour(&mut app, RED);
    list_says(&mut app, "Card · Light");
    app.send_keys("p");
    wait_for_colour(&mut app, BLUE);
}

/// A method of a class is not drawn, and what a drawing told of a function of its name is not its own.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_librarys_previews_are_only_those_of_the_function_that_was_drawn() {
    let flow = Flow::new("previews-library-class", true);
    let code = "package a\n\nimport lib.BrandPreviews\n\nclass Box {\n    @BrandPreviews\n    \
                fun Card() {}\n}\n\n@BrandPreviews\nfun Card() {}\n";
    fs::write(&flow.file, code).unwrap();
    flow.mode("both");
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    agree(&mut app);
    app.send_keys("C-x o");
    list_says(&mut app, "Not drawn");
    assert!(flow.log().is_empty(), "the class's own is not drawn");
    app.send_keys("n");
    let state = list_says(&mut app, "Card · Dark");
    let text = state["text"].to_string();
    assert_eq!(text.matches("Card · Dark").count(), 1, "{state}");
    assert_eq!(text.matches("Card · @BrandPreviews").count(), 1, "{state}");
    wait_for_colour(&mut app, BLUE);
}

/// `android` is asked for a function by its name, so of two of one name it is not asked.
#[test]
#[ignore = "opens a window; run with `just e2e`"]
fn a_librarys_previews_are_not_told_of_two_functions_of_one_name() {
    let flow = Flow::new("previews-library-twins", true);
    let code = "package a\n\nimport lib.BrandPreviews\n\n@BrandPreviews\nfun Card() {}\n\n\
                @BrandPreviews\nfun Card(of: Int = 1) {}\n";
    fs::write(&flow.file, code).unwrap();
    flow.mode("both");
    let mut app = flow.start("  proj-compose  ");
    app.run_command("preview-open", None).unwrap();
    agree(&mut app);
    app.send_keys("C-x o");
    let state = list_says(&mut app, "has several functions");
    let text = state["text"].to_string();
    assert_eq!(text.matches("Card · @BrandPreviews").count(), 2, "{state}");
    assert!(!text.contains("Card · Dark"), "{state}");
    assert!(flow.log().is_empty());
}

/// Answers the question before the project's first drawing.
fn agree(app: &mut App) {
    app.wait_for("the question", |state| {
        (state["prompts"].as_array()).is_some_and(|open| !open.is_empty())
    });
    app.send_keys("y");
}
