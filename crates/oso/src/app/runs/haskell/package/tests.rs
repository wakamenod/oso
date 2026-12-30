//! Tests of what is read of a `.cabal` file for its tests (ADR 0361, step 7c).
//!
//! Must not depend on: files.

use super::{Suite, of_project, of_stack, package};

const PACKAGE: &str = "\
cabal-version: 3.0
-- name: not-this
Name:   my-app
version: 0.1

common shared
  default-language: GHC2021
  build-depends:
    , base >=4 && <5
    , text

library
  import: shared
  hs-source-dirs: src

test-suite spec
  import:         shared
  type:           exitcode-stdio-1.0
  hs-source-dirs: ./test, more/
  main-is:        Spec.hs
  other-modules:
    A.BSpec
    CSpec
  build-depends:  my-app, hspec ^>=2.11
  if os(windows)
    build-depends: Win32
  else
    build-depends:
      unix

Test-Suite 'odd'
  main-is: X.hs

test-suite plain
  main-is: Main.hs
  build-depends: base,tasty:{a,b}

source-repository head
  location: https://example.com/spec
";

#[test]
fn a_suite_has_its_own_fields_and_those_it_imports() {
    let package = package(PACKAGE.as_bytes()).unwrap();
    assert_eq!(package.name, "my-app");
    let strings = |of: &[&str]| of.iter().map(|of| (*of).to_owned()).collect::<Vec<_>>();
    assert_eq!(
        package.suites,
        [
            Suite {
                name: "spec".into(),
                directories: strings(&["test", "more"]),
                main: strings(&["Spec.hs"]),
                modules: strings(&["A.BSpec", "CSpec"]),
                uses: strings(&["my-app", "hspec", "Win32", "unix", "base", "text"]),
            },
            Suite {
                name: "plain".into(),
                directories: strings(&[""]),
                main: strings(&["Main.hs"]),
                modules: Vec::new(),
                uses: strings(&["base", "tasty"]),
            },
        ],
        "one with a name that is none is left out"
    );
}

#[test]
fn a_name_that_could_be_an_option_or_a_target_is_none() {
    for name in ["-x", "a:b", "a/b", "a b", "", "\u{e9}", "$pkg"] {
        let text = format!("name: {name}\ntest-suite t\n  main-is: A.hs\n");
        let found = package(text.as_bytes()).map(|package| package.name);
        // Of `a b` the first word counts.
        assert_eq!(found.as_deref(), (name == "a b").then_some("a"), "{name}");
        let text = format!("name: a\ntest-suite {name}\n  main-is: A.hs\n");
        assert_eq!(package(text.as_bytes()).unwrap().suites, [], "{name}");
    }
    assert_eq!(package(b"test-suite a\n  name: b\n"), None);
    assert_eq!(package(&[0xff; 9]), None);
}

/// Imports in a ring, and sections without end.
#[test]
fn a_strange_file_ends() {
    let ring = "name: a\ncommon b\n  import: c\ncommon c\n  import: b\ntest-suite t\n  import: b\n";
    assert_eq!(package(ring.as_bytes()).unwrap().suites.len(), 1);
    let many = format!(
        "name: a\n{}",
        "test-suite t\n  main-is: A.hs\n".repeat(9_999)
    );
    assert_eq!(
        package(many.as_bytes()).unwrap().suites.len(),
        super::MAX_SECTIONS
    );
}

#[test]
fn a_project_names_its_packages() {
    let project = "packages: ., sub/\n  ./libs/*\n  -- no\n  a/b.cabal\npackage a\n  x: y\n";
    assert_eq!(of_project(project), ["", "sub", "libs/*", "a"]);
    assert_eq!(of_project("with-compiler: ghc\n"), [""; 0]);
    assert_eq!(of_project("packages: /etc ../x\n"), ["..", "../x"]);

    let stack =
        "resolver: x\npackages: # all\n- .\n- 'sub' # one\n\n- \"libs/a/\"\nextra-deps:\n- b-1\n";
    assert_eq!(of_stack(stack), ["", "sub", "libs/a"]);
    assert_eq!(of_stack("packages: [., sub]\n"), ["", "sub"]);
    assert_eq!(of_stack("resolver: x\n"), [""]);
}
