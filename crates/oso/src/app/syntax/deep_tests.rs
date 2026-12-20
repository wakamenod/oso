//! Deeply nested text on a small stack (ADR 0111): what would overflow a worker's stack ends the
//! process, so it is highlighted in a process of the test's own.
//!
//! Must not depend on: the pool or the worker; the child calls a document directly.

use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::time::Duration;

use oso_core::rope::Rope;
use oso_platform::process::{Executable, Sink, Source, Spawn, spawn};
use oso_syntax::{Document, Highlighted, Language, Queries};

/// The variable that makes [`deep_role`] the child.
const ROLE: &str = "OSO_TEST_DEEP_ROLE";

/// What the child says once it is through.
const PASSED: &str = "every deep text was highlighted";

/// The child's stack: about ten times what these texts need, and a third of what they took while
/// the parser merged two readings of a text with a frame for each level.
const STACK: usize = 256 << 10;

/// How long each text is, on lines short enough to be parsed.
const BYTES: usize = 8 << 10;

#[test]
fn nesting_read_two_ways_merges_on_a_small_stack() {
    let this = Executable::absolute(std::env::current_exe().unwrap()).unwrap();
    let mut child = spawn(&Spawn {
        executable: &this,
        args: &[
            "app::syntax::deep_tests::deep_role".into(),
            "--exact".into(),
            "--ignored".into(),
            "--nocapture".into(),
        ],
        cwd: None,
        project: None,
        inherit: &[],
        stdin: Source::Closed,
        stdout: Sink::Piped,
        stderr: Sink::Null,
        own_process_group: false,
        own_session: false,
        set: &[(ROLE, OsStr::new("1"))],
        terminal: None,
        pass_fd: None,
        args_logged: true,
    })
    .unwrap();
    let mut said = String::new();
    let mut stdout = child.stdout.take().unwrap();
    stdout.read_to_string(&mut said).unwrap();
    let status = child.wait().unwrap();
    assert!(
        status.success() && said.contains(PASSED),
        "{status}: {said}"
    );
}

#[test]
#[ignore = "run only as the process the test above starts"]
fn deep_role() {
    if std::env::var_os(ROLE).is_none() {
        return;
    }
    let deep = std::thread::Builder::new().stack_size(STACK).spawn(|| {
        for unit in ["[{<a>b\n", ",@`do |x|"] {
            let text = unit.repeat(BYTES / unit.len());
            let mut document = Document::new(Language::Bash, Rope::from(text.as_str()));
            let slice = Duration::from_secs(60);
            let clock = oso_platform::thread_time::now;
            let done = document.highlight(&mut Queries::new(), &[], slice, clock);
            assert_eq!(done, Highlighted::Done, "{unit:?}");
        }
    });
    deep.unwrap().join().unwrap();
    writeln!(std::io::stdout(), "{PASSED}").unwrap();
}
