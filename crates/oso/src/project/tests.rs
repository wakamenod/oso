//! The tests of finding a file's project, on scratch directories.
//!
//! Must not depend on: `app`, winit or the GPU.

use std::fs;
use std::time::Duration;

use oso_core::buffer::Buffer;
use oso_core::editor::Editor;

use super::*;

/// A scratch directory with no links in its path, removed at the end of the test.
struct Scratch(PathBuf);

impl Scratch {
    fn new(test: &str) -> Self {
        let name = format!("oso-project-test-{}-{test}", std::process::id());
        let path = fs::canonicalize(std::env::temp_dir()).unwrap().join(name);
        let _ = fs::remove_dir_all(&path);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn dir(&self, relative: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn file(&self, relative: &str, content: &str) -> PathBuf {
        let path = self.0.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, content).unwrap();
        path
    }

    /// Whether `detect` found no project inside the scratch directory, which may itself sit
    /// under some project.
    fn none_inside(&self, location: &Path) -> bool {
        detect(location, None, &[]).is_none_or(|found| !found.root.path.starts_with(&self.0))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn root_of(location: &Path) -> Option<PathBuf> {
    detect(location, None, &[]).map(|found| found.root.path)
}

#[test]
fn the_nearest_marker_above_the_file_is_the_root() {
    let scratch = Scratch::new("nearest");
    let outer = scratch.dir("outer");
    scratch.dir("outer/.git");
    let inner = scratch.dir("outer/vendor/lib");
    scratch.dir("outer/vendor/lib/.hg");
    let jj = scratch.dir("outer/other");
    scratch.dir("outer/other/.jj");
    assert_eq!(root_of(&outer.join("src/main.rs")), Some(outer.clone()));
    assert_eq!(root_of(&inner.join("src/lib.rs")), Some(inner));
    assert_eq!(root_of(&jj.join("a.txt")), Some(jj));
    // A new file whose directories do not exist yet is in the project above them.
    assert_eq!(root_of(&outer.join("new/dir/file.rs")), Some(outer));
}

#[test]
fn a_file_with_no_marker_above_it_is_in_no_project_of_its_own() {
    let scratch = Scratch::new("none");
    let file = scratch.file("loose/notes.md", "");
    assert!(scratch.none_inside(&file));
}

#[test]
fn a_marker_that_is_a_file_or_a_link_is_no_marker() {
    let scratch = Scratch::new("kinds");
    let plain = scratch.dir("plain");
    scratch.file("plain/.jj", "not a directory");
    scratch.file("plain/.hg", "");
    assert!(scratch.none_inside(&plain.join("a")));
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let real = scratch.dir("real/.git");
        let linked = scratch.dir("linked");
        symlink(&real, linked.join(".git")).unwrap();
        symlink(&real, linked.join(".hg")).unwrap();
        symlink(&real, linked.join(".jj")).unwrap();
        assert!(scratch.none_inside(&linked.join("a")));
    }
}

#[cfg(unix)]
#[test]
fn a_linked_directory_on_the_way_up_ends_the_walk() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("linked-way");
    scratch.dir("p/.git");
    let elsewhere = scratch.dir("p/x");
    let alias = scratch.0.join("alias");
    symlink(&elsewhere, &alias).unwrap();
    // The loader always gives the real place; a path through a link is not followed.
    assert!(scratch.none_inside(&alias.join("a.rs")));
}

#[test]
fn the_home_directory_is_never_a_project_nor_what_is_above_it() {
    let scratch = Scratch::new("home");
    let home = scratch.dir("home");
    scratch.dir("home/.git");
    let project = scratch.dir("home/src/p");
    scratch.dir("home/src/p/.git");
    assert_eq!(detect(&home.join("notes.md"), Some(&home), &[]), None);
    assert_eq!(detect(&home.join("src/loose/a.rs"), Some(&home), &[]), None);
    assert_eq!(
        detect(&project.join("a.rs"), Some(&home), &[]).map(|found| found.root.path),
        Some(project)
    );
}

#[cfg(unix)]
#[test]
fn the_root_carries_its_identity() {
    use std::os::unix::fs::MetadataExt;
    let scratch = Scratch::new("identity");
    let root = scratch.dir("p");
    scratch.dir("p/.git");
    let metadata = fs::metadata(&root).unwrap();
    let found = detect(&root.join("a"), None, &[]).unwrap();
    let identity = found.root.identity.expect("an identity");
    assert_eq!(
        found.root.identity,
        crate::git::dir_identity(&root, &metadata)
    );
    // A volume's on macOS, which a restart of the machine keeps (ADR 0204); one with a birth
    // time on Linux, which a directory made again with the same inode does not have (ADR 0285).
    let kind = match identity {
        oso_core::project::DirIdentity::Volume { inode, .. } => {
            assert_eq!(inode, metadata.ino());
            "volume"
        }
        oso_core::project::DirIdentity::Born { device, inode, .. } => {
            assert_eq!((device, inode), (metadata.dev(), metadata.ino()));
            "born"
        }
        oso_core::project::DirIdentity::Device { device, inode } => {
            assert_eq!((device, inode), (metadata.dev(), metadata.ino()));
            "device"
        }
    };
    if cfg!(target_os = "macos") {
        assert_eq!(kind, "volume");
    } else if !cfg!(target_os = "linux") || metadata.created().is_err() {
        assert_eq!(kind, "device");
    } else {
        assert_eq!(kind, "born");
    }
}

#[test]
fn a_worktrees_git_file_is_kept_by_its_words() {
    let scratch = Scratch::new("worktree");
    let worktree = scratch.dir("main/.claude/worktrees/x");
    let named = scratch.0.join("main/.git/worktrees/x");
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", named.display()),
    )
    .unwrap();
    let found = detect(&worktree.join("src/a.rs"), None, &[]).unwrap();
    assert_eq!(found.root.path, worktree);
    assert_eq!(found.worktree_of, Some(scratch.0.join("main")));
}

