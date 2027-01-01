//! That a command wrote, which its thread notes for the headers (ADR 0361, step 2e).
//!
//! Must not depend on: cargo; another program stands in for it.

use super::*;

/// What a run wrote counts also where nothing of it shows, and one that wrote nothing has written never.
#[test]
fn that_a_command_wrote_is_noted_though_none_of_it_shows() {
    let base = std::env::temp_dir().canonicalize().unwrap();
    let wrote = |program: &'static str, words: &[&str]| {
        let start = Start {
            what: What::Named {
                program: Program::Named(program),
                words: words.iter().map(|word| (*word).to_owned()).collect(),
                tests: None,
                builds: Some(Builds::ByCargo("CARGO_PROFILE_DEV_DEBUG".to_owned())),
                then: None,
                trust: TrustedRoot::for_tests(base.clone()),
                trusted: Vec::new(),
            },
            directory: base.clone(),
            read: true,
            ..start("", true)
        };
        let shown = std::sync::Mutex::new(String::new());
        let (_controls, taken) = mpsc::channel();
        let shared = Shared::default();
        run(&start, &taken, &shared, &|event| {
            if let ShellEvent::Output { text, .. } | ShellEvent::Ended { text, .. } = event {
                shown.lock().unwrap().push_str(&text.text);
            }
            shared.in_flight.store(0, Ordering::SeqCst);
            true
        });
        (shown.into_inner().unwrap(), shared.wrote.at().is_some())
    };
    let hidden = r#"{"reason":"build-finished","success":true}"#;
    assert_eq!(wrote("echo", &[hidden]), (String::new(), true));
    assert_eq!(wrote("true", &[]), (String::new(), false));
}
