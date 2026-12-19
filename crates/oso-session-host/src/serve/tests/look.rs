//! A look at a real host (ADR 0312, step 6a): what it says of itself, owned or orphaned, and
//! that a look changes neither its owner nor its orphan timeout; and the owner's shorter orphan
//! timeout.
//!
//! Must not depend on: the person's own private directory or state: every host is one its test
//! started, in a scratch directory.

use oso_platform::control::ControlStream;

use super::{ORPHAN_MS, Started, connect, exits, hello, recv, send, start_cat, start_with};
use crate::wire::{FromHost, LOOKS_FROM, Looked, Refusal, ToHost, VERSIONS};

/// What host `started` says to a look in `versions`: what it is, or its refusal.
fn look_in_versions(started: &Started, versions: (u32, u32)) -> Result<Looked, Refusal> {
    let mut looking = connect(started);
    send(&mut looking, &ToHost::Look { versions });
    let answer = recv(&mut looking);
    // A look gets one frame, then the host closes.
    assert_eq!(recv(&mut looking), None, "the host closes after its answer");
    match answer {
        Some(FromHost::Looked(looked)) => Ok(looked),
        Some(FromHost::Refused(why)) => Err(why),
        other => panic!("neither a look's answer nor a refusal: {other:?}"),
    }
}

/// Detaches the owner, as a restart does, and waits for the host to close it.
fn detach(owner: &mut ControlStream) {
    send(owner, &ToHost::Detach);
    assert_eq!(recv(owner), None);
}

/// A look in versions without looks is refused, before its peer is judged.
#[test]
fn a_look_in_a_version_without_looks_is_refused() {
    let mut started = start_cat();
    hello(&mut started.owner);
    for versions in [
        (1, LOOKS_FROM - 1),
        (VERSIONS.1 + 1, VERSIONS.1 + 2),
        (0, 0),
    ] {
        assert_eq!(
            look_in_versions(&started, versions),
            Err(Refusal::Version),
            "{versions:?}"
        );
    }
    // On Linux no peer is proven yet (step 8), and a look is refused as an attach is.
    if !cfg!(target_os = "macos") {
        assert_eq!(
            look_in_versions(&started, VERSIONS),
            Err(Refusal::Unverified)
        );
    }
}

/// The owner may make the orphan timeout shorter, never longer.
#[test]
fn an_owner_shortens_the_orphan_timeout_and_never_lengthens_it() {
    let mut shortened = start_cat();
    hello(&mut shortened.owner);
    send(&mut shortened.owner, &ToHost::Orphan(300));
    detach(&mut shortened.owner);
    assert!(exits(&mut shortened.host).success(), "ended after 300 ms");

    let mut kept = start_with("/bin/cat", &[], &[(ORPHAN_MS, "300")]);
    hello(&mut kept.owner);
    send(&mut kept.owner, &ToHost::Orphan(60 * 60 * 1000));
    detach(&mut kept.owner);
    assert!(exits(&mut kept.host).success(), "still ended after 300 ms");
}

/// Where a peer is proven, and a look answered.
#[cfg(target_os = "macos")]
mod proven {
    use std::os::unix::ffi::OsStrExt as _;
    use std::time::{Duration, Instant};

    use oso_platform::control::{ControlDir, Socket};

    use super::super::{
        ORPHAN_MS, PATIENCE, Started, hello, lines, scratch, send, start_cat, start_from,
        start_with, this, written_and_echoed,
    };
    use super::{detach, look_in_versions};
    use crate::wire::{Claude, Looked, ToHost, VERSIONS, read_frame, write_frame};

    fn look(started: &Started) -> Looked {
        look_in_versions(started, VERSIONS).unwrap()
    }

