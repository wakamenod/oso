//! The frames oso and a host send each other (ADR 0312, sections 2 to 6), and their bytes.
//!
//! Must not depend on: the stream's own format; a line is bytes to the host, never parsed.
//!
//! - A frame is its length, 4 bytes, then a tag byte and its fields, all little-endian. The
//!   length counts the tag and the fields, and is at most [`MAX_FRAME`]. Bytes, text and lists
//!   carry a 4-byte count first.
//! - Reading takes any bytes: what is not a whole, known frame is an error, never a panic.
//! - oso's first frame on the inherited connection is [`ToHost::Start`]; on a later one, its
//!   [`ToHost::Hello`]. The host answers either with its [`FromHost::Hello`], or with
//!   [`FromHost::Refused`] and closes. Both hellos lead with the versions each speaks, and
//!   they and [`ToHost::Stop`] keep their bytes in every version.
//! - A start's first fields after its tag are the versions oso speaks, in every version too, so
//!   that a host reads them, and refuses one it does not share, before it reads the rest.
//! - From version 2, a later connection may begin with [`ToHost::Look`] instead: the host
//!   answers with [`FromHost::Looked`], what it is, and closes. A look takes no owner's place.

use std::io::{self, Read, Write};

use crate::limits::{MAX_BLOB, MAX_FRAME, MAX_ITEMS, MAX_LINE, MAX_PINS, MAX_SESSION, MAX_START};

mod bytes;
#[cfg(test)]
mod tests;

use bytes::{Reader, Writer};

/// The versions of this protocol this build speaks. Versions are additive: a later one only
/// adds frames, and oso speaks every one from 1. Version 2 adds [`ToHost::Look`],
/// [`FromHost::Looked`] and [`ToHost::Orphan`].
pub const VERSIONS: (u32, u32) = (1, 2);

/// The first version with [`ToHost::Look`]: a host answers a look only in it or later.
pub const LOOKS_FROM: u32 = 2;

/// What oso sends a host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToHost {
    /// The first frame on the inherited connection: what to start.
    Start(Spec),
    /// The first frame on a later connection: who asks to attach.
    Hello(Attach),
    /// One whole line for `claude`'s input, without its newline.
    Input(Vec<u8>),
    /// Every line up to this one is applied.
    Ack(u64),
    /// Keep this line for the next owner.
    Pin(u64),
    /// This line no longer matters.
    Unpin(u64),
    /// The first line of the turn under way: it and every later line are kept.
    Floor(u64),
    /// The metadata blob, which the next owner reads back.
    Blob(Vec<u8>),
    /// Sends `signal` to `claude`, or to its process group.
    Signal { signal: Signal, group: bool },
    /// Closes `claude`'s input.
    CloseInput,
    /// Ends `claude` as a stop does: its input closed, `SIGTERM` to its group, `SIGKILL` after
    /// the grace. The host exits once its end is acked.
    Stop,
    /// The owner leaves on purpose, for a restart: the host is orphaned.
    Detach,
    /// The first frame on a later connection that only looks (version 2): who looks, by the
    /// versions it speaks. The host answers with [`FromHost::Looked`] and closes.
    Look { versions: (u32, u32) },
    /// The orphan timeout, in milliseconds, from now on (version 2): taken only if shorter than
    /// the host's, which is at most [`ORPHAN_TIMEOUT`](crate::limits::ORPHAN_TIMEOUT).
    Orphan(u64),
}

/// What a host sends oso.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FromHost {
    /// The answer to a start or an attach: the host's state, then the log's lines follow.
    Hello(Hello),
    /// One line of the log.
    Line(Line),
    /// The connection is refused, and closes.
    Refused(Refusal),
    /// The answer to a look: what the host is. The connection then closes.
    Looked(Looked),
}

/// What a host starts, as oso resolved it. Paths, arguments and values are the system's bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Spec {
    /// The versions oso speaks, lowest and highest. They come first after the tag in every
    /// version, so that a host refuses one it does not share before it reads the rest.
    pub versions: (u32, u32),
    /// `claude`'s absolute path.
    pub program: Vec<u8>,
    pub args: Vec<Vec<u8>>,
    /// Its whole environment on top of the base set, by name and value.
    pub env: Vec<(String, Vec<u8>)>,
    /// The directory it runs in.
    pub cwd: Vec<u8>,
    /// The session's id, which the host's hello names.
    pub session: String,
    /// oso's own executable, which a peer of a build signed ad hoc must run.
    pub oso: Vec<u8>,
    pub state_dir: StateDir,
    pub blob: Vec<u8>,
}

/// A state directory's identity, by its device and inode: an oso attaches only hosts of its
/// own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateDir {
    pub device: u64,
    pub inode: u64,
}

