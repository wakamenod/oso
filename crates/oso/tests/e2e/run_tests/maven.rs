//! The tests of a Maven project, in the running app (ADR 0361, step 7e).
//!
//! Must not depend on: a Maven or a Java installed. The project's own `mvnw`, which is what runs, is a script here,
//! and no language server starts.

use super::super::config::set_mode;
use super::{Flow, TESTS};

const FILE: &str = "package p;\n\nimport org.junit.jupiter.api.Test;\n\nclass OneTest {\n  @Test\n  \
    void adds() {\n    assertEquals(1, 2);\n  }\n}\n";

/// What Maven 3.10.3 writes for one test that failed.
const FAILED: &str = "[INFO] Running p.OneTest\n\
    [ERROR] p.OneTest.adds -- Time elapsed: 0.001 s <<< FAILURE!\n\
    org.opentest4j.AssertionFailedError: expected: <1> but was: <2>\n\
    \tat p.OneTest.adds(OneTest.java:8)\n\n[INFO] Results:\n[ERROR] Failures: \n\
    [ERROR]   OneTest.adds:8 expected: <1> but was: <2>\n\
    [ERROR] Tests run: 1, Failures: 1, Errors: 0, Skipped: 0\n";

/// The project's `mvnw` runs the test of a part from the top, and the failure is gone to. It runs again by
/// `C-c c r`, in which Maven finds no such test and ends with 0.
#[test]
#[ignore = "opens windows; run with `just e2e`"]
fn a_maven_project_s_test_runs_by_its_mvnw_and_its_failure_is_gone_to() {
    let manual = |_: &std::path::Path| "[lsp]\nstart = \"manual\"\n".to_owned();
    let mut flow = Flow::with_config("run-tests-maven", true, manual);
    let at = flow.scratch.path().display().to_string();
    flow.scratch.write("failed", FAILED.as_bytes());
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{at}/asked'\nif [ -e '{at}/none' ]; then\n\
         echo '[INFO] Tests run: 0, Failures: 0, Errors: 0, Skipped: 0'; exit 0; fi\n\
         cat '{at}/failed'\nexit 1\n"
    );
    let mvnw = flow.scratch.write("shop/mvnw", script.as_bytes());
    set_mode(&mvnw, 0o755);
    flow.scratch
        .write("shop/pom.xml", b"<modules><module>a</module></modules>");
    flow.scratch.write("shop/a/pom.xml", b"<project/>");
    flow.visit("shop/a/src/test/java/p/OneTest.java", FILE);
    flow.app.send_keys("M->");
    let (test, rest) = (
        "-Dtest=p.OneTest#adds",
        "-pl a -am -Dsurefire.failIfNoSpecifiedTests=false",
    );
    let shown =
        format!("./mvnw -B test '{test}' -pl a -am '-Dsurefire.failIfNoSpecifiedTests=false'");
    flow.shows("C-c c t", &shown);
    flow.app.send_keys("RET");
    flow.ran(&[&format!("-B test {test} {rest}")]);
    flow.shows_failures();
    flow.app.send_keys("M-<");
    flow.app.send_keys("C-x `");
    flow.at("the failure's line", "OneTest.java", 7);
    flow.app.send_keys("C-x o");
    flow.app
        .wait_for("the failures", |state| state["buffer"]["name"] == TESTS);
    flow.scratch.write("none", b"");
    flow.app.send_keys("C-c c r");
    let asked = format!("-B test {test} {rest}");
    flow.ran(&[&asked, &asked]);
    // Its words, `No test ran`, are withheld, as those of every run's end.
    flow.app
        .wait_for("the run's end", |state| state["modeline"].is_null());
}