#[test]
fn what_a_git_file_names_is_never_looked_up() {
    let scratch = Scratch::new("never-followed");
    let remote = scratch.dir("remote");
    scratch.file("remote/.git", "gitdir: /net/host/share/.git/worktrees/a\n");
    let found = detect(&remote.join("a"), None, &[]).unwrap();
    let claim = found.worktree_of.expect("a claim");
    // A rooted path keeps the root's drive on Windows, as joining it does.
    #[cfg(unix)]
    assert_eq!(claim, PathBuf::from("/net/host/share"));
    #[cfg(windows)]
    assert!(
        claim.is_absolute() && claim.ends_with("net/host/share"),
        "{claim:?}"
    );
    #[cfg(unix)]
    {
        // A link on the way stays in the words, as nothing resolves them.
        use std::os::unix::fs::symlink;
        scratch.dir("real/.git/worktrees/b");
        symlink(scratch.0.join("real"), scratch.0.join("alias")).unwrap();
        let worktree = scratch.dir("b");
        let named = scratch.0.join("alias/.git/worktrees/b");
        fs::write(
            worktree.join(".git"),
            format!("gitdir: {}\n", named.display()),
        )
        .unwrap();
        let found = detect(&worktree.join("a"), None, &[]).unwrap();
        assert_eq!(found.worktree_of, Some(scratch.0.join("alias")));
    }
}

#[test]
fn a_submodule_or_an_oversized_git_file_names_no_main_repository() {
    let scratch = Scratch::new("not-worktree");
    let sub = scratch.dir("main/sub");
    scratch.dir("main/.git");
    scratch.file("main/sub/.git", "gitdir: ../.git/modules/sub\n");
    let found = detect(&sub.join("a.rs"), None, &[]).unwrap();
    assert_eq!(found.root.path, sub);
    assert_eq!(found.worktree_of, None);
    let big = scratch.dir("big");
    let text = format!("gitdir: /w/m/.git/worktrees/a\n{}", "#".repeat(2000));
    fs::write(big.join(".git"), text).unwrap();
    assert_eq!(detect(&big.join("a"), None, &[]).unwrap().worktree_of, None);
}

