# oso-session-host

A native session's host (ADR 0312): the process, one per `claude -p`, that is `claude`'s
parent and owner of its pipes, so that the session keeps running and keeps its stream while
no oso is attached, after a crash or across `oso-restart`; and the protocol oso speaks to it.
oso starts it from beside its own executable; it depends on `oso-platform` only.

- `limits`: the ADR's bounds (16 MiB a line, 64 KiB a blob, 64 pins, 32 MiB a log, the last
  64 KiB of standard error, 30 min orphaned at most, 5 s from `SIGTERM` to `SIGKILL`, 2 s for
  a quiet peer). Change them only with the ADR.
- `wire`: the frames, length-prefixed and little-endian. Any bytes read as an error or a frame,
  never a panic: the proptests check it. The hello and `stop` are frozen in every version;
  versions are additive, and oso speaks every one from 1. Version 2 adds a look (`Look`,
  answered by `Looked`, what the host is but nothing it keeps, then closed) and `Orphan`, an
  owner's shorter orphan timeout, never a longer one.
- `log`: the stream log in memory. Every line gets a sequence number in one count (`claude`'s
  output, the lines written to its input, standard error in pieces, the end). A line leaves it
  only once acked, unpinned and below the floor; past the bound, acked lines at or past the
  floor go first, oldest first, with a gap marked; when only unacked or pinned lines are left,
  the host stops reading `claude`'s output until an ack.
- `start`: the first connection, inherited as descriptor 3 (`ControlStream::inherited`), brings
  the start: `claude`'s absolute path, its arguments, its whole environment by value, its
  directory, oso's executable, the state directory's identity and the first blob. The host
  binds `<pid>-host.sock` in oso's private directory (`Socket::Host`), spawns `claude` through
  `oso_platform::process` in a process group of its own, at once, and on macOS enters the
  session host's sandbox (`Profile::SessionHost`); if it cannot, it stops `claude` and exits:
  no host runs outside it.
- `proof`: a later peer must be the same user, run code signed as the host is
  (`signature::check_peer_signed_like_this_app`; ad hoc, the oso executable it was told, which
  must pass ADR 0133 Q3's checks), not descend from its `claude` (`Peer::descends_from`), and
  name the same state directory. One owner at a time: a second is refused, never stolen. A
  peer that only looks is proven the same way, but may be of any state directory.
- `serve`: the host's life. Threads read `claude`'s output and error, write its input, take
  connections, read the owner's frames and wait for `SIGTERM` (`process::take_termination`);
  one thread owns the log and decides; a look is answered on the thread that judged it, and
  takes no owner's place. It exits once the owner acks `claude`'s end, after its orphan
  timeout (ending `claude` as a stop does), or at `SIGTERM` (the same). `SIGHUP` and
  `SIGINT` are ignored.
- It never parses the stream, writes a line of its own, writes a file, opens a network
  connection, reads the person's configuration or starts a second process.
- Tests: the wire's round trips and proptests, the log's rules, and the host run as oso runs
  it, the test binary in a host's role with `cat` standing in for `claude`.
- No `unsafe` and no OS bindings here (ADR 0039): what the host needs of the system is
  `oso-platform`'s.
