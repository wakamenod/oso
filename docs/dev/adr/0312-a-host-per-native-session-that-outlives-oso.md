# 0312. A host per native session that outlives oso (ADR 0281's option B)

- Status: Accepted; P0 measured (2026-12-13), its P2 certificate half left to step 4; step 1 as
  built (2026-12-13); step 2 as built (2026-12-14); step 3 planned and 3a part 1 built
  (2026-12-14); 3b built (2026-12-14); step 4 planned, 4a and 4b built (2026-12-14); step 5 built (2026-12-14);
  "Reading a connection, as amended" (2026-12-15); "The bridge's cut, as amended" (2026-12-15);
  step 6 planned and 6a built, with "The orphan timeout, as amended" (2026-12-15); 6b built
  (2026-12-15); step 7 planned, 7a-1 and 7a-2 built (2026-12-15); P2's certificate half
  measured (2026-12-15); the updater keeps a bundle a host runs from, ADR 0320 (2026-12-15);
  "A send while a session is being attached, as amended" (2026-12-15); step 7b built: hosts on
  unless set (2026-12-15); "A send while a session is being attached" extended to a session a
  restart carries with its pipes or resumes (2026-12-15); "A reader on its own end, as amended"
  (2026-12-18); "A host that cannot be verified, as amended" (2026-12-19); "The hosts looked at
  before a restart, as amended" planned (2026-12-19) and built (2026-12-20); "An end already
  told, as amended" (2026-12-20); "A host that did not start, as amended" and "The wait for a new host's hello, as amended" (2026-12-29); amended by 0341 (what is kept is the driver's to say, 2026-12-22,
  not built yet; a host of a driver not known is left alone, 2026-12-24)
- Date: 2026-12-13

## Context

- [ADR 0281](0281-native-sessions-carried-over-oso-restart.md) (option A, built 2026-12-13) hands
  a native session's three pipes to the new instance at `oso-restart`. The `claude -p` process,
  its turn, its open card and its background work go on. A crash still ends every session: the
  pipes' oso ends close, and each `claude` ends (ADR 0281, section 6, "The new instance crashes
  after the old one has gone"; Consequences).
- The author chose "A first, B later after trying A" (2026-12-12). A is in daily use. They now
  want B designed: a process per session that outlives oso, so that a session survives a crash,
  a Force Quit, and a new instance that dies after the old one has gone.
- B reopens [ADR 0133](0133-keeping-terminals-over-an-update.md)'s rejected option B, a host
  that outlives oso. 0133 rejected it for three costs:
  - **T-keep:** while no oso runs, the host holds every program's input and output, and anything
    that reaches it can read or type into every terminal;
  - **socket trust of its own:** a listening socket, and the proof that the peer is the person's
    oso;
  - **its own update problem:** the host is the old binary until it restarts, and macOS does not
    expect an app's helper to outlive it.
  It said such a host "deserves its own ADR if crashes or the parser's isolation become the
  priority". ADR 0281 section 7 kept the rejection ("No host process is added").
- What is different for a native session than for a PTY:
  - There is no terminal parser (T-parse) and no shell. The stream is JSON lines from one
    `claude` process, which oso already reads as untrusted.
  - A same-user process can already run `claude` itself with the person's login, and read every
    transcript under Claude Code's directory. What a session's host holds that such a process
    cannot make for itself is narrower: this conversation's context in a running process, the
    permission mode the person gave it, the open asks it waits on, and the person's belief that
    the rows in oso are this session's own (section 10).
  - A session is one process with a clear end. A host can live exactly as long as its `claude`,
    which bounds the update problem.
- ADR 0281's parts that B reuses: a process known by id and start time
  (`sessions/stream/process.rs`, `Carried`); the reader that keeps the CLI's own lines
  (`sessions/stream/kept.rs`); the takeover that reads the transcript, then the stream, and drops
  what the rows already hold by message id (step 5a-1, Q2); the bridge's gap outcomes ("outcome
  unknown", "not executed", `channel/mcp/gap.rs`); and the follows record
  (`channel/mcp/follows.rs`).

## Decision

Each native session's `claude -p` runs under a small host process, `oso-session-host`, that oso
starts for it. The host is `claude`'s parent and owns its pipes. oso talks to the host over a
socket. When oso crashes, the host keeps the session running, keeps the lines no oso has taken
yet, and waits for an oso to attach. A new oso of the same state directory attaches at its
start, replays what it missed, and the session goes on as after `oso-restart`.

### 1. The host

- **One per `claude` process** (question 2). The host starts one `claude` and ends with it. A
  resume, a fork or a hand-back from the TUI is a new process and gets a new host. No host
  serves two sessions, and none starts a second process.
- **A binary of its own** (question 3): `oso-session-host`, from a new crate of that name, a
  library (the wire) and a binary. It depends on `oso-platform` only. It ships in `oso.app` beside
  oso and the view helper, signed as they are, and oso finds it as it finds the view helper
  ([ADR 0231](0231-images-and-pdfs.md)).
- **What it owns:**
  - the `claude` process: it spawned it, it reaps it, it alone may signal it by id;
  - its standard input, output and error;
  - the stream log (section 3), in memory;
  - one metadata blob, at most 64 KiB, that its owner sets and the next owner reads; the host
    never reads it (section 3);
  - a listening socket in oso's private directory (section 4), and the one connection of its
    owner.
- **What it never does:** parse the stream (it splits lines at `\n`, and nothing more); write a
  line of its own to `claude`'s input; answer a request; start a second process; write a file;
  open a network connection; read the person's configuration. It has no authority `claude`
  does not already have: it adds only the ability to keep `claude` running without oso.

### 2. How it starts

- **Spawned by oso, never by launchd** (question 1). oso judges trust on the start thread
  exactly as today ([ADR 0165](0165-native-claude-sessions-the-route.md), part 4a; ADR 0176 for
  a space's directory), then spawns the host through `oso-platform::process`, in a session of
  its own (`setsid`), with no controlling terminal, directory `/`, and the standard streams on
  `/dev/null`. No launch agent, no plist, nothing that runs at login.
- **The first connection is inherited.** The host gets one end of a socket pair as descriptor
  3, as `oso-restart`'s child does ([ADR 0133](0133-keeping-terminals-over-an-update.md)). Its
  first owner is the oso that started it, proven by the pair alone. On it, oso sends the start
  spec: `claude`'s absolute path as oso resolved it, its arguments, its whole environment (the
  allowlist oso applies today, by value), its directory, and the metadata blob.
- **The host then** binds its listening socket, spawns `claude` through
  `oso-platform::process` in a process group of its own, as oso does today, and on macOS enters
  its sandbox (section 10, question 9). It reports `claude`'s id and start time, and oso holds
  them as it holds a carried process's.
- **The look before the spawn** moves from just before `claude`'s spawn to just before the
  host's. The host spawns `claude` at once, with nothing between.
- **When the host cannot start** (its binary missing or failing its signature check, the
  socket not made, the disk full), oso starts `claude` itself as today and says so once: "Session
  NAME will not survive an oso crash: its host did not start (REASON)", and in the session's own
  transcript "This session" in place of the name (the author, 2026-12-29).
- **Opt-out:** `[sessions] host = false` starts every session as today (question 1). Off Unix,
  and on Linux until its step, there is no host.

### 3. The stream log

- **Every line gets a sequence number,** in one count: the CLI's output lines, the lines oso
  wrote to its input, its standard error in pieces, and the end with its status.
- **The input.** oso sends a whole line in a frame. The host writes it whole to `claude`'s
  input, then logs it as written. A frame cut short by a crash is dropped whole: the CLI never
  gets part of a line. An answer to a `can_use_tool` is such a line.
- **Acks.** The owner acks a sequence number once its UI thread has applied every line up to
  it, batched (every 100 ms or 64 lines).
- **Pins.** The owner pins the lines a new owner needs and no transcript holds: the last
  `system/init`, the answer to `initialize`, each open `can_use_tool`, the last `TodoWrite` call
  and its result, and each text sent and not yet replayed. These are what `kept.rs` keeps today
  and ADR 0281 carries in `native_carried`. At most 64 pins; the owner unpins a line once it no
  longer matters (an ask answered, a text replayed).
- **The floor.** The owner sets a floor: the first line of the turn under way. Lines at or past
  the floor are kept, so a new owner can see the turn from its start.
- **What is dropped:** a line that is acked, unpinned and below the floor.
- **The bound (question 8):** 32 MiB a host. Past it, the host first drops acked lines at or
  past the floor, oldest first, and marks the gap (a new owner then relies on the transcript for
  what it lost, by message id, as ADR 0281 step 5a-1 does). It never drops an unacked or pinned
  line: when those alone reach the bound, it stops reading `claude`'s output until an owner
  acks. The CLI holds what it has not written (ADR 0281, P1). A line over 16 MiB (`MAX_LINE`) is
  dropped and logged as a skipped line of N bytes, as oso's reader skips one today.
- **Standard error:** the last 64 KiB, never pinned.
- **The metadata blob** holds what oso needs back that no line says: the session's id and
  display name, the mode, model and effort as oso last knew them, the bridge's binding (ADR
  0121's slot, `{pid, started}`), the turn's start, the last turn's end already told ("An end
  already told, as amended"), and the id of the oso that started the
  session (for the follows record, section 7). The reader validates it as `native_carried`'s
  entries are validated, and the stream's own word wins: a mode the stream says is taken over a
  blob's, and never one that asks less (ADR 0281, section 7).

### 4. Attaching

- **The socket:** `<host pid>-host.sock`, in oso's private directory: `$XDG_RUNTIME_DIR/oso`,
  else `oso-<uid>` in the temporary directory, created `0700` and refused if it is a link,
  another user's, looser, or carries an access list (ADR 0032, ADR 0065). The socket is `0600`.
  The name follows the directory's `<pid>-<name>` rule, and is short: a session id would pass
  the 104 bytes of a macOS socket address under a deep `TMPDIR`.
