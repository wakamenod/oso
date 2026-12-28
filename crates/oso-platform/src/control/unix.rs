//! The control sockets on Unix: Unix domain sockets in a `0700` directory.
//!
//! Must not depend on: `text` or the protocol spoken over the socket.

// The only place allowed to open local sockets (clippy.toml).
#![expect(
    clippy::disallowed_types,
    reason = "the control sockets are the one user of Unix domain sockets"
)]

mod gone;
mod peer;
pub use peer::descends;
pub(super) use peer::grandparent;
// Passing descriptors, for the restart of terminals: `oso dev`'s (ADR 0120, step 11) and
// `oso-restart`'s (ADR 0133).
mod rights;

use std::ffi::OsString;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::{Peer, Socket, is_plain_name, owner_pid, socket_of};
use crate::file_meta::seal;
use crate::privacy::{
    euid, itself_problem, list_problem, parent_is_safe, whole_parent_list_problem,
};

/// The private directory that holds control sockets and the files they
/// write. Every way to get one checks the directory first.
#[derive(Debug, Clone)]
pub struct ControlDir {
    path: PathBuf,
}

impl ControlDir {
    /// The default directory, created if missing.
    pub fn open() -> io::Result<Self> {
        Self::at(default_path(
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::temp_dir(),
            euid(),
        )?)
    }

    /// The default directory, which must already exist. For clients, which
    /// have nothing to connect to otherwise.
    pub fn open_existing() -> io::Result<Self> {
        let path = default_path(
            std::env::var_os("XDG_RUNTIME_DIR"),
            std::env::temp_dir(),
            euid(),
        )?;
        Self::check_parent(&path)?;
        Self::checked(path)
    }

    /// The directory at `path`, created with mode `0700` if missing. Its
    /// parent must exist, and must not let other users replace the
    /// directory: not writable by group or others, or sticky like `/tmp`.
    pub fn at(path: impl Into<PathBuf>) -> io::Result<Self> {
        let path = path.into();
        Self::check_parent(&path)?;
        match DirBuilder::new().mode(0o700).create(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(with_path(e, "cannot create", &path)),
        }
        Self::checked(path)
    }

