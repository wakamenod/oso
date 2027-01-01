//! Tests of which Python runs a project's tests (ADR 0361, step 5), on directories in a scratch
//! directory.
//!
//! Must not depend on: the editor or a process; these look at files only.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use oso_platform::process::Executable;

use super::{Dart, Package, Program, Python, SdkTool, Wrapper, in_home, installed, outside};
use crate::config::Flutter;

/// A main repository and a worktree of it, as git leaves them.
struct Trees {
    base: PathBuf,
    main: PathBuf,
    tree: PathBuf,
}

impl Trees {
    fn new(name: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let base = base.join(format!("oso-python-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (main, tree) = (base.join("main"), base.join("tree"));
        let entry = main.join(".git/worktrees/wt");
        fs::create_dir_all(&entry).unwrap();
        fs::create_dir_all(&tree).unwrap();
        let back = format!("{}\n", tree.join(".git").display());
        fs::write(entry.join("gitdir"), back).unwrap();
        fs::write(tree.join(".git"), format!("gitdir: {}\n", entry.display())).unwrap();
        for directory in [&base, &main, &tree] {
            mode(directory, 0o755);
        }
        Self { base, main, tree }
    }

    fn of(&self, trusted: &[&PathBuf]) -> Result<Python, String> {
        let trusted: Vec<PathBuf> = trusted.iter().map(|root| (*root).clone()).collect();
        Python::of(&self.tree, &trusted)
    }
}

impl Drop for Trees {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// Makes an environment in `root`, whose `python` is a file of its own.
fn environment(root: &Path) {
    let bin = root.join(".venv/bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(root.join(".venv/pyvenv.cfg"), "").unwrap();
    fs::write(bin.join("python"), "").unwrap();
    for path in ["", "bin", "bin/python", "pyvenv.cfg"] {
        mode(&root.join(".venv").join(path), 0o755);
    }
}

#[test]
fn a_worktree_runs_its_own_python_else_the_main_repository_s_else_the_one_on_path() {
    let trees = Trees::new("which");
    let both = [&trees.main, &trees.tree];
    assert_eq!(trees.of(&both), Ok(Python::OnPath), "neither has one");
    environment(&trees.main);
    let main = Python::Main(trees.main.clone());
    assert_eq!(trees.of(&both), Ok(main.clone()));
    let path = main.executable(&trees.tree, std::slice::from_ref(&trees.main));
    let path = path.unwrap().unwrap();
    assert_eq!(path.path(), trees.main.join(".venv/bin/python"));
    environment(&trees.tree);
    assert_eq!(trees.of(&both), Ok(Python::Own));
}

/// With the way out said, whether or not the main repository has an environment: oso does not look.
#[test]
fn a_worktree_whose_main_repository_is_not_trusted_or_does_not_record_it_runs_none() {
    let trees = Trees::new("untrusted");
    for with in [false, true] {
        if with {
            environment(&trees.main);
        }
        let why = trees.of(&[&trees.tree]).unwrap_err();
        assert!(
            why.contains("not trusted") && why.contains("make a .venv here"),
            "{why}"
        );
        assert!(why.contains(trees.main.to_str().unwrap()), "{why}");
    }
    fs::write(trees.main.join(".git/worktrees/wt/gitdir"), "/else/.git\n").unwrap();
    let why = trees.of(&[&trees.main, &trees.tree]).unwrap_err();
    assert!(why.contains("does not record this worktree"), "{why}");
    environment(&trees.tree);
    assert_eq!(
        trees.of(&[]),
        Ok(Python::Own),
        "its own needs no other's trust"
    );
}

/// No other Python runs in the place of one that is there.
#[test]
fn an_environment_that_fails_a_check_is_a_reason_and_not_passed_over() {
    let trees = Trees::new("failing");
    let both = [&trees.main, &trees.tree];
    environment(&trees.main);
    mode(&trees.main.join(".venv/bin"), 0o777);
    let why = trees.of(&both).unwrap_err();
    assert!(
        why.starts_with("the main repository's .venv is not used"),
        "{why}"
    );
    fs::create_dir(trees.tree.join(".venv")).unwrap();
    let why = trees.of(&both).unwrap_err();
    assert!(why.starts_with("the project's .venv is not used"), "{why}");
}

/// What a command was made with is looked at again as it starts.
#[test]
fn a_python_that_changed_since_its_command_was_made_does_not_start() {
    let trees = Trees::new("changed");
    let trusted = [trees.main.clone()];
    let start = |python: &Python| python.executable(&trees.tree, &trusted);
    assert_eq!(start(&Python::OnPath).unwrap().map(|_| ()), None);
    environment(&trees.main);
    let another = "another one now";
    assert!(start(&Python::OnPath).unwrap_err().contains(another));
    let main = Python::Main(trees.main.clone());
    assert!(start(&main).is_ok());
    // The main repository's trust was taken back.
    assert!(
        main.executable(&trees.tree, &[])
            .unwrap_err()
            .contains("not trusted")
    );
    environment(&trees.tree);
    assert!(start(&main).unwrap_err().contains(another));
    assert!(start(&Python::Own).is_ok());
    mode(&trees.tree.join(".venv/bin/python"), 0o777);
    assert!(
        start(&Python::Own)
            .unwrap_err()
            .contains("others can change it")
    );
}

/// Its links are followed, and what they lead to must be the project's own; it is looked at again as it
/// starts.
#[test]
fn a_package_s_program_runs_only_where_it_passes_the_check() {
    let trees = Trees::new("package");
    let root = &trees.tree;
    let bin = root.join("node_modules/.bin");
    let program = root.join("node_modules/vitest/vitest.mjs");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(program.parent().unwrap()).unwrap();
    fs::create_dir_all(root.join("a/b")).unwrap();
    fs::write(&program, "").unwrap();
    for path in [
        &root.join("node_modules"),
        &bin,
        program.parent().unwrap(),
        &program,
    ] {
        mode(path, 0o755);
    }
    let of = || Package::of(root, &root.join("a/b"), "vitest");
    assert_eq!(of(), None);
    let link = bin.join("vitest");
    std::os::unix::fs::symlink("../vitest/vitest.mjs", &link).unwrap();
    let package = of().unwrap();
    assert_eq!(package.executable(root).unwrap().path(), program);
    let typed = Program::Package(package.clone());
    assert_eq!(typed.typed(2), "../../node_modules/.bin/vitest");
    assert_eq!(typed.to_string(), "node_modules/.bin/vitest");

    let why = |says: &str| {
        let why = package.executable(root).unwrap_err();
        assert!(
            why.starts_with("node_modules/.bin/vitest is not used: "),
            "{why}"
        );
        assert!(why.contains(says), "{why}");
    };
    for path in [&program, &bin] {
        mode(path, 0o775);
        why("others can change it");
        mode(path, 0o755);
    }
    // What leads out of the project is refused, not passed over.
    let outside = trees.base.join("vitest");
    fs::write(&outside, "").unwrap();
    mode(&outside, 0o755);
    fs::remove_file(&link).unwrap();
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    assert_eq!(of().as_ref(), Some(&package));
    why("leads outside the project");
    fs::remove_file(&link).unwrap();
    why("not there");
}

/// The nearest `gradlew` runs, and one that fails the check is a reason: no other runs in its place.
#[test]
fn a_project_s_gradlew_is_the_nearest_and_passes_the_check() {
    let trees = Trees::new("wrapper");
    let root = &trees.tree;
    let part = root.join("a/b");
    fs::create_dir_all(&part).unwrap();
    mode(&root.join("a"), 0o755);
    let of = |directory: &Path| Wrapper::of(root, directory, "gradlew");
    assert_eq!(of(&part), None);
    // What is above the root is none of the project's.
    fs::write(trees.base.join("gradlew"), "").unwrap();
    assert_eq!(of(&part), None);
    let script = root.join("gradlew");
    fs::write(&script, "").unwrap();
    mode(&script, 0o755);
    let wrapper = of(&part).unwrap();
    assert_eq!(wrapper.executable(root).unwrap().path(), script);
    let typed = Program::Wrapper(wrapper.clone());
    assert_eq!(
        (typed.typed(0), typed.typed(2)),
        ("./gradlew".into(), "../../gradlew".into())
    );
    assert_eq!(typed.variables(), ["JAVA_HOME", "GRADLE_USER_HOME"]);

    let why = |wrapper: &Wrapper, says: &str| {
        let why = wrapper.executable(root).unwrap_err();
        assert!(
            why.contains("gradlew is not used: ") && why.contains(says),
            "{why}"
        );
    };
    mode(&script, 0o775);
    why(&wrapper, "others can change it");
    mode(&script, 0o644);
    why(&wrapper, "cannot be run");
    mode(&script, 0o755);
    // A nearer one that leads out of the project is taken, and refused.
    let nearer = root.join("a/gradlew");
    std::os::unix::fs::symlink(trees.base.join("gradlew"), &nearer).unwrap();
    let nearer = of(&part).unwrap();
    assert_eq!(Program::Wrapper(nearer.clone()).typed(2), "../gradlew");
    why(&nearer, "leads outside the project");
}

/// The SDK that is found as the program starts may be another than the one the prompt showed.
#[test]
fn a_dart_at_another_path_than_the_one_shown_does_not_start() {
    let trees = Trees::new("dart");
    let sdk = |name: &str| {
        let base = trees.base.join(name);
        fs::create_dir_all(base.join("bin/cache/dart-sdk/bin")).unwrap();
        for program in ["bin/cache/dart-sdk/bin/dart", "bin/flutter"] {
            fs::write(base.join(program), "").unwrap();
            mode(&base.join(program), 0o755);
        }
        base.display().to_string()
    };
    let (one, two) = (sdk("one"), sdk("two"));
    let flutter = Flutter {
        sdk: Some(one.clone()),
        env: vec!["HTTPS_PROXY".into()],
        ..Flutter::default()
    };
    let main = &trees.main;
    for (tool, program) in [
        (SdkTool::Dart, "bin/cache/dart-sdk/bin/dart"),
        (SdkTool::Flutter, "bin/flutter"),
    ] {
        let shown = Dart::of(main, main, tool, (&flutter, &[])).unwrap();
        assert_eq!(shown.path, Path::new(&one).join(program));
        assert!(shown.executable(main, &[]).is_ok());
        let now = Dart {
            sdk: Some(two.clone()),
            ..shown
        };
        let why = now.executable(main, &[]).unwrap_err();
        assert!(why.contains("another one now"), "{why}");
        let mut variables = vec!["PUB_CACHE", "PUB_HOSTED_URL"];
        if tool == SdkTool::Flutter {
            variables.extend(["FLUTTER_STORAGE_BASE_URL", "HTTPS_PROXY"]);
        }
        assert_eq!(now.variables(), variables);
    }
}

/// The person's own program is one outside the project, whatever way its path takes there.
#[test]
fn a_program_of_the_person_s_own_is_never_in_the_project() {
    let trees = Trees::new("own");
    let program = |path: &Path| {
        fs::write(path, "").unwrap();
        mode(path, 0o755);
    };
    let (out, within) = (trees.base.join("tool"), trees.tree.join("tool"));
    program(&out);
    program(&within);
    let link = trees.base.join("link");
    std::os::unix::fs::symlink(&within, &link).unwrap();
    let asked = |path: &Path| outside(Executable::absolute(path).unwrap(), &trees.tree);
    assert_eq!(asked(&out).unwrap().path(), out);
    for path in [&within, &link, &trees.base.join("main/../tree/tool")] {
        let why = asked(path).unwrap_err();
        assert!(
            why.contains("is in the project"),
            "{}: {why}",
            path.display()
        );
    }
}

#[test]
fn uv_is_found_where_its_own_installer_puts_it_but_never_in_the_project() {
    let trees = Trees::new("uv");
    let (home, project) = (trees.base.join("home"), &trees.main);
    for home in [&home, project] {
        let bin = home.join(".local/bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join("uv"), "#!/bin/sh\n").unwrap();
        mode(&bin.join("uv"), 0o755);
    }
    let found = in_home("uv", project, Some(&home)).unwrap();
    assert_eq!(found.path(), home.join(".local/bin/uv"));
    // A home that is the project itself, one without the tool, and none.
    for not in [Some(&**project), Some(&*trees.tree), None] {
        let why = in_home("uv", project, not).unwrap_err();
        assert!(
            why.contains("PATH") && why.contains("~/.local/bin"),
            "{why}"
        );
    }
    // Any other name is looked for on PATH alone.
    let why = installed("oso-no-such-tool", project).unwrap_err();
    assert!(!why.contains(".local"), "{why}");
}
