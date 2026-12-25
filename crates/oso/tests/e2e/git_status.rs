//! A git status in a running instance (ADR 0127, step 1a): refused in a restricted project,
//! then `C-x g` in a trusted one lists its untracked and unstaged files; `n` and `TAB` show a
//! file's hunks; `s` stages one hunk alone, `U` unstages it, `s` on a section stages its
//! files; `RET` visits a hunk's line; `q` goes back. And an agent's save in the repository
//! runs no git: the status is only marked stale until the person's next key in it, while a
//! save of the person's reads it again. Once its project's trust was taken back and given again,
//! `g` reads it. With marks as images, as they are unless told, icons and a change's bar are drawn
//! over blanks (ADR 0355); the other flows turn them off, and read the rows as text.
//!
//! Must not depend on: the app's internals, or logic a lower layer can test. The layout, the
//! staging and the keys have their own tests.

use std::path::{Path, PathBuf};

use super::agent::{insert, let_in};
use super::config::set_mode;
use super::harness::{App, Scratch};
use super::review::{git, rows};
use super::row_heights::{grid, numbers};
use super::{cursor, typing};

const TEXT: &str = "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n11\n12\n13\n14\n15\n";

/// A committed project, `proj-git`, with `a.txt` changed near its start and its end and
/// `new.txt` untracked; returns `a.txt`.
pub(super) fn project(scratch: &Scratch) -> PathBuf {
    let file = scratch.write("proj-git/a.txt", TEXT.as_bytes());
    let root = scratch.path().join("proj-git");
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["add", "-A"]);
    git(
        &root,
        &[
            "-c",
            "user.name=e2e",
            "-c",
            "user.email=e2e@example.invalid",
            "commit",
            "-q",
            "--no-gpg-sign",
            "-m",
            "base",
        ],
    );
    // Lines 2 and 14 only: a replace of "2\n" would change line 12 too.
    let changed = TEXT
        .replacen("\n2\n", "\ntwo\n", 1)
        .replace("\n14\n", "\nfourteen\n");
    std::fs::write(&file, changed).unwrap();
    scratch.write("proj-git/new.txt", b"new\n");
    file
}

/// The status's rows once `done` holds for them, or the last read after 5 s.
pub(super) fn rows_until(app: &mut App, done: impl Fn(&[String]) -> bool) -> Vec<String> {
    let mut seen = Vec::new();
    for _ in 0..200 {
        seen = rows(app, 40);
        if done(&seen) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    seen
}

pub(super) fn has(rows: &[String], row: &str) -> bool {
    rows.iter().any(|shown| shown == row)
}

/// The row point is on.
fn at_point(app: &mut App) -> String {
    let (row, _) = cursor(&app.state());
    let shown = rows(app, 40);
    shown
        .get(usize::try_from(row).unwrap())
        .cloned()
        .unwrap_or_default()
}

/// No language server of the machine's starts in the trusted repository (ADR 0138), and no icon
/// takes room in a status's rows (ADR 0355).
const AS_TEXT: &str = "[lsp]\nstart = \"manual\"\n[ui]\nmarks = \"text\"\n";
/// The same with the icons, and the bars of changes.
const WITH_ICONS: &str = "[lsp]\nstart = \"manual\"\n";

fn started(scratch: &Scratch, file: &Path, config: &str) -> App {
    // The configuration in a directory of its own: the agent never saves into it, and the
    // project is beside it.
    set_mode(scratch.path(), 0o700);
    let config = scratch.write("conf/config.toml", config.as_bytes());
    set_mode(&scratch.path().join("conf"), 0o700);
    set_mode(&config, 0o644);
    let mut app = App::start_with_config(Some(file), scratch.path(), &config);
    app.wait_until_ready();
    app.wait_for("the project", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("  proj-git  restricted  "))
    });
    app
}

/// An instance on `file`, whose status `C-x g` first refuses, as its project is restricted, then
/// shows once the project is trusted.
pub(super) fn trusted_status(scratch: &Scratch, file: &Path) -> App {
    trusted_status_with(scratch, file, AS_TEXT)
}