/// An oso's hello on a later connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Attach {
    /// The oldest and newest versions it speaks.
    pub versions: (u32, u32),
    pub state_dir: StateDir,
}

/// A host's hello.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hello {
    /// The oldest and newest versions it speaks.
    pub versions: (u32, u32),
    pub session: String,
    pub claude: Claude,
    pub blob: Vec<u8>,
    pub floor: u64,
    pub pins: Vec<u64>,
    /// How long it had no owner, in milliseconds; 0 for its first.
    pub orphaned_ms: u64,
}

/// What a host says of itself to a look (version 2): never its blob, pins or lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    /// The oldest and newest versions it speaks.
    pub versions: (u32, u32),
    pub session: String,
    /// The state directory of the oso that started it.
    pub state_dir: StateDir,
    /// The executable of the oso that started it.
    pub oso: Vec<u8>,
    pub claude: Claude,
    /// Its owner's process ID, if it has an owner and the system said it.
    pub owner: Option<u32>,
    /// How long it has had no owner, in milliseconds; 0 while it has one.
    pub orphaned_ms: u64,
}

/// The host's `claude`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Claude {
    /// Running, by its ID and its start, in nanoseconds since the Unix epoch.
    Running {
        pid: u32,
        started_ns: u64,
    },
    Ended(End),
}

/// How `claude` ended: its exit code, or the signal that ended it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Code(i32),
    Signal(i32),
    /// The system said neither.
    Unknown,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub seq: u64,
    pub kind: Kind,
    /// The line, without its newline; empty for an end, a gap or a skipped line.
    pub bytes: Vec<u8>,
}

/// What a line of the log is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A line of `claude`'s output.
    Out,
    /// A line written to `claude`'s input.
    In,
    /// A piece of its standard error.
    Err,
    /// It ended.
    End(End),
    /// Lines the host dropped past its bound: how many, and their bytes.
    Gap { lines: u64, bytes: u64 },
    /// A line of output over [`MAX_LINE`], of so many bytes, not kept.
    Skipped { bytes: u64 },
}

/// Why a host refused a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// It has an owner already.
    Busy,
    /// No version both speak.
    Version,
    /// Another state directory's.
    StateDir,
    /// Its peer did not prove itself.
    Unverified,
    /// Its first frame was not the one asked for, or not whole.
    Malformed,
}

/// Signals oso may ask for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    Interrupt,
    Terminate,
    Kill,
}

const START: u8 = 1;
const HELLO_TO: u8 = 2;
const INPUT: u8 = 3;
const ACK: u8 = 4;
const PIN: u8 = 5;
const UNPIN: u8 = 6;
const FLOOR: u8 = 7;
const BLOB: u8 = 8;
const SIGNAL: u8 = 9;
const CLOSE_INPUT: u8 = 10;
const STOP: u8 = 11;
const DETACH: u8 = 12;
const LOOK: u8 = 13;
const ORPHAN: u8 = 14;
const HELLO_FROM: u8 = 64;
const LINE: u8 = 65;
const REFUSED: u8 = 66;
const LOOKED: u8 = 67;

