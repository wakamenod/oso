//! The tangle's flow on synthetic Org files in a scratch directory: what is planned and
//! refused, when the person is asked and what the question lists, what a yes remembers, and
//! what is written. No window: the question opens on an editor of the test's own.
//!
//! Must not depend on: a window, the person's state directory or home; these run on
//! synthetic files in a scratch directory.

use std::fs;
use std::path::{Path, PathBuf};

use oso_core::buffer::{Baseline, Buffer, ChangedBy, Replacement};
use oso_core::editor::Editor;
use oso_core::org::tangle::Scope;
use oso_core::rope::Rope;
use oso_core::window::{Screen, ViewSize};

use super::remembered::Remembered;
use super::work::{Done, Planned, plan, planned, write};
use super::{Next, next, question, remember_yes, unsaved_visit};
use crate::saver::tangle::Outcome;

/// An empty directory of this test's own, its real path.
fn scratch() -> PathBuf {
    let test = std::thread::current();
    let test = test.name().unwrap_or("test").replace("::", "-");
    let name = format!("oso-tangle-{}-{test}", std::process::id());
    let dir = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir(&dir).unwrap();
    dir
}

/// A block of `sh` tangling `body` to `target`, with `more` header arguments.
fn block(target: &str, more: &str, body: &str) -> String {
    format!("#+begin_src sh :tangle {target}{more}\n{body}\n#+end_src\n")
}

/// The Org file `text` written as `init.org` in `dir`, planned for `scope`.
fn plan_in(dir: &Path, text: &str, scope: Scope) -> Result<Planned, String> {
    let source = dir.join("init.org");
    fs::write(&source, text).unwrap();
    planned(
        1,
        &Rope::from(text),
        &source,
        Path::new("/nowhere-home"),
        scope,
    )
}

fn paths(dir: &Path, names: &[&str]) -> Vec<PathBuf> {
    names.iter().map(|name| dir.join(name)).collect()
}

