//! The bounds on what oso and a host send each other and what a host keeps (ADR 0312, sections
//! 3, 5 and 10), which both ends check. Change them only with the ADR.
//!
//! Must not depend on: `wire`; plain numbers.

use std::time::Duration;

/// The most bytes of one line of the stream, as oso's reader takes it (`MAX_LINE`); a longer
/// one is skipped and logged as so many bytes.
pub const MAX_LINE: usize = 16 << 20;

/// The most bytes of the metadata blob, which the owner sets and the next owner reads.
pub const MAX_BLOB: usize = 64 << 10;

/// The most lines pinned at once.
pub const MAX_PINS: usize = 64;

/// The most bytes the log keeps, past which it drops acked lines, then stops reading.
pub const LOG_BOUND: usize = 32 << 20;

/// The most bytes of `claude`'s standard error kept, its last.
pub const KEPT_STDERR: usize = 64 << 10;

/// The most bytes of standard error one line of the log holds.
pub const STDERR_PIECE: usize = 4 << 10;

/// How long a host waits with no owner before it ends `claude` and exits.
pub const ORPHAN_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long a stop waits after `SIGTERM` before `SIGKILL`.
pub const STOP_GRACE: Duration = Duration::from_secs(5);

/// How long a peer may take to send its hello, and a write to a peer may block.
pub const QUIET_PEER: Duration = Duration::from_secs(2);

/// How long a long-lived reader of a connection waits before it reads again, through
/// [`Rereading`](oso_platform::control::Rereading): macOS may not wake a read already waiting
/// when the connection is shut down while a write races it, and a read begun after sees the
/// end, or its cut.
pub const LOOK_AGAIN: Duration = Duration::from_millis(500);

/// The peers judged at once: a connection past them is closed unheard, so peers that never
/// speak cost at most this many threads, each for at most [`QUIET_PEER`].
pub const PENDING: usize = 4;

/// The most arguments or environment variables a start names.
pub const MAX_ITEMS: usize = 4096;

/// The most bytes of a session's id.
pub const MAX_SESSION: usize = 256;

/// The most bytes of a frame after its length: a whole line and its header.
pub const MAX_FRAME: usize = MAX_LINE + 64;

/// The most bytes a start may take in all: its arguments, environment, paths and blob.
pub const MAX_START: usize = 4 << 20;