fn trusted_status_with(scratch: &Scratch, file: &Path, config: &str) -> App {
    let mut app = started(scratch, file, config);
    // A restricted project runs no git: the status refuses.
    app.send_keys("C-x g");
    let state = app.state();
    assert_eq!(
        state["echo"],
        "The status runs git, which this project is not trusted to run: M-x trust-project"
    );
    assert_eq!(state["buffer"]["name"], "a.txt");
    app.send_keys(&format!("M-x {} RET y", typing("trust-project")));
    app.wait_for("the trust", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("Trusted "))
    });
    app.send_keys("C-x g");
    app.wait_for("the status", |state| {
        state["buffer"]["name"] == "*git: proj-git*"
    });
    // The status then reads the branch's pull request on a thread of its own and, with no
    // GitHub remote here, says once why there is none (`pr_head_read`'s error). Said late, that
    // notice would take the place of what the next keys say, as a refusal or `Copied`, before a
    // test reads it. A head read that came to say nothing here would leave this to time out.
    app.wait_for("the pull request's notice", |state| {
        state["echo"]
            .as_str()
            .is_some_and(|echo| echo.starts_with("PR: "))
    });
    app
}

/// Takes the trust of the project the window shows back there, does `meanwhile`, sees `g` say
/// `refused`, and trusts the project again, from the same buffer.
pub(super) fn untrusted_then_trusted(app: &mut App, refused: &str, meanwhile: impl Fn()) {
    let buffer = app.state()["buffer"]["name"].clone();
    app.send_keys(&format!("M-x {} RET", typing("untrust-project")));
    app.wait_for("the trust taken back", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.ends_with(" is restricted again"))
    });
    meanwhile();
    app.send_keys("g");
    assert_eq!(app.state()["echo"], refused);
    app.send_keys(&format!("M-x {} RET y", typing("trust-project")));
    let state = app.wait_for("the trust", |state| {
        (state["echo"].as_str()).is_some_and(|echo| echo.starts_with("Trusted "))
    });
    assert_eq!(state["buffer"]["name"], buffer);
}

/// A status whose project's trust was taken back runs no git, and says so; once the project is
/// trusted again, from the status itself, `g` reads it (ADR 0114, as amended).
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_status_reads_again_on_g_once_its_project_is_trusted_again() {
    let scratch = Scratch::new("git-status-trusted-again");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    // Read whole first: a read under way as the trust goes says so late, over what comes next.
    let whole =
        |rows: &[String]| has(rows, "Unstaged changes (1)") && has(rows, "Untracked files (1)");
    let shown = rows_until(&mut app, whole);
    assert!(whole(&shown), "{shown:?}");
    let refused =
        "The status runs git, which this project is not trusted to run: M-x trust-project";
    untrusted_then_trusted(&mut app, refused, || {
        std::fs::write(file.with_file_name("later.txt"), "later\n").unwrap();
    });
    app.send_keys("g");
    let later = |rows: &[String]| rows.iter().any(|row| row.contains("later.txt"));
    let shown = rows_until(&mut app, later);
    assert!(later(&shown), "{shown:?}");
}