impl ToHost {
    /// The frame's bytes, its length first.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::frame();
        match self {
            Self::Start(spec) => {
                w.u8(START);
                w.u32(spec.versions.0);
                w.u32(spec.versions.1);
                w.bytes(&spec.program);
                w.count(spec.args.len());
                for arg in &spec.args {
                    w.bytes(arg);
                }
                w.count(spec.env.len());
                for (name, value) in &spec.env {
                    w.bytes(name.as_bytes());
                    w.bytes(value);
                }
                w.bytes(&spec.cwd);
                w.bytes(spec.session.as_bytes());
                w.bytes(&spec.oso);
                w.state_dir(spec.state_dir);
                w.bytes(&spec.blob);
            }
            Self::Hello(attach) => {
                w.u8(HELLO_TO);
                w.u32(attach.versions.0);
                w.u32(attach.versions.1);
                w.state_dir(attach.state_dir);
            }
            Self::Input(line) => {
                w.u8(INPUT);
                w.bytes(line);
            }
            Self::Ack(seq) => w.tagged_u64(ACK, *seq),
            Self::Pin(seq) => w.tagged_u64(PIN, *seq),
            Self::Unpin(seq) => w.tagged_u64(UNPIN, *seq),
            Self::Floor(seq) => w.tagged_u64(FLOOR, *seq),
            Self::Blob(blob) => {
                w.u8(BLOB);
                w.bytes(blob);
            }
            Self::Signal { signal, group } => {
                w.u8(SIGNAL);
                w.u8(match signal {
                    Signal::Interrupt => 0,
                    Signal::Terminate => 1,
                    Signal::Kill => 2,
                });
                w.u8(u8::from(*group));
            }
            Self::CloseInput => w.u8(CLOSE_INPUT),
            Self::Stop => w.u8(STOP),
            Self::Detach => w.u8(DETACH),
            Self::Look { versions } => {
                w.u8(LOOK);
                w.u32(versions.0);
                w.u32(versions.1);
            }
            Self::Orphan(ms) => w.tagged_u64(ORPHAN, *ms),
        }
        w.finish()
    }

    /// The frame `body` holds, its tag first and its length taken off.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidData`] for anything but a whole, known frame within the limits.
    pub fn from_body(body: &[u8]) -> io::Result<Self> {
        let mut r = Reader::new(body);
        let frame = match r.u8()? {
            START => {
                if body.len() > MAX_START {
                    return Err(bytes::malformed("a start over its limit"));
                }
                let versions = (r.u32()?, r.u32()?);
                let program = r.bytes(MAX_LINE)?;
                let args = r.list(MAX_ITEMS, |r| r.bytes(MAX_LINE))?;
                let env = r.list(MAX_ITEMS, |r| Ok((r.text(MAX_LINE)?, r.bytes(MAX_LINE)?)))?;
                Self::Start(Spec {
                    versions,
                    program,
                    args,
                    env,
                    cwd: r.bytes(MAX_LINE)?,
                    session: r.text(MAX_SESSION)?,
                    oso: r.bytes(MAX_LINE)?,
                    state_dir: r.state_dir()?,
                    blob: r.bytes(MAX_BLOB)?,
                })
            }
            HELLO_TO => Self::Hello(Attach {
                versions: (r.u32()?, r.u32()?),
                state_dir: r.state_dir()?,
            }),
            INPUT => Self::Input(r.bytes(MAX_LINE)?),
            ACK => Self::Ack(r.u64()?),
            PIN => Self::Pin(r.u64()?),
            UNPIN => Self::Unpin(r.u64()?),
            FLOOR => Self::Floor(r.u64()?),
            BLOB => Self::Blob(r.bytes(MAX_BLOB)?),
            SIGNAL => Self::Signal {
                signal: match r.u8()? {
                    0 => Signal::Interrupt,
                    1 => Signal::Terminate,
                    2 => Signal::Kill,
                    _ => return Err(bytes::malformed("an unknown signal")),
                },
                group: r.flag()?,
            },
            CLOSE_INPUT => Self::CloseInput,
            STOP => Self::Stop,
            DETACH => Self::Detach,
            LOOK => Self::Look {
                versions: (r.u32()?, r.u32()?),
            },
            ORPHAN => Self::Orphan(r.u64()?),
            _ => return Err(bytes::malformed("an unknown frame")),
        };
        r.end_of_body()?;
        Ok(frame)
    }
}