    /// A look at an owned host says what it is and who owns it, and the owner goes on as
    /// before, told nothing of the look.
    #[test]
    fn a_look_at_an_owned_host_says_what_it_is_and_leaves_the_owner_be() {
        let mut started = start_cat();
        let first = hello(&mut started.owner);
        let looked = look(&started);
        assert_eq!(looked.versions, VERSIONS);
        assert_eq!(looked.session, "session-1");
        assert_eq!(looked.state_dir, started.state_dir);
        assert_eq!(looked.oso, this().as_os_str().as_bytes());
        assert_eq!(looked.claude, first.claude);
        assert!(matches!(looked.claude, Claude::Running { pid, .. } if pid > 0));
        // The first owner is this test process, at the pair's other end.
        assert_eq!(looked.owner, Some(std::process::id()));
        assert_eq!(looked.orphaned_ms, 0);
        // The owner's next frames are its own line's, not anything of the look's.
        send(&mut started.owner, &ToHost::Input(b"after".to_vec()));
        assert!(written_and_echoed(&lines(&mut started.owner, 2), b"after"));
    }

    /// A look at an orphaned host says how long it has had no owner, and never starts its
    /// orphan timeout again: looked at all the time, it still ends on time.
    #[test]
    fn a_look_never_holds_an_orphaned_host_past_its_timeout() {
        // Long enough for the first look: on macOS its proof can take over a second while
        // the crate's tests run in parallel.
        let mut started = start_with("/bin/cat", &[], &[(ORPHAN_MS, "4000")]);
        hello(&mut started.owner);
        detach(&mut started.owner);
        let detached = Instant::now();
        std::thread::sleep(Duration::from_millis(200));
        let looked = look(&started);
        assert_eq!(looked.owner, None);
        assert!(looked.orphaned_ms >= 200, "{}", looked.orphaned_ms);
        // Looked at every 100 ms, a timeout started again would never pass. The host may go
        // between a look's steps, so what each says is not asked.
        let dir = ControlDir::at(started.scratch.join("oso")).unwrap();
        while started.host.try_wait().unwrap().is_none() {
            assert!(detached.elapsed() < PATIENCE, "the host never ended");
            if let Ok((_, mut looking)) = dir.connect(Socket::Host, Some(started.host.id())) {
                let look = ToHost::Look { versions: VERSIONS };
                let _ = write_frame(&mut looking, &look.to_bytes());
                let _ = looking.set_read_timeout(Some(PATIENCE));
                let _ = read_frame(&mut looking);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        assert!(
            detached.elapsed() >= Duration::from_millis(4000),
            "ended before its timeout"
        );
    }

    /// oso's own look (`attach::look`) at a real host.
    #[test]
    fn oso_looks_at_a_real_host() {
        use crate::attach::look_in;
        let mut started = start_cat();
        hello(&mut started.owner);
        let dir = ControlDir::at(started.scratch.join("oso")).unwrap();
        let looked = look_in(&dir, started.host.id(), VERSIONS, &this()).unwrap();
        assert_eq!(looked.session, "session-1");
        assert_eq!(looked.owner, Some(std::process::id()));
    }

    /// An install beside a host that runs (ADR 0320, as amended): with its file moved aside it
    /// is proven from there; with another program written over its file, or the file gone, it
    /// is not, and oso is told that apart from a process that is no host.
    #[test]
    fn a_host_is_proven_only_while_its_own_file_is_on_disk() {
        use crate::attach::{NotAttached, look_in};
        let bundle = scratch();
        let (file, aside) = (bundle.join("host"), bundle.join("aside"));
        std::fs::copy(this(), &file).unwrap();
        let mut started = start_from(&file, "/bin/cat", &[], &[]);
        hello(&mut started.owner);
        // A program renamed in its first milliseconds may be ended (ADR 0320).
        std::thread::sleep(Duration::from_millis(300));
        let dir = ControlDir::at(started.scratch.join("oso")).unwrap();
        let look = |program| look_in(&dir, started.host.id(), VERSIONS, program);
        assert!(look(&file).is_ok(), "before the install");

        std::fs::rename(&file, &aside).unwrap();
        std::fs::copy("/bin/cat", &file).unwrap();
        assert!(look(&aside).is_ok(), "moved aside");

        std::fs::rename(&file, &aside).unwrap();
        assert!(
            matches!(look(&aside), Err(NotAttached::Replaced)),
            "written over"
        );
        std::fs::remove_file(&aside).unwrap();
        assert!(matches!(look(&aside), Err(NotAttached::Replaced)), "gone");
        drop(started);
        std::fs::remove_dir_all(&bundle).unwrap();
    }
}