/// A main repository at `main` with a worktree at `worktree`, both under `scratch`, as
/// `git worktree add` leaves them: the worktree's `.git` names its entry, whose `gitdir`
/// names the worktree's `.git` back.
fn worktree_pair(scratch: &Scratch, main: &str, worktree: &str) -> (PathBuf, PathBuf) {
    let main = scratch.dir(main);
    let worktree = scratch.dir(worktree);
    let entry = main.join(".git/worktrees/wt");
    fs::create_dir_all(&entry).unwrap();
    fs::write(
        entry.join("gitdir"),
        format!("{}\n", worktree.join(".git").display()),
    )
    .unwrap();
    fs::write(
        worktree.join(".git"),
        format!("gitdir: {}\n", entry.display()),
    )
    .unwrap();
    (main, worktree)
}

#[test]
fn a_worktree_belongs_with_a_trusted_main_repository_that_records_it() {
    let scratch = Scratch::new("checked");
    let (main, worktree) = worktree_pair(&scratch, "main", "wt");
    let found = detect(&worktree.join("a.rs"), None, &[]).unwrap();
    assert_eq!(found.checked_main, None, "not trusted, so not looked at");
    let found = detect(&worktree.join("a.rs"), None, std::slice::from_ref(&main)).unwrap();
    let checked = found.checked_main.expect("checked");
    assert_eq!(checked.path, main);
    #[cfg(unix)]
    {
        let metadata = fs::metadata(&main).unwrap();
        assert_eq!(checked.identity, crate::git::dir_identity(&main, &metadata));
        assert!(checked.identity.is_some());
    }
    let other = scratch.dir("other");
    let found = detect(&worktree.join("a.rs"), None, &[other]).unwrap();
    assert_eq!(found.checked_main, None, "another root trusted");
}

#[test]
fn a_root_the_main_repository_does_not_record_back_is_its_own() {
    let scratch = Scratch::new("unrecorded");
    let (main, worktree) = worktree_pair(&scratch, "main", "wt");
    // Another directory whose `.git` names the same entry, word for word.
    let copy = scratch.dir("copy");
    fs::copy(worktree.join(".git"), copy.join(".git")).unwrap();
    let found = detect(&copy.join("a.rs"), None, std::slice::from_ref(&main)).unwrap();
    assert_eq!(found.root.path, copy);
    assert_eq!(found.worktree_of, Some(main.clone()), "it claims it");
    assert_eq!(found.checked_main, None, "but is not recorded");
    // A record that names nothing, or a file too long.
    let entry = main.join(".git/worktrees/wt/gitdir");
    for text in [String::new(), "#".repeat(2000)] {
        fs::write(&entry, text).unwrap();
        let found = detect(&worktree.join("a.rs"), None, std::slice::from_ref(&main)).unwrap();
        assert_eq!(found.checked_main, None);
    }
}

#[cfg(unix)]
#[test]
fn a_link_at_a_worktrees_place_or_its_git_belongs_with_nothing() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("linked");
    let (main, worktree) = worktree_pair(&scratch, "main", "wt");
    // A `.git` that is a link is no marker, so the root is not the worktree's.
    let beside = scratch.dir("beside");
    scratch.dir("beside/.hg");
    let linked = scratch.dir("beside/linked");
    symlink(worktree.join(".git"), linked.join(".git")).unwrap();
    let found = detect(&linked.join("a.rs"), None, std::slice::from_ref(&main)).unwrap();
    assert_eq!(found.root.path, beside);
    assert_eq!(found.checked_main, None);
    // The record, linked to one that names this root, is not read through the link.
    let elsewhere = scratch.file(
        "elsewhere",
        &format!("{}\n", worktree.join(".git").display()),
    );
    let entry = main.join(".git/worktrees/wt/gitdir");
    fs::remove_file(&entry).unwrap();
    symlink(&elsewhere, &entry).unwrap();
    let found = detect(&worktree.join("a.rs"), None, &[main]).unwrap();
    assert_eq!(found.checked_main, None);
}

