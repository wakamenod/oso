//! A terminal with no program of oso's in it: another program of the person's opens it by its name (ADR 0371). A debugger's
//! adapter starts the program that it debugs itself, and that program is to have a terminal of oso's.
//!
//! Must not depend on: who opens it, or how the name gets there.
//!
//! - oso starts nothing in it, so there is no process id and no status at its end.
//! - Nobody who opens it is checked: the system lets only the person's own processes open it.

use std::io;
use std::path::PathBuf;
#[cfg(unix)]
use std::time::Duration;

use oso_platform::process::pty::{self, Size};

use super::Terminal;
use crate::limits;
use crate::snapshot::Palette;

/// How long a terminal waits for the one who is to open it: longer than debugpy waits for its launcher, which is 60 s.
#[cfg(unix)]
const OPENED_WITHIN: Duration = Duration::from_secs(90);

/// What a terminal looks like that another program opens.
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub size: Size,
    /// Lines, at most `limits::SCROLLBACK_MAX`.
    pub scrollback: usize,
    pub palette: Palette,
}

impl Terminal {
    /// Opens a terminal with nothing in it, and gives its name, for another program to open. It ends once the last program
    /// that holds it is gone, or if nobody makes it its controlling terminal within a minute and a half. `wake` is as in
    /// [`Terminal::start`].
    ///
    /// # Errors
    ///
    /// If the system gives no terminal. Windows has none yet.
    pub fn open(screen: Screen, wake: Box<dyn Fn() + Send>) -> io::Result<(Terminal, PathBuf)> {
        let (master, slave) = pty::open(limits::clamp(screen.size))?;
        let name = slave.path();
        #[cfg(unix)]
        let work = move |channels: super::thread::Channels<'_>| {
            super::thread::run_opened(
                (master, slave),
                screen,
                OPENED_WITHIN,
                limits::WAITS,
                channels,
            );
        };
        #[cfg(not(unix))]
        let work = move |()| {
            let _unused = (master, slave, screen);
        };
        Ok((Terminal::spawn(work, wake)?, name))
    }
}