    /// Refuses a parent where other users could rename the directory away
    /// and put their own in its place after it is checked.
    fn check_parent(path: &Path) -> io::Result<()> {
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        // All of this goes by the one place a link leads to.
        let real = fs::canonicalize(parent).map_err(|e| with_path(e, "cannot inspect", parent))?;
        let meta = fs::metadata(&real).map_err(|e| with_path(e, "cannot inspect", parent))?;
        if !parent_is_safe(meta.mode()) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "refusing to use {} for the control socket: other users can write to it",
                    parent.display()
                ),
            ));
        }
        match list_problem(&real, whole_parent_list_problem)
            .map_err(|e| with_path(e, "cannot inspect", parent))?
        {
            Some(problem) => Err(refused(parent, problem.message())),
            None => Ok(()),
        }
    }

    /// Checks the directory without following a symlink at `path` itself.
    fn checked(path: PathBuf) -> io::Result<Self> {
        let meta =
            fs::symlink_metadata(&path).map_err(|e| with_path(e, "cannot inspect", &path))?;
        match itself_problem(&path, &meta).map_err(|e| with_path(e, "cannot inspect", &path))? {
            Some(problem) => Err(refused(&path, problem.message())),
            None => Ok(Self { path }),
        }
    }

    /// The directory's path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Listens on `socket` for this process. For the dev socket, files left by
    /// an earlier process with the same ID are removed first; for the agent
    /// channel, the sessions' socket, a session's host's and the hooks', only its own socket. Other stale
    /// files are left to [`Self::remove_stale`], which may block.
    pub fn listen(&self, socket: Socket) -> io::Result<ControlListener> {
        self.listen_as(socket, std::process::id())
    }

    fn listen_as(&self, socket: Socket, pid: u32) -> io::Result<ControlListener> {
        let name = socket.file_name(pid);
        let path = self.path.join(&name);
        match socket {
            Socket::Dev => drop(CleanupGuard {
                dir: self.path.clone(),
                pid,
                only: None,
            }),
            // This process's own listener may be there: it is never unlinked.
            Socket::Agent | Socket::Session | Socket::Host | Socket::Ran
                if UnixStream::connect(&path).is_ok() =>
            {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    format!("{} is listening already", path.display()),
                ));
            }
            Socket::Agent | Socket::Session | Socket::Host | Socket::Ran => {
                let _ = fs::remove_file(&path);
            }
        }
        let listener = UnixListener::bind(&path).map_err(|e| with_path(e, "cannot bind", &path))?;
        // The directory already keeps other users out; this is a second wall.
        fs::set_permissions(&path, Permissions::from_mode(0o600))?;
        // Only this listener's guard removes this socket: by the file it bound, not its name.
        let only = match socket {
            Socket::Dev => None,
            Socket::Agent | Socket::Session | Socket::Host | Socket::Ran => {
                let meta = fs::symlink_metadata(&path)?;
                Some(Only {
                    name,
                    file: identity(&meta),
                })
            }
        };
        let cleanup = CleanupGuard {
            dir: self.path.clone(),
            pid,
            only,
        };
        Ok(ControlListener {
            listener,
            socket,
            cleanup,
        })
    }

    /// Connects to `socket` of the instance with process ID `pid`, or of the
    /// only instance that has one if `pid` is `None`. Returns the instance's
    /// process ID and the stream. Fails with [`io::ErrorKind::NotFound`] when
    /// no instance has one, and with [`io::ErrorKind::InvalidInput`] when
    /// several do and `pid` is `None`.
    pub fn connect(&self, socket: Socket, pid: Option<u32>) -> io::Result<(u32, ControlStream)> {
        if let Some(pid) = pid {
            let path = self.path.join(socket.file_name(pid));
            let stream =
                UnixStream::connect(&path).map_err(|e| with_path(e, "cannot connect to", &path))?;
            return Ok((pid, ControlStream::verified(stream)?));
        }
        let mut live = Vec::new();
        for pid in self.pids(socket)? {
            if let Ok(stream) = UnixStream::connect(self.path.join(socket.file_name(pid))) {
                live.push((pid, stream));
            }
        }
        match live.len() {
            1 => {
                let (pid, stream) = live.remove(0);
                Ok((pid, ControlStream::verified(stream)?))
            }
            0 => Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("no {} found in {}", socket.what(), self.path.display()),
            )),
            _ => {
                let pids: Vec<String> = live.iter().map(|(pid, _)| pid.to_string()).collect();
                Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!(
                        "found more than one {} (pids {}); choose one with --pid",
                        socket.what(),
                        pids.join(", ")
                    ),
                ))
            }
        }
    }

    /// Writes `bytes` to a new file `<pid>-<name>` with mode `0600`, for
    /// this process. Fails if the file exists, without following symlinks.
    /// `name` must be a plain file name.
    pub fn write_private_file(&self, name: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        if !is_plain_name(name) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("not a plain file name: {name:?}"),
            ));
        }
        let path = self.path.join(format!("{}-{name}", std::process::id()));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .map_err(|e| with_path(e, "cannot create", &path))?;
        if let Err(e) = seal(&file) {
            let _ = fs::remove_file(&path);
            return Err(with_path(e, "cannot use", &path));
        }
        // No fsync: the file is a short-lived dev artifact read right away.
        file.write_all(bytes)?;
        Ok(path)
    }

    /// The process IDs of the directory's sockets of this kind, in ascending order, whether or
    /// not each listens still: a native session's host's, for oso to look for its hosts
    /// (ADR 0312, step 4).
    ///
    /// # Errors
    ///
    /// If the directory cannot be read.
    pub fn pids(&self, socket: Socket) -> io::Result<Vec<u32>> {
        let mut pids: Vec<u32> = self
            .file_names()?
            .iter()
            .filter_map(|name| socket_of(name))
            .filter_map(|(pid, kind)| (kind == socket).then_some(pid))
            .collect();
        pids.sort_unstable();
        Ok(pids)
    }

    /// The names of the directory's entries that are valid UTF-8.
    fn file_names(&self) -> io::Result<Vec<String>> {
        Ok(fs::read_dir(&self.path)?
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .collect())
    }

    /// Removes the files of other instances that are gone: each of their
    /// sockets refuses connections, or they have no socket at all. This
    /// process's files are kept. A probe connects and sends nothing; the agent
    /// channel asks the person about a connection only once it sends a request. Errors are ignored; a file that cannot be removed does
    /// no harm.
    ///
    /// Probing a socket may block (on Linux, while a stopped instance's
    /// backlog is full), so call this away from the UI thread. On macOS a
    /// full backlog refuses connections instead, so such a live instance
    /// would be treated as stale and lose its socket file: it goes on serving
    /// the clients it has, and cannot be found again until it listens anew. A
    /// process that can fill the backlog runs as the same user, and could
    /// remove the file itself.
    pub fn remove_stale(&self) {
        let own_pid = std::process::id();
        let Ok(names) = self.file_names() else {
            return;
        };
        let live: Vec<u32> = names
            .iter()
            .filter_map(|name| socket_of(name).map(|(pid, _)| (pid, name)))
            .filter(|&(pid, name)| {
                pid == own_pid || UnixStream::connect(self.path.join(name)).is_ok()
            })
            .map(|(pid, _)| pid)
            .collect();
        for name in &names {
            if let Some(pid) = owner_pid(name)
                && pid != own_pid
                && !live.contains(&pid)
            {
                let _ = fs::remove_file(self.path.join(name));
            }
        }
    }
}

/// `$XDG_RUNTIME_DIR/oso` if that is an absolute path, otherwise
/// `oso-<euid>` in `temp_dir`, which must be absolute too. The user ID keeps
/// users apart in a shared `/tmp`.
fn default_path(
    xdg_runtime_dir: Option<OsString>,
    temp_dir: PathBuf,
    euid: u32,
) -> io::Result<PathBuf> {
    match xdg_runtime_dir.map(PathBuf::from) {
        Some(dir) if dir.is_absolute() => Ok(dir.join("oso")),
        _ if temp_dir.is_absolute() => Ok(temp_dir.join(format!("oso-{euid}"))),
        _ => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the temporary directory {} is not an absolute path",
                temp_dir.display()
            ),
        )),
    }
}

