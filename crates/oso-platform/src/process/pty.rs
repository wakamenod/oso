//! Pseudo-terminals, for the terminal (ADR 0120): the master end oso reads and
//! writes, and the slave end a child of [`super::spawn`] runs in.
//!
//! Must not depend on: `control` or `text`, or any idea of what runs in the
//! terminal or how its output is parsed. The terminal's own settings (whether it
//! echoes, edits lines) are read here; what they mean for a program is the
//! caller's.
//!
//! - Both ends are close-on-exec from the moment they are opened, so no other
//!   child inherits them; the master is non-blocking.
//! - A child runs in a session of its own, with the slave as its controlling
//!   terminal, and the spawn rules of [`super`] hold for it.
//! - Once the child has started, the master takes the [`Slave`] ([`Master::keep`]), which
//!   is the one place that knows whether holding it keeps the child's last words (macOS) or
//!   hides the terminal's end (Linux).
//! - [`Master::wait`] waits for the master or a [`Waker`], so the thread that
//!   owns a terminal sleeps until there is work. [`wait_readable`] waits so for any
//!   readable descriptor, such as a pipe (ADR 0281).
//!
//! macOS and Linux only for now; elsewhere [`open`] and [`wake_pair`] return
//! [`io::ErrorKind::Unsupported`]. ConPTY will fill `open`, `read`, `write`,
//! `resize` and `wait`; it has no echo flag, process groups or hang-up, so there
//! [`Master::reads_secret`], [`Master::foreground_group`] and [`Master::hang_up`]
//! will return [`io::ErrorKind::Unsupported`]. A caller treats any error from
//! `reads_secret` as a password prompt (a secret), and any error from
//! `foreground_group` as a shell that is not in the foreground.

#[cfg(not(unix))]
mod other;
#[cfg(all(test, unix))]
mod tests;
#[cfg(unix)]
mod unix;

#[cfg(not(unix))]
use other as imp;
#[cfg(unix)]
use unix as imp;

use std::io;
use std::time::Duration;

/// The size of a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub rows: u16,
    pub columns: u16,
    /// The width of the text area in pixels, 0 if not known.
    pub width: u16,
    /// The height of the text area in pixels, 0 if not known.
    pub height: u16,
}

/// The end of a terminal oso reads the child's output from and writes its
/// input to.
#[derive(Debug)]
pub struct Master(imp::Master);

/// The end of a terminal a child runs in, given to [`super::Spawn`].
#[derive(Debug)]
pub struct Slave(imp::Slave);

/// Whether this process has the keyboard of the terminal it was started in: it is in that terminal's
/// foreground process group (ADR 0394). False with no terminal, behind another program in it, or
/// where the system does not say.
pub fn has_keyboard() -> bool {
    super::started::in_front()
}

/// Opens a terminal of `size`.
pub fn open(size: Size) -> io::Result<(Master, Slave)> {
    let (master, slave) = imp::open(size)?;
    Ok((Master(master), Slave(slave)))
}

impl Slave {
    /// Its name, by which another program of the person's can open the same end (ADR 0371).
    pub fn path(&self) -> std::path::PathBuf {
        self.0.path()
    }

    /// The same end, whose child is left halted before its first instruction, for a debugger that attaches to it
    /// (ADR 0371). Who starts it has to set it going or end it: it does neither by itself. macOS alone has this.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::Unsupported`] elsewhere than on macOS.
    pub fn halting(self) -> io::Result<Slave> {
        #[cfg(target_os = "macos")]
        {
            let mut slave = self;
            slave.0.halts = true;
            Ok(slave)
        }
        #[cfg(not(target_os = "macos"))]
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "oso starts a program halted on macOS only",
        ))
    }
}

impl Master {
    /// Takes the end the child runs in, once the child has started.
    ///
    /// macOS drops what was not read yet when the last process that holds that end closes it, so
    /// a program that prints a line and ends at once could lose it. There the master holds the
    /// end for as long as it lives. The terminal's end is still seen: the child leads the
    /// terminal's session, and as it exits the system waits until its words are read and then
    /// takes the end from everyone who holds it. So the terminal ends when the child does, also
    /// if the child closed its own streams before.
    ///
    /// Linux keeps the words, and there the master would never see the end: it closes it.
    pub fn keep(&mut self, slave: Slave) {
        self.0.keep(slave.0);
    }

    /// Reads what the child wrote. Never blocks: with nothing to read, it
    /// returns [`io::ErrorKind::WouldBlock`]. It returns `Ok(0)` once no
    /// process holds the terminal any more. One read returns a few KiB at most,
    /// so a reader reads until `WouldBlock` before it waits again.
    pub fn read(&self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }

    /// Writes input for the child. Never blocks: while the terminal is full, it
    /// returns [`io::ErrorKind::WouldBlock`].
    pub fn write(&self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    /// Sets the terminal's size, which signals its foreground process group.
    pub fn resize(&self, size: Size) -> io::Result<()> {
        self.0.resize(size)
    }

    /// Whether the terminal is set as for a password prompt: echo off while the terminal
    /// edits lines (canonical mode), as `sudo`, `ssh` and `read -s` set it (ADR 0120). A
    /// terminal set to pass keys raw, as a shell's line editor or `vim` set it, has echo off
    /// too, and does not count.
    pub fn reads_secret(&self) -> io::Result<bool> {
        self.0.reads_secret()
    }

    /// The terminal's foreground process group, `None` if it has none.
    pub fn foreground_group(&self) -> io::Result<Option<u32>> {
        self.0.foreground_group()
    }

    /// Sends `SIGHUP` to the terminal's foreground process group, as closing a
    /// terminal does. Does nothing if it has none.
    pub fn hang_up(&self) -> io::Result<()> {
        self.0.hang_up()
    }

    /// Waits until the master can be read (or has ended), can be written if
    /// `writable` is asked for, or `wakeup` is woken, or `timeout` passes;
    /// forever if it is `None`. Empties `wakeup`. A signal may end the wait
    /// early with nothing ready. A terminal can nearly always be written, so ask
    /// for `writable` only while input waits to be written, or the wait never
    /// sleeps.
    pub fn wait(
        &self,
        wakeup: &Wakeup,
        writable: bool,
        timeout: Option<Duration>,
    ) -> io::Result<Ready> {
        self.0.wait(&wakeup.0, writable, timeout)
    }
}

/// Handing a master to the instance that replaces this one: under `oso dev` the supervisor
/// carries it over the control socket (ADR 0120, step 11), and over `oso-restart` the instance
/// going sends it over the socket pair it shares with the one coming (ADR 0133).
#[cfg(unix)]
impl Master {
    /// Another descriptor for this terminal's master, close-on-exec, to send to the next
    /// instance. Reads and writes through either are the same terminal's.
    pub fn try_clone_fd(&self) -> io::Result<std::os::fd::OwnedFd> {
        self.0.try_clone_fd()
    }

    /// The master `fd` is, as the instance this one replaces sent it. Refused unless it is a
    /// terminal's master; made non-blocking, as [`open`] makes one. On macOS it holds the end the
    /// child runs in again, as after [`Master::keep`], unless the child has ended or is ending.
    pub fn from_fd(fd: std::os::fd::OwnedFd) -> io::Result<Master> {
        imp::Master::from_fd(fd).map(Master)
    }
}

/// Wakes the thread that waits in [`Master::wait`].
#[derive(Debug, Clone)]
pub struct Waker(imp::Waker);

/// What [`Master::wait`] watches beside the master.
#[derive(Debug)]
pub struct Wakeup(imp::Wakeup);

/// A [`Waker`] and the [`Wakeup`] it wakes.
pub fn wake_pair() -> io::Result<(Waker, Wakeup)> {
    let (waker, wakeup) = imp::wake_pair()?;
    Ok((Waker(waker), Wakeup(wakeup)))
}

/// Waits as [`Master::wait`] does, for any descriptor `poll` takes, such as a pipe's read end:
/// until `fd` can be read or has ended, `wakeup` is woken, or `timeout` passes; forever if it is
/// `None`. Empties `wakeup`. A signal may end the wait early with nothing ready. So a thread
/// that reads a child's output can be stopped between reads, as a native session's reader is
/// at `oso-restart` (ADR 0281). `writable` is never set.
#[cfg(unix)]
pub fn wait_readable(
    fd: std::os::fd::BorrowedFd<'_>,
    wakeup: &Wakeup,
    timeout: Option<Duration>,
) -> io::Result<Ready> {
    use std::os::fd::AsRawFd;
    unix::wait_fd(fd.as_raw_fd(), &wakeup.0, false, timeout)
}

impl Waker {
    /// Wakes the waiting thread. Never blocks, and costs nothing while a wake is
    /// already pending: wakes not yet seen are one.
    pub fn wake(&self) -> io::Result<()> {
        self.0.wake()
    }
}

/// What [`Master::wait`] found.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Ready {
    /// The master can be read, or has ended.
    pub readable: bool,
    /// The master can be written.
    pub writable: bool,
    /// The [`Waker`] was woken.
    pub woken: bool,
}

/// What [`super::spawn`] makes the child's standard streams and controlling terminal from.
#[cfg(unix)]
impl Slave {
    /// Makes the slave the standard streams and controlling terminal of the child `command`
    /// starts, by a fork (ADR 0137).
    #[cfg(target_os = "macos")]
    pub(in crate::process) fn run_in(
        &self,
        command: &mut std::process::Command,
        signals: &'static [libc::c_int],
    ) -> io::Result<()> {
        unix::run_in(&self.0, command, signals)
    }

    /// Whether the child that gets it is left halted.
    #[cfg(target_os = "macos")]
    pub(in crate::process) fn halts(&self) -> bool {
        self.0.halts
    }

    /// The session whose controlling terminal this is.
    #[cfg(target_os = "linux")]
    pub(in crate::process) fn session(&self) -> io::Result<libc::pid_t> {
        self.0.session()
    }

    /// The slave's path, which the child opens as its controlling terminal on Linux.
    #[cfg(target_os = "linux")]
    pub(in crate::process) fn name(&self) -> &std::ffi::CStr {
        &self.0.name
    }
}

#[cfg(not(unix))]
impl Slave {
    /// No slave exists here.
    pub(in crate::process) fn never(&self) -> ! {
        self.0.never()
    }
}