- **Both ends prove the other** (question 6):
  - the same user (`getpeereid` / `SO_PEERCRED`), as every oso socket;
  - on macOS, the peer runs code signed by the certificate that signed this process, checked on
    the running process by its audit token (`LOCAL_PEERTOKEN`), not on the file its path names.
    A build signed ad hoc, or a Linux build, checks instead that the peer runs the executable
    the host was told at its start (`proc_pidpath`, `/proc/<pid>/exe`), and that the file passes
    ADR 0133 Q3's checks (owned by the person or root, writable by no one else up to the root);
  - the host refuses a peer descended from its own `claude` (it walks the peer's parents), so a
    session cannot attach to its own host, or stop it with the CLI below;
  - the peer names its state directory's identity (device and inode), and the host its own;
    an oso attaches only hosts of its own state directory. This also keeps dev and e2e
    instances, with scratch state directories, away from the person's hosts.
- **What the proof means:** the peer runs oso's own code, so it does only what oso does. It is
  no boundary against code that can run as the person and inject into oso, which the hardened
  runtime refuses for a signed build.
- **One owner at a time.** A second connection is refused while the owner's is open: no steal.
  The only hand-over is `oso-restart`'s (section 6), where the old owner detaches first.
- **Finding hosts.** At its start, once its record of sessions is read, oso lists the
  `*-host.sock` in its private directory, connects to each, and attaches every host of its
  state directory that is orphaned and whose session its record has as a native session. A
  host whose session the record lacks is not attached; it is listed (section 8).
- **Taking the stream over** (as ADR 0281 step 5a-1, with the host in place of the carried
  state):
  1. the host's hello: its protocol versions, the session id, `claude`'s id and start time or
     its end and status, the metadata blob, the floor and the pins;
  2. oso reads the session's earlier rows from the transcript, within its time;
  3. the host replays the pinned lines, then every line from the floor, each with its number,
     then the live lines; a gap marker where it dropped some;
  4. oso reads them as a taken-over stream: a message whose id the rows hold is dropped, open
     asks become cards again through the live reader (`stream::asked`), the input lines it
     logged tell which texts were sent and which answers were given, and one note says "Kept
     running while oso was not (N min).";
  5. oso acks, sets its pins and floor anew, and writes the blob.
  Nothing is lost: a line leaves the log only once acked by an owner that applied it. Nothing is
  doubled: the new owner starts with no lines, and the transcript's rows are matched by id.

### 5. How it ends

- **`claude` ends.** The host reaps it; it alone can, so the id is not reused while it waits.
  It logs the end with its status and pins it. Once its owner acks the end, it exits. A stop
  or an interrupt oso asks for is signalled by the host, to the process or its group, by
  today's rules (`SIGTERM`, `SIGKILL` after 5 s): the end now has a status again, unlike a
  carried process's.
- **The orphan timeout (question 4).** The host is orphaned when its owner's connection ends
  without a detach. After 30 min orphaned with no oso attached, it ends `claude` as a stop does
  (input closed, `SIGTERM` to the group, `SIGKILL` after 5 s), keeps the end in its log, and
  exits. A `claude` that ended while orphaned keeps its host until the timeout, so that the next
  oso can show how it ended. While orphaned, the session runs on as the person left it: its
  turn, its mode, its background work. An ask waits: nothing answers it.
- **A quit** (`C-x C-c`) ends every session as today, through its host, and each host exits
  (question 5). Only a crash, a Force Quit, a kill and `oso-restart` leave a host running.
- **Logout and reboot.** launchd sends the host `SIGTERM` with the person's other processes. It
  ends `claude` as a stop does, within launchd's grace, and exits. At the next start no host is
  found, and each session shows stopped, as after a crash today.
- **`SIGTERM` from anyone** (Activity Monitor, `kill`) does the same. `SIGHUP` and `SIGINT` are
  ignored: the host has no terminal.

### 6. `oso-restart`, and ADR 0281's carry

- **A hosted session is not carried by its pipes** (question 7). The instance going acks, then
  detaches each host with "restarting". The new instance attaches at its start, as after a
  crash. The restart's only path for a hosted session is section 4's, so every restart tests the
  path a crash needs.
- **What stays from ADR 0281:** its holds (section 3) still apply where they keep a line from
  being cut (a control request oso sent and the CLI has not answered); `native_carried` stays
  for a session with no host (opt-out, no host binary, a session started before this ADR), and
  its section 6 for skew.
- **The capability.** The new instance's hello says `session_hosts: 1`. An older new instance,
  which does not, cannot attach: the instance going then does as ADR 0281 section 6's skew does
  for its sessions (waits for idle, ends them, the new one resumes them), and never leaves a host
  orphaned on purpose. *Amended 2026-12-19:* one that can attach hosts looks at each before this
  one lets it go, and a session whose host it could not attach is ended and resumed, alone ("The
  hosts looked at before a restart, as amended").
- **A detach for a restart** starts the orphan timeout as any detach does. The restart's own
  failures (the new instance does not start) leave the instance going attached: it never
  detached.

### 7. The agent channel and the bridge while no oso runs

- **The host listens only for oso.** It speaks the host protocol alone: no MCP, no channel
  method, nothing an agent reaches. The `oso mcp` binary is oso's code, but the host refuses a
  peer descended from its `claude` (section 4), and no oso command line attaches or writes.
- **The bridge** is `claude`'s child and lives on. While no oso runs, its calls fail as ADR 0281
  step 2 has them: none is held, as no restart is likely, so each is "not executed", or
  "outcome unknown" if the crash cut a call already sent.
- **After the attach,** the new oso writes the follows record naming the oso the blob says
  started the session (`channel/mcp/follows.rs`), so the bridge finds the new instance. Its
  claim is judged as ADR 0121's: the bridge's parent is the session's `claude`, now known by the
  id and start time its host reports, and held unreaped by that host; the slot is bound to the
  process the blob names, as a carried terminal's is, and the permission slot with it (ADR 0281,
  step 6). With no binding in the blob, the first claim after the attach binds it, as at a
  session's start.
- **Reach is unchanged.** Starting, stopping and attaching need no new agent tool. No MCP tool
  is added, so the bridge's tool count does not change.

### 8. What the person sees

- **In the session:** the note "Kept running while oso was not (N min)." where the attach
  begins, as "Carried over oso-restart." is today.
- **At start:** "Reattached N sessions that kept running while oso was not." in the echo area,
  and in `*Messages*` each one's name.
- **A command, `session-hosts`** (reach `Look` to list, `Person` to stop): every host in the
  private directory, of any state directory, with its session, its state directory, whether
  attached, how long orphaned, and why one is not attached (another instance's, another state
  directory's, unverified, a protocol this oso does not speak). `k` stops one, after a question.
- **From a shell, while no oso runs:** `oso hosts` lists them, and `oso hosts stop ID` or
  `--all` stops them. It runs oso's binary as a client, under section 4's proof, and can only
  list and stop: never attach, read the stream or write a line. Each host also shows as
  `oso-session-host` in Activity Monitor, inside `oso.app`.
- **Spaces** shows a hosted session as any native session. One whose host is unreachable shows
  that reason in its row, and `session-stop` stops it.

### 9. Failures

- **The host crashes.** `claude`'s input ends and its output breaks, so it ends. oso sees the
  connection end with no end logged, says "claude's host ended unexpectedly", and checks
  `claude` by id and start time; one still running after 5 s gets `SIGTERM`, by `Carried`'s
  rules. The session shows stopped, and is not resumed by itself (as ADR 0281, section 6, as
  amended).
- **oso crashes while attaching.** The host is orphaned again; nothing was acked, so nothing is
  lost.
- **A host that stalls** (does not read its socket): oso's writes have a 2 s deadline; past it,
  oso treats the host as unreachable and lists it.
- **Version skew between host and oso.**
  - The protocol's hello gives a range of versions. Versions are additive. oso speaks every
    version from 1; dropping one takes an ADR. The hello and `stop` are frozen in every version.
  - A host older than oso: attached in its version.
  - A host newer than oso (a downgrade): not attached; listed as "from a newer oso", and
    `stop` ends it. The session then resumes with `--resume` when the person asks.
  - The host's binary replaced by an update: the running host is the old code, and lives no
    longer than its `claude`. It is never replaced in place.
  - A restart into an older new instance: section 6.
- **The disk is full.** The host writes no file; its socket is an inode only. If it cannot be
  made, the host refuses to start, and section 2's fallback runs. oso's own writes (the follows
  record) fail as they fail today, logged.
- **Two osos.**
  - Same state directory: each host has one owner. An instance attaches at its start only the
    orphaned hosts; another live instance's hosts are not touched. Two starting together: the
    first to attach wins, the other is refused and lists it as another instance's.
  - A host orphaned while another instance of the same state directory runs (its own instance
    crashed): that instance does not take it by itself. `session-hosts` lists it, and the person
    may attach it with `a` there (`Person`).
  - Other state directories (dev builds, e2e): never attached; listed, and stoppable.
- **The host cannot be verified** (signature, executable, state directory): not attached,
  listed with the reason. oso never signals a host it could not verify but by the person's `k`,
  checked by id and start time.

### 10. Trust and security (REVIEW.md)

- **What the host may do:** start one `claude` with the spec its first owner gave, move whole
  lines both ways, keep its log in memory, signal its `claude` or its group on its owner's
  request or its own end, and listen on one `0600` socket in a `0700` directory.
- **What it must not do:** parse the stream; answer, approve or write anything of its own; spawn
  again; write a file; open a network connection (no network code, `deny.toml` unchanged);
  accept a peer that fails section 4; outlive its `claude` by more than the orphan timeout.
- **The sandbox (question 9).** On macOS, once `claude` runs, the host enters a sandbox of its
  own through `oso-platform::sandbox`, as the view helper does: no file write, no network, no
  process exec, signals only to its children, its socket only. `claude` was spawned before, so
  it does not inherit it. A host exploited through its socket then reaches only its own
  session.
- **T-keep, as it arises now.** While no oso runs, each host holds its session's input. What a
  process that reaches it could do: type into the conversation, answer its open asks (approve a
  tool call), stop it, and read its stream. What it gains over what a same-user process has
  already: a running conversation's context and mode (a session in `bypassPermissions` or
  `auto` acts without asks), credentials that `claude` holds in memory and the keychain would
  otherwise ask about, and rows the person will later read as the session's own. It cannot
  reach other sessions (one host each), oso's buffers (the host has none), or anything `claude`
  could not do. Reaching it needs the person's user and oso's own signed code.
- **Unattended authority** is the larger new risk: an agent acting after the person believes
  oso ended. It is bounded by the 30 min timeout, a quit that ends sessions, the note and echo
  at the next start, `oso hosts`, and Activity Monitor.
- **T-socket.** A listening socket in release builds, while no oso runs. Bounded as the
  sessions' socket is: one owner, the proof both ways, frames bounded (16 MiB a line, 64 KiB a
  blob), a peer that sends nothing in 2 s closed, at most 4 pending connections.
- **T-parse.** The host parses only its own framing. The stream is parsed in oso, as today.
- **T-exec and updates.** oso spawns the host from beside its own executable, after the
  signature check; no update runs a host. The host never execs.
- **Process spawning** gains a second spawner: the host spawns `claude` through
  `oso-platform::process`, with the environment oso chose. Logged as every spawn.

### 11. TUI sessions

Out of scope. A TUI session's `claude` runs in a terminal whose PTY master oso holds; keeping it
is ADR 0133's option B with a terminal engine and T-parse, and needs its own ADR. A session
handed to the TUI (ADR 0165 part 4d-1) leaves its host as its process ends.

### 12. Cost

- **Per idle host:** one process blocked in `poll` on five descriptors (output, error, the
  listener, the owner's connection, a signal pipe), with one timer only while orphaned: no CPU.
  Memory: a small Rust binary, expected 1–3 MiB resident (to be measured in P0), plus its log:
  the pins (tens of KiB: the `initialize` answer is the largest) and the turn under way (usually
  under 1 MiB, at most 32 MiB).
- **At 64 sessions,** about 100–200 MiB resident at worst, usually far less.
- **Per line:** one more read, write and socket hop: microseconds, against a stream of KiB to a
  few MiB a second. No keystroke goes through a host but a sent message.
- **oso:** acks and pins, a few frames a second while a turn streams.

### 13. Code

- **New crate `oso-session-host`** (library: the wire; binary: the host). Edges:
  `oso-session-host → oso-platform`, `oso → oso-session-host` (the wire). Needs this ADR (ADR
  0038), `Cargo.toml`, `Cargo.lock`, `guardrails/layers.txt`, a public API snapshot, and
  `packaging/` to bundle and sign the binary: all protected.
- **`oso-platform`:** a running peer's code identity by audit token (`control::unix::peer`,
  `signature`; new `unsafe` with `// SAFETY:`); a spawn from a spec whose environment is given
  whole; the host's sandbox profile. New public items.
- **`oso`:** `sessions/stream` gains a third process kind, a hosted one, over the host's
  socket; `kept.rs` becomes pins; `app/sessions/hosting/native` starts through the host,
  attaches at start, detaches at a restart, and falls back; `carry` leaves hosted sessions out
  of `native_carried` and says `session_hosts`; `channel/mcp/follows.rs` and the bridge's
  admission; the `session-hosts` command; the `oso hosts` command line.
- **No new dependency.** No dev code in the host.

### Steps

Each is one PR; sizes are rough, with tests.

- **P0 (this ADR, and probes).** Docs only. Probes, with the real CLI against a stub of the
  Messages API on 127.0.0.1 and no login, as ADR 0281's P0:
  - (P1) a process in its own session, started by `oso.app` launched from Finder, outlives the
    app's `SIGKILL` and Force Quit;
  - (P2) the audit-token signature check passes for a host whose `oso.app` was replaced by an
    install, and works inside the sandbox;
  - (P3) `claude -p` whose output is not read for 30 min, then read, loses and repeats nothing
    (ADR 0281 measured 30 s);
  - (P4) a session under a host whose oso has gone still gets the folder access macOS gave oso;
  - (P5) an idle host's resident memory, and a line's added latency.
- **1. `oso-platform`:** the peer's code identity, the spawn from a spec, the sandbox profile.
  **S–M** (~400 lines).
