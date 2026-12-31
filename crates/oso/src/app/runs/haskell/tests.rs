//! Tests of the command that runs Haskell's tests (ADR 0361, step 7c).
//!
//! Must not depend on: a Haskell installed, or a process.

use std::fs;
use std::path::PathBuf;

use oso_core::editor::NamedTest;

use super::super::program::Program;
use super::super::results::TestTool;
use super::{Not, Tool, Which, command, here};

struct Project(PathBuf);

impl Project {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let base = std::env::temp_dir().canonicalize().unwrap();
        let name = format!("oso-haskell-command-{name}-{}", std::process::id());
        let project = Self(base.join(name));
        let _ = fs::remove_dir_all(&project.0);
        for (path, text) in files {
            let path = project.0.join("p").join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
        }
        project
    }

    /// The program, its directory below the root, and its words; and the packages by their directories
    /// below the root.
    fn command(&self, file: &str, which: Which<'_>) -> Result<([String; 3], Vec<String>), Not> {
        let root = self.0.join("p");
        let (found, tool) = command(&root, &root, &root.join(file), which)?;
        let Program::Named(program) = found.program else {
            panic!("{:?}", found.program);
        };
        let below = |path: &str| {
            let path = path.strip_prefix(root.to_str().unwrap()).unwrap();
            path.trim_start_matches('/').to_owned()
        };
        let TestTool::Haskell { stack, packages } = tool else {
            panic!("{tool:?}");
        };
        assert_eq!(stack, program == "stack");
        let packages = (packages.iter())
            .map(|(name, at)| format!("{name} {}", below(at)))
            .collect();
        let at = below(found.directory.to_str().unwrap());
        Ok(([program.to_owned(), at, found.words.join("|")], packages))
    }

    fn words(&self, file: &str, which: Which<'_>) -> Result<String, Not> {
        self.command(file, which).map(|([.., words], _)| words)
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
        modules: modules.iter().map(|of| (*of).to_owned()).collect(),
        range: 0..1,
        call: true,
        arguments: None,
    }
}

const PACKAGE: &str = "name: app
test-suite spec
  hs-source-dirs: test
  main-is: Spec.hs
  build-depends: base, hspec
test-suite tree
  hs-source-dirs: test-tasty
  build-depends: base, tasty, tasty-hunit
test-suite unit
  hs-source-dirs: test-unit
  build-depends: base, HUnit
test-suite one
  hs-source-dirs: shared
  main-is: One.hs
  other-modules: A.OneSpec
  build-depends: hspec, tasty
test-suite two
  hs-source-dirs: shared
  main-is: Two.hs
";

