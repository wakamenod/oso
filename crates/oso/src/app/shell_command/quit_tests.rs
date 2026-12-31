//! How a command ends as oso quits.
//!
//! Must not depend on: dune; a script stands in for it.

use super::*;

/// dune ends its tests, which are in groups of their own, when it is asked to end: so as oso quits it gets no
/// `SIGKILL` behind the `SIGTERM`, unlike any other program.
#[test]
fn as_oso_quits_dune_has_the_time_to_end_its_tests() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let base = base.join(format!("oso-run-dune-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(base.join("w")).unwrap();
    let script = "#!/bin/sh\ntrap 'sleep 0.3; touch \"$1\"; exit 1' TERM\necho began\n\
                  while :; do sleep 0.05; done\n";
    for name in ["dune", "another"] {
        let (program, ended) = (base.join(name), base.join(format!("{name}-ended")));
        crate::loopback::script::write(&program, script);
        let start = Start {
            what: What::Named {
                program: Program::Own(program.display().to_string()),
                words: vec![ended.display().to_string()],
                tests: None,
                builds: None,
                then: None,
                trust: TrustedRoot::for_tests(base.join("w")),
                trusted: Vec::new(),
            },
            directory: base.join("w"),
            ..start("", true)
        };
        let (_controls, taken) = mpsc::channel();
        let shared = Shared::default();
        run(&start, &taken, &shared, &|event| {
            shared.in_flight.store(0, Ordering::SeqCst);
            if matches!(event, ShellEvent::Output { ref text, .. } if text.text.contains("began")) {
                shared.end();
            }
            true
        });
        assert_eq!(ended.exists(), name == "dune", "{name}");
    }
    std::fs::remove_dir_all(base).unwrap();
}