- **2. `oso-session-host`:** spawn, log, pins, acks, floor, bound, socket, proof, orphan
  timeout, signals, `SIGTERM`, the sandbox; unit tests over real pipes with `cat` standing in
  for `claude`, as ADR 0281 step 3's. **L** (~1,200).
- **3. oso starts through a host** behind a dev hook, `OSO_DEV_SESSION_HOST`: the hosted
  stream, acks and pins from the reader, the blob, the fallback. **M–L** (~800).
- **4. Attaching at start:** discovery, the proof, the replay, the note, cards again, the
  follows record and the bridge's slot. **L** (~900).
- **5. `oso-restart` through detach and attach,** the capability, an older new instance, the
  quit. **M** (~500).
- **6. What the person sees:** `session-hosts`, `oso hosts`, the echo, Spaces' reason.
  **M** (~500).
- **7. End-to-end flows** with the stand-in `claude -p`, then `[sessions] host` on by default.
  The test kills only its own oso child, by the id it spawned, with `SIGKILL`, and stops only
  its own hosts (its scratch state and runtime directories) at the end:
  - `hosted_crash_mid_turn`: a reply under way; oso killed; a new oso on the same state
    directory reattaches; the same `claude` id, the first half drawn once, the rest streamed,
    the note shown;
  - `hosted_crash_with_ask`: a card open; oso killed; the card shown again and answered; the
    same process goes on;
  - `hosted_crash_sent`: a message sent just before the kill is shown once, as sent;
  - `hosted_orphan_timeout`: with a dev hook making it 2 s, no oso: `claude` ended, the host
    gone, the next start shows the session stopped;
  - `hosted_host_killed`: the host killed: the session stopped, said so, `claude` gone;
  - `hosted_two_osos`: two starts race for one orphaned host: one owner, the other lists it;
  - `hosted_skew`: a dev hook makes the host say a newer protocol: listed, stopped by `k`;
  - `hosted_bridge`: a bridge call across the kill: "not executed" while none runs, then
    answered by the new oso, unasked;
  - `hosted_restart`: `oso-restart` with a turn under way, through detach and attach.
  **M–L** (~900).
- **8. Linux,** after a probe of systemd's user scopes. Its own PR.

## P0, as measured

Measured on 2026-12-13 on the Mac mini (arm64, macOS 26), with throwaway programs in scratch
directories, all deleted afterwards. Only the probes' own processes were signalled. P5 moved
to step 2 (the author's choice, through oso-2's orchestrator), to be measured on the host
itself.

- **P1: a process in its own session outlives its app.** A throwaway app bundle, signed ad hoc
  and started by LaunchServices (`open -n`), spawned a child that called `setsid` and wrote a
  line every second. `SIGKILL` of the app's process alone, as Force Quit sends: 60 s later the
  child still ran, its parent now `launchd`, its lines going on. `SIGTERM` of the app alone: the
  same. So section 2's spawn in a session of its own is enough; no launch agent is needed.
- **P2, its sandbox half (the author's choice: the certificate half waits for step 1).** A
  host stand-in, signed ad hoc, spawned its one child, bound its socket, then entered a sandbox,
  under each of two profiles: one allowing by default and denying file writes, IP networking,
  binding, exec and fork; one denying by default and allowing file reads, Mach lookups, process
  information, signals to its children and inbound Unix sockets. Under both: a file write and a
  spawn were denied; `accept`, the peer's audit token (`LOCAL_PEERTOKEN`) and `proc_pidpath`
  worked; `SecCodeCopyGuestWithAttributes` by the audit token, `SecCodeCheckValidity` and the
  dynamic signing information (with the cdhash) all succeeded; and `SIGTERM` to its own child
  worked, the child reaped with that signal. Section 10's sandbox holds as written.
  - **Not measured:** the signing certificate's requirement on a running peer whose bundle an
    install replaced. The Mac mini's signing key could not be used from a session with no
    person at it (`errSecInternalComponent`), and nothing was changed to allow it. Step 1
    measures it with the installed oso.
- **P3: output left unread for 30 min, then read by another process.** CLI 2.1.269, with
  ADR 0281's P0 setup: a stub of the Messages API on 127.0.0.1, a dummy key, a scratch
  configuration directory, telemetry, updates and other traffic off, and a `security` stand-in
  that refused every lookup, so no keychain was read and no login used. The CLI ran with oso's
  native arguments and `--permission-prompt-tool=stdio`. The stub streamed 600 numbered text
  deltas, one every 50 ms. The first reader stopped at the first delta and read nothing for
  1,800 s; a second process was then given duplicates of standard input and output, and the
  first closed its copies. Across both, all 621 lines (162 KB) parsed and each of the 600 deltas
  came exactly once. A second message, written by the second process, got its own `result`, and
  the CLI exited 0 when its input closed. The stub finished sending about 35 s into the pause:
  the CLI held what it had not written for the rest of it. So a host that stops reading at its
  bound (section 3) loses nothing over at least 30 min.
- **P4: a child's folder access is charged to the app that started it, after the app has
  gone.** The same app, its executable a compiled launcher, had its `setsid` child read a
  scratch file in `~/Documents`. TCC charged the request to the app's bundle (its responsible
  process), not to the child, and raised a prompt; with no person at the Mac mini, the read
  waited, and the probe stopped there ("prompted / denied"). After `SIGKILL` of the app, the
  child's request was still the bundle's. So a host and its `claude` carry `oso.app`'s grants
  after oso has gone, and a prompt they raise names oso. (A first run, whose executable was a
  shell script, was charged to `/bin/sh`, a platform binary, which TCC denies unasked: oso's
  own executable is compiled, so that case does not arise.) The probe's TCC entries were reset
  afterwards.

## Step 1, as built

Built on 2026-12-13, in `oso-platform`. The author's choices, through oso-2's orchestrator,
are marked.

