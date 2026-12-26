# oso-platform

OS abstractions: the text system backends, the clipboard (ADR 0074), and later
IME and filesystem (ADR 0003, ADR 0004). `clipboard` runs on threads of
its own, as reading it can wait on another process. `privacy` holds what keeps text
private to its user: no core dumps, and private directories (ADR 0062), where oso's
state, configuration and cache (ADR 0142) live, the home directory, and who else can change a file by its mode
(ADR 0108), and
`file_meta` what decides who may reach a file beyond its mode (ADR 0065), and opening and
listing a directory relative to itself, with the names of owners and groups and the local time
zone's offset that a directory listing shows (ADR 0114, ADR 0134), and a directory's APFS
volume UUID and inode, which a restart keeps (`file_meta::volume_identity`, ADR 0204). The
control sockets' transport lives in `control`, in every build, for the dev socket,
the agent channel (ADR 0085) and the sessions' socket (ADR 0165, step 2; its bridges' claims
alone since ADR 0195), and a native session's host's own socket (`Socket::Host`, ADR 0312);
only the dev tooling, the agent channel and a session's host listen. `Peer::descends_from`
tells whether the process at the other end descends from a given one, so that a session's host
refuses its own `claude`'s descendants. Passing descriptors over a connection (`control/unix/rights.rs`) and a PTY master
from a descriptor serve the restart of terminals, `oso dev`'s (ADR 0120, step 11) and
`oso-restart`'s, whose socket pair `ControlStream::pair` makes and whose new instance takes it
as descriptor 3 (`ControlStream::inherited`, `process::PassedFd`, ADR 0133; its number is
`privacy::inheritance`'s). The view helper takes its end of such a pair the same way
(ADR 0231). `shared_map` makes memory shared with it whose size cannot change: a POSIX shared
memory object on macOS, a sealed `memfd` on Linux, a section backed by the page file on Windows
(ADR 0251). On Windows `process::spawn_sandboxed` starts the helper in its AppContainer, with
mitigations, in a job, and `helper_pipe` holds its two pipes and duplicates a file or the
section into it. oso's side maps it read-only and only copies
out of it; the helper's alone writes. `sandbox` shuts the calling process into the system's
sandbox, on macOS and on Linux on x86_64 and aarch64 (ADR 0251); on Windows, on those two, it
only checks the sandbox oso started the helper in (`sandbox/windows.rs`: the token, the job, each mitigation,
each by name in `sandbox::checks`, and the token's attributes in `sandbox::token_attributes`);
elsewhere it fails, and nothing that needed it runs (ADR 0231).
`file_meta::stat_open` asks a file by its descriptor or handle alone, and `helper_pipe::take_file`
and `take_section` take what oso duplicated into the helper. With the
`view-decoders` feature, which only `oso-view-helper` turns on, on macOS, `image_io` reads a
picture's size from its header and draws it through ImageIO, for HEIC, HEIF and TIFF; it runs in
the helper's sandbox, never in oso's process. Process spawning lives in `process`, and pseudo-terminals in
`process::pty`, in every build (ADR 0120); a child started in a process group of its own can be
sent `SIGTERM` or `SIGKILL` with what it started (`Child::signal_group`, ADR 0127); a process oso
did not start, handed over at `oso-restart`, is known by its ID and start time and signalled only
while it still has that start (`process::Carried`, ADR 0281), and `pty::wait_readable` waits for
any readable descriptor with a terminal's wakeup; `process::take_termination` takes `SIGTERM`
from its default end, for a session's host to end its `claude` first, and ignores `SIGHUP` and
`SIGINT`, while children still start with every signal's default (ADR 0312); and one
started in a session of its own (`Spawn::own_session`, Unix only) has no controlling terminal
to ask a passphrase on (ADR 0127, step 2). On macOS and Linux `process/unix.rs` starts each child
with `posix_spawn`, which gets only the descriptors its file actions name; a terminal's child on
macOS still forks, through `pty/unix.rs`'s hook (ADR 0137). `notify` asks for the person's attention for agent
sessions (ADR 0121). `random` reads the system's random bytes, for ids such as a hosted
session's (ADR 0121): `/dev/urandom` on Unix, `BCryptGenRandom` on Windows. `host` gives the machine's name, for a terminal's OSC 7 directory
(ADR 0141). `thread_time` gives the CPU time the calling thread has run, which the syntax
worker's time limits are measured in (ADR 0172). `window` holds the window layer's
events, which the tip crate's winit adapter builds too, and on macOS the window system itself, in `window/appkit/`
(ADR 0070). On macOS, in every build, `signature` checks that code is validly signed by the
certificate that signed this process, for CEF's framework, and that the process at the other
end of a socket runs code so signed, checked on the running process by its audit token (or,
with no certificate, runs the program it was told), for a session's host and oso (ADR 0312);
and gives a file's SHA-256, for a CEF download the
updater checks against its list, a SHA-256 fed a part at a time, and whether an RSA or P-256
key, given as its `SubjectPublicKeyInfo`, signed a digest, for an extension's CRX3 proofs,
and whether another vendor's program is signed by its team, as 1Password's helper (ADR 0206);
for a dist (ADR 0212), the team this process was signed for and whether code is signed for a
team and notarized. `sandbox` also has a session host's profile: it reads, takes connections
on the socket it bound and signals its `claude` and what that started, and writes, spawns and reaches the network
nothing (ADR 0312). With the `library` feature, on macOS, `library` loads a library by its
absolute path for good, for the browser and the device helper (ADR 0357). With the `browser` feature,
which turns that one on, `keychain` reads one generic password from the person's keychain,
returned as a `Secret` that shows nothing of itself. With it, the window layer also has what
an embedded browser needs, knowing nothing of it: hiding a window of the browser's own that oso
does not show (`hide_foreign_window`), the app's `NSApplication` subclass
(`appkit/app.rs`), child views and the keys oso takes from them first (`appkit/embed.rs`), and
a message pump on the main run loop (`appkit/pump.rs`).

- Depends on no workspace crate. It is the only crate that may use OS
  bindings (`objc2*`, `core-foundation*`, `libc`, `windows*`, ...).
- OS details stay behind its types and traits: no CoreText, Win32 or libc
  types in its public API.
- Every `unsafe` block needs a `// SAFETY:` comment.
- Processes are spawned only through `oso-platform::process` (ADR 0010,
  ADR 0047, ADR 0120), in every build.
  `process::terminate_parent` sends `SIGTERM` to this process's own parent only, while it
  is still its parent (a pidfd on Linux), for `oso mcp` to stop its moved session
  (ADR 0151, step 2).
  `process::open_link` starts the system's opener on an `https` address of plain
  characters (ADR 0127, step 5a); which addresses may open is the caller's to decide.
  There is no network code.
- Each OS backend sits in its own `cfg`-gated module. Linux and Windows
  must keep building and passing tests in CI (Tier 2).
- Module layers are in `guardrails/layers.txt` (`[oso-platform]`).
- Every Rust file opens with its responsibility and a `Must not depend on:`
  paragraph (ADR 0041). The test checks names in backticks against the layers.
- Anything `pub` is in the API snapshot (`just public-api`).