impl FromHost {
    /// The frame's bytes, its length first.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut w = Writer::frame();
        match self {
            Self::Hello(hello) => {
                w.u8(HELLO_FROM);
                w.u32(hello.versions.0);
                w.u32(hello.versions.1);
                w.bytes(hello.session.as_bytes());
                w.claude(hello.claude);
                w.bytes(&hello.blob);
                w.u64(hello.floor);
                w.count(hello.pins.len());
                for pin in &hello.pins {
                    w.u64(*pin);
                }
                w.u64(hello.orphaned_ms);
            }
            Self::Line(line) => {
                w.u8(LINE);
                w.u64(line.seq);
                match line.kind {
                    Kind::Out => w.u8(0),
                    Kind::In => w.u8(1),
                    Kind::Err => w.u8(2),
                    Kind::End(end) => {
                        w.u8(3);
                        w.end(end);
                    }
                    Kind::Gap { lines, bytes } => {
                        w.u8(4);
                        w.u64(lines);
                        w.u64(bytes);
                    }
                    Kind::Skipped { bytes } => {
                        w.u8(5);
                        w.u64(bytes);
                    }
                }
                w.bytes(&line.bytes);
            }
            Self::Refused(why) => {
                w.u8(REFUSED);
                w.u8(match why {
                    Refusal::Busy => 0,
                    Refusal::Version => 1,
                    Refusal::StateDir => 2,
                    Refusal::Unverified => 3,
                    Refusal::Malformed => 4,
                });
            }
            Self::Looked(looked) => {
                w.u8(LOOKED);
                w.u32(looked.versions.0);
                w.u32(looked.versions.1);
                w.bytes(looked.session.as_bytes());
                w.state_dir(looked.state_dir);
                w.bytes(&looked.oso);
                w.claude(looked.claude);
                match looked.owner {
                    Some(pid) => {
                        w.u8(1);
                        w.u32(pid);
                    }
                    None => w.u8(0),
                }
                w.u64(looked.orphaned_ms);
            }
        }
        w.finish()
    }

    /// The frame `body` holds, its tag first and its length taken off.
    ///
    /// # Errors
    ///
    /// [`io::ErrorKind::InvalidData`] for anything but a whole, known frame within the limits.
    pub fn from_body(body: &[u8]) -> io::Result<Self> {
        let mut r = Reader::new(body);
        let frame = match r.u8()? {
            HELLO_FROM => Self::Hello(Hello {
                versions: (r.u32()?, r.u32()?),
                session: r.text(MAX_SESSION)?,
                claude: r.claude()?,
                blob: r.bytes(MAX_BLOB)?,
                floor: r.u64()?,
                pins: r.list(MAX_PINS, Reader::u64)?,
                orphaned_ms: r.u64()?,
            }),
            LINE => {
                let seq = r.u64()?;
                let kind = match r.u8()? {
                    0 => Kind::Out,
                    1 => Kind::In,
                    2 => Kind::Err,
                    3 => Kind::End(r.end()?),
                    4 => Kind::Gap {
                        lines: r.u64()?,
                        bytes: r.u64()?,
                    },
                    5 => Kind::Skipped { bytes: r.u64()? },
                    _ => return Err(bytes::malformed("an unknown kind of line")),
                };
                Self::Line(Line {
                    seq,
                    kind,
                    bytes: r.bytes(MAX_LINE)?,
                })
            }
            REFUSED => Self::Refused(match r.u8()? {
                0 => Refusal::Busy,
                1 => Refusal::Version,
                2 => Refusal::StateDir,
                3 => Refusal::Unverified,
                4 => Refusal::Malformed,
                _ => return Err(bytes::malformed("an unknown refusal")),
            }),
            LOOKED => Self::Looked(Looked {
                versions: (r.u32()?, r.u32()?),
                session: r.text(MAX_SESSION)?,
                state_dir: r.state_dir()?,
                oso: r.bytes(MAX_LINE)?,
                claude: r.claude()?,
                owner: r.flag()?.then(|| r.u32()).transpose()?,
                orphaned_ms: r.u64()?,
            }),
            _ => return Err(bytes::malformed("an unknown frame")),
        };
        r.end_of_body()?;
        Ok(frame)
    }
}

/// A connection's reader that reads again when a read times out, so that no timeout reaches the
/// caller and a frame begun is read whole. Its connection's read timeout is
/// [`LOOK_AGAIN`](crate::limits::LOOK_AGAIN): macOS may not wake a read already waiting when
/// the other end is shut down while a write into the connection races it, and the read begun
/// after the timeout sees the end.
#[derive(Debug)]
pub struct Rereading<R>(pub R);

impl<R: Read> Read for Rereading<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.0.read(buf) {
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                    ) => {}
                read => return read,
            }
        }
    }
}

/// Reads one frame's body, its tag first: `None` if the stream ended before a frame began.
///
/// # Errors
///
/// What reading said, or [`io::ErrorKind::InvalidData`] for a length of 0 or over
/// [`MAX_FRAME`], and [`io::ErrorKind::UnexpectedEof`] for a frame cut short.
pub fn read_frame(from: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0_u8; 4];
    let mut got = 0;
    while got < length.len() {
        match from.read(&mut length[got..]) {
            Ok(0) if got == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    let length = usize::try_from(u32::from_le_bytes(length))
        .map_err(|_| bytes::malformed("a length past this system's"))?;
    if length == 0 || length > MAX_FRAME {
        return Err(bytes::malformed("a frame's length out of bounds"));
    }
    // Read as it comes, so that a length alone allocates nothing.
    let mut body = Vec::new();
    from.take(length as u64).read_to_end(&mut body)?;
    if body.len() < length {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    Ok(Some(body))
}

/// Writes `frame`'s bytes whole.
///
/// # Errors
///
/// What writing said.
pub fn write_frame(to: &mut impl Write, frame: &[u8]) -> io::Result<()> {
    to.write_all(frame)?;
    to.flush()
}

/// The versions a start's `body` leads with, whatever follows them: `None` if it is no start,
/// or too short to say.
#[cfg(any(unix, test))]
pub(crate) fn start_versions(body: &[u8]) -> Option<(u32, u32)> {
    let mut r = Reader::new(body);
    if r.u8().ok()? != START {
        return None;
    }
    Some((r.u32().ok()?, r.u32().ok()?))
}

/// Whether a peer speaking `theirs` and this build share a version, and the newest they do.
#[must_use]
pub fn common_version(theirs: (u32, u32)) -> Option<u32> {
    let low = theirs.0.max(VERSIONS.0);
    let high = theirs.1.min(VERSIONS.1);
    (theirs.0 <= theirs.1 && low <= high).then_some(high)
}