- **The peer's code identity:** `signature::check_peer_signed_like_this_app(socket,
  executable)`, in `signature/peer.rs`. It reads the peer's audit token (`LOCAL_PEERTOKEN`),
  looks up the code that process runs by the token (`SecCodeCopyGuestWithAttributes`), and
  checks it, as it runs, against "signed by the certificate that signed this process"
  (`SecCodeCheckValidity`). A process signed ad hoc has no certificate to compare: the
  peer's code need then only be valid, and its program, as `proc_pidpath` names it by the
  token's process ID, must be `executable`. The path is read before the code is checked, so
  a process that took a gone peer's ID is never judged as it: the check by the token then
  fails. New errors: `PeerUnknown` (no token, or no code for it) and `OtherProgram`.
  `control::unix::peer` is unchanged.
- **`signature` is in every macOS build**, no longer behind the `browser` feature, as the host
  and oso check each other with it (the author approved the change to `lib.rs`, and the text
  of `crates/oso-platform/Cargo.toml`'s comment and `crates/oso-platform/AGENTS.md`).
- **No spawn from a spec (the author's choice).** The host spawns `claude` with
  `process::Spawn` as it is: its `set`, `inherit` and `own_session` say all a host needs.
  Section 13's "a spawn from a spec whose environment is given whole" is not built.
- **The sandbox:** `sandbox::Profile::SessionHost` and `sandbox::SESSION_HOST_PROFILE`, the
  profile that denies by default, measured in P2, macOS only; Linux and Windows refuse it, so
  a host there fails closed until step 8.
  - **Signals to others too (the author's choice, by measurement).** Under `(allow signal
    (target children))` alone, the host's `SIGTERM` to its child's process group reached the
    child but not the child's own child, which ran on; without the sandbox, the same signal
    reached both. `(target others)` alone refused the child. So the profile allows both, and
    section 10's "signals only to its children" holds no more: the sandbox lets the host
    signal any process of its user, as the system does. What the host signals stays its
    code's to decide: its `claude` by ID, or that process's group (section 5).
  - The host cannot remove its own socket once sandboxed: the next instance to bind there
    removes it as stale, as `ControlDir::listen` does today.
- **Tests:** the peer check over a socket pair to the test binary itself, with its own path
  and another; a descriptor that is no socket. And a child of the test binary that binds a
  sessions' socket, starts a child and a process group with a grandchild (each the test
  binary), enters the profile, and then must take a connection, judge its peer and stop the
  child and the whole group, while a file write and a spawn fail. The layers apply to test
  modules too: `signature` and `sandbox` may use neither `process` nor `control`, and
  `control` may not use `process`. So the socket-pair test is `control`'s, the sandbox test
  is `process`'s, with its socket made through `libc`, and a test with a peer signed by Apple,
  which would spawn from `signature`, was dropped.
- **The certificate half of P2 moved to step 4 (the author's choice):** measured there with two
  real dist builds on the Mac mini, one replacing the other, with no throwaway signing and no
  use of the signing key outside the dist's own.

## Step 2, as built

Built on 2026-12-14: the crate `oso-session-host`, a library and the binary, whose `main` only
calls the library's `run`. The author's choices, through oso-2's orchestrator, are marked.

- **The wire** (`wire`, public, for oso's side in step 3): frames of a little-endian `u32`
  length, a tag byte and the fields. oso sends `Start`, `Hello` (its versions and state
  directory), `Input`, `Ack`, `Pin`, `Unpin`, `Floor`, `Blob`, `Signal`, `CloseInput`, `Stop`
  and `Detach`; the host sends `Hello`, `Line` and `Refused`. A frame is read through a limit,
  so a length alone allocates nothing, and every body must be used to its last byte. The
  bounds both ends check are in `limits`. Version 1 is the only one.
- **The log** (`log`): numbered lines of output, input, standard error and the end; an ack, a
  floor and at most 64 pins; past 32 MiB, acked lines that are neither pinned nor the end
  become gap markers, and the output is no longer read until acks make room. The last
  64 KiB of standard error is kept.
- **Threads, one deciding** (Q2, the author's choice): a thread blocks on each of `claude`'s
  pipes, on the socket, on the owner's connection and on `SIGTERM`, and tells one thread that
  owns the log, the owner and `claude`. A peer is judged on a thread of its own, at most four at
  once, so a silent one holds up no one; the decider only takes or refuses one that proved
  itself.
- **Four peers judged at once, the system's backlog** (Q3, the author's choice): section 10's
  "at most 4 pending connections" are the peers being judged; a connection past them is closed
  unheard. The socket keeps the backlog `bind` gives it, so no `listen` call of the host's own,
  and no exception in the listening guard.
- **The start:** the first frame on descriptor 3 within 2 s; then the socket
  `<pid>-host.sock` in the private directory oso's environment names; then `claude`, in its
  own process group, with the start's environment on the base set and its arguments never
  logged; then the sandbox, failing closed. `SIGTERM`,
  `SIGHUP` and `SIGINT` are blocked before any thread starts, and only `SIGTERM` is waited for:
  a closed terminal or a `C-c` in the shell that started oso leaves a host running.
- **The first owner** is the oso that started the host, over the inherited pair, proven by it.
  A later one is checked in this order: a version both speak, the same state directory, not
  descended from `claude`, then its code (step 1's check; for an ad hoc build also ADR 0133
  Q3's checks on the oso executable named in the start). It is refused while there is an
  owner. On Linux no later peer is proven yet, and every one is refused until step 8.
- **The end:** once the owner acks `claude`'s end, the host exits. After the orphan timeout,
  or at `SIGTERM`, it ends `claude` as a stop does (its input closed, `SIGTERM` to its group,
  `SIGKILL` after 5 s) and exits once it has reaped it. A signal from the owner is sent only
  while `claude` is unreaped, as its ID could then be another's.
- **`oso-platform`:** `control::Socket::Host`; `control::Peer::descends_from`;
  `process::take_termination`, which blocks the three signals and returns what waits for
  `SIGTERM`.
- **Tests:** the wire's round trips and malformed bytes, with property tests; the log's rules;
  and the host run as oso runs it: the test binary started again in the host's role, with
  one end of a pair as descriptor 3, a scratch private directory, and `/bin/cat` or
  `/bin/sh` standing in for `claude`. On macOS the host runs in its sandbox, and a second
  connection of the test binary attaches as an ad hoc build's oso would.
- **`guardrails/layers.txt`'s comment on `signature` and `sandbox`** names the host too (Q4,
  the author's choice).
- **Not yet:** the binary is not bundled or signed beside oso (Q1, the author's choice: step 3),
  and nothing in oso starts a host.

## Step 3, as planned

The author's choices on 2026-12-14, through oso-2's orchestrator, each the recommended (a):

- **Two parts (Q1):** 3a bundles the host beside oso; 3b starts native sessions through it,
  behind `OSO_DEV_SESSION_HOST`.
- **The updater first (Q2):** a dist checks a newer one's every Mach-O against its own list
  (ADR 0212), and refuses one it does not know. So 3a's first part teaches that check a host
  that may be there or not, and the bundle gains the host only once a dist with that check is
  installed, in a follow-up. The host runs nothing before step 7, so the wait costs nothing.
- **No host on Linux before step 8 (Q3):** `just install` puts none beside oso there.
- **Versions in the start (Q4):** `Start` names the versions oso speaks, so that a host of
  another version refuses before it spawns `claude`. Wire version 1 has not shipped.
- **A real dist (Q5):** checked by the next regular dist after the bundle gains the host: its
  signatures, notarization and smoke run, and the in-app update to it.

## Step 3a, part 1, as built

Built on 2026-12-14, in `oso-browser`'s updater (`update/sign.rs`):

- `Contents/MacOS/oso-session-host` may be in a bundle or not. Where it is, it must be a file
  of its own, neither a link nor a folder, and a Mach-O; it is signed after the view helper with
  its own identifier, `io.github.wakamenod.oso.session-host`, and no entitlements, and checked
  so: by a dist, with the team and notarization, as the view helper is.
- A CEF update signs the host again with the rest of the bundle, so that the host and oso keep
  one signer: step 4's check of a peer "signed like this app" depends on it.

## Step 3b, as built

Built on 2026-12-14, behind a dev switch, with the author's three choices, each (a):

- **The switch.** A dev build on macOS starts a native session through its host while
  `OSO_DEV_SESSION_HOST` is `1` and `oso-session-host` is beside oso's executable;
  `just dev` and `just run-dev` build it there. Only the switch is dev code: `release-safety`
  checks that its name is in no release build. If the host refuses its start, says nothing
  within `QUIET_PEER` or goes, the session starts as before, and the log says so. (Since
  2026-12-29 the person is told too: "A host that did not start, as amended"; and its hello has
  15 s: "The wait for a new host's hello, as amended".)
- **The start.** oso spawns the host through `oso-platform::process`: no arguments, in `/`, in a
  session of its own, one end of a pair as its descriptor 3, the session's project left out of
  its `PATH`, which `claude` gets from it. The start carries `claude`'s variables by value: the
  names passed on, as oso's environment has them, and the ones oso sets.
- **Versions in the start** (step 3, question 4). A start's first fields after its tag are the
  versions oso speaks, in every version. A host that shares none answers `Refused(Version)` and
  exits with status 7, before it reads the rest, binds its socket or spawns anything.
- **The stream** (question 1). The same threads read and write the host's connection in place
  of the pipes. The reader never waits for the batcher, as a host drops an owner whose reads
  stall past `QUIET_PEER`; what waits is bounded by the host's log, which holds `claude` back
  past its bound until lines are acked. The batcher acks a line only once the app has it. Each
  line the reader keeps for a restart (`kept.rs`) is pinned, and unpinned once replaced:
  at most 21, under `MAX_PINS`. A gap or a skipped line reads as an unreadable one, and
  standard error comes as its pieces. One thread writes every frame, from a queue that never
  waits; a write the host does not take within 10 s closes the connection, which ends the
  stream.
- **Signals.** An interrupt goes to `claude` alone, a stop's signals to its group, each as a
  frame. The bridge's claims are unchanged: the stream gives `claude`'s ID from the host's
  hello, and the host reaps it.
- **Restart** (question 2). A stream through a host never pauses: a restart that would carry
  it ends and resumes the native sessions, as with a new instance that cannot take them.
- **Exit** (question 3). As oso exits, or a stream is killed, the host is sent `SIGTERM`, and
  ends `claude` as a stop does; a thread of oso's reaps it.
- **The host's socket** (2026-12-14). A host that ends leaves its `<pid>-host.sock`, as its
  sandbox forbids the unlink; the sweep of gone instances' files, run as each native session
  starts, removes it, and so also covers a host ended by `SIGKILL`.
- **Checks.** A host played in oso's tests: acks after the hand-on, pins, signals, the end and
  its code, a connection gone, the kill, no hello. A test run by hand starts a built host with
  scratch directories. The host's tests refuse a start in other versions, whole or cut.

## Step 4, as planned

The author's choices on 2026-12-14, through oso-2's orchestrator:

- **Two parts.** 4a lays the ground and attaches nothing: oso's side of an attach in the host's
  crate, the blob, and the floor. 4b attaches at start.
- **Only a dev build with `OSO_DEV_SESSION_HOST` set attaches** at its start. Any other oso
  leaves hosts alone, and each ends at its orphan timeout.
- **The blob is JSON** (section 3), at most 64 KiB: `{"v": 1, "oso", "session": {"id", "name",
  "mode", "model", "effort", "remote"}, "bridge": {"pid", "started"}, "turn": {"started"}}`. The
  session is a restart's resume, read by its parser and limits; the bridge is a carried
  terminal's; times are microseconds since the Unix epoch. It is additive, as the wire is: a key
  not known is passed over, a newer `v` read for the keys known, a field that does not read left
  out alone, and a blob that is not a JSON object read as one that says nothing. It lives in the
  host's memory alone: no file, record or state changes, and `STATE_VERSION` stays.
- **`ControlDir::pids`** in `oso-platform` lists the sockets of one kind, so that the naming
  rule stays in one place.

## Step 4a, as built

Built on 2026-12-14. Nothing attaches yet:

- **oso's side of an attach** is `oso_session_host::attach`, in the host's crate, which the
  layer rules already let name the private directory, in a layer of its own between `serve`,
  whose tests attach a real host, and `start` and `proof`. `hosts` lists the hosts' sockets.
  `attach` connects to one and proves it before it says anything, then says its hello and reads
  the host's: a hello, or a refusal. The proof is the host's own, from the other end: the
  process listening is the one its socket names, and it runs the host's executable beside
  oso's, signed as oso is, or, signed ad hoc, that very file, which only the person and root
  can change. Each step has `QUIET_PEER`.
- **The blob** is `carry::host_blob`. The start carries oso's id and the session as it starts.
  The app says it again once the session runs, and as each turn starts and ends, with its name,
  the mode in force, the bridge's binding and the turn's start. The bridge binds at its first
  call, within a turn, so a crash before that turn ends leaves the blob without it, and the
  first claim after an attach binds it.
- **The floor** is set by the reader: the line that wrote the person's message while no turn
  ran. A result ends the turn.
- **Checks.** The client against a host played in its tests: attached, refused, not a hello,
  another program, a socket under another's name, a host gone. A real host its first owner
  left, attached and replaying. The blob written and read back, a newer one, what does not
  read, the bound. The floor at each turn's first message only, the blob sent again, and the
  start's.

## Step 4b, as built

Built on 2026-12-14, in a dev build with `OSO_DEV_SESSION_HOST` set:

- **When.** Once the record is read, oso looks on a thread of its own for the hosts of the
  native sessions it has stopped, but not of those a restart resumes or carries. It attaches
  each as 4a proves it, and keeps it only if its hello names one of those sessions: the hello
  is where a host names its session, so the host of another is attached and let go at once,
  which starts its orphan timeout again. A host not attached (another instance's, another
  state directory's, unverified, a version this oso does not speak) is logged only.
- **The replay is read before anything goes on:** what comes until the connection is quiet
  for 250 ms between two frames, a frame begun read whole; the host writes it in one go
  before any live line. Of the CLI's requests in it, only those still open go on: not one
  before the floor, one an input line answered, one it withdrew, or one a result came after.
  So nothing the oso before answered is answered again, and no card shows that was answered.
- **The stream starts at once,** as a host lets go of an owner that does not read within
  `QUIET_PEER`. What it reads waits behind a gate while the session's earlier turns are read
  from the transcript, and goes on after them.
- **Taken over as a carried session is,** by the same code: the note "Kept running while oso
  was not (N min).", the mode, model, effort and Remote Control as the blob says (else as the
  record has them), its turn running if the blob says one started, its next request after the
  last its log holds, its bridge's slot bound as the blob says, and `claude` known by the id
  and start its host reports. The follows record names the oso the blob says started it.
- **Repeats.** Until the first message the transcript did not draw, the replay's messages are
  dropped by their ids, as a carried stream's are, and the parts of streamed ones, which are
  drawn whole. The person's messages come from the log's input lines: each is dropped with
  its replay, and those left show as sent just before that first message.
- **Said.** `*Messages*` names each session, and the echo area says "Reattached N sessions
  that kept running while oso was not." A host whose `claude` ended is told its end was read,
  and exits; the session says "claude ended while oso was not, with exit code N." and stays
  stopped.
- **Ended** by its id and start time, as it is no child of this oso's. A session no longer
  stopped once its host is attached ends it, as a carried one does.
- **Checks.** The replay: which requests were dealt with, the requests and messages oso wrote,
  the quiet that ends it with a frame begun read whole. A stream over a played host's replay
  hands on only the ask still open and the message written, and acks every line. The gate.
  What the replay drops and holds back, and the note.

## Step 5, as built

Built on 2026-12-14, in a dev build with `OSO_DEV_SESSION_HOST` set. The author's choices,
through oso-2's orchestrator: the note is the one a carried session shows, a host the new
instance cannot attach is left as after a crash, only `oso-restart` changes, and its hello
gains the key below. It replaces step 3b's end and resume for these sessions.

- **The capability.** On the restart's pair, the new instance's hello says `session_hosts: 1`
  if it attaches hosts; only the number 1 counts. Nothing is written for it: no record, state
  or `STATE_VERSION` changes, and an older build passes the key over. `oso dev`'s order never
  says it, and ends and resumes the sessions a host runs, as before.
- **The export** splits the native sessions that run. Those with no host are carried by their
  pipes, as ADR 0281 has it. Those a host runs are left to their hosts if the new instance said
  `session_hosts`: each keeps its blob in its host as it is then, the restart holds it as it
  holds a carried one (refused while its mode changes or a session starts), and the state
  neither resumes nor carries it. Otherwise the restart does as ADR 0281's skew does (section
  6).
- **The exit.** Only once the restart's exit is allowed does the instance going send each of
  those hosts `Detach`. It signals nothing and leaves `claude`'s input open; if the frame is
  not written before it has gone, the connection's close lets the host go the same way. What
  it had not acked is replayed to the next owner, which drops it as a repeat (step 4b). A
  restart that stays, at any point, forgets which hosts it left: they stay its own, and a
  later quit ends them as before.
- **The new instance** looks for hosts once the instance before has gone and the record is
  read, after the sessions the state carries and resumes, not at its start; it looks for none
  if the instance before stays. It waits for the instance before to go even when the state
  carries no terminal and names no session, as a session left to its host is not in it. A
  host whose connection to the instance before has not closed yet refuses as another oso's,
  and is asked again every 50 ms for up to 2 s.
- **Taken over as after a crash** (step 4b), but with the note "Carried over oso-restart.",
  as a session carried by its pipes shows, and said in neither the echo area nor
  `*Messages*`, as those are not. Shown meanwhile, its earlier turns were read as a stopped
  session's, with how to resume it last; any session taken over, by its pipes or from its
  host, hides that line as it hides the stopped note.
- **Not attached** (gone, unproven, refused, or its replay not read): logged; the session
  stays stopped and says so, as after a crash; the host is sent no signal, and ends at its
  orphan timeout.
- **Checks.** The hello's key, read only as 1, and the export told what the new instance
  said. Which hosts the restart holds, lets go only at its exit, and forgets when it stays. A
  stream through a played host sends `Detach` and no signal. A host another oso has, asked
  again only within the time given. In the app, with a stand-in `claude` and scratch
  directories: `oso-restart` during a turn; the same `claude` and host, now the new
  instance's; the earlier turns, the note, and the turn's reply as it came, once each; a new
  turn answered by the same process; `ctl exit` ending oso, the host and `claude`. The
  restart flows of the end-to-end suite, which set no host, pass.

## Reading a connection, as amended

Amended on 2026-12-15, the orchestrator's choice on the author's delegation. It fixes a test
of the stream that failed about once in 200 runs under load, and the same risk in oso.

- macOS sometimes does not wake a read already waiting on one end of a connection when the
  other end is shut down while a write into the connection races it. In a plain C probe under
  load, 375 of 48,000 such shutdowns were missed; none of 48,000 closes, nor of 48,000 exits of
  the process holding the end. A read begun after the shutdown sees the end.
- So the two readers that run for a connection's life, oso's reader of its host (step 3b)
  and the host's reader of its owner, read with a timeout of `LOOK_AGAIN` (500 ms, in
  `limits`) and read again after each (`wire::Rereading`; `control::Rereading` since "A reader
  on its own end, as amended"). No timeout reaches either, and a frame begun is read whole. An
  end said by a shutdown is seen within `LOOK_AGAIN` at worst;
  the exit of a host, or of oso, still ends the read at once.
- The hello and the replay keep `QUIET_PEER` and the replay's settling time: there a timeout
  drops a quiet peer, or ends the replay.
- The agent channel, the bridge and the restart's pair also end a reader by a shutdown. They
  are left for later.

## The bridge's cut, as amended

Amended on 2026-12-15, the author's choice.

- On macOS, a shutdown of both halves of a connection's own end also clears that end's read
  timeout, and a read already waiting may miss it as above: in a plain C probe under load, 30
  of 48,000 such shutdowns while the peer wrote, and 24 with the read's timeout set. A shutdown
  of the writing half alone keeps the timeout: none of 48,000.
- So the bridge's cut of a call (`oso mcp`, ADR 0085) shuts down only its writing half
  (`ControlStream::shutdown_write`) and sets a flag that its read looks at every 500 ms. oso
  reads the end at once and closes the person's question, as before. The call ends when oso
  closes, or at the read's next look.
- The agent channel's reader and this ADR's two readers still shut down their own end; each
  also ends once the other end closes. They stay as they are for now.

## A reader on its own end, as amended

Amended on 2026-12-18, the author's choice.

- The host's `orphan` and oso's writer of a host's frames shut down both halves of the very end
  their reader reads on, and the agent channel's end of a connection does the same. A read
  missed there waits until the other end closes, which every peer traced does, though a peer
  that hangs keeps a thread and a descriptor. Probed under load, 8 processes, with a read
  waiting on the end shut down while the other end wrote: a shutdown of both halves left 32 of
  20,000 reads waiting past 2 s in a plain probe, and 42 of 20,000 through the type below; its
  cut left none of 20,000 in either.
- So one reader serves the long-lived readers of a connection:
  `oso_platform::control::Rereading`, made by `ControlStream::rereading` on a handle of its own
  with its read timeout, together with its `Cut`. It reads again after each timeout, and a frame
  or line begun is read whole. The cut marks it cut, which it looks at before each read, and
  shuts down only this end's writing, which keeps the timeout: the other end reads the end at
  once, and the read here ends at its next timeout at the latest, whatever the other end does.
  It replaces the host's `wire::Rereading` and the bridge's own reader.
- The host's `orphan` and oso's writer of a host's frames end their reader with its cut, and so
  does the bridge's cut of a call, as before. The restart's pair keeps its shutdown: no reader
  waits on the end it shuts down.
- The agent channel's end of a connection, which oso closes however its serving ends, sets a
  flag of its own that its reading thread looks at every `POLL` and shuts down only its writing.
  It keeps its own reader, not a `Rereading`: each of its reads waits only what is left of the
  line's time, which needs the timeout a `Rereading` hides.
- With only its writing shut down, an end still takes what the other end writes until its last
  handle closes, where a shutdown of both halves dropped it: at most for a timeout, as the
  reader then ends and its handle closes.

## Step 6, as planned

The author's choices on 2026-12-14 and 2026-12-15, through oso-2's orchestrator:

- **Two parts.** 6a is the protocol and the host; 6b, in oso, what the person sees.
- **A look, in wire version 2.** oso learns what a host is from a frame of its own, not by
  attaching and detaching: an attach would start the orphan timeout again and replay the log,
  and would learn nothing of a host another oso owns, or another state directory's.
- **A stop is `SIGTERM` to the host,** sent only after the person's `y`, and only once the
  host's start time is checked, so that a reused process ID is never signalled. This is the
  process-signalling gate, approved in this form.
- **`oso hosts` is in every build.** It refuses to stop a host from under that host's own
  `claude`, as section 4 has it, and asks `y` on the terminal for each stop.
- **The echo** names the hosts of this state directory not attached, and those that could not
  be looked at; another state directory's hosts (a dev build's, the end-to-end flows') are only
  listed.
- **`k` on a host attached to this oso** stops its session as `session-stop` does, through its
  owner: oso sends it no signal.
- **`a`,** attaching a host by hand (section 9), comes with step 7.
- **Step 7's dev hooks keep the host free of dev code** (section 13): the owner may shorten the
  orphan timeout with a frame ("The orphan timeout, as amended"), and a newer protocol is played
  by an oso that says versions the host does not share. The frames are in 6a; oso's dev hooks
  come with the flows that use them, in 7a.
- **Step 7 in two.** 7a: the end-to-end flows, `a`, and `[sessions] host`, still off by default
  in a release. Then P2's certificate half, which no step has measured yet, on the Mac mini with
  two real dists, one installed over the other. 7b turns hosts on by default; every native flow
  then runs through a host, but for ADR 0281's carried flows, which set `host = false`.
- **Step 8 waits:** these plans go up to 7b.

## Step 6a, as built

Built on 2026-12-15, in `oso-session-host`. Nothing in oso looks yet (6b):

- **Wire version 2.** `VERSIONS` is `(1, 2)`; `LOOKS_FROM` is 2. A later connection may begin
  with `Look`, its versions, in place of a hello. The host answers with `Looked`, then closes:
  the host's versions, its session, the state directory and executable of the oso that started
  it, its `claude` (running, by ID and start, or how it ended), its owner's process ID, and how
  long it has had no owner. A look is told nothing the host keeps: no blob, pin or line. A
  hello, a start and `stop` keep their bytes. A host of version 1 refuses a look as malformed,
  as it does any frame it does not know.
- **Who may look:** a peer proven as one that attaches is (the same user, not descended from
  `claude`, running oso's code), sharing a version of 2 or later, and of any state directory, as
  `session-hosts` lists them all. On Linux, where no peer is proven yet, a look is refused as
  unverified until step 8.
- **A look changes nothing.** It is judged and answered on the thread that judged it, among the
  four of `PENDING`, with what the deciding thread hands over at once; a looker that does not
  read is dropped after `QUIET_PEER`, and holds up no one. It neither takes nor drops the owner,
  and never starts the orphan timeout again.
- **The owner's process ID** is the one the system gives for its connection as it attaches; for
  the first owner, the pair's other end.
- **`Orphan`**, from the owner, makes the orphan timeout shorter, never longer; the host keeps
  the shorter one for its life, across owners.
- **oso's side:** `attach::look(pid, versions, program)`, proven as `attach` is, each step within
  `QUIET_PEER`. The versions are the caller's, so that 7a's dev hook can say others.
- **Moved to 7a:** oso's dev hooks, `OSO_DEV_HOST_ORPHAN_MS` (sends `Orphan`) and
  `OSO_DEV_HOST_VERSIONS` (the versions of an attach and a look), with their names in
  `release-safety`'s list, come with the flows that use them, so 6a changes no `Justfile`.
- **Checks.** The new frames' round trips and the proptests over them; the hello's bytes and a
  look's. A real host: a look while owned (what it is, its owner, and the owner's stream as
  before); while orphaned (how long, and looked at every 100 ms it still ends on time); refused
  in versions without looks; oso's `look`. A played host: what a look reads, a refusal, a host of
  version 1, a hello in reply, a host not proven. `Orphan` shortens, and never lengthens.

## Step 6b, as built

Built on 2026-12-15, in oso. What the person sees of the hosts:

- **`M-x session-hosts`** (`Look`, as section 8 has it) shows `*Session Hosts*`: each host in the
  private directory, of any state directory, looked at on `oso-session-hosts`, four at once. A
  row says the host's process ID, its session (the record's name, else its id), "this state
  directory" or "another state directory", "attached here", "another oso's (PID)" or "orphaned
  N min", and its `claude` (running, or how it ended); or why it was not looked at: unreachable,
  unverified, from an older oso (a host of version 1, which refuses a look), from a newer oso
  (no shared version), refused, or did not answer. The other oso's executable is not shown. An
  agent's `session-hosts` waits while a native session's request is in sight, as it changes the
  window. `g` looks again; `n`, `p`, `q`.
- **`k`, `session-host-stop`** (`Person`) asks first, naming the host and its session; the `y`
  runs the command again, which finds the stop asked. A host attached here: its session is
  stopped as `session-stop` stops it, with no signal (Q4). Any other: `SIGTERM` through
  `process::Carried::signal`, which checks the start time first. The start time is read
  before and after the look, and kept only where both agree. A host the look did not prove,
  unreachable or unverified, is never signalled: its process ID may be another program's by
  then. A host of a newer oso is proven only if it runs the same code; one installed over it is
  unverified until P2's certificate half is settled (step 7).
- **`oso hosts`**, in every build on Unix, prints the same rows; `oso hosts stop PID...` and
  `oso hosts stop --all` ask `y` on the terminal for each host, stop none with no terminal, and
  refuse the host they run under (Q2 (b)): a socket pair's far end is the process itself, and
  `Peer::descends_from` says whether it descends from that host, and so from its `claude`. No
  new `oso-platform` function.
- **At start, a look first.** `found::find` looks at each host before it attaches one, and
  attaches only an orphaned host of this state directory whose session the record has stopped.
  Another state directory's host is left alone and not counted. One another oso has is asked
  again within the time the caller gives, after a restart only, as before. A host of version 1 is
  attached as step 4b did, and kept only so. Every other host is left, with why.
- **The echo**, but after a restart: "N session hosts not attached: M-x session-hosts", counting
  this state directory's hosts left and those not looked at (Q3).
- **`*Spaces*`.** A stopped session's row says why its host was not attached, when the look said
  its session: "its host runs it for another oso", or "its host could not be attached". A host
  that could not be looked at names no session, so no row names it, unlike section 8's
  "unreachable"; the echo and the list do. `session-stop` on such a row asks to stop that host,
  as `k` does.
- **Checks.** Unit: the rows' text and why a look found none; which hosts a look says to attach
  or leave; what a stopped session's row names, and the echo; `oso hosts`' words, a stop with no
  terminal, one under its host, one of a host not proven, and a `n`, none of which signals. No
  end-to-end flow yet (step 7).

## Step 7, as planned

The author's choices on 2026-12-15, through oso-2's orchestrator:

- **`[sessions] host` decides only what a new session starts through** (Q1 (a)). While it is
  true, a new native session on macOS starts through a host, if the host is beside oso's
  executable; it is off by default until 7b. It does not decide attaching: on macOS every
  build attaches, at its start and through `oso-restart`, the orphaned hosts of its own state
  directory whose sessions it has stopped, and `a` attaches one by hand. A restart's new
  instance says whether it attaches before its configuration is read, and a host that runs
  loses nothing by being attached; with the key off, no host starts, so there is none to attach
  but one the person started before. This replaces step 4's "Only a dev build with
  `OSO_DEV_SESSION_HOST` set attaches", and is a change to the trust model, approved in this
  form: what is attached is unchanged, an orphaned host of this state directory that proves
  itself, and only the build that may attach is wider.
- **`OSO_DEV_SESSION_HOST` stays until 7b** (Q4 (a)), as `[sessions] host = true` in a dev build.
- **Section 9's host crash is built in 7a:** a hosted stream whose connection ends with no end
  of `claude`'s, while oso neither let the host go nor ended it, and whose host is gone within
  1 s, says "claude's host ended unexpectedly." in the session's rows; the session stays stopped
  and is not resumed by itself. `claude` is then checked by its ID and the start its host said;
  one still running 5 s later is sent `SIGTERM`, its group while it leads one, by `Carried`'s
  rules, on a thread of its own. This is a process-signalling gate, approved in this form.
- **`a` in `*Session Hosts*`** (`session-host-attach`, `Person`) attaches the host at point when
  its row says it is an orphaned host of this state directory whose session is stopped here; it
  is looked at again and attached as one found at start, on a thread of its own, and another
  oso's is not waited for. Any other row says why not.
- **Two dev hooks**, in a dev build only, and named in `just release-safety`'s markers:
  `OSO_DEV_HOST_ORPHAN_MS` makes oso send each host it starts or attaches `Orphan` with that
  many milliseconds; `OSO_DEV_HOST_VERSIONS` (`A-B`) makes the versions an attach and a look
  say, so that every host looks newer. A start says the build's versions always.
- **7a in two PRs** (Q2 (a)). 7a-1: the above, and the flows `hosted_crash_mid_turn`,
  `hosted_host_killed`, `hosted_orphan_timeout`, `hosted_skew` and `hosted_two_osos`. 7a-2:
  `hosted_crash_with_ask`, `hosted_crash_sent`, `hosted_bridge` and `hosted_restart`. Then P2's
  certificate half on the Mac mini, then 7b.
- **Each hosted flow has a runtime directory of its own** (Q3 (a)), a short scratch
  `XDG_RUNTIME_DIR`, so that its instances, its hosts and its sockets are never the person's.
  The harness kills only its own oso child, by the handle it spawned, with `SIGKILL`; at the end
  it sends `SIGTERM` only to the hosts whose sockets are in that directory, each proven a host
  of the build under test by a look and checked by its start time, and leaves any other. A flow
  that kills a host kills only one so proven.

## Step 7a-1, as built

Built on 2026-12-15, as "Step 7, as planned" has it, but for these:

- **A host's crash leaves its session failed,** not marked stopped: its end comes with no
  status, as that of any `claude` that dies does. It is not resumed by itself, and the rows say
  "claude's host ended unexpectedly.".
- **`g` in `*Session Hosts*` runs `session-hosts-refresh`** (`Look`), which looks again only
  there. `M-x` leaves out a command bound only in a keymap not active, so step 6b's
  `session-hosts`, bound to `g` there alone, was missing from `M-x` everywhere else, though the
  echo names it. It is bound nowhere now.
- **A host attached shows so at once** (the author, 2027-01-02): its row in `*Session Hosts*` says `attached here` with no new
  look, and the cursor stays. Before, it said `orphaned` until `g`. `Reattached NAME: it kept running while oso was not.` stands in
  the echo area also where the agent channel comes on for the session, whose own line took its place at once before.
- **The harness proves a flow's hosts through `oso hosts`,** run with the flow's runtime
  directory: a host lets only oso's own code look, so a test process cannot. It reads each
  host's start time before and after, and keeps a host only where both agree; a row unreachable
  or unverified is no host proven. What it signals is as planned. `attach::look_in` stays
  private to the host's crate: oso-session-host's public API is unchanged.
- **The flows,** macOS only: `hosted_crash_mid_turn`, `hosted_host_killed`,
  `hosted_orphan_timeout`, `hosted_skew` and `hosted_two_osos`. Their stand-in `claude` writes
  the uuids its transcript has on its lines, as the CLI does, by which a replay is matched. In
  `hosted_two_osos` the last two osos start one after the other, as the harness's starts each
  wait until the instance listens: one attaches the host, the other counts it.
- **Moved for the size limit:** `claude`'s input through its host to `host/input.rs`, and the
  configuration's `[sessions]` accessors to `configuration/sessions.rs`.
- **Checks.** Unit: the key; what `a` says of a host it did not attach; a host gone with no
  end said is a crash, and neither an end said nor a connection gone while the host runs is;
  `M-x` listing `session-hosts`, and `g` in the list. End to end, on a MacBook one at a time: the five flows, and the
  restart and carried flows, which every macOS build's attaching now reaches.

## Step 7a-2, as built

Built on 2026-12-15, as "Step 7, as planned" has it, but for these:

- **A call the replay says again runs again.** A session taken over has its earlier turns read
  as a stopped one's first, which leaves the last turn's calls unfinished, and the replayed
  message that makes one is dropped, as the transcript drew it. A request for a call that
  waited for the person at the crash so found no call waiting, and was denied after 2 s. Now a
  call that a dropped message makes, and that the rows hold as unfinished with no result, runs
  again in the turn under way, and the request for it asks the person, as before the crash. A
  session that came over `oso-restart` drops its stream's repeats the same way (ADR 0281), and
  its calls run again too. No other request changes between asked and denied.
- **The blob says the bridge's binding as the bridge is let in,** as well as at the session's
  start and at each turn's start and end. A bridge that bound after its turn ended left the
  blob without it, and the oso that attached the host after a crash then asked the person about
  the session's own bridge, as about another agent's: a native session's channel slot is tied
  to its permission slot, which the bridge does not take again. What the attaching oso admits
  is unchanged. **Left open:** a crash after the bridge is let in and before the blob's frame
  reaches the host leaves it without the binding, and the person is asked, as before.
- **The harness ends an instance a restart started by its start time.**
  `App::started_by_a_restart_in` finds it in the flow's runtime directory and keeps its start
  time once it says its ID; at the flow's end it is sent `SIGKILL` through `Carried`, only while
  that start time still matches.
- **The stand-in `claude` says again each message it takes,** with the transcript's uuid, as
  the CLI does with `--replay-user-messages`; without it, a message sent before the crash was
  said not taken.
- **The flows,** macOS only: `hosted_crash_with_ask`, `hosted_crash_sent`, `hosted_bridge` and
  `hosted_restart`. In `hosted_crash_sent` the turn that ended before the attach folds to one
  line, so the flow counts the message, not the reply. In `hosted_bridge` a call the bridge
  makes while no oso runs is answered "the connection to oso broke: …", an error and not
  "outcome unknown": the bridge holds a call through its gap only while a restart is likely.
- **Left untested:** a call under way as oso crashes, whose outcome the bridge says is unknown.
- **Checks.** Unit: a call said again runs again, but not one with its result, one running
  already or one the rows do not hold; the calls of a dropped replay or repeat are kept, and
  a message with none adds none. End to end, on a MacBook one at a time: the four flows, the
  five of 7a-1, and the restart and carried flows.

## Step 7b, as built

Built on 2026-12-15, as "Step 7, as planned" has it (Q1 (a), Q4 (a)), with the author's choices
on its plan, through oso-2's orchestrator:

- **`[sessions] host` is on unless set, in every build,** a dev build as a release, so that
  a dev oso and the flows run what ships. `host = false` starts new sessions with no host;
  attaching is unchanged (Q1 (a)). Hosts run on macOS only; elsewhere the key changes nothing
  until step 8. An oso with no host beside its executable starts its sessions as before, saying
  nothing. This is the switch Q1 (a) approved in the trust model: a release now starts a host
  process for each new native session.
- **`OSO_DEV_SESSION_HOST` is gone,** and its marker in `just release-safety` with it.
  `OSO_DEV_HOST_ORPHAN_MS` and `OSO_DEV_HOST_VERSIONS` stay, for the hosted flows.
- **Every flow type that may start a native session has a runtime directory of its own**
  (as Q3 (a) has it for the hosted flows): the native flows', the worktree flows' and the
  dictation flow's that types into a composer. A flow that restarts finds the new instance in it
  (`App::started_by_a_restart_of`). As a net, before an instance whose flow gave it no runtime
  directory is told to exit, the harness lists its children named `oso-session-host`; once it
  exits, each is sent `SIGTERM`, checked by its start time, and the flow fails.
- **Flows with `host = false`,** each saying why: those of what a restart does to a
  session with no host. The eight `carried*` flows (ADR 0281's carry); `restart` (ADR 0165,
  part 4c: ended, then resumed); `restart_wait` (a turn holds a restart that ends its session;
  one a host or the pipes carry it holds only what cannot be carried part way); `taken_over`
  (ADR 0281, step 5a); `past`'s session resumed after a restart; `remote`'s four flows across
  `oso-restart`, of the reconnection a resume asks for; and `request`'s flow whose card holds a
  restart (one a host or the pipes carry holds nothing of it). Every other native flow runs
  through its host, the `hosted_*` flows with no `host = true` of their own.
- **Only the native flows with no host start with `OSO_DEV_NO_NATIVE_PIPES`.** With it, the
  instance going ends a hosted session too, and the new one resumes it through a new host; so
  the hosted flows that restart take a release's way, detached and attached. Among them is the
  flow of a composer's draft across `oso-restart` (ADR 0165, as amended): its draft, point
  where it was, goes with the next message to the same `claude`, with no second run, sent as
  soon as the new instance shows it ("A send while a session is being attached, as amended").
- **Checks.** Unit: the key on unless set, and `false`. End to end, on a MacBook one at a time:
  the flows changed.
- **An update by the updater, as measured with ADR 0320.** Two dists built from main after ADR
  0320, the newer waiting as the updater keeps a verified one; each oso ran from its executable
  in a scratch environment of its own (state, configuration, home and runtime directory), with
  `[sessions] host = true`, a stand-in `claude` and no keychain item read. In the newer dist the
  person started a session through its host and sent it a message, then rolled back. The older
  oso said that the newer bundle stays in `browser/kept/` while a session's host of that build
  runs from it, and attached the session from that host. Once the host was stopped from
  `*Session Hosts*`, the next `oso-restart` removed the kept bundle, saying so, and `kept/` was
  empty. A stopped host's socket file stays in the runtime directory: minor, left.
- **Left open,** found on the way and not changed here:
  - A dist install whose `oso-restart` cannot hand over (a prompt open in the instance going)
    leaves the swap made and the older oso running; the next browser start takes the newer
    dist's trial as failed, and marks it bad though it never ran (ADR 0212).
  - `browser-rollback` is refused while a dist is on trial, until its browser has started,
    though the trial's message offers it (ADR 0212).
  - `oso-restart` ends a hosted session that never spoke, and its host with it: only a session
    that spoke is carried (ADR 0165, part 4c).

## P2's certificate half, as measured

Measured on 2026-12-15 with two real dists, one after the other from main, both signed with the
same Developer ID and notarized. Their `oso` and `oso-session-host` executables differed
(another CDHash each): between them, a host that cannot read its own signature came to exit
with status 8 before it spawns `claude`, as no later oso could attach it (#1257). Each oso ran
from its executable in a scratch environment of its own (state, configuration, home and runtime
directory), with `[sessions] host = true`, a stand-in `claude`, the updater off and no page
opened; no keychain item was read and no prompt appeared. The person started one session in the
older dist, whose host then ran its turn. The older oso was ended with `SIGKILL`, and the newer
bundle put in its place as the updater does: unpacked beside it, then renamed over it.

- **Round A: the older bundle removed,** as the updater discards it. The running host then has
  no code the system can name: `codesign --verify` by its process says "host has no guest with
  the requested attributes", where the newer oso, whose file is there, is "dynamically valid".
  The newer oso's look says "unverified: not this oso's host", and at its start "1 session host
  not attached". Its proof of the host stops at the lookup by the audit token
  (`SecCodeCopyGuestWithAttributes`), before any certificate is compared; the host's own proof
  of the newer oso was not reached. The session would wait unattached until the orphan timeout.
- **Round B: the older bundle kept,** renamed aside. The running host is "dynamically valid",
  its code found at the bundle's new path. The newer oso's look proves it, and each side the
  other; at its start the newer oso attaches it ("Reattached 1 session that kept running while
  oso was not."), and the host is then its own, `claude` running.
- **So** section 4's check holds across dists signed with the same certificate: what fails is
  the lookup of a running process whose executable is gone. `oso hosts` says so: a host whose
  bundle was replaced and kept is proven; one whose executable was removed is unverified.
- **Not measured:** an update by the updater itself, which needs the person's token in the
  keychain; the swap was made by hand to the same end. Round A could not tell the host's proof
  of the newer oso apart, as oso's failed first.
- **The updater keeps the older bundle (the author's choice, through oso-2's orchestrator):**
  while a host started from the bundle an update replaces still runs, the updater moves that
  bundle aside and keeps it, and discards it once none does. Hosts carrying a copy of their own
  was not chosen. This is the direction for the updater; it is not built yet. (Built as
  [ADR 0320](0320-the-updater-keeps-a-bundle-a-host-runs-from.md).)

## The orphan timeout, as amended

Amended on 2026-12-15, the author's choice (step 6, as planned).

- Section 5's orphan timeout is at most 30 min. From wire version 2 its owner may make it
  shorter with `Orphan`, never longer, and the host keeps the shorter one for its life.
- Only a dev oso sends it, under `OSO_DEV_HOST_ORPHAN_MS`, for step 7's `hosted_orphan_timeout`;
  no release build does. The host itself has no dev code (section 13).

## A send while a session is being attached, as amended

Amended on 2026-12-15, the author's choice, after step 7b's flows found it.

- **What was found.** In the instance an `oso-restart` starts, or the next one after a crash, a
  hosted session has no process of oso's until its host is attached: it reads stopped. A send
  in that gap was queued as to a session that ended, and the queue paused. It stayed paused
  after the attach, until the person sent again.
- **Now.** A session whose host is looked for is being attached until the look ends. Before
  the record is read, which says whose hosts are looked for, each session with no process may
  be: a restart's carried composer takes sends from the instance's start. A send to a session
  being attached is queued unpaused, as one to a process that starts (ADR 0165, "Pausing"), and
  the composer says that it goes once the session runs. Once the attach is done, it goes as at
  any time, to the same `claude`, with no second send. Where no host may be attached, nothing
  changes.
- **When the attach fails.** The host is not found, cannot be proven, has ended, or its stream
  is not taken over; or, at the record's read, its host is not looked for: the session is no
  longer being attached, and what was sent waits for the person, the queue paused, as for a
  session that ended. A session the person resumed meanwhile, or that a restart resumes, is
  left as its resume has it.
- **A session with no host, as amended.** Amended on 2026-12-15, the author's choice, after
  the composer's draft flow failed on Linux, where no host runs. The new instance holds a
  session that the restart carries with its pipes (ADR 0281) until the instance before has
  gone and the record is read, then takes it over; one the restart ended it resumes then. Each
  read as stopped meanwhile, and a send in that gap stayed paused as above, though the session
  ran on or resumed. Now it is awaited as one being attached is: from the new instance's start
  until it is taken over or resumed. A send to it is queued unpaused and goes to the process
  carried, or to the one resumed. When its take-over fails, it resumes as before (ADR 0165,
  part 4c), and what was sent waits for the person, the queue paused, as when an attach fails.
  So does what was sent to one not resumed: the record has no such stopped session, the resume
  is refused, or the instance before stays.
- **Code.** `Attaching::looking` holds the sessions being attached
  (`app/sessions/hosting/native/attached.rs`); `Resuming::awaits` adds those the restart takes
  over or resumes (`restarting.rs`); `says::run_of` reads it, and `App::hold_unawaited` holds
  what was sent to one no longer awaited. Only a dev build waits before the look, under
  `OSO_DEV_HOST_ATTACH_DELAY_MS`, for the flow `hosted_send_while_attaching`; `just
  release-safety` checks that no release build has it.

## A host that cannot be verified, as amended

Amended on 2026-12-19, the author's choice. An install had replaced the file of hosts that ran,
so the new oso could not prove them ([ADR 0320](0320-the-updater-keeps-a-bundle-a-host-runs-from.md),
"`just install`, as amended", which now keeps that file). oso gave the person no way to see it:
nothing was said after the restart, `session-stop` said "That session does not run", and
`session-resume` offered only a fork.

- **The check, `a`, `k` and the orphan timeout are unchanged.** A host not proven is never
  attached and never signalled, whatever the reason said. This replaces section 9's "but by the
  person's `k`", as step 6b had already built it.
- **Why it is not proven.** `attach::NotAttached::Replaced` says apart that the program's file was
  replaced or removed since the process started. The list says so: "unverified: its program was
  replaced or removed since it started". It proves nothing of who the process is. When the whole
  bundle has gone, the system names no code at all, as for a process that ended, and the row says
  only "unverified: not this oso's host".
- **Its session.** A host not proven is told nothing and asked nothing, so its session is found
  elsewhere: the stopped session whose `claude`, by Claude Code's registry, runs under that
  process, by the parents the system names (`control::descends`). It is used only for what oso
  says.
- **What is said.**
  - After `oso-restart` too, the echo counts the hosts not attached, where step 6b left it out.
    It leaves out a host of no stopped session and one that no longer listens, as the hosts of
    sessions the restart ended may still be going.
  - The session's row in `*Spaces*`: "its host could not be verified when oso started".
  - `session-stop`: "Not stopped: host PID is unverified. It ends at most 30 min after its oso;
    then resume it (NAME)". The name comes last, as the echo area cuts what does not fit its row.
  - `session-resume`'s question names the host, and says that the session resumes once it ended.
  - `k` and `oso hosts stop` add the same of the 30 min. It is the most any host waits: oso cannot
    tell whether this one was told less, or whether another oso has it.
  - `session-stop` and `session-resume` name the host only while that process runs, by its ID and
    start time.
- **An agent's `session_resume`** is refused with the words it had.

## The hosts looked at before a restart, as amended

Planned on 2026-12-19, the author's choices; built on 2026-12-20. `oso-restart` let every host go and the
new oso then found that it could not attach some: their sessions ran on where no oso reached them.
[ADR 0320](0320-the-updater-keeps-a-bundle-a-host-runs-from.md) keeps a replaced host's file where
it can. This covers the rest at a restart: a host that is not proven, or that shares no version
with the new oso, is found while this oso still has it.

- **Who looks.** The new oso, as it is the one that must attach. Its hello says `host_looks: 1`;
  only the number 1 counts. Before the export, the instance going sends it the process IDs of the
  hosts it has, in `look-hosts`, and the new oso looks at each as `*Session Hosts*` does. A look
  changes neither a host's owner nor its orphan timeout, and nothing is paused or handed over yet.
  The check itself is unchanged, and so is the host's protocol. A browser build staged for the
  restart is in place by then, so the look is at the files the new oso will have.
- **What an answer means.**

  | The look | The session |
  |---|---|
  | answered, by this session's host and state directory | goes over as it runs |
  | refused as malformed: a host of version 1 | goes over, attached as before |
  | not proven, or its program replaced | cannot go over |
  | refused the new oso as not verified, or shares no version with it | cannot go over |
  | answered as another session's, or another state directory's | cannot go over |
  | unreachable, not read, or not answered in time | goes over, as before this |

  Only a clear no ends a session. One that cannot be told goes over as it did before, and may be
  left to its orphan timeout.
- **The limits.** At most 64 hosts are asked about, as many as a state resumes, and 4 are looked at
  at once. The new oso answers within 5 s, whatever is still open: it begins no look after that, and
  one not answered by then cannot be told. Looks run on threads of their own, and each ends by its
  own limits (`QUIET_PEER`). The instance going waits 10 s for the answer, as for any other, and its
  UI thread never waits. A host past the 64th is not looked at and goes over as before.
- **The new oso dies, or does not answer.** It ended, the pair closed, the 10 s passed, or the
  answer cannot be read: the restart stops there, as when a new instance does not start. This oso
  stops it and keeps everything: no terminal was paused, no host let go and no session ended. A
  look open then closes, which the host takes as any look's end. The restart is not tried again by
  itself. On the second start, below, the sessions ended for it resume here.
- **A new oso that does not say `host_looks`,** an older build, is asked nothing, and the restart
  goes on as before this.
- **Some cannot go over.** The new oso is stopped, and this one keeps everything. Only those
  sessions are then waited for, as [ADR 0165](0165-native-claude-sessions-the-route.md) part 4b
  waits for a session it ends: a turn or a card of theirs holds the restart, and one of another
  session does not. Once they are idle they are ended, as `session-stop` ends one, on hosts this
  oso has. The new oso is started again, takes the others over as they run, and resumes the ended
  ones with `--resume`, each in a new host.
  - **An idle session** is not asked about. The echo area says "oso-restart: the new oso cannot
    attach NAME, so it ends and resumes there".
  - **One in a turn, or with a card open,** is never cut off: "oso-restart waits for NAME to be
    idle, as the new oso cannot attach it; C-g cancels".
  - **One with background work** is not ended unasked. The restart stays here at once, without
    waiting for the turn, as that work may not end: "oso-restart: the new oso cannot attach NAME,
    and ending it would end its background work; everything stays here". The next `oso-restart`
    asks (ADR 0165, part 4b, as amended). Work that starts during the wait stops the restart too.
- **No loop.** One `oso-restart` starts a new oso at most twice. The second start looks again, as
  an install may have come between. If it finds another session that cannot go over, it does not
  wait again, as those ended for it would stay stopped meanwhile: the restart stays here, they
  resume here, and the echo area says "oso-restart: the new oso cannot attach NAME either;
  everything stays here". The person or an agent asks again.
- **`C-g` in the wait** cancels the restart, as in any wait of it, and so do `C-x C-c` and
  `quit-when-idle`. Nothing was ended by then, so every session runs on here. While a new oso is
  being asked, and while idle sessions end (10 s at most), `C-g` does not cancel, as now.
- **A session that changes in the wait.** One that ends, or that the person stops, is waited for
  no more. Once none is left, the restart goes on to its second start. A session started in the
  wait is looked at there.
- **What is kept of a look.** Which hosts could not go over, by process ID and start time, until
  each ends, a later look says otherwise, or this oso ends. It only words the next question: a
  session is ended only for what that restart's own look found.
- **The browser.** A staged browser build is swapped in before the new oso starts, with the
  browser ended ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), step B7b). If the first start then
  stops for a host, the swap is undone, and the browser is off here until the restart is done, as
  after any restart that stays. The echo area says so with the wait.
- **What this does not cover:** a crash or a kill, where no oso is left to ask; an install between
  the second look and the exit; and `oso dev`'s order, which ends and resumes these sessions
  already.
- **Trust.** The process IDs go only over the pair, from parent to child, and name only hosts this
  oso has. The answer is a process ID and one of a few words for each. An ID not asked about is
  passed over, and a word not known cannot be told. A new oso that answers falsely gains nothing,
  as it is given every session next. No host is signalled that this oso does not have.
- **As built (2026-12-20).** What the text above does not say, or says otherwise:
  - The ask names each host's session too, by its id, as the new oso could not tell otherwise that
    a host answered for another session. The ids are in the state that follows, over the same pair.
  - The hosts asked about are those the export would leave to the new oso: of the sessions given a
    message, and not being stopped or handed to the TUI.
  - The second start comes through the wait in every case, so 2 s after nothing holds it: a prompt
    opened meanwhile does not refuse it, and an agent's restart still waits for the person ([ADR
    0230](0230-agents-restart-oso-after-an-install.md)).
  - What is kept of a look is on the session's buffer, and goes when the session's process ends or
    another starts, which says the same as a process ID and a start time. A look that could not
    tell leaves it.
  - A session that ended in the wait and runs again has another host: the second start looks at it.
  - A new oso with no host beside it, or whose state directory cannot be read, can tell nothing of
    any host: every session goes over as before this. The old oso says so in the echo area as the
    restart goes on, as it does whenever the looks told nothing of any host.
  - Any restart that stays says why once more when the agent channel it turned on again is on: the
    channel's own message took the echo area, so the reason was not seen.
  - While something else holds the wait too, the echo area says "the new oso cannot attach NAME:
    oso-restart waits for OTHERS to be idle; C-g cancels".
  - The second start is the last also when the new oso then cannot take the sessions over running
    (ADR 0281, section 6).
- **Tests.** What each answer means; the limits, with hosts that never answer; a new
  oso that ends, is silent or answers badly; the second start's refusal; the holds and the end of
  only those sessions; `C-g`. End to end, with oso and its host copied to a scratch directory, so
  that the host's file is really replaced: two sessions, of which one goes over as it runs and one
  is resumed; a turn under way; background work, stayed and then asked.

## An end already told, as amended

Amended on 2026-12-20, after a worker's old end woke its orchestrator again at each restart.

- **What was found.** A host keeps the last turn whole, from its floor, and replays it at each
  attach, also when it ended long before. The new oso drops the messages its transcript has, but
  read the turn's `result` as an end of now. So after each `oso-restart` an idle session became
  done, or to review, since the restart, and its orchestrator was woken again for a turn it had
  been told of (ADR 0302).
- **The floor stays.** Moving it past a turn that ended would lose what the transcript does not
  have yet, and an end that came while no oso was attached.
- **Now the blob names the last end told:** `"ended": {"result", "at", "unseen"}`, the uuid of
  the turn's `result` line, when it ended, and whether nobody has seen it. The next oso draws the
  replay as before, up to and including that very `result`, but takes no state, wake or recap
  from it. The session is idle, or done since `at` if it was unseen; whether it is to review is
  looked for again. A turn the blob says is under way goes on instead. What comes after that
  `result` is new.
- **When an end is named.** Only once no wake of its worker waits in this oso: it went, the
  person dropped it, or its rule keeps none. Until then the end before it stays named. A
  restart's state carries the wakes that wait (ADR 0302, section 8), so as it is exported the
  last end is named too; a restart that stays takes that back, and the new oso takes it back
  while the wake it was given waits.
- **What the blob says is not trusted** beyond this. A field that does not read, an id that is
  empty or over 64 bytes, or a time before its process started or to come leaves the whole
  `ended` out. So does a `result` that is not in the replay, or is there twice. Then every end is
  told, as before.
- **Other versions.** The key is additive: an older oso passes over it and tells the end again,
  and a blob without it reads as before.
- **What stays.** The first restart into this change tells each last end once more, as the older
  oso's blob names none. A `result` with no uuid is told again each time. oso tells the host
  right after the wake goes: a crash in the milliseconds between tells that end again, and one
  before the orchestrator's process has read the message may lose it, as any message just sent.
- **Code.** `app/sessions/hosting/native/told.rs` says which end is named, `attached.rs` finds it
  in the replay, and `sessions/state.rs` starts a session done. Flows: `hosted_told_once`.

## A host that did not start, as amended

Amended on 2026-12-29: the code now does what section 2 says. Until then step 3b's log line was
all that was said.

- **Once the session runs without the host it was to have**, the echo area says once: "Session NAME
  will not survive an oso crash: its host did not start (REASON)", and `*Messages*` keeps it. It
  names the session (the author, 2026-12-29). A long name is cut, and signs that would not show
  are escaped.
- **A row of the session's transcript** says the same as "This session" (the author, 2026-12-29).
- **The log** has the line without the name, which may come from a transcript (ADR 0145).
- It is said last of what the start says. A session that ended meanwhile says nothing of it.
- **Every reason counts:** the host's program is missing or no program; oso has no state directory,
  or could not prepare the start; the system did not start the host; the host was killed, ended,
  refused, answered otherwise or said nothing in time. A host that ended before its hello
  is told apart by its exit status (its sandbox, its socket or the session's program, its
  signature), which oso waits for at most 500 ms.
- **REASON is one of oso's own fixed phrases.** The error itself, which may name a path or a
  variable, goes to the log alone.
- **Resumes too**, where oso goes on without the host. A resume on opencode whose host failed is
  still refused, in the words it had (ADR 0341).
- **Nothing is said** with `[sessions] host = false`, or on a system without hosts.
- **When a host is used is unchanged**, and so is the wire.
- **Code.** `sessions/stream/host/no_host.rs` holds the reasons; the start thread's report carries
  one (`start::Ready::no_host`). Flow: `hosted_no_host`.

## The wait for a new host's hello, as amended

Amended on 2026-12-29: 15 s in place of 2 s (the author, 2026-12-29).

- **What was found.** macOS checks a new host file as it first runs, before any line of the
  host's: about 250 ms on a quiet Mac, and new files wait for each other. On a busy Mac hosts
  were later than 2 s, and their sessions ran without one.
- **Now** oso gives a host it has just started 15 s (`HELLO_WAIT`) to take its start and to say its
  hello, the two together: each read and write has what is left of it, as a large start goes over
  in parts.
- **`QUIET_PEER` stays 2 s**, and bounds all it did but this: what a host already running, or its
  peer, says, and the host's own read of its start, which oso writes at once.
- **What a host that hangs costs.** Its session starts without it after 15 s, not 2 s. Until then the
  session is starting: what the person sends is queued, `oso-restart` waits for it, and an agent
  that started it has no answer. A resume on opencode is refused as late. The UI waits for
  nothing. A host that ends is seen at once, as before.
- **The trust is looked at again** before oso starts the session itself after a host failed, as that
  look may now be 15 s old. If it was taken back, the session does not start.
- **Code.** `HELLO_WAIT` in `sessions/stream/host/no_host.rs`.

## Changes to accepted ADRs

- **ADR 0133, "Alternatives considered", option B "Rejected for now":** lifted for native
  sessions only. Hosts keep no PTY; T-keep now arises for native sessions, bounded as section 10
  says. A PTY host stays rejected.
- **ADR 0281, section 7, "No host process is added (option (B) stays rejected, ADR 0133)":** a
  host is added per native session. Its section 2's carry of pipes is for sessions with no host;
  a hosted session restarts by detach and attach (section 6). Its Consequences' "A crash still
  ends every session's reader" holds only for those.
- **ADR 0165, Code and part 4c:** a native session's `claude` is the host's child, not oso's.
  Ending and resuming stays the fallback.
- **ADR 0281, section 6, and ADR 0165, part 4b:** a session whose host the new oso cannot attach is
  waited for and ended alone, and its background work is asked about ("The hosts looked at before
  a restart, as amended").
- **ADR 0165, step 2's "Pausing":** a send while a session's host is being attached, or while
  a restart takes it over with its pipes or resumes it, waits unpaused, as one while the
  process starts ("A send while a session is being attached, as amended").
- **ADR 0121, "The bridge and the channel" and "A bridge slot is kept for its first process,
  as amended":** a bridge's parent may be a session's `claude` that its verified host holds
  unreaped, known by id and start time, as well as one oso holds as its child.
- **ADR 0010 and ADR 0047 (process spawning):** a second process spawns through
  `oso-platform::process`: the host, once, for its `claude`.
- **ADR 0085:** unchanged in reach. The channel and the bridge's outcomes apply as section 7
  says.

## Consequences

- A native session survives an oso crash, a Force Quit and a failed restart, for 30 min, with
  its turn, cards and background work.
- `oso-restart` and a crash share one path, which every restart exercises.
- A carried session's end has a status again, and its group can be signalled safely, as its
  parent, the host, holds it unreaped (ADR 0281's question 6 no longer arises for hosted
  sessions).
- A new binary, crate, socket and protocol to keep in step for as long as a host may live.
- An agent may act for up to 30 min after oso has gone. The person sees it only at the next
  start, in `oso hosts`, or in Activity Monitor.
- One process more per session.

## Alternatives considered

- **Only option A (today).** No new process or socket, but a crash ends every session.
- **A holder of descriptors** (question 10 (b)). No hop and no log: the host
  holds copies of the pipes and is the parent, and the new oso reads where the pipe is. But a
  crash loses what the dead oso had read and not applied (a line in part, an open ask), leaves no
  pins, and a write cut by the crash leaves part of a line on the CLI's input. The new oso would
  have to interrupt every turn under way.
- **One host per person,** a daemon for every session. One process, but one socket and process
  for every session's authority, a crash of it ends them all, and its life is no session's: the
  update problem returns whole.
- **A launch agent** (a plist in `~/Library/LaunchAgents`). It survives what a spawned process
  may not, but writes a file that runs at login, and outlives every oso by design.
- **A subcommand of `oso` as the host** (question 3 (b)). No new crate, but each host maps the
  whole editor, CEF's frameworks included, and every parser oso has.
- **A journal on disk.** It survives the host's crash, but writes every line of
  every session to disk, which [ADR 0165](0165-native-claude-sessions-the-route.md) leaves to
  Claude Code's own transcript, and the stream holds what secret buffers withhold no less than
  the transcript.
- **A host that understands turns and asks.** It needs no pins, but puts a
  JSON parser and the stream's meaning in a process with the session's authority.
- **Replacing the host in place on an update,** by exec. A host lives no
  longer than its `claude`, so a new binary comes with the next process.

## The author's choices

The author chose (a) on every question on 2026-12-13, through oso-2's orchestrator, and
accepted this ADR:

- **Q1 (a), explicitly:** ADR 0133's rejection of option B is lifted for native sessions.
  Hosts run on macOS, on by default once step 7 passes, and `[sessions] host = false` opts out.
- **Q4 (a):** the orphan timeout is 30 min.
- **Q5 (a):** a quit ends every session as today.
- **Q2, Q3, Q6, Q7, Q8, Q9 and Q10 (a):** one host per `claude` process; a crate and binary of
  its own; the peer proven by user and signing certificate, refusing `claude`'s descendants;
  `oso-restart` by detach and attach; a 32 MiB log; the sandbox; the host relays and keeps the
  log.

The gates are approved at build time: the author approves the exact text of each protected
file's diff (`Cargo.toml`, `Cargo.lock`, `guardrails/layers.txt`, the public API snapshots,
`packaging/`, `crates/*/tests/`) and of any new `unsafe`, through oso-2's orchestrator, before
its commit.

## Questions

The options are kept as they were put, with the recommended option first.

1. **The trust decision: lift ADR 0133's rejection of option B for native sessions.**
   (a) Yes: hosts for native sessions on macOS, on by default once step 7 passes, with
   `[sessions] host = false` to opt out. (b) Yes, but opt-in until it has run for a while.
   (c) No: keep A only.
2. **One host per what.**
   (a) Per `claude` process: it ends with its session, and one exploited reaches one session.
   (b) One per person, for every session.
3. **The host's binary.**
   (a) A new crate and binary, `oso-session-host`, depending on `oso-platform` only, bundled
   and signed beside oso. (b) A hidden subcommand of `oso`: no new crate, but each host maps the
   whole editor.
4. **The orphan timeout.**
   (a) 30 min, then `claude` is ended. (b) 5 min: a crash and a relaunch only. (c) None: until
   logout. (d) A setting, default 30 min.
5. **A quit.**
   (a) `C-x C-c` ends every session as today; only a crash, a kill and `oso-restart` leave
   hosts. (b) A quit may leave them running.
6. **How a peer is proven.**
   (a) Same user, and on macOS the same signing certificate on the running process by its
   audit token; for an ad hoc or Linux build, the same executable passing ADR 0133 Q3's checks;
   a peer descended from the session's `claude` refused. (b) Same user only, by the directory's
   `0700`. (c) (a) and a secret in the keychain.
7. **`oso-restart` for a hosted session.**
   (a) Detach and attach, as after a crash: one path, tested by every restart; ADR 0281's carry
   only for sessions with no host. (b) Keep carrying, handing the host's connection over the
   pair, and attach only after a crash.
8. **The log's bound.**
   (a) 32 MiB a host; acked lines past the floor dropped first with a gap marked; unacked and
   pinned lines never dropped, and the host stops reading at the bound. (b) 8 MiB, the same
   rules.
9. **Sandboxing the host on macOS once `claude` runs.**
   (a) Yes, as the view helper: no file write, no network, no exec, signals to its children
   only. (b) No.
10. **Relay, or only hold the pipes.**
    (a) The host relays whole lines and keeps the log (section 3). (b) It only keeps copies of
    the pipes; a crash may lose a line or an open ask, and the new oso
    interrupts any turn under way.