#[test]
fn a_worktrees_directory_is_compared_before_and_after_the_reads() {
    let scratch = Scratch::new("compared");
    let (main, worktree) = worktree_pair(&scratch, "main", "wt");
    let git_file = fs::read(worktree.join(".git")).unwrap();
    let trusted = [main.clone()];
    let check = |place: &Metadata| check_main((&worktree, place), &git_file, &main, &trusted);
    let walked = fs::symlink_metadata(&worktree).unwrap();
    assert!(check(&walked).is_some());
    let old = scratch.0.join("old");
    fs::rename(&worktree, &old).unwrap();
    worktree_pair(&scratch, "main", "wt");
    #[cfg(unix)]
    assert!(check(&fs::symlink_metadata(&old).unwrap()).is_none());
    assert!(check(&fs::symlink_metadata(&worktree).unwrap()).is_some());
    assert!(linked_worktree(&main, &worktree).is_some());
}

#[test]
fn the_thread_answers_each_request_and_wakes_once_answers_wait() {
    let scratch = Scratch::new("thread");
    let root = scratch.dir("p");
    scratch.dir("p/.git");
    let (woken, wakes) = mpsc::channel();
    let mut detector = Detector::new(None, move || woken.send(()).is_ok());
    let mut editor = Editor::with_buffer(Buffer::new("x"));
    let id = editor.add_buffer(Buffer::new("y"));
    let request = ProjectRequest {
        buffer: id,
        location: root.join("a.rs"),
    };
    detector.find(request.clone(), Arc::from([]));
    wakes.recv_timeout(Duration::from_secs(10)).unwrap();
    let (answers, roots) = detector.take();
    assert_eq!(answers.len(), 1);
    assert!(roots.is_empty());
    assert_eq!(answers[0].0, request);
    assert_eq!(
        answers[0].1.as_ref().map(|found| &found.root.path),
        Some(&root)
    );
    let (answers, roots) = detector.take();
    assert!(answers.is_empty() && roots.is_empty());
    // A root's answer wakes too, and each take that empties both lets the next wake.
    for _ in 0..2 {
        detector.find_root(root.clone(), Arc::from([]));
        wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        let (answers, roots) = detector.take();
        assert!(answers.is_empty());
        assert_eq!(roots.len(), 1);
        assert_eq!(roots[0].0, root);
        assert_eq!(roots[0].1.as_ref().map(|f| &f.root.path), Some(&root));
    }
}

/// The same places as `walk`'s `a_marker_counts_as_detection_counts_it`, whose copy of the
/// rule must agree with this one: keep the two alike.
#[cfg(unix)]
#[test]
fn a_marker_is_what_the_walker_counts_as_one() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("walker-markers");
    let elsewhere = Scratch::new("walker-markers-elsewhere");
    elsewhere.dir("repo/.git");
    scratch.dir("a/.git");
    scratch.file("b/.git", "gitdir: ../.git/worktrees/b\n");
    scratch.dir("c/.jj");
    scratch.dir("d/.hg");
    scratch.dir("e");
    symlink(elsewhere.0.join("repo/.git"), scratch.0.join("e/.git")).unwrap();
    scratch.file("f/.hg", "");
    scratch.file("g/.jj", "");
    for (dir, marked) in [
        ("a", true),
        ("b", true),
        ("c", true),
        ("d", true),
        ("e", false),
        ("f", false),
        ("g", false),
    ] {
        let found = detect(&scratch.0.join(dir).join("x.rs"), None, &[]);
        let here = found.is_some_and(|found| found.root.path == scratch.0.join(dir));
        assert_eq!(here, marked, "{dir}");
    }
}