/// From a hunk's header, `RET` on its line `+fourteen` visits the file at line 14, and `C-x g`
/// comes back.
fn visit_fourteen(app: &mut App) {
    let line = rows(app, 40)
        .iter()
        .position(|row| row == "+fourteen")
        .unwrap();
    let (row, _) = cursor(&app.state());
    for _ in row..u64::try_from(line).unwrap() {
        app.send_keys("C-n");
    }
    assert_eq!(at_point(app), "+fourteen");
    app.send_keys("RET");
    let state = app.wait_for("the file", |state| state["buffer"]["name"] == "a.txt");
    assert_eq!(cursor(&state).0, 13);
    app.send_keys("C-x g");
    app.wait_for("the status", |state| {
        state["buffer"]["name"] == "*git: proj-git*"
    });
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_status_stages_a_hunk_alone_unstages_it_and_stages_a_section() {
    let scratch = Scratch::new("git-status-flow");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    let shown = rows_until(&mut app, |rows| has(rows, "M  a.txt  +2 -2"));
    assert!(shown[0].starts_with("Head:     main "), "{shown:?}");
    assert!(shown[0].ends_with(" base"), "{shown:?}");
    for row in ["Untracked files (1)", "?  new.txt", "Unstaged changes (1)"] {
        assert!(has(&shown, row), "{row}: {shown:?}");
    }
    // Point starts on the first section's heading; `n` walks the headings.
    assert_eq!(at_point(&mut app), "Untracked files (1)");
    app.send_keys("n n n");
    assert_eq!(at_point(&mut app), "M  a.txt  +2 -2");

    // `TAB` shows the file's two hunks; `n` goes to the first.
    app.send_keys("TAB");
    let shown = rows_until(&mut app, |rows| has(rows, "+fourteen"));
    assert!(has(&shown, "@@ -1,5 +1,5 @@"), "{shown:?}");
    assert_eq!(at_point(&mut app), "M  a.txt  +2 -2");
    app.send_keys("n");
    assert_eq!(at_point(&mut app), "@@ -1,5 +1,5 @@");

    // `s` stages that hunk alone.
    app.send_keys("s");
    let shown = rows_until(&mut app, |rows| has(rows, "Staged changes (1)"));
    assert_eq!(app.state()["echo"], "Staged a hunk");
    assert!(has(&shown, "M  a.txt  +1 -1"), "{shown:?}");
    let unstaged = shown
        .iter()
        .position(|row| row == "Unstaged changes (1)")
        .unwrap();
    let staged = shown
        .iter()
        .position(|row| row == "Staged changes (1)")
        .unwrap();
    assert!(unstaged < staged);
    // The unstaged side still holds the other hunk, open, and point is on it.
    assert!(has(&shown, "+fourteen"), "{shown:?}");
    assert!(!has(&shown, "+two"), "{shown:?}");
    assert!(at_point(&mut app).starts_with("@@ -11,"));

    // `RET` on its added line visits the file there.
    visit_fourteen(&mut app);

    // `U` unstages it all again.
    app.send_keys("U");
    let shown = rows_until(&mut app, |rows| !has(rows, "Staged changes (1)"));
    assert_eq!(app.state()["echo"], "Unstaged a file");
    assert!(has(&shown, "M  a.txt  +2 -2"), "{shown:?}");

    // `s` on the untracked section's heading adds its file.
    app.send_keys("M-<");
    app.send_keys("n");
    assert_eq!(at_point(&mut app), "Untracked files (1)");
    app.send_keys("s");
    let shown = rows_until(&mut app, |rows| has(rows, "A  new.txt  +1 -0"));
    assert!(!has(&shown, "Untracked files (1)"), "{shown:?}");

    // `q` goes back to the file.
    app.send_keys("q");
    assert_eq!(app.state()["buffer"]["name"], "a.txt");
}

/// The rows keep blanks where the icons are, so that copying gives no odd character; the icons
/// and the bar past the numbers are drawn over them.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_status_draws_icons_and_the_size_of_a_change_over_blanks() {
    let scratch = Scratch::new("git-status-icons");
    let file = project(&scratch);
    let mut app = trusted_status_with(&scratch, &file, WITH_ICONS);
    let changed = "M     a.txt  +2 -2";
    let shown = rows_until(&mut app, |rows| has(rows, changed));
    for row in ["   Untracked files (1)", "?     new.txt"] {
        assert!(has(&shown, row), "{row}: {shown:?}");
    }
    assert!(shown[0].starts_with("Head:        main "), "{shown:?}");

    let state = app.state();
    let ([x0, y0], [width, height]) = grid(&state);
    let area = &state["windows"][0]["area"];
    let cell = |key: &str| area[key].as_f64().expect("an area's cell");
    let (left, top) = (x0 + cell("column") * width, y0 + cell("row") * height);
    let (tops, picture) = (numbers(&state, "tops"), app.screenshot());
    // Whether anything is drawn in these cells of the row that shows `text`.
    let drawn = |text: &str, columns: std::ops::Range<usize>| {
        let row = (shown.iter().position(|row| row == text)).expect("the row");
        let at = |column: usize| (left + column as f64 * width).round() as u32;
        let y = |row: usize| (top + tops[row] as f64).round() as u32;
        let cells = at(columns.start) + 1..at(columns.end) - 1;
        (picture.foreground_in(cells, y(row) + 1..y(row + 1) - 1)).is_some()
    };
    assert!(drawn(changed, 3..5), "the file's icon");
    assert!(!drawn(changed, 5..6), "the blank past it");
    assert!(drawn("?     new.txt", 3..5), "an untracked file's icon");
    let numbers_end = changed.len();
    assert!(drawn(changed, numbers_end + 2..numbers_end + 14), "its bar");
    assert!(!drawn(changed, numbers_end..numbers_end + 2), "the gap");
    let untracked = "?     new.txt".len();
    assert!(
        !drawn("?     new.txt", untracked..untracked + 14),
        "no bar for a file with no counts"
    );
}

