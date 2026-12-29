//! Which programs a project's files name, against what cargo 1.96 takes them for.
//!
//! Must not depend on: cargo.

use std::os::unix::fs::symlink;

use super::*;

const MAIN: &str = "fn main() {}\n";

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let id = std::process::id();
        let dir = std::env::temp_dir().join(format!("oso-debug-programs-{name}-{id}"));
        let _ = fs::remove_dir_all(&dir);
        let project = Self(dir);
        for (path, text) in files {
            project.write(path, text);
        }
        project
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// What is offered from the directory `from`, without `cargo run`'s own words.
    fn lines(&self, from: &str) -> Vec<String> {
        let root = self.0.join("root");
        let found = programs(&root, &root.join(from));
        (found.into_iter())
            .map(|of| of.line.replace("cargo run ", ""))
            .collect()
    }
}

impl Drop for Project {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn package(name: &str, more: &str) -> String {
    format!("[package]\nname = \"{name}\"\nedition = \"2024\"\n{more}")
}

#[test]
fn a_package_s_programs_are_those_that_cargo_finds_and_those_it_is_told_of() {
    let project = Project::new(
        "one",
        &[
            (
                "root/Cargo.toml",
                &package("shop", "default-run = \"two\"\n"),
            ),
            ("root/src/main.rs", MAIN),
            ("root/src/bin/one.rs", MAIN),
            ("root/src/bin/two/main.rs", MAIN),
            ("root/src/bin/none/part.rs", ""),
            ("root/src/bin/.hidden.rs", MAIN),
            ("root/src/bin/a b.rs", MAIN),
        ],
    );
    assert_eq!(
        project.lines("src"),
        ["--bin two", "--bin shop", "--bin one"]
    );

    // One said to be at a file's place is not found again there, by its name or by its place.
    let said = "[[bin]]\nname = \"renamed\"\npath = \"./src/main.rs\"\n\
                [[bin]]\nname = \"one\"\nrequired-features = [\"a\", \"b-c\"]\n\
                [[bin]]\nname = \"x --config y\"\n";
    project.write("root/Cargo.toml", &package("shop", said));
    let expected = ["--bin one --features a,b-c", "--bin renamed", "--bin two"];
    assert_eq!(project.lines(""), expected);

    let off = format!("autobins = false\n{said}");
    project.write("root/Cargo.toml", &package("shop", &off));
    assert_eq!(project.lines(""), expected[..2]);
    // So it is in the oldest edition, which one that names none has.
    let old = format!("[package]\nname = \"shop\"\n{said}");
    project.write("root/Cargo.toml", &old);
    assert_eq!(project.lines(""), expected[..2]);
}

#[test]
fn members_are_named_and_the_nearest_package_comes_first() {
    let project = Project::new(
        "members",
        &[
            (
                "root/Cargo.toml",
                "[workspace]\nmembers = [\"a\", \"crates/*\", \"deep/*/k-*\", \"../out\", \"x?\"]\n\
                 exclude = [\"crates/not\"]\n",
            ),
            ("root/a/Cargo.toml", &package("app", "")),
            ("root/a/src/main.rs", MAIN),
            ("root/crates/b/Cargo.toml", &package("b", "")),
            ("root/crates/b/src/main.rs", MAIN),
            ("root/crates/not/Cargo.toml", &package("not", "")),
            ("root/crates/not/src/main.rs", MAIN),
            ("root/crates/lib/Cargo.toml", &package("lib", "")),
            ("root/crates/lib/src/lib.rs", ""),
            ("root/deep/q/k-1/Cargo.toml", &package("k", "")),
            ("root/deep/q/k-1/src/main.rs", MAIN),
            ("root/xy/Cargo.toml", &package("xy", "")),
            ("root/xy/src/main.rs", MAIN),
            ("out/Cargo.toml", &package("out", "")),
            ("out/src/main.rs", MAIN),
        ],
    );
    let (a, b, k) = ("-p app --bin app", "-p b --bin b", "-p k --bin k");
    assert_eq!(project.lines(""), [a, b, k]);
    assert_eq!(project.lines("crates/b/src"), [b, a, k]);
    // One that is none of the workspace's runs where it is.
    let own = "cd crates/not && --bin not";
    assert_eq!(project.lines("crates/not/src"), [own, a, b, k]);
    let found = programs(&project.0.join("root"), &project.0.join("root"));
    assert_eq!(found[1].file, "crates/b/Cargo.toml");
}

#[test]
fn a_root_package_is_named_only_where_others_are_meant_without_a_name() {
    let of = |more: &str| package("top", &format!("[workspace]\nmembers = [\"m\"]\n{more}"));
    let project = Project::new(
        "root",
        &[
            ("root/Cargo.toml", &of("")),
            ("root/src/main.rs", MAIN),
            ("root/m/Cargo.toml", &package("m", "")),
            ("root/m/src/main.rs", MAIN),
        ],
    );
    assert_eq!(project.lines(""), ["--bin top", "-p m --bin m"]);
    project.write("root/Cargo.toml", &of("default-members = [\"m\"]\n"));
    assert_eq!(project.lines(""), ["-p top --bin top", "-p m --bin m"]);
}

#[test]
fn nothing_outside_the_root_is_read_and_odd_files_give_nothing() {
    let project = Project::new(
        "links",
        &[
            ("root/Cargo.toml", "[workspace]\nmembers = [\"*\"]\n"),
            ("out/Cargo.toml", &package("out", "")),
            ("out/src/main.rs", MAIN),
            ("out/bins/stolen.rs", MAIN),
            ("root/in/Cargo.toml", &package("in", "")),
            ("root/in/src/lib.rs", ""),
            ("root/bad/Cargo.toml", "[package\n"),
            ("root/bad/src/main.rs", MAIN),
            ("root/big/src/main.rs", MAIN),
        ],
    );
    let root = project.0.join("root");
    symlink(project.0.join("out"), root.join("linked")).unwrap();
    symlink(project.0.join("out/bins"), root.join("in/src/bin")).unwrap();
    let long = package("big", &"#".repeat(MAX_BYTES));
    project.write("root/big/Cargo.toml", &long);
    assert!(project.lines("").is_empty());
    assert!(project.lines("linked/src").is_empty());
    assert!(programs(&project.0.join("none"), &project.0).is_empty());

    // Deep nesting ends with the thread's own stack, as the app gives it.
    let deep = package(
        "in",
        &format!("x = {}{}\n", "[".repeat(50_000), "]".repeat(50_000)),
    );
    project.write("root/in/Cargo.toml", &deep);
    let from = root.clone();
    let look = std::thread::Builder::new().stack_size(crate::config::STACK);
    let _ = look
        .spawn(move || programs(&root, &from))
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn a_pattern_s_star_stands_for_any_part_of_a_name() {
    for (name, pattern, fit) in [
        ("shop", "*", true),
        ("shop-a", "shop-*", true),
        ("shop", "shop-*", false),
        ("a-shop-b", "*shop*", true),
        ("ab", "a*b*c", false),
        ("aXbYc", "a*b*c", true),
        ("a", "a*a", false),
    ] {
        assert_eq!(fits(name, pattern), fit, "{name} {pattern}");
    }
}
