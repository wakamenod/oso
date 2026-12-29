//! What a start on opencode is given, and what refuses it.
//!
//! Must not depend on: opencode; nothing here starts a process.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use super::{Listening, refused_on};

/// Where opencode was not measured nothing starts, and the reason names what does start.
#[test]
fn opencode_starts_on_macos_alone() {
    assert_eq!(refused_on("macos"), None);
    for os in ["linux", "windows", "freebsd"] {
        let why = refused_on(os).unwrap();
        assert!(why.contains("only on macOS"), "{why}");
        assert!(why.contains("driver = \"claude\""), "{why}");
    }
}

/// Nothing starts that could not ask the person: no path, and the reason.
#[test]
fn a_start_waits_for_the_socket_and_without_it_says_why() {
    let said = |sent: Option<Result<PathBuf, String>>, held: bool| {
        let (sender, receiver) = mpsc::channel();
        if let Some(sent) = sent {
            sender.send(sent).unwrap();
        }
        let _held = held.then_some(sender);
        Listening(receiver).wait(Duration::from_millis(20))
    };
    let path = PathBuf::from("/run/1-session.sock");
    assert_eq!(said(Some(Ok(path.clone())), true), Ok(path));
    for (sent, held, why) in [
        (Some(Err("no room".to_owned())), true, "no room"),
        (None, true, "it took too long"),
        (None, false, "it was given up"),
    ] {
        let refused = said(sent, held).unwrap_err();
        assert_eq!(
            refused,
            format!(
                "opencode could not ask you anything, as oso's socket for sessions did not \
                 start: {why}"
            )
        );
    }
}

#[cfg(target_os = "macos")]
mod launches {
    use std::ffi::OsString;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    use oso_platform::process::Executable;

    use super::super::{Kind, Listening, Opencode, Order, launch_of};
    use crate::sessions::driver::opencode::config::{
        CONTENT_VARIABLE, NO_PROJECT_VARIABLES, Permissions, READS_OF_OSO, Tools,
    };
    use crate::sessions::identity::SessionId;
    use crate::sessions::start::connect::Leave;
    use crate::sessions::start::extra::{Extra, Orders};
    use crate::sessions::start::{SpaceStart, Told, line_tests};

    /// A state directory of a test's own.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            let mut random = [0; 8];
            oso_platform::random::fill(&mut random).unwrap();
            let name = format!("oso-start-{:016x}", u64::from_ne_bytes(random));
            let dir = std::env::temp_dir().canonicalize().unwrap().join(name);
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn orders() -> Extra {
        Extra {
            orders: Some(Orders {
                space_id: "s1".to_owned(),
                text: "the text".to_owned(),
                space: "the space".to_owned(),
            }),
            ..Extra::default()
        }
    }

    /// The variables of a start, in a space's own directory or not, `gated` or not, or why it is refused.
    fn given(
        state: &Path,
        (in_space, gated): (bool, bool),
        (permissions, tools): (Permissions, Tools),
        extra: &Extra,
    ) -> Result<Vec<(String, OsString)>, String> {
        let exe = std::env::current_exe().unwrap();
        let (send, socket) = mpsc::channel();
        send.send(Ok(PathBuf::from("/run/sessions.sock"))).unwrap();
        let opencode = Opencode {
            program: Some(exe.clone()),
            socket: Listening(socket),
            permissions,
            tools,
            conversation: None,
            earlier: false,
        };
        let space = in_space.then(|| SpaceStart {
            in_space_directory: true,
            made: None,
            members: Vec::new(),
            trusted: Vec::new(),
            reads: Vec::new(),
            told: Told::default(),
            instructions: None,
        });
        let order = Order {
            state: Some(state.to_owned()),
            space,
            ..line_tests::order(Kind::New, line_tests::native_with(Leave::Blocked))
        };
        let id = SessionId::from_random([1; 16]);
        let shell = Executable::absolute(exe).unwrap();
        launch_of(&order, &opencode, &id, &shell, (gated, extra)).map(|(_, set)| set)
    }

    const RULED: (Permissions, Tools) = (Permissions::Ask, Tools::Off);

    #[test]
    fn an_orchestrator_starts_in_its_space_told_what_it_is() {
        let scratch = Scratch::new();
        let set = given(&scratch.0, (true, true), RULED, &orders()).unwrap();
        let of = |name: &str| {
            let found = set.iter().find(|(set, _)| set == name);
            found.map(|(_, value)| value.to_str().unwrap().to_owned())
        };
        for name in NO_PROJECT_VARIABLES {
            assert_eq!(of(name).as_deref(), Some("1"), "{name}");
        }
        let content = of(CONTENT_VARIABLE).unwrap();
        let content: serde_json::Value = serde_json::from_str(&content).unwrap();
        let read =
            |at: usize| fs::read_to_string(content["instructions"][at].as_str().unwrap()).unwrap();
        assert_eq!([read(0), read(1)], ["the text", "the space"]);
        assert!(content["policies"].to_string().contains(READS_OF_OSO[0]));
        // One that orchestrated before is told nothing and has no tool unasked.
        let before = given(&scratch.0, (true, true), RULED, &Extra::default()).unwrap();
        let before = before[0].1.to_str().unwrap();
        assert!(!before.contains("instructions") && !before.contains(READS_OF_OSO[0]));
    }

    #[test]
    fn in_a_spaces_directory_nothing_starts_without_its_gate_or_by_other_rules() {
        let scratch = Scratch::new();
        for (place, rules, extra) in [
            ((true, false), RULED, orders()),
            ((false, true), RULED, Extra::default()),
            ((false, false), RULED, orders()),
            ((true, true), (Permissions::Own, Tools::Off), orders()),
            ((true, true), (Permissions::Ask, Tools::On), orders()),
        ] {
            let why = given(&scratch.0, place, rules, &extra).unwrap_err();
            assert!(
                why.contains("only a space's orchestrator"),
                "{place:?}: {why}"
            );
        }
        given(&scratch.0, (false, false), RULED, &Extra::default()).unwrap();
    }

    /// opencode says nothing of a file that is not there, so oso looks and says why.
    #[test]
    fn without_its_files_the_orchestrator_does_not_start() {
        let scratch = Scratch::new();
        let link = scratch.0.join("opencode-space/s1/orders.md");
        given(&scratch.0, (true, true), RULED, &orders()).unwrap();
        fs::remove_file(&link).unwrap();
        std::os::unix::fs::symlink("/etc/hosts", &link).unwrap();
        let why = given(&scratch.0, (true, true), RULED, &orders()).unwrap_err();
        let said = "The session did not start: what the orchestrator is told is not in place: ";
        assert!(why.starts_with(said), "{why}");
        assert!(why.contains("orders.md"), "{why}");
    }
}