#[test]
fn the_first_tangle_asks_and_lists_the_whole_set() {
    let dir = scratch();
    let text = [block("a.sh", "", "echo a"), block("b.sh", "", "echo b")].concat();
    let planned = plan_in(&dir, &text, Scope::File).unwrap();
    assert_eq!(planned.set.paths(), paths(&dir, &["a.sh", "b.sh"]));
    let remembered = Remembered::start(None, || {});
    assert_eq!(next(&remembered, &planned), Next::Ask(None));
    assert_eq!(
        question::label(&planned),
        "Tangle init.org into these 2 files?"
    );
    // The first time, nothing is new: nothing is marked.
    let listing = question::listing(&planned, None);
    assert!(
        listing.lines().all(|line| line
            .strip_prefix("  ")
            .is_some_and(|path| Path::new(path).is_absolute())),
        "{listing}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_yes_remembers_and_the_same_set_asks_nothing_after() {
    let dir = scratch();
    let text = block("a.sh", "", "echo a");
    let planned = plan_in(&dir, &text, Scope::File).unwrap();
    let mut remembered = Remembered::start(None, || {});
    assert_eq!(remember_yes(&mut remembered, &planned, None), Some(true));
    let again = plan_in(&dir, &text, Scope::File).unwrap();
    assert_eq!(next(&remembered, &again), Next::Write);
    // Another body to the same file is the same set.
    let edited = plan_in(&dir, &block("a.sh", "", "echo changed"), Scope::File).unwrap();
    assert_eq!(next(&remembered, &edited), Next::Write);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_set_asks_again_and_marks_what_is_new() {
    let dir = scratch();
    let mut remembered = Remembered::start(None, || {});
    let first = plan_in(&dir, &block("a.sh", "", "echo a"), Scope::File).unwrap();
    remember_yes(&mut remembered, &first, None);
    // A target added.
    let text = [block("a.sh", "", "echo a"), block("c.sh", "", "echo c")].concat();
    let added = plan_in(&dir, &text, Scope::File).unwrap();
    let Next::Ask(Some(before)) = next(&remembered, &added) else {
        panic!("a target added must ask");
    };
    let listing = question::listing(&added, Some(&before));
    assert_eq!(
        listing,
        format!(
            "  {}\n+ {}\n",
            dir.join("a.sh").display(),
            dir.join("c.sh").display()
        )
    );
    // A target renamed.
    let renamed = plan_in(&dir, &block("b.sh", "", "echo a"), Scope::File).unwrap();
    assert!(matches!(next(&remembered, &renamed), Next::Ask(Some(_))));
    // A target removed.
    remember_yes(&mut remembered, &added, None);
    assert!(matches!(next(&remembered, &first), Next::Ask(Some(_))));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_part_asks_about_the_whole_file_s_set() {
    let dir = scratch();
    let text = [block("a.sh", "", "echo a"), block("b.sh", "", "echo b")].concat();
    let at = text.find("echo b").unwrap();
    let mut remembered = Remembered::start(None, || {});
    let part = plan_in(&dir, &text, Scope::Block(at)).unwrap();
    // Only b.sh is written, but the set asked about is the whole file's.
    assert_eq!(part.targets.len(), 1);
    assert_eq!(part.targets[0].path, dir.join("b.sh"));
    assert_eq!(part.set.paths(), paths(&dir, &["a.sh", "b.sh"]));
    assert_eq!(next(&remembered, &part), Next::Ask(None));
    // Once the file's set is remembered, C-u asks nothing.
    assert_eq!(remember_yes(&mut remembered, &part, None), Some(true));
    let again = plan_in(&dir, &text, Scope::TargetOf(at)).unwrap();
    assert_eq!(next(&remembered, &again), Next::Write);
    // With the set changed elsewhere in the file, C-u asks.
    let grown = [text.as_str(), &block("c.sh", "", "echo c")].concat();
    let part = plan_in(&dir, &grown, Scope::Block(at)).unwrap();
    assert!(matches!(next(&remembered, &part), Next::Ask(Some(_))));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_part_tangles_though_the_rest_is_refused_and_its_yes_is_not_remembered() {
    let dir = scratch();
    let text = [
        block("a.sh", " :var x=1", "echo a"),
        block("b.sh", "", "echo b"),
    ]
    .concat();
    // The whole file is refused, with the line.
    let whole = plan_in(&dir, &text, Scope::File).err().unwrap();
    assert!(
        whole.starts_with("Tangle refused: ") && whole.ends_with("(line 1)"),
        "{whole}"
    );
    let at = text.find("echo b").unwrap();
    let part = plan_in(&dir, &text, Scope::Block(at)).unwrap();
    assert_eq!(part.set.paths(), paths(&dir, &["b.sh"]));
    assert!(
        part.partial
            .as_deref()
            .is_some_and(|why| why.ends_with("(line 1)"))
    );
    assert_eq!(
        question::label(&part),
        "Tangle part of init.org into this file?"
    );
    let listing = question::listing(&part, None);
    assert!(
        listing.starts_with("The rest of init.org cannot tangle: "),
        "{listing}"
    );
    assert!(listing.contains("this yes is not remembered"), "{listing}");
    let mut remembered = Remembered::start(None, || {});
    assert_eq!(remember_yes(&mut remembered, &part, None), None);
    assert_eq!(remembered.files().count(), 0);
    // Even with the scope's set remembered by some other way, a part always asks.
    remembered.remember(part.canonical.as_deref().unwrap(), part.set.paths(), None);
    assert!(matches!(next(&remembered, &part), Next::Ask(Some(_))));
    // The targets are looked at on disk as a whole file's are.
    fs::create_dir(dir.join("b.sh.d")).unwrap();
    let to_dir = text.replace(":tangle b.sh", ":tangle b.sh.d");
    let at_dir = to_dir.find("echo b").unwrap();
    let refused = plan_in(&dir, &to_dir, Scope::Block(at_dir)).err().unwrap();
    assert!(refused.ends_with("is a directory"), "{refused}");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(dir.join("init.org"), dir.join("b.link")).unwrap();
        let to_source = text.replace(":tangle b.sh", ":tangle b.link");
        let at_link = to_source.find("echo b").unwrap();
        let refused = plan_in(&dir, &to_source, Scope::Block(at_link))
            .err()
            .unwrap();
        assert!(refused.ends_with("is the Org file itself"), "{refused}");
    }
    // A refusal inside the scope still refuses.
    let at = text.find("echo a").unwrap();
    assert!(plan_in(&dir, &text, Scope::Block(at)).is_err());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn refusals_come_before_any_question() {
    let dir = scratch();
    fs::create_dir(dir.join("dir")).unwrap();
    let refused = plan_in(&dir, &block("dir", "", "echo a"), Scope::File)
        .err()
        .unwrap();
    assert_eq!(
        refused,
        format!(
            "Tangle refused: {} is a directory",
            dir.join("dir").display()
        )
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let read_only = dir.join("ro.sh");
        fs::write(&read_only, "x\n").unwrap();
        fs::set_permissions(&read_only, fs::Permissions::from_mode(0o444)).unwrap();
        let refused = plan_in(&dir, &block("ro.sh", "", "echo a"), Scope::File);
        let root = fs::OpenOptions::new().write(true).open(&read_only).is_ok();
        if !root {
            assert!(refused.err().unwrap().ends_with("is read-only"));
        }
        // The Org file itself, through a link.
        symlink(dir.join("init.org"), dir.join("self.org")).unwrap();
        let refused = plan_in(&dir, &block("self.org", "", "echo a"), Scope::File);
        assert!(refused.err().unwrap().ends_with("is the Org file itself"));
    }
    // The Org file by its own name, which the plan refuses with its line.
    let refused = plan_in(&dir, &block("init.org", "", "echo a"), Scope::File);
    assert!(refused.err().unwrap().contains("(line 1)"));
    // A file with no block to tangle says so, but not after a save.
    assert!(
        plan_in(&dir, "* Notes\n", Scope::File)
            .unwrap()
            .targets
            .is_empty()
    );
    let source = dir.join("init.org");
    match plan(1, &Rope::from("* Notes\n"), &source, Scope::File, false) {
        Done::Said { said, .. } => assert_eq!(said, "No block of init.org tangles to a file"),
        done => panic!("{done:?}"),
    }
    let quiet = plan(1, &Rope::from("* Notes\n"), &source, Scope::File, true);
    assert!(matches!(quiet, Done::Untangled { number: 1 }), "{quiet:?}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_symlinked_org_path_matches_its_record() {
    let dir = scratch();
    let text = block("a.sh", "", "echo a");
    let first = plan_in(&dir, &text, Scope::File).unwrap();
    let mut remembered = Remembered::start(None, || {});
    remember_yes(&mut remembered, &first, None);
    #[cfg(unix)]
    {
        let link = dir.join("link.org");
        std::os::unix::fs::symlink(dir.join("init.org"), &link).unwrap();
        let by_link = planned(
            2,
            &Rope::from(text.as_str()),
            &link,
            Path::new("/nowhere-home"),
            Scope::File,
        )
        .unwrap();
        assert_eq!(by_link.canonical, first.canonical);
        assert_eq!(next(&remembered, &by_link), Next::Write);
    }
    // Forgotten, it asks again.
    assert!(remembered.forget(first.canonical.as_deref().unwrap()));
    assert_eq!(next(&remembered, &first), Next::Ask(None));
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_question_says_who_changed_the_file_since_its_last_yes() {
    let dir = scratch();
    let mut planned = plan_in(&dir, &block("a.sh", "", "echo a"), Scope::File).unwrap();
    planned.changed_by = Some(ChangedBy::Agent);
    assert_eq!(
        question::label(&planned),
        "An agent changed init.org: tangle it into this file?"
    );
    planned.changed_by = Some(ChangedBy::Outside);
    assert_eq!(
        question::label(&planned),
        "init.org changed outside oso: tangle it into this file?"
    );
    planned.partial = Some("why".into());
    assert_eq!(
        question::label(&planned),
        "init.org changed outside oso: tangle part of it into this file?"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn the_question_lists_its_targets_in_a_window_below_that_goes_with_it() {
    let dir = scratch();
    let text = [block("a.sh", "", "echo a"), block("b.sh", "", "echo b")].concat();
    let planned = plan_in(&dir, &text, Scope::File).unwrap();
    let mut editor = Editor::default();
    editor.set_view_size(ViewSize::new(30, 400));
    let first = editor.window().id();
    let (frame, tiling) = (editor.frame().clone(), editor.tiling());
    let asking = question::ask(&mut editor, Box::new(planned), None).unwrap();
    assert!(asking.open(&editor));
    // The person reads the targets while the question is open: a window below the selected
    // one lists them, laid out and drawn, a row a target, as Emacs's `dired-mark-pop-up` does.
    let shown = (editor.windows())
        .find(|window| editor.buffer(window.buffer()).unwrap().name() == "*Tangle targets*")
        .expect("no window lists the targets");
    let (window, list) = (shown.id(), shown.buffer());
    let listed = editor.buffer(list).unwrap().text().to_string();
    assert!(
        listed.contains("a.sh") && listed.contains("b.sh"),
        "{listed}"
    );
    let (above, below) = (
        editor.frame().regions(first).unwrap(),
        editor.frame().regions(window).unwrap(),
    );
    assert_eq!(below.text.row, above.modeline.row + 1);
    // Fitted to its 2 rows, wide enough for the scratch paths not to wrap.
    assert_eq!(below.text.rows, 2, "{listed:?}");
    let mut screen = Screen::default();
    editor.screen_of(window, &mut screen);
    let drawn: Vec<&str> = (screen.rows().iter())
        .map(|row| listed[row.start..row.end].trim_end())
        .filter(|row| !row.is_empty())
        .collect();
    assert_eq!(drawn, listed.lines().collect::<Vec<_>>());
    assert!(editor.buffer(list).unwrap().withheld_from_agents());
    let label = editor.prompt().unwrap().label().to_owned();
    assert!(
        label.starts_with("Tangle init.org into these 2 files?"),
        "{label}"
    );
    // A second question is not stacked over the first.
    let again = plan_in(&dir, &text, Scope::File).unwrap();
    let refused = question::ask(&mut editor, Box::new(again), None)
        .err()
        .unwrap();
    assert_eq!(
        refused,
        "Not tangled: a question is open; C-c C-v t asks again"
    );
    // `n` or `C-g`: the question closes, and its window goes, the frame as it was.
    editor.quit();
    assert!(!asking.open(&editor));
    let planned = question::close(&mut editor, Some(asking)).unwrap();
    assert_eq!(planned.targets.len(), 2);
    assert_eq!(editor.windows().len(), 1);
    assert_eq!(editor.window().id(), first);
    assert_eq!(editor.frame(), &frame);
    assert_eq!(editor.tiling(), tiling);
    assert!(editor.buffer(list).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn with_no_room_below_the_selected_window_lists_the_targets_and_shows_its_buffer_after() {
    let dir = scratch();
    let text = block("a.sh", "", "echo a");
    let planned = plan_in(&dir, &text, Scope::File).unwrap();
    let mut editor = Editor::default();
    // Narrower than the 160 columns a split side by side needs.
    editor.set_view_size(ViewSize::new(4, 100));
    let (first, shown) = (editor.window().id(), editor.window().buffer());
    let asking = question::ask(&mut editor, Box::new(planned), None).unwrap();
    // As Emacs's `dired-mark-pop-up` in a frame too small to split: the only window lists them.
    assert_eq!(
        editor
            .windows()
            .filter(|window| window.id() == first)
            .count(),
        1
    );
    let list = editor.window_by_id(first).unwrap().buffer();
    assert_eq!(editor.buffer(list).unwrap().name(), "*Tangle targets*");
    assert!(editor.prompt().is_some());
    editor.quit();
    question::close(&mut editor, Some(asking)).unwrap();
    assert_eq!(editor.window().buffer(), shown);
    assert!(editor.buffer(list).is_none());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn targets_are_written_each_whatever_became_of_the_one_before() {
    let dir = scratch();
    let text = [
        block("a.sh", "", "echo a"),
        block("missing/b.sh", "", "echo b"),
        block("c.sh", "", "echo c"),
        block("d.sh", "", "echo d"),
    ]
    .concat();
    fs::write(dir.join("c.sh"), "echo c\n").unwrap();
    let planned = plan_in(&dir, &text, Scope::File).unwrap();
    let targets = (planned.targets.into_iter())
        .map(|target| {
            let skipped = target.path.ends_with("d.sh");
            (target, skipped)
        })
        .collect();
    let Done::Written { rows, .. } = write(1, "init.org".into(), targets) else {
        panic!("not written");
    };
    let outcomes: Vec<Option<Outcome>> = rows.into_iter().map(|row| row.outcome).collect();
    assert!(matches!(outcomes[0], Some(Outcome::Created)));
    assert!(matches!(outcomes[1], Some(Outcome::Failed(_))));
    assert_eq!(outcomes[2], Some(Outcome::Unchanged));
    assert_eq!(outcomes[3], None);
    assert_eq!(fs::read_to_string(dir.join("a.sh")).unwrap(), "echo a\n");
    assert!(!dir.join("d.sh").exists());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn a_target_a_modified_buffer_visits_is_skipped() {
    let mut editor = Editor::default();
    let path = PathBuf::from("/tmp/oso-tangle-visited/a.sh");
    let mut buffer = Buffer::visiting(path.clone());
    buffer.finish_empty();
    buffer.set_baseline(Baseline {
        location: path.clone(),
        file: None,
    });
    let id = editor.add_buffer(buffer);
    // Unmodified, it reads the target again after the write.
    assert!(!unsaved_visit(&editor, &path));
    let edit = Replacement {
        range: 0..0,
        text: "typed",
    };
    editor.apply_edits(id, &[edit]).unwrap();
    assert!(unsaved_visit(&editor, &path));
    assert!(!unsaved_visit(
        &editor,
        Path::new("/tmp/oso-tangle-visited/b.sh")
    ));
}
