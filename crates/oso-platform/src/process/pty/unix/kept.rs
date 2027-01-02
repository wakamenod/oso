//! The child's end of a terminal, held beside its master on macOS, so that the last words of a
//! program that ends at once are not lost ([`super::super::Master::keep`], ADR 0120, "The last
//! words on macOS, as amended"). Elsewhere nothing is held.
//!
//! Must not depend on: `control` or `text`.

use std::ffi::CStr;
use std::fs::File;
use std::os::fd::OwnedFd;

use super::Slave;

/// What a master holds of the child's end: nothing but on macOS. It is only held, never used.
#[derive(Debug, Default)]
pub(super) struct Kept {
    _end: Option<OwnedFd>,
}

impl Kept {
    /// Holds `slave`, whose child has started, where that keeps its words; else closes it.
    pub(super) fn of(slave: Slave) -> Kept {
        Kept {
            _end: cfg!(target_os = "macos").then_some(slave.fd),
        }
    }

    /// Nothing is held here.
    #[cfg(not(target_os = "macos"))]
    pub(super) fn again(_master: &File, _name: &CStr) -> Kept {
        Kept::default()
    }

    /// Opens the child's end again for a master another instance sent, by `name`, which the
    /// system gave for this master: no other terminal has it while the master is open.
    ///
    /// Opened after the child ended, it would hide the terminal's end for good. So it is held
    /// only if, asked after the open, the leader of the terminal's session runs and is not in
    /// its exit: the system then still has to take the end from all who hold it, this one too.
    /// That the terminal has a session is not enough, as it still has one in the middle of its
    /// leader's exit. Whatever cannot be told holds nothing: then the last words can be lost,
    /// but never the end.
    #[cfg(target_os = "macos")]
    pub(super) fn again(master: &File, name: &CStr) -> Kept {
        Kept {
            _end: super::open_slave(name)
                .ok()
                .filter(|_| leader_goes_on(master)),
        }
    }

    /// Whether an end is held.
    #[cfg(test)]
    pub(super) fn holds(&self) -> bool {
        self._end.is_some()
    }
}

/// Whether the leader of `master`'s session runs and is not in its exit.
///
/// The system does not say it of another user's process, such as a setuid one (`sudo`, `login`).
/// The session is asked for again at the end: a terminal still has it only while its leader was
/// not waited for, so the number asked about was the leader's and not a later process's.
#[cfg(target_os = "macos")]
fn leader_goes_on(master: &File) -> bool {
    let session = || super::session_of(master).ok();
    let Some(leader) = session() else {
        return false;
    };
    let in_exit = u32::try_from(leader).map(crate::process::started::in_its_exit);
    matches!(in_exit, Ok(Ok(Some(false)))) && session() == Some(leader)
}
