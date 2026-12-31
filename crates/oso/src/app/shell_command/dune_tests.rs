//! The `dune` of a project's own switch, looked at before each start (ADR 0361, step 10a).
//!
//! Must not depend on: dune; a script stands in for it.

use std::fs;
use std::os::unix::fs::symlink;

use super::*;

/// Whoever asks for the same run again, as a key, `recompile` or a save, it is this one that starts.
#[test]
fn the_switch_is_judged_anew_at_each_start_of_the_same_run() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("oso-run-switch-{}", std::process::id()));
    let _ = fs::remove_dir_all(&base);
    let root = base.join("w");
    fs::create_dir_all(root.join("_opam/bin")).unwrap();
    let script = "#!/bin/sh\necho \"${PATH%%:*} $*\"\n";
    crate::loopback::script::write(&root.join("_opam/bin/dune"), script);
    let start = Start {
        what: What::Named {
            program: Program::Dune,
            words: vec!["test".into(), "--root".into(), ".".into()],
            tests: None,
            builds: None,
            then: None,
            trust: TrustedRoot::for_tests(root.clone()),
            trusted: Vec::new(),
        },
        directory: root.clone(),
        project: Some(root.clone()),
        ..start("", true)
    };
    let whole = format!("{} test --root .\n", root.join("_opam/bin").display());
    let again = || {
        let (text, end, _, _) = ran(&start, None);
        (text, end)
    };
    assert_eq!(again(), (whole.clone(), End::Code(0)));

    // Its directory led elsewhere since: nothing runs, nor the `dune` on `PATH`.
    fs::rename(root.join("_opam"), base.join("kept")).unwrap();
    symlink(base.join("kept"), root.join("_opam")).unwrap();
    let why = "the project's _opam/bin/dune is not used: _opam is no directory";
    assert_eq!(again(), (String::new(), End::Failed(why.into())));
    fs::remove_file(root.join("_opam")).unwrap();
    fs::rename(base.join("kept"), root.join("_opam")).unwrap();
    assert_eq!(again(), (whole, End::Code(0)));
    fs::remove_dir_all(base).unwrap();
}
