//! Tests of the command that runs Node's tests (ADR 0361, step 5). What each path and pattern does was
//! tried with Node 26.5 on macOS, with files beside whose names the unescaped path would match.
//!
//! Must not depend on: a Node installed, or a process.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use oso_core::editor::NamedTest;

use super::{MAX_BYTES, Not, Which, by_jest, by_node, by_vitest, command, escaped};

const NODE: &str = r#"{"scripts": {"test": "node --test"}}"#;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, package: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-node-command-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/sub")).unwrap();
        for path in ["", "a", "a/sub"] {
            mode(&root.join(path), 0o755);
        }
        let project = Self(root);
        project.package(package);
        project
    }

    fn package(&self, text: &str) {
        fs::write(self.0.join("a/package.json"), text).unwrap();
    }

    fn shown(&self, file: &str, which: Which<'_>) -> Result<String, Not> {
        let (found, _) = command(&self.0, &self.0, &self.0.join(file), which)?;
        let below = found.directory.strip_prefix(&self.0).unwrap();
        let words = found.words.join(" ");
        Ok(format!("{}$ {} {words}", below.display(), found.program))
    }

    fn all_says(&self) -> String {
        match self.shown("a/a.test.js", Which::All) {
            Err(Not::Said(why)) => why,
            other => format!("{other:?}"),
        }
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn test(modules: &[&str], name: &str) -> NamedTest {
    NamedTest {
        name: name.to_owned(),
        modules: modules.iter().map(|name| (*name).to_owned()).collect(),
        range: 0..1,
        call: true,
        arguments: None,
    }
}

#[test]
fn one_a_file_and_all_run_where_the_package_is() {
    let project = Project::new("runs", NODE);
    let one = test(&["outer"], "adds (1)");
    let tests = [one.clone()];
    let ran = |more: &str| Ok(format!("a$ node --test --test-reporter=spec{more}"));
    let file = "a/sub/[id].test.ts";
    let words = r" --test-name-pattern=^outer adds \(1\)$ sub/[[]id[]].test.ts";
    assert_eq!(project.shown(file, Which::One(&one)), ran(words));
    let words = " sub/[[]id[]].test.ts";
    assert_eq!(project.shown(file, Which::File(&tests)), ran(words));
    assert_eq!(project.shown(file, Which::All), ran(""));
    assert_eq!(project.shown(file, Which::File(&[])), Err(Not::Tests));
    // Files that the script names are not all that Node would find.
    project.package(r#"{"scripts": {"test": "node --test 'test/**/*.js' a.js"}}"#);
    assert_eq!(project.shown(file, Which::File(&tests)), ran(words));
    assert!(project.all_says().contains("names its files"));
}

#[test]
fn a_script_with_more_in_it_is_not_known() {
    let project = Project::new("script", "");
    for script in [
        "vitest watch",
        "vitest run --coverage",
        "vitest run a.test.js",
        "vitest && x",
        "CI=1 vitest",
        "jest --ci",
        "jest; x",
        "npx jest",
        "node a.js",
        "node --import tsx --test",
        "node --test --import tsx",
        "node --test '-r' x",
        "node --test && rm x",
        "node --test; x",
        "node --test $X",
        "node --test `x`",
        "X=1 node --test",
        "node --test\\n x",
        "npx node --test",
        "node --test | tee x",
        "node --test > x",
        "",
    ] {
        project.package(&format!(r#"{{"scripts": {{"test": "{script}"}}}}"#));
        assert!(project.all_says().contains("does not know"), "{script}");
    }
    for known in ["node --test", "vitest", "jest"] {
        project.package(&format!(
            r#"{{"scripts": {{"pretest": "x", "test": "{known}"}}}}"#
        ));
        assert!(project.all_says().contains("does not know"), "{known}");
    }
    for none in [
        "{}",
        "[]",
        r#"{"scripts": {"test": 1}}"#,
        r#"{"scripts": []}"#,
    ] {
        project.package(none);
        assert!(project.all_says().contains("no test script"), "{none}");
    }
}

/// None further up is taken in its place, and none above the root.
#[test]
fn the_nearest_package_alone_is_read_and_none_above_the_root() {
    let project = Project::new("nearest", NODE);
    fs::write(project.0.join("package.json"), NODE).unwrap();
    let unread = |project: &Project| project.all_says().contains("cannot be read");
    for bad in ["", "{", "\u{0}"] {
        project.package(bad);
        assert!(unread(&project), "{bad:?}");
    }
    let mut large = NODE.to_owned();
    large += &" ".repeat(MAX_BYTES + 1 - large.len());
    project.package(&large);
    assert!(unread(&project));
    large.pop();
    project.package(&large);
    assert!(project.shown("a/a.test.js", Which::All).is_ok());

    let path = project.0.join("a/package.json");
    let outside = project.0.with_extension("outside.json");
    fs::write(&outside, NODE).unwrap();
    fs::remove_file(&path).unwrap();
    std::os::unix::fs::symlink(&outside, &path).unwrap();
    let refused = unread(&project);
    fs::remove_file(&outside).unwrap();
    assert!(refused, "a link out of the root");
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    assert!(unread(&project));

    let root = project.0.join("a/sub");
    assert_eq!(super::project(&root, &root.join("a.test.js")), None);
    assert!(super::project(&project.0, &project.0.join("a/sub/a.test.js")).is_some());
}

#[test]
fn a_path_is_escaped_or_has_no_command() {
    for (path, pattern) in [
        ("a-b_c.d+e~f.js", "a-b_c.d+e~f.js"),
        ("[id].js", "[[]id[]].js"),
        ("[...all].js", "[[]...all[]].js"),
        ("(g).js", "[(]g[)].js"),
        ("@(a).js", "@[(]a[)].js"),
        ("$b c.js", "$b c.js"),
        ("日é.js", "日é.js"),
    ] {
        assert_eq!(escaped(&["d", path]), Some(format!("d/{pattern}")));
    }
    for sign in "*?{}!\\|^\"'`<>&;#%,=:\n\t\u{7f}\u{202e}".chars() {
        for path in [format!("{sign}a.js"), format!("a{sign}.js")] {
            assert_eq!(escaped(&["d", &path]), None, "{path:?}");
        }
    }
    // An option, to the `node` that `node --test` starts. Below a directory it is none.
    assert_eq!(escaped(&["-r.js"]), None);
    assert_eq!(escaped(&["d", "-r.js"]).as_deref(), Some("d/-r.js"));
    assert_eq!(escaped(&[]), None);
}

/// The pattern of the test whose names are `names`, as Node gets it.
fn pattern(names: &[&str]) -> Result<String, Not> {
    let words = by_node(false, Some(names), Some(&["a.js"]))?;
    Ok(words[2]
        .strip_prefix("--test-name-pattern=")
        .unwrap()
        .to_owned())
}

#[test]
fn a_name_is_a_pattern_of_itself_alone() {
    let ends = |name: &str| pattern(&["a", name]).unwrap();
    for sign in r"\.+*?()|[]{}^$#&-~".chars() {
        assert_eq!(ends(&format!("{sign}b")), format!(r"^a \{sign}b$"));
    }
    for sign in "/!@%,:;<>=`'\"é".chars() {
        assert_eq!(
            ends(&format!("{sign}b{sign}")),
            format!("^a {sign}b{sign}$")
        );
    }
    assert_eq!(pattern(&["/a/i"]), Ok("^/a/i$".to_owned()));
    assert_eq!(pattern(&[" a ", " b  "]), Ok("^a   b$".to_owned()));
    for blank in ["", "  "] {
        assert_eq!(pattern(&[blank]), Err(Not::Unnamed));
    }
    for odd in ["a\nb", "a\rb", "\u{0}", "a\u{1b}[1m"] {
        assert!(matches!(pattern(&[odd]), Err(Not::Said(_))), "{odd:?}");
    }
}

fn install(project: &Project, at: &str, name: &str) {
    let bin = project.0.join(at).join("node_modules/.bin");
    fs::create_dir_all(&bin).unwrap();
    fs::write(bin.join(name), "").unwrap();
    for path in [bin.parent().unwrap(), &bin, &bin.join(name)] {
        mode(path, 0o755);
    }
}

fn mode(path: &Path, mode: u32) {
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).unwrap();
}

/// The nearest one that is installed runs, no higher than the root, as a script of the package's would.
#[test]
fn vitest_and_jest_run_from_the_project_s_own_packages() {
    let project = Project::new("bin", "");
    let one = test(&["outer"], "adds (1)");
    let file = "a/sub/[id].test.tsx";
    for (script, name, words) in [
        ("vitest", "vitest", "run --reporter=default"),
        ("vitest run", "vitest", "run --reporter=default"),
        ("vitest --run", "vitest", "run --reporter=default"),
        ("jest", "jest", ""),
    ] {
        let _ = fs::remove_dir_all(project.0.join("node_modules"));
        let _ = fs::remove_dir_all(project.0.join("a/node_modules"));
        project.package(&format!(r#"{{"scripts": {{"test": "{script}"}}}}"#));
        let why = project.all_says();
        assert!(
            why.starts_with(&format!("{name} is not in node_modules/.bin")),
            "{why}"
        );
        install(&project, "", name);
        let ran = |at: &str, more: &str| Ok(format!("a$ {at}node_modules/.bin/{name} {more}"));
        assert_eq!(project.shown(file, Which::All), ran("", words));
        install(&project, "a", name);
        assert_eq!(project.shown(file, Which::All), ran("a/", words));
        let (all, picked) = if name == "jest" {
            let all = "--runTestsByPath sub/[id].test.tsx".to_owned();
            (all, r"-t ^outer adds \(1\)$")
        } else {
            let all = format!("{words} sub/[id].test.tsx");
            (all, r"-t ^outer(?: >)? adds \(1\)$")
        };
        let tests = [one.clone()];
        assert_eq!(project.shown(file, Which::File(&tests)), ran("a/", &all));
        let picked = format!("{all} {picked}");
        assert_eq!(project.shown(file, Which::One(&one)), ran("a/", &picked));
    }
    // One that others can change is told at once, and the next one up does not run in its place.
    install(&project, "", "jest");
    mode(&project.0.join("a/node_modules/.bin/jest"), 0o775);
    let why = project.all_says();
    assert!(
        why.starts_with("a/node_modules/.bin/jest is not used: others can change it"),
        "{why}"
    );
    project.package(NODE);
    let why = project.shown(file, Which::One(&one)).unwrap_err();
    assert!(matches!(why, Not::Said(why) if why.contains("no .jsx or .tsx")));
}

/// Tried with vitest 5.1.2 and jest 30.5.2: a path with these signs is the file alone. vitest finds none
/// with `#`.
#[test]
fn a_path_for_vitest_and_jest_is_as_it_is_or_has_no_command() {
    let words = |parts: &[&str]| {
        let vitest = by_vitest(None, Some(parts)).map(|words| words[2].clone());
        let jest = by_jest(None, Some(parts)).map(|words| words[1].clone());
        assert_eq!(vitest, jest);
        vitest.ok()
    };
    let odd = "[id] (g) {a,b} $q é%41!&;'=~+.js";
    assert_eq!(words(&["d", odd]), Some(format!("d/{odd}")));
    for (first, given) in [("-r.js", "./-r.js"), ("!r.js", "./!r.js"), ("@r", "./@r")] {
        assert_eq!(words(&[first]).as_deref(), Some(given));
    }
    for sign in "*?\\|^\"`<>#:\n\t\u{7f}\u{202e}".chars() {
        assert_eq!(words(&["d", &format!("a{sign}.js")]), None, "{sign:?}");
    }
    assert_eq!(words(&[]), None);
}

#[test]
fn a_name_for_vitest_and_jest_is_a_pattern_of_itself_alone() {
    let both = |names: &[&str]| {
        let vitest = by_vitest(Some(names), None)?.pop().unwrap();
        by_jest(Some(names), None).map(|mut words| (vitest, words.pop().unwrap()))
    };
    let (vitest, jest) = both(&["a ", " b.c", "-d"]).unwrap();
    assert_eq!(vitest, r"^a (?: >)?  b\.c(?: >)? \-d$");
    assert_eq!(jest, r"^a   b\.c \-d$");
    assert_eq!(both(&["", " "]), Err(Not::Unnamed));
    assert!(matches!(both(&["a\nb"]), Err(Not::Said(_))));
}