fn refused(path: &Path, why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!(
            "refusing to use {} for the control socket: it {why}",
            path.display()
        ),
    )
}

fn with_path(e: io::Error, what: &str, path: &Path) -> io::Error {
    io::Error::new(e.kind(), format!("{what} {}: {e}", path.display()))
}

/// A listening control socket. Accepts only peers of the same user.
#[derive(Debug)]
pub struct ControlListener {
    listener: UnixListener,
    socket: Socket,
    cleanup: CleanupGuard,
}

impl ControlListener {
    /// The socket's path.
    pub fn socket_path(&self) -> PathBuf {
        self.cleanup
            .dir
            .join(self.socket.file_name(self.cleanup.pid))
    }

    /// Waits for the next connection. A peer running as another user is
    /// disconnected and reported as [`io::ErrorKind::PermissionDenied`].
    pub fn accept(&self) -> io::Result<ControlStream> {
        let (stream, _) = self.listener.accept()?;
        ControlStream::verified(stream)
    }

    /// A guard that removes the socket when dropped, and for the dev socket
    /// the files this process wrote too. The listener itself may live on a
    /// thread that never returns, so the owner of the guard decides when to
    /// clean up.
    pub fn cleanup_guard(&self) -> CleanupGuard {
        self.cleanup.clone()
    }
}

/// Removes this process's socket and files from the control directory when
/// dropped: all of them but its agent socket, which has its own guard, or only
/// the one file it names.
#[derive(Debug, Clone)]
pub struct CleanupGuard {
    dir: PathBuf,
    pid: u32,
    only: Option<Only>,
}

