//! The tests of a Gradle project, in the running app (ADR 0361, step 7d).
//!
//! Must not depend on: a Gradle or a Java installed. The project's own `gradlew`, which is what runs, is a script
//! here, and no language server starts.

use std::os::unix::fs::PermissionsExt as _;

use super::super::config::set_mode;
use super::{Flow, TESTS, windows};

const FILE: &str = "package p;\n\nimport org.junit.jupiter.api.Test;\n\nclass OneTest {\n  @Test\n  \
    void adds() {\n    assertEquals(1, 2);\n  }\n}\n";

/// What Gradle 9.9.4 writes for one test that failed, with oso's script.
const FAILED: &str = "> Task :test FAILED\n\nOneTest > adds() FAILED\n    \
    org.opentest4j.AssertionFailedError: expected: <1> but was: <2>\n        \
    at app//org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:531)\n        \
    at app//p.OneTest.adds(OneTest.java:8)\noso: 1 tests, 0 passed, 1 failed, 0 skipped\n";

/// The project's `gradlew` runs with oso's script, which oso writes before the first run of all, and the failure is
/// gone to though another package has a file of the same name.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_gradle_project_s_test_runs_by_its_gradlew_and_its_failure_is_gone_to() {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-gradle", true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", FAILED.as_bytes());
    // The last word is the path of oso's script, whose text is kept.
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{at}/asked'\n\
         cat \"$7\" > '{at}/text'\ncat '{at}/failed'\nexit 1\n"
    );
    let gradlew = flow.scratch.write("shop/gradlew", script.as_bytes());
    set_mode(&gradlew, 0o755);
    flow.scratch.write("shop/build.gradle", b"");
    flow.scratch
        .write("shop/src/test/java/q/OneTest.java", FILE.as_bytes());
    flow.visit("shop/src/test/java/p/OneTest.java", FILE);
    flow.app.send_keys("M->");
    let (asked, idle) = (
        "test --rerun --tests p.OneTest.adds",
        "-Dorg.gradle.daemon.idletimeout=600000",
    );
    let script = format!("{at}/state/runs/oso.gradle");
    let shown = format!("./gradlew {asked} '{idle}' --init-script {script}");
    flow.shows("C-c c t", &shown);
    // The first run ever: oso has written nothing yet.
    assert!(!std::path::Path::new(&script).exists());
    flow.app.send_keys("RET");
    flow.ran(&[&format!("{asked} {idle} --init-script {script}")]);
    flow.app
        .wait_for("the failures' window", |state| windows(state) == 2);
    let mode = std::fs::metadata(&script).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let text = std::fs::read_to_string(flow.scratch.path().join("text")).unwrap();
    assert!(text.starts_with("// Written by oso"), "{text}");
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "OneTest.java", 7);
    flow.app.wait_for("the file of its package", |state| {
        state["buffer"]["path"]
            .as_str()
            .is_some_and(|path| path.contains("/p/"))
    });
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
}