#[test]
fn a_test_is_asked_for_by_its_names_from_its_own_suite() {
    let project = Project::new("one", &[("app.cabal", PACKAGE)]);
    let one = test(&["add", "with a / slash"], r#"is "quoted" \ é"#);
    let cabal = "test|--test-show-details=direct|app:test:";
    assert_eq!(
        project.words("test/A/BSpec.hs", Which::One(&one)).unwrap(),
        format!(
            r#"{cabal}spec|--test-option=--match|--test-option=/add/with a / slash/is "quoted" \ é/"#
        )
    );
    assert_eq!(
        project
            .words("test-tasty/Main.hs", Which::One(&one))
            .unwrap(),
        format!(
            r#"{cabal}tree|--test-option=-p|--test-option=$NF == "is \"quoted\" \\ é" && $(NF-1) == "with a / slash" && $(NF-2) == "add""#
        )
    );
    // By Stack in one word, that it takes apart.
    fs::write(project.0.join("p/stack.yaml"), "resolver: x\n").unwrap();
    assert_eq!(
        project.words("test/A/BSpec.hs", Which::One(&one)).unwrap(),
        r#"test|app:test:spec|--test-arguments="--match" "/add/with a / slash/is \"quoted\" \\ é/""#
    );
    let small = test(&[], r#"a "b""#);
    assert_eq!(
        project
            .words("test-tasty/Main.hs", Which::One(&small))
            .unwrap(),
        r#"test|app:test:tree|--test-arguments="-p" "$NF == \"a \\\"b\\\"\"""#
    );
}

#[test]
fn what_cannot_be_asked_for_runs_nothing_and_says_why() {
    let project = Project::new("not", &[("app.cabal", PACKAGE)]);
    let said = |file: &str, name: &str| match project.words(file, Which::One(&test(&[], name))) {
        Err(Not::Said(why)) => why,
        other => panic!("{other:?}"),
    };
    assert!(said("test-unit/Main.hs", "a").contains("unit is not of hspec alone"));
    assert!(said("shared/One.hs", "a").contains("one is not of hspec alone"));
    // Cabal would put the system's name there.
    assert!(said("test/Spec.hs", "costs $os").contains("$ before a letter"));
    assert!(
        project
            .words("test/Spec.hs", Which::One(&test(&[], "costs $5")))
            .is_ok()
    );
    assert!(said("src/A.hs", "a").contains("does not tell which test suite"));
    let control = project.words("test/Spec.hs", Which::One(&test(&["a\u{1}"], "b")));
    assert_eq!(control, Err(Not::Unnamed));
    assert_eq!(
        project.words("test/Spec.hs", Which::File(&[])),
        Err(Not::Tests)
    );
}

#[test]
fn a_file_runs_the_suite_that_holds_it() {
    let project = Project::new("file", &[("app.cabal", PACKAGE)]);
    let tests = [test(&[], "a")];
    let suite = |file: &str| {
        let words = project.words(file, Which::File(&tests))?;
        Ok(words.rsplit(':').next().unwrap().to_owned())
    };
    assert_eq!(suite("test/A/BSpec.hs").unwrap(), "spec");
    assert_eq!(suite("test-unit/Main.hs").unwrap(), "unit");
    // Two share a directory: the one that names the file.
    assert_eq!(suite("shared/One.hs").unwrap(), "one");
    assert_eq!(suite("shared/A/OneSpec.hs").unwrap(), "one");
    assert_eq!(suite("shared/Two.hs").unwrap(), "two");
    assert!(matches!(suite("shared/Three.hs"), Err(Not::Said(_))));
    // A literate file is a module too.
    assert_eq!(suite("test/BSpec.lhs").unwrap(), "spec");
    assert_eq!(suite("shared/A/OneSpec.lhs").unwrap(), "one");
}

#[test]
fn the_nearest_project_says_the_tool_and_stack_goes_first() {
    let sub = PACKAGE.replace("name: app", "name: sub");
    let project = Project::new(
        "tool",
        &[
            ("cabal.project", "packages: . libs/*\n"),
            ("app.cabal", PACKAGE),
            ("libs/sub/sub.cabal", &sub),
            ("libs/none/a.txt", ""),
            ("own/cabal.project", ""),
            ("own/two.cabal", "name: two\n"),
        ],
    );
    let all = |file: &str| project.command(file, Which::All).unwrap();
    let cabal = "test|--keep-going|--test-show-details=direct|all";
    let both = ["app ".to_owned(), "sub libs/sub".to_owned()];
    let expected = (["cabal", "", cabal].map(str::to_owned), both.to_vec());
    assert_eq!(all("libs/sub/test/A.hs"), expected);
    let own = (
        ["cabal", "own", cabal].map(str::to_owned),
        vec!["two own".to_owned()],
    );
    assert_eq!(all("own/notes.md"), own);
    // The suite of the package that the file is in, from the project's directory.
    let words = project.words("libs/sub/test/A.hs", Which::File(&[test(&[], "a")]));
    assert!(words.unwrap().ends_with("sub:test:spec"));

    fs::write(project.0.join("p/stack.yaml"), "packages: [., libs/sub]\n").unwrap();
    let expected = (
        ["stack", "", "test|--keep-going"].map(str::to_owned),
        both.to_vec(),
    );
    assert_eq!(all("libs/sub/test/A.hs"), expected);
}

/// Nothing outside the root says anything, and two `.cabal` files are refused, as the tools do.
#[test]
fn what_is_outside_or_twofold_counts_as_none() {
    let project = Project::new(
        "none",
        &[
            ("a/x.cabal", PACKAGE),
            ("a/y.cabal", PACKAGE),
            ("b/A.hs", ""),
        ],
    );
    let root = project.0.join("p");
    assert_eq!(here(&root.join("a"), &root), None);
    fs::write(project.0.join("cabal.project"), "").unwrap();
    assert_eq!(project.words("b/A.hs", Which::All), Err(Not::Package));
    std::os::unix::fs::symlink(
        project.0.join("cabal.project"),
        root.join("b/cabal.project"),
    )
    .unwrap();
    assert_eq!(project.words("b/A.hs", Which::All), Err(Not::Package));
    fs::write(root.join("b/z.cabal"), "name: z\n").unwrap();
    assert_eq!(here(&root.join("b"), &root), Some((".cabal", Tool::Cabal)));
    // A package outside is not looked at.
    fs::write(root.join("b/stack.yaml"), "packages: [../../.., /etc, .]\n").unwrap();
    let (_, packages) = project.command("b/A.hs", Which::All).unwrap();
    assert_eq!(packages, ["z b"]);
}