/// What tells one socket file from another made in its place.
fn identity(meta: &fs::Metadata) -> (u64, u64, i64, i64) {
    (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
}

/// The one socket a guard removes: by name, and only while that name is still the file its
/// listener bound, so that an old guard never removes a newer listener's socket.
#[derive(Debug, Clone)]
struct Only {
    name: String,
    /// Device, inode and when the inode last changed: an inode number freed by one socket
    /// can be given at once to the next (Linux does), so the number alone tells nothing.
    file: (u64, u64, i64, i64),
}

impl Drop for CleanupGuard {
    fn drop(&mut self) {
        if let Some(only) = &self.only {
            let path = self.dir.join(&only.name);
            if fs::symlink_metadata(&path).is_ok_and(|meta| identity(&meta) == only.file) {
                let _ = fs::remove_file(path);
            }
            return;
        }
        let Ok(entries) = fs::read_dir(&self.dir) else {
            return;
        };
        // The agent channel's socket and the sessions' have guards of their own.
        let kept = [Socket::Agent, Socket::Session, Socket::Host, Socket::Ran]
            .map(|socket| socket.file_name(self.pid));
        for entry in entries.flatten() {
            if let Some(name) = entry.file_name().to_str()
                && owner_pid(name) == Some(self.pid)
                && !kept.iter().any(|kept| kept == name)
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

/// A connection whose peer runs as the same user.
#[derive(Debug)]
pub struct ControlStream(UnixStream);

impl ControlStream {
    fn verified(stream: UnixStream) -> io::Result<Self> {
        check_peer(peer::owner(&stream)?, euid())?;
        Ok(Self(stream))
    }

    /// The process at the other end, as the system reports it.
    pub fn peer(&self) -> Peer {
        peer::of(&self.0)
    }

    /// Another handle to the same connection.
    pub fn try_clone(&self) -> io::Result<Self> {
        self.0.try_clone().map(Self)
    }

    /// Ends the connection both ways, for every handle to it. On macOS a read already waiting
    /// on another handle may miss it, with its timeout cleared, if the other end writes at that
    /// moment: a reader on this end is ended by a [`Cut`](super::Cut) instead (ADR 0312,
    /// "Reading a connection").
    pub fn shutdown(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Both);
    }

    /// Ends this side's writing, for every handle to it: the other end reads the end, and
    /// reads here go on as before, their timeout kept. A shutdown of both halves clears this
    /// end's read timeout on macOS, and a read already waiting may then miss the end and wait
    /// with none (ADR 0312, "Reading a connection").
    pub fn shutdown_write(&self) {
        let _ = self.0.shutdown(std::net::Shutdown::Write);
    }

    /// Limits how long a read may block. `None` blocks indefinitely. A connection the other
    /// end has closed takes any timeout: no read on it blocks.
    pub fn set_read_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        closed_takes_any(self.0.set_read_timeout(timeout))
    }

    /// Limits how long a write may block. `None` blocks indefinitely. A connection the other
    /// end has closed takes any timeout: no write on it blocks.
    pub fn set_write_timeout(&self, timeout: Option<Duration>) -> io::Result<()> {
        closed_takes_any(self.0.set_write_timeout(timeout))
    }

    /// A connected pair that no socket file names, both ends close-on-exec: what
    /// `oso-restart` shares with the instance it starts, which inherits one end as
    /// [`INHERITED_FD`] (ADR 0133), what oso shares with the view helper, which inherits one the
    /// same way (ADR 0231), and what tests connect. macOS marks the ends close-on-exec
    /// only a moment later, which no child of oso's sees: each gets only the descriptors it is
    /// given (ADR 0137).
    pub fn pair() -> io::Result<(Self, Self)> {
        let (a, b) = UnixStream::pair()?;
        Ok((Self::verified(a)?, Self::verified(b)?))
    }

    /// The end of a pair this process inherited as [`INHERITED_FD`] from the instance that
    /// started it with `oso-restart` (ADR 0133), or from the oso that started it as its view
    /// helper (ADR 0231), now close-on-exec. Call it first thing, while
    /// this process has one thread, so that no child can inherit the descriptor before it is
    /// marked. Taken once: a second call fails, as the descriptor is close-on-exec by then.
    ///
    /// # Errors
    ///
    /// If it was taken before, if nothing is open there, if what is open is not a Unix domain
    /// socket, or if its peer runs as another user. The caller judges the peer itself.
    pub fn inherited() -> io::Result<Self> {
        // SAFETY: `F_GETFD` reads the flags of a descriptor number and touches no memory; it
        // fails with `EBADF` if nothing is open there.
        let flags = unsafe { libc::fcntl(INHERITED_FD, libc::F_GETFD) };
        if flags < 0 {
            return Err(io::Error::last_os_error());
        }
        // An inherited descriptor is not close-on-exec, as no exec would have kept it; one that
        // is was taken already, or is not one this process inherited.
        if flags & libc::FD_CLOEXEC != 0 {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "the descriptor was not inherited, or was taken already",
            ));
        }
        // SAFETY: `F_SETFD` sets the flags of a descriptor number, open as the call above
        // showed, and touches no memory.
        if unsafe { libc::fcntl(INHERITED_FD, libc::F_SETFD, libc::FD_CLOEXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
        // SAFETY: `fstat` writes one `stat` into the buffer, which is that large and outlives
        // the call; the descriptor is open, as the call above showed.
        if unsafe { libc::fstat(INHERITED_FD, stat.as_mut_ptr()) } != 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fstat` succeeded, so it filled the whole `stat`.
        let stat = unsafe { stat.assume_init() };
        if stat.st_mode & libc::S_IFMT != libc::S_IFSOCK {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "the inherited descriptor is not a socket",
            ));
        }
        // SAFETY: the descriptor is open and a socket, as checked above, and nothing else in
        // this process owns it: it was inherited, and was not close-on-exec until just now,
        // which a second call sees and refuses.
        let fd = unsafe { OwnedFd::from_raw_fd(INHERITED_FD) };
        let stream = UnixStream::from(fd);
        // Only a Unix domain socket has a Unix address.
        stream.local_addr()?;
        Self::verified(stream)
    }
}

/// The descriptor a child started by `oso-restart` (ADR 0133), or oso's view helper (ADR 0231),
/// holds its end of the pair at.
pub const INHERITED_FD: RawFd = crate::privacy::inheritance::INHERITED_FD;

impl AsFd for ControlStream {
    fn as_fd(&self) -> BorrowedFd<'_> {
        self.0.as_fd()
    }
}

impl Peer {
    /// Whether the process at the other end is `ancestor` or descends from it, by the parents
    /// the system names: a session's host refuses its own `claude` and what that started
    /// (ADR 0312). False when the system names no process.
    pub fn descends_from(&self, ancestor: u32) -> bool {
        self.process
            .as_ref()
            .is_some_and(|process| peer::descends(process.pid(), ancestor))
    }
}

impl Read for ControlStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.0.read(buf)
    }
}

impl Write for ControlStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.0.flush()
    }
}

/// What setting a timeout returned, with macOS's refusal on a closed connection taken as
/// done. Once the other end has closed a connection, both its ways are shut, and macOS refuses
/// every socket option on it with `EINVAL`: a probe that connects and goes, or a server that
/// hangs up at once, would otherwise read as "Invalid argument". A read on such a connection
/// finds its end at once, and a write fails at once, so no timeout is needed. A timeout std
/// refuses itself, such as zero, carries no OS error and stays an error.
fn closed_takes_any(set: io::Result<()>) -> io::Result<()> {
    match set {
        Err(e) if cfg!(target_vendor = "apple") && e.raw_os_error() == Some(libc::EINVAL) => Ok(()),
        set => set,
    }
}

/// Accepts a peer only if it runs as `own`, the effective user ID of this
/// process. A root peer is refused unless this process runs as root.
fn check_peer(peer: u32, own: u32) -> io::Result<()> {
    if peer == own {
        Ok(())
    } else {
        // The user IDs are left out of the message, which is logged.
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "refused a control socket peer running as another user",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::peer::owner as peer_owner;
    use super::{ControlDir, ControlStream, Socket, check_peer, default_path, euid};
    use std::ffi::OsString;
    use std::fs::{self, Permissions};
    use std::io::{BufRead, BufReader, ErrorKind, Write};
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU32, Ordering};

    /// A fresh scratch directory for one test, removed when dropped.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            // Keep it short: socket paths are limited to about 100 bytes.
            let path = std::env::temp_dir().join(format!("osoc-{}-{n}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            fs::set_permissions(&path, Permissions::from_mode(0o700)).unwrap();
            Self(path)
        }

        fn join(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn mode(path: &Path) -> u32 {
        fs::symlink_metadata(path).unwrap().mode() & 0o7777
    }

    #[test]
    fn creates_the_directory_with_mode_0700() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        assert_eq!(mode(dir.path()), 0o700);
    }

    #[test]
    fn refuses_a_directory_with_mode_0755() {
        let scratch = Scratch::new();
        let path = scratch.join("c");
        fs::create_dir(&path).unwrap();
        fs::set_permissions(&path, Permissions::from_mode(0o755)).unwrap();
        let err = ControlDir::at(&path).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("mode is not 0700"), "{err}");
        // It is refused, not repaired.
        assert_eq!(mode(&path), 0o755);
    }

    #[test]
    fn refuses_a_symlink_to_a_private_directory() {
        let scratch = Scratch::new();
        let target = scratch.join("real");
        ControlDir::at(&target).unwrap();
        let link = scratch.join("link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = ControlDir::at(&link).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("symlink"), "{err}");
    }

    #[test]
    fn refuses_a_file() {
        let scratch = Scratch::new();
        let path = scratch.join("c");
        fs::write(&path, b"").unwrap();
        let err = ControlDir::at(&path).unwrap_err();
        assert!(err.to_string().contains("not a directory"), "{err}");
    }

    #[test]
    fn refuses_a_directory_owned_by_another_user() {
        // Only root can create one, so this runs where `/` is owned by
        // another user, which is everywhere except as root.
        if euid() == 0 {
            return;
        }
        let err = ControlDir::at("/").unwrap_err();
        assert!(err.to_string().contains("owned by another user"), "{err}");
    }

    #[test]
    fn open_existing_does_not_create() {
        // The default directory may exist on a developer machine, so check
        // the check itself: a missing directory is an error.
        let scratch = Scratch::new();
        let err = ControlDir::checked(scratch.join("missing")).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn default_path_prefers_an_absolute_xdg_runtime_dir() {
        let tmp = PathBuf::from("/tmp");
        assert_eq!(
            default_path(Some(OsString::from("/run/user/501")), tmp.clone(), 501).unwrap(),
            PathBuf::from("/run/user/501/oso")
        );
        assert_eq!(
            default_path(Some(OsString::from("relative")), tmp.clone(), 501).unwrap(),
            PathBuf::from("/tmp/oso-501")
        );
        assert_eq!(
            default_path(None, tmp, 501).unwrap(),
            PathBuf::from("/tmp/oso-501")
        );
    }

    #[test]
    fn default_path_refuses_a_relative_temp_dir() {
        let err = default_path(None, PathBuf::from("tmp"), 501).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_list_on_the_directory_or_its_parent_counts_as_it_does_for_any_private_directory() {
        use crate::file_meta::test_list::{clear, set_for_everyone};

        let scratch = Scratch::new();
        let parent = scratch.join("parent");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, Permissions::from_mode(0o755)).unwrap();
        let path = parent.join("c");

        set_for_everyone(&parent, "allow", "write");
        assert!(ControlDir::at(&path).is_err());
        assert!(!path.exists());
        set_for_everyone(&parent, "allow,directory_inherit", "read");
        assert!(ControlDir::at(&path).is_err());
        assert!(!path.exists());
        set_for_everyone(&parent, "deny", "delete");
        ControlDir::at(&path).unwrap();
        clear(&parent);

        set_for_everyone(&path, "allow", "read");
        let err = ControlDir::at(&path).unwrap_err();
        assert!(err.to_string().contains("access list"), "{err}");
        set_for_everyone(&path, "deny", "readsecurity");
        let err = ControlDir::at(&path).unwrap_err();
        clear(&path);
        assert!(err.to_string().contains("cannot inspect"), "{err}");
        set_for_everyone(&parent, "deny", "readsecurity");
        let err = ControlDir::at(&path).unwrap_err();
        clear(&parent);
        assert!(err.to_string().contains("cannot inspect"), "{err}");

        set_for_everyone(&path, "deny", "delete");
        ControlDir::at(&path).unwrap();
        clear(&path);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn a_list_taken_after_the_check_stops_a_private_file_and_leaves_nothing() {
        use crate::file_meta::test_list::{clear, set_for_everyone};

        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        set_for_everyone(dir.path(), "allow,file_inherit", "read");
        let err = dir.write_private_file("shot.png", b"made up").unwrap_err();
        assert!(err.to_string().contains("access list"), "{err}");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);

        // A deny taken the same way is only removed.
        set_for_everyone(dir.path(), "deny,file_inherit,only_inherit", "delete");
        let path = dir.write_private_file("shot.png", b"made up").unwrap();
        fs::remove_file(path).unwrap();
        clear(dir.path());
    }

    #[test]
    fn refuses_a_parent_other_users_can_write() {
        let scratch = Scratch::new();
        let parent = scratch.join("shared");
        fs::create_dir(&parent).unwrap();
        fs::set_permissions(&parent, Permissions::from_mode(0o777)).unwrap();
        let err = ControlDir::at(parent.join("c")).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::PermissionDenied);
        assert!(err.to_string().contains("other users can write"), "{err}");
        assert!(!parent.join("c").exists(), "nothing is created");
        // A sticky one, like /tmp, is fine.
        fs::set_permissions(&parent, Permissions::from_mode(0o1777)).unwrap();
        ControlDir::at(parent.join("c")).unwrap();
    }

    #[test]
    fn only_peers_of_the_same_user_are_accepted() {
        assert!(check_peer(501, 501).is_ok());
        assert!(check_peer(0, 0).is_ok());
        for (peer, own) in [(502, 501), (0, 501), (501, 0)] {
            let err = check_peer(peer, own).unwrap_err();
            assert_eq!(err.kind(), ErrorKind::PermissionDenied, "{peer} {own}");
        }
    }

    #[test]
    fn bind_replaces_a_symlink_planted_at_its_socket_path() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let target = scratch.join("target");
        fs::write(&target, b"keep").unwrap();
        let own = dir.path().join(format!("{}.sock", std::process::id()));
        std::os::unix::fs::symlink(&target, &own).unwrap();
        let listener = dir.listen(Socket::Dev).unwrap();
        assert!(fs::symlink_metadata(&own).unwrap().file_type().is_socket());
        assert_eq!(fs::read(&target).unwrap(), b"keep");
        drop(listener);
    }

    #[test]
    fn binds_a_private_socket_and_accepts_the_same_user() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let listener = dir.listen(Socket::Dev).unwrap();
        let socket = listener.socket_path();
        assert_eq!(mode(&socket), 0o600);

        let (pid, mut client) = dir.connect(Socket::Dev, None).unwrap();
        assert_eq!(pid, std::process::id());
        let server = listener.accept().unwrap();
        client.write_all(b"ping\n").unwrap();
        let mut line = String::new();
        BufReader::new(server).read_line(&mut line).unwrap();
        assert_eq!(line, "ping\n");
    }

    #[test]
    fn peer_uid_is_our_own() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(peer_owner(&a).unwrap(), euid());
        assert!(ControlStream::pair().is_ok());
    }

    #[test]
    fn connect_reports_no_instance() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let err = dir.connect(Socket::Dev, None).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
    }

    #[test]
    fn connect_asks_for_a_pid_when_several_run() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let _ours = dir.listen(Socket::Dev).unwrap();
        let _other = UnixListener::bind(dir.path().join("1.sock")).unwrap();
        let err = dir.connect(Socket::Dev, None).unwrap_err();
        assert!(err.to_string().contains("--pid"), "{err}");
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
        assert_eq!(dir.connect(Socket::Dev, Some(1)).unwrap().0, 1);
    }

    #[test]
    fn bind_removes_stale_sockets_and_their_files() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        // A socket whose listener is gone refuses connections.
        drop(UnixListener::bind(dir.path().join("7.sock")).unwrap());
        fs::write(dir.path().join("7-screenshot-1.png"), b"").unwrap();
        // Files of an instance with no socket at all.
        fs::write(dir.path().join("8-screenshot-1.png"), b"").unwrap();
        // A live instance and a file that belongs to no instance stay.
        let live = UnixListener::bind(dir.path().join("9.sock")).unwrap();
        fs::write(dir.path().join("9-screenshot-1.png"), b"").unwrap();
        fs::write(dir.path().join("notes.txt"), b"").unwrap();

        let _listener = dir.listen(Socket::Dev).unwrap();
        dir.remove_stale();
        let mut names = dir.file_names().unwrap();
        names.sort();
        let own = format!("{}.sock", std::process::id());
        let mut expected = vec![
            own,
            "9-screenshot-1.png".to_owned(),
            "9.sock".to_owned(),
            "notes.txt".to_owned(),
        ];
        expected.sort();
        assert_eq!(names, expected);
        drop(live);
    }

    #[test]
    fn cleanup_removes_only_our_files() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let listener = dir.listen(Socket::Dev).unwrap();
        let shot = dir.write_private_file("screenshot-1.png", b"png").unwrap();
        fs::write(dir.path().join("9-screenshot-1.png"), b"").unwrap();
        drop(listener.cleanup_guard());
        assert!(!shot.exists());
        assert!(!listener.socket_path().exists());
        assert!(dir.path().join("9-screenshot-1.png").exists());
    }

    #[test]
    fn the_agent_socket_is_private_and_found_on_its_own() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let _dev = dir.listen(Socket::Dev).unwrap();
        let err = dir.connect(Socket::Agent, None).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::NotFound);
        assert!(err.to_string().contains("agent channel"), "{err}");

        let agent = dir.listen(Socket::Agent).unwrap();
        let socket = agent.socket_path();
        assert_eq!(
            socket.file_name().unwrap(),
            format!("{}-agent.sock", std::process::id()).as_str()
        );
        assert_eq!(mode(&socket), 0o600);
        let (pid, _client) = dir.connect(Socket::Agent, None).unwrap();
        assert_eq!(pid, std::process::id());
        assert!(agent.accept().is_ok());
    }

    #[test]
    fn the_agent_sockets_guard_removes_only_that_socket() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let dev = dir.listen(Socket::Dev).unwrap();
        let shot = dir.write_private_file("screenshot-1.png", b"png").unwrap();
        let agent = dir.listen(Socket::Agent).unwrap();
        drop(agent.cleanup_guard());
        assert!(!agent.socket_path().exists());
        assert!(dev.socket_path().exists());
        assert!(shot.exists());
        // Listening again replaces a socket left behind, and leaves the rest.
        drop(UnixListener::bind(agent.socket_path()).unwrap());
        let again = dir.listen(Socket::Agent).unwrap();
        assert!(again.socket_path().exists());
        assert!(dev.socket_path().exists());
        assert!(shot.exists());
    }

    #[test]
    fn the_dev_sockets_guard_leaves_the_agent_socket() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let agent = dir.listen(Socket::Agent).unwrap();
        let dev = dir.listen(Socket::Dev).unwrap();
        assert!(agent.socket_path().exists());
        drop(dev.cleanup_guard());
        assert!(!dev.socket_path().exists());
        assert!(agent.socket_path().exists());
        let (pid, _client) = dir.connect(Socket::Agent, None).unwrap();
        assert_eq!(pid, std::process::id());
    }

    #[test]
    fn the_sessions_socket_is_kept_as_the_agent_socket_is() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let session = dir.listen(Socket::Session).unwrap();
        let err = dir.listen(Socket::Session).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        let dev = dir.listen(Socket::Dev).unwrap();
        drop(dev.cleanup_guard());
        assert!(session.socket_path().exists());
        let (pid, _client) = dir
            .connect(Socket::Session, Some(std::process::id()))
            .unwrap();
        assert_eq!(pid, std::process::id());
        drop(session.cleanup_guard());
        assert!(!session.socket_path().exists());
    }

    #[test]
    fn a_live_agent_socket_is_never_replaced() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let first = dir.listen(Socket::Agent).unwrap();
        let err = dir.listen(Socket::Agent).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert!(first.socket_path().exists());
        let (pid, _client) = dir.connect(Socket::Agent, None).unwrap();
        assert_eq!(pid, std::process::id());
    }

    /// Under the name of a process that has gone alone, and its guard removes that socket.
    #[test]
    fn listens_under_the_name_of_a_process_that_has_gone() {
        // No process has this ID.
        const GONE: u32 = i32::MAX.unsigned_abs();
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let err = |socket, pid| dir.listen_for_gone(socket, pid).unwrap_err().kind();
        assert_eq!(
            err(Socket::Session, std::process::id()),
            ErrorKind::InvalidInput
        );
        assert_eq!(err(Socket::Dev, GONE), ErrorKind::InvalidInput);
        let path = dir.path().join(Socket::Session.file_name(GONE));
        drop(UnixListener::bind(&path).unwrap());
        let listener = dir.listen_for_gone(Socket::Session, GONE).unwrap();
        assert_eq!(listener.socket_path(), path);
        assert_eq!(mode(&path), 0o600);
        assert_eq!(err(Socket::Session, GONE), ErrorKind::AlreadyExists);
        dir.remove_stale();
        assert!(path.exists(), "it listens, so it is not swept");
        drop(listener.cleanup_guard());
        assert!(!path.exists());
    }

    #[test]
    fn only_the_current_listeners_guard_removes_the_agent_socket() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let old = dir.listen(Socket::Agent).unwrap();
        let old_guard = old.cleanup_guard();
        // The old listener goes, and a new one takes the name; a copy of the old guard is left.
        drop(old);
        let new = dir.listen(Socket::Agent).unwrap();
        drop(old_guard);
        assert!(
            new.socket_path().exists(),
            "the old guard left the new socket"
        );
        drop(new.cleanup_guard());
        assert!(!new.socket_path().exists());
    }

    #[test]
    fn an_agent_socket_alone_keeps_an_instance_alive() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        // A release instance with the channel on has only its agent socket.
        let live = UnixListener::bind(dir.path().join("9-agent.sock")).unwrap();
        fs::write(dir.path().join("9-notes"), b"").unwrap();
        drop(UnixListener::bind(dir.path().join("7-agent.sock")).unwrap());
        dir.remove_stale();
        let mut names = dir.file_names().unwrap();
        names.sort();
        assert_eq!(names, ["9-agent.sock", "9-notes"]);
        drop(live);
    }

    /// The hosts' process IDs, for oso to look for them (ADR 0312, step 4): of their kind
    /// alone, in order, a socket that no longer listens too.
    #[test]
    fn the_pids_of_one_kind_of_socket_are_listed_in_order() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let _live = UnixListener::bind(dir.path().join("12-host.sock")).unwrap();
        drop(UnixListener::bind(dir.path().join("9-host.sock")).unwrap());
        let _agent = UnixListener::bind(dir.path().join("10-agent.sock")).unwrap();
        fs::write(dir.path().join("11-host.png"), b"").unwrap();
        assert_eq!(dir.pids(Socket::Host).unwrap(), [9, 12]);
        assert_eq!(dir.pids(Socket::Agent).unwrap(), [10]);
        assert!(dir.pids(Socket::Session).unwrap().is_empty());
    }

    /// Another oso's sweep takes no socket that hooks tell at (ADR 0352), if it is that oso's only one.
    #[test]
    fn a_hooks_socket_that_listens_is_kept_and_a_gone_one_swept() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let live = UnixListener::bind(dir.path().join("9-ran.sock")).unwrap();
        drop(UnixListener::bind(dir.path().join("7-ran.sock")).unwrap());
        dir.remove_stale();
        assert_eq!(dir.file_names().unwrap(), ["9-ran.sock"]);
        drop(live);
    }

    /// A session's host cannot remove its own socket: its sandbox writes nothing (ADR 0312).
    /// The sweep does, once the host is gone, however it ended; a running host's stays.
    #[test]
    fn a_gone_hosts_socket_is_swept_and_a_running_ones_kept() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let running = UnixListener::bind(dir.path().join("9-host.sock")).unwrap();
        drop(UnixListener::bind(dir.path().join("7-host.sock")).unwrap());
        dir.remove_stale();
        assert_eq!(dir.file_names().unwrap(), ["9-host.sock"]);
        drop(running);
    }

    #[test]
    fn a_peer_is_named_by_the_system() {
        let (a, _b) = ControlStream::pair().unwrap();
        let peer = a.peer();
        if cfg!(any(target_os = "macos", target_os = "linux")) {
            assert_eq!(peer.process.unwrap().pid(), std::process::id());
        }
    }

    #[test]
    fn a_connection_the_other_end_closed_takes_timeouts_and_ends_at_once() {
        use std::io::Read;
        use std::time::Duration;
        // As a probe for stale sockets leaves it, or `oso ctl` choosing among instances: macOS
        // refuses new timeouts on such a connection with `EINVAL`.
        let (mut a, b) = ControlStream::pair().unwrap();
        drop(b);
        a.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        a.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        assert_eq!(a.read(&mut [0; 1]).unwrap(), 0);
        // A zero timeout is still a mistake.
        let err = a.set_read_timeout(Some(Duration::ZERO)).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }

    #[test]
    fn private_files_are_0600_and_never_overwritten() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let path = dir.write_private_file("a.png", b"one").unwrap();
        assert_eq!(mode(&path), 0o600);
        assert_eq!(fs::read(&path).unwrap(), b"one");
        let err = dir.write_private_file("a.png", b"two").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(fs::read(&path).unwrap(), b"one");
    }

    #[test]
    fn private_files_do_not_follow_symlinks() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let target = scratch.join("target");
        let name = format!("{}-b.png", std::process::id());
        std::os::unix::fs::symlink(&target, dir.path().join(name)).unwrap();
        assert!(dir.write_private_file("b.png", b"x").is_err());
        assert!(!target.exists());
    }

    #[test]
    fn private_files_need_plain_names() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let err = dir.write_private_file("../x.png", b"x").unwrap_err();
        assert_eq!(err.kind(), ErrorKind::InvalidInput);
    }

    /// A session's host refuses its own `claude` and what that started (ADR 0312): this test
    /// is the other end of its own pair, so it descends from itself and its parents only.
    #[test]
    fn a_peer_descends_from_itself_and_its_parents_only() {
        let (ours, _theirs) = ControlStream::pair().unwrap();
        let peer = ours.peer();
        assert!(peer.descends_from(std::process::id()));
        assert!(peer.descends_from(std::os::unix::process::parent_id()));
        assert!(!peer.descends_from(u32::MAX));
        assert!(!super::Peer::default().descends_from(std::process::id()));
    }

    /// A session's host's socket is named for its process, and is its own.
    #[test]
    fn a_hosts_socket_is_named_for_its_pid_and_listens() {
        let scratch = Scratch::new();
        let dir = ControlDir::at(scratch.join("c")).unwrap();
        let listener = dir.listen(Socket::Host).unwrap();
        assert_eq!(
            listener.socket_path().file_name().unwrap(),
            OsString::from(format!("{}-host.sock", std::process::id())).as_os_str()
        );
        let (pid, _stream) = dir.connect(Socket::Host, None).unwrap();
        assert_eq!(pid, std::process::id());
        listener.accept().unwrap();
        assert!(dir.listen(Socket::Host).is_err(), "listening already");
    }

    /// A session's host and oso check each other's code over their socket (ADR 0312). `cargo
    /// test` binaries are signed ad hoc by the linker, so only validity and the program's path
    /// are asked: each end of a pair is this test binary.
    #[cfg(target_os = "macos")]
    #[test]
    fn each_end_of_a_pair_runs_this_ad_hoc_program_and_no_other() {
        use crate::signature::{SignatureError, check_peer_signed_like_this_app, own_signer};
        use std::os::fd::AsFd as _;
        let (ours, theirs) = ControlStream::pair().unwrap();
        let this = std::env::current_exe().unwrap();
        let own = own_signer().unwrap();
        assert_eq!(
            check_peer_signed_like_this_app(ours.as_fd(), &this, own),
            Ok(())
        );
        assert_eq!(
            check_peer_signed_like_this_app(theirs.as_fd(), &this, own),
            Ok(())
        );
        assert_eq!(
            check_peer_signed_like_this_app(theirs.as_fd(), Path::new("/bin/ls"), own),
            Err(SignatureError::OtherProgram)
        );
    }
}