/// A session's directory reached through a link, or by `..`, is resolved before the walk,
/// which stops at a link and goes up by the text; a missing one is in no project. A file's
/// location, already real, and a new file's directory not made yet stay (ADR 0132).
#[cfg(unix)]
#[test]
fn the_real_place_resolves_a_session_s_directory() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("real-place");
    let real = scratch.dir("work/oso");
    fs::create_dir(real.join(".git")).unwrap();
    let plain = scratch.dir("work/plain");
    let link = scratch.0.join("link");
    symlink(&real, &link).unwrap();
    let through = link.join(DIRECTORY_STANDIN);
    assert_eq!(real_place(&through), Some(real.join(DIRECTORY_STANDIN)));
    let found = detect(&real_place(&through).unwrap(), None, &[]).unwrap();
    assert_eq!(found.root.path, real);
    // `..` goes up by the real place, not past `oso` by the text.
    let dotted = real.join("../plain").join(DIRECTORY_STANDIN);
    assert_eq!(real_place(&dotted), Some(plain.join(DIRECTORY_STANDIN)));
    // A directory gone, as a removed worktree's, is in no project, not its parent's.
    let gone = real.join(".claude/worktrees/gone").join(DIRECTORY_STANDIN);
    assert_eq!(real_place(&gone), None);
    let file = real.join("notes.md");
    assert_eq!(real_place(&file), Some(file.clone()));
    let missing = scratch.0.join("not-yet/notes.md");
    assert_eq!(real_place(&missing), Some(missing.clone()));
}

/// oso-core asks a session's directory under the name this thread knows it by.
#[test]
fn a_session_s_request_names_the_stand_in() {
    let mut editor = Editor::default();
    let terminal = editor.add_terminal_buffer("*claude: oso*");
    editor.set_hosts_session(terminal, true);
    editor.request_directory_project(terminal, Path::new("/work/oso"));
    let request = editor.take_project_requests().pop().unwrap();
    assert_eq!(
        request.location,
        Path::new("/work/oso").join(DIRECTORY_STANDIN)
    );
}

/// A listing of a repository's directory, reached through a link to it as `~/Dropbox` is to
/// cloud storage, is found in that repository's project as its files are, by the detector's
/// own thread (ADR 0213).
#[cfg(unix)]
#[test]
fn a_listing_through_a_link_is_in_its_repository_s_project() {
    use std::os::unix::fs::symlink;
    let scratch = Scratch::new("listing");
    let real = scratch.dir("cloud/notes");
    fs::create_dir(real.join(".git")).unwrap();
    scratch.dir("cloud/notes/config");
    let link = scratch.0.join("link");
    symlink(scratch.0.join("cloud"), &link).unwrap();
    let (woken, wakes) = mpsc::channel();
    let mut detector = Detector::new(None, move || woken.send(()).is_ok());
    let mut editor = Editor::default();
    for listed in [link.join("notes"), link.join("notes/config")] {
        let id = editor.add_listing(listed.clone());
        let request = editor.take_project_requests().pop().unwrap();
        assert_eq!(request.location, listed.join(DIRECTORY_STANDIN));
        detector.find(request, Arc::from([]));
        wakes.recv_timeout(Duration::from_secs(10)).unwrap();
        let (answers, _) = detector.take();
        let (request, found) = answers.into_iter().next().unwrap();
        assert_eq!(found.as_ref().map(|found| &found.root.path), Some(&real));
        editor.project_found(&request, found);
        let project = editor.buffer(id).unwrap().project().expect("a project");
        assert_eq!(editor.project(project).unwrap().root(), real);
    }
}

#[test]
fn a_root_asked_about_is_found_only_as_the_root_it_is() {
    let scratch = Scratch::new("root-asked");
    let repo = scratch.dir("repo");
    scratch.dir("repo/.git");
    let inner = scratch.dir("repo/src");
    let found = detect_root(&repo, None, &[]).unwrap();
    assert_eq!(found.root.path, repo);
    // A directory inside a project is no root of its own.
    assert_eq!(detect_root(&inner, None, &[]), None);
    assert_eq!(detect_root(&scratch.0.join("gone"), None, &[]), None);
}
