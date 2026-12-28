//! Tests of the command that runs Node's tests (ADR 0361, step 5). What each path and pattern does was
//! tried with Node 26.5 on macOS, with files beside whose names the unescaped path would match.
//!
//! Must not depend on: a Node installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::{MAX_BYTES, Not, Which, command, escaped, pattern};

const NODE: &str = r#"{"scripts": {"test": "node --test"}}"#;

struct Project(PathBuf);

impl Project {
    fn new(name: &str, package: &str) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let root = base.join(format!("oso-node-command-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("a/sub")).unwrap();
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
        "vitest",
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
    project.package(r#"{"scripts": {"pretest": "x", "test": "node --test"}}"#);
    assert!(project.all_says().contains("does not know"));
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
