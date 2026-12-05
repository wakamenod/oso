//! What the agent channel's questions call who asks (ADR 0085, ADR 0206): the connection's
//! question says who reports itself as connecting, as the system names it, and every later
//! question names the agent as [`agent`] does, the same process. Names are escaped and quoted
//! so that no name can change how the question reads.
//!
//! Must not depend on: sockets, threads or editor state; it only words what it is given.

use oso_platform::control::{Peer, PeerProcess};

/// The most characters of a session's name a question shows: past them its middle goes, so
/// that a question naming it fits a frame 800 pixels wide (the author, 2026-12-05).
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub const MOST_SESSION_NAME: usize = 24;

/// A process as the system names it, with its pid.
fn named(process: &PeerProcess) -> String {
    match process.name() {
        Some(name) => format!("\"{name}\" (pid {})", process.pid()),
        None => format!("an unnamed process (pid {})", process.pid()),
    }
}

/// The parent of `oso mcp` that counts: not the system's first process, which adopts orphans.
fn parent(peer: &Peer) -> Option<&PeerProcess> {
    peer.parent.as_ref().filter(|parent| parent.pid() > 1)
}

/// What the connection's question says: who reports itself as connecting, as the system
/// names them. `oso mcp` is named so only when the process runs this program; its parent
/// counts only then, and not when it is the system's first process, which adopts orphans.
pub fn connection(peer: &Peer) -> String {
    match (&peer.process, peer.runs_this_program) {
        (Some(process), true) => {
            let parent = parent(peer).map_or_else(|| "an unknown process".to_owned(), named);
            format!(
                "let a process that reports itself as {parent} control oso through oso mcp (pid {})?",
                process.pid()
            )
        }
        (Some(process), false) => {
            format!(
                "let a process that reports itself as {} control oso?",
                named(process)
            )
        }
        (None, _) => "let a process the system does not name control oso?".to_owned(),
    }
}

/// What a question names the agent behind `peer`, a connection the person let in, by: the one
/// the connection's question named, as `"claude" (pid 812)`, the process that started
/// `oso mcp` rather than the bridge itself, or `oso mcp (pid 815)` when it has no parent
/// that counts; `None` if the system named no process.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub fn agent(peer: &Peer) -> Option<String> {
    let process = peer.process.as_ref()?;
    Some(if peer.runs_this_program {
        parent(peer).map_or_else(|| format!("oso mcp (pid {})", process.pid()), named)
    } else {
        named(process)
    })
}

/// What a question names a session oso hosts by: `session NAME`, the name's middle going past
/// [`MOST_SESSION_NAME`] characters; `*Agent*` keeps the whole name from its connection.
#[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
pub fn session(name: &str) -> String {
    let count = name.chars().count();
    if count <= MOST_SESSION_NAME {
        return format!("session {name}");
    }
    let head_count = MOST_SESSION_NAME / 4;
    let head: String = name.chars().take(head_count).collect();
    let tail: String = (name.chars())
        .skip(count - (MOST_SESSION_NAME - head_count - 1))
        .collect();
    format!("session {head}…{tail}")
}

#[cfg(test)]
mod tests {
    use super::connection;
    use oso_platform::control::{Peer, PeerProcess};

    fn process(pid: u32, name: &str) -> Option<PeerProcess> {
        Some(PeerProcess::new(pid, Some(name)))
    }

    #[test]
    fn names_the_bridge_and_who_started_it_only_when_it_is_this_program() {
        let peer = Peer {
            process: process(815, "oso"),
            parent: process(812, "claude"),
            runs_this_program: true,
        };
        assert_eq!(
            connection(&peer),
            "let a process that reports itself as \"claude\" (pid 812) control oso through oso mcp (pid 815)?"
        );
        let impostor = Peer {
            runs_this_program: false,
            ..peer.clone()
        };
        assert_eq!(
            connection(&impostor),
            "let a process that reports itself as \"oso\" (pid 815) control oso?"
        );
    }

    #[test]
    fn an_adopted_or_unknown_parent_is_unknown() {
        for parent in [process(1, "launchd"), None] {
            let peer = Peer {
                process: process(815, "oso"),
                parent,
                runs_this_program: true,
            };
            assert!(connection(&peer).contains("an unknown process control oso"));
        }
        let unnamed = Peer {
            process: Some(PeerProcess::new(9, None)),
            parent: None,
            runs_this_program: false,
        };
        assert!(connection(&unnamed).contains("an unnamed process (pid 9)"));
        assert!(connection(&Peer::default()).contains("does not name"));
    }

    #[test]
    fn a_name_cannot_rewrite_the_question() {
        let peer = Peer {
            process: process(815, "oso\u{202e}?n ro y"),
            parent: None,
            runs_this_program: false,
        };
        let question = connection(&peer);
        assert!(question.is_ascii(), "{question}");
        assert!(question.contains("\\u{202e}"), "{question}");
    }

    #[test]
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    fn the_agent_is_named_as_the_connection_question_named_it() {
        use super::agent;
        let bridge = Peer {
            process: process(815, "oso"),
            parent: process(812, "claude"),
            runs_this_program: true,
        };
        assert_eq!(agent(&bridge).as_deref(), Some("\"claude\" (pid 812)"));
        assert!(connection(&bridge).contains("\"claude\" (pid 812)"));
        for parent in [process(1, "launchd"), None] {
            let adopted = Peer {
                parent,
                ..bridge.clone()
            };
            assert_eq!(agent(&adopted).as_deref(), Some("oso mcp (pid 815)"));
        }
        // A process that only calls itself oso is named as itself, never by its parent.
        let impostor = Peer {
            runs_this_program: false,
            ..bridge.clone()
        };
        assert_eq!(agent(&impostor).as_deref(), Some("\"oso\" (pid 815)"));
        let unnamed = Peer {
            process: Some(PeerProcess::new(9, None)),
            parent: None,
            runs_this_program: false,
        };
        assert_eq!(
            agent(&unnamed).as_deref(),
            Some("an unnamed process (pid 9)")
        );
        assert_eq!(agent(&Peer::default()), None);
    }

    #[test]
    #[cfg(all(feature = "browser", target_os = "macos", target_arch = "aarch64"))]
    fn a_long_session_name_loses_its_middle() {
        use super::{MOST_SESSION_NAME, session};
        assert_eq!(session("oso-2"), "session oso-2");
        let fits = "a".repeat(MOST_SESSION_NAME);
        assert_eq!(session(&fits), format!("session {fits}"));
        let long = format!("start-{}-end-of-it", "x".repeat(40));
        let said = session(&long);
        assert_eq!(said, "session start-…xxxxxxx-end-of-it");
        assert_eq!(
            said.strip_prefix("session ").unwrap().chars().count(),
            MOST_SESSION_NAME
        );
    }
}