#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn an_agents_save_only_marks_the_status_stale_until_the_persons_key() {
    let scratch = Scratch::new("git-status-agent");
    let file = project(&scratch);
    let mut app = trusted_status(&scratch, &file);
    rows_until(&mut app, |rows| has(rows, "M  a.txt  +2 -2"));
    // The file beside the status, which the person leaves selected.
    app.send_keys(&format!("C-x 3 C-x o C-x b {} RET C-x o", typing("a.txt")));
    assert_eq!(app.state()["buffer"]["name"], "*git: proj-git*");
    let mut agent = let_in(&mut app);
    // An agent cannot select a buffer with keys of its own, so it starts beside the status.
    agent.run("other-window", None, "look").unwrap();
    assert_eq!(app.state()["buffer"]["name"], "a.txt");
    insert(&mut agent, "x");
    let saved = agent.run("save-buffer", None, "change").unwrap();
    assert!(saved.get("waiting").is_none(), "{saved}");
    app.wait_for("the save", |state| state["buffer"]["modified"] == false);
    // The person goes to the status, which is no key in it yet.
    app.send_keys("C-x o");
    let state = app.wait_for("the stale mark", |state| {
        state["modeline"]
            .as_str()
            .is_some_and(|modeline| modeline.contains("stale: g reads it again"))
    });
    assert_eq!(state["buffer"]["name"], "*git: proj-git*");
    // No git ran: the status still shows the file as it was before the agent's save.
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(has(&rows(&mut app, 40), "M  a.txt  +2 -2"));
    // The person's next key in it reads it, and the mark goes.
    app.send_keys("n");
    let shown = rows_until(&mut app, |rows| has(rows, "M  a.txt  +3 -3"));
    assert!(has(&shown, "M  a.txt  +3 -3"), "{shown:?}");
    let modeline = app.state()["modeline"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(!modeline.contains("stale"), "{modeline}");
    // A save the person starts, from the file beside it, reads the status again with no key in
    // it and no mark: `C-x o` back into it reads nothing of itself.
    app.send_keys(&format!("C-x o M-> {} C-x C-s", typing("end")));
    assert_eq!(app.state()["buffer"]["name"], "a.txt");
    app.wait_for("the person's save", |state| {
        state["buffer"]["modified"] == false
    });
    app.send_keys("C-x o");
    assert_eq!(app.state()["buffer"]["name"], "*git: proj-git*");
    let shown = rows_until(&mut app, |rows| has(rows, "M  a.txt  +4 -3"));
    assert!(has(&shown, "M  a.txt  +4 -3"), "{shown:?}");
    let modeline = app.state()["modeline"]
        .as_str()
        .unwrap_or_default()
        .to_owned();
    assert!(!modeline.contains("stale"), "{modeline}");
}
