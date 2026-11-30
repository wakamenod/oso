# oso-term

The terminal model (ADR 0120): libghostty-vt behind the crate-private `Engine` trait, oso's
escape-sequence policy, and a thread per terminal that owns its PTY, its child and its engine.

- May depend on `oso-core` and `oso-platform` only; only the tip crate depends on it. Module
  layers are in `guardrails/layers.txt` (`[oso-term]`).
- It parses untrusted output in memory-unsafe code. All `unsafe` is in `engine/ghostty/ffi.rs`,
  `ffi/mouse.rs` and `ffi/snapshot.rs`, `raw.rs`, `raw/callbacks.rs`, `raw/mouse.rs`,
  `raw/screen.rs` and `raw/snapshot.rs` (the architecture test checks it): one operation per block,
  each with its `// SAFETY:` comment. Everything else is safe code over `raw`. No `unwrap` or
  `expect` outside tests.
- A callback runs inside the library's parse: it only pushes onto the sink, never calls back
  into a function that writes the terminal, and catches any panic.
- Every struct, constant and packed bit position in `ffi` and `ghostty::layout` is checked
  against the library's own manifest (`manifest_tests`). Add a declaration and its check
  together. The key modifier bits, `#define`s the manifest leaves out, are checked through the
  encoder instead (`keys` tests).
- The policy is one function per effect in `policy.rs`, and each row of ADR 0120's table has a
  test in `policy/tests.rs` that feeds the sequence. A new sequence gets its row and its test.
- Input is encoded on the terminal's thread, against the modes the program has by then: keys
  by the library's encoder, mouse reports by its mouse encoder (`engine/ghostty/pointers.rs`
  over `raw/mouse.rs`), pastes and focus reports by `input.rs`, safe code. The thread keeps
  the button held (`Inputs::button_held`, served by `terminal/thread/pointer.rs`); the wheel's `↑` and `↓` of mode 1007 are
  keys the UI sends, never made from a pointer here. A paste keeps no
  control character but TAB and LF, so it cannot end its own bracket. Input that sends anything
  scrolls the view to the bottom; a focus report does not.
- What a sequence carries for oso to show goes through `policy::text`. Nothing here writes
  terminal text to a log line or the disk.
- Nothing grows without a bound in `limits.rs`. The input queue counts what a key, a pointer or
  a paste may take until the thread has encoded it.
- The library is pinned in `ghostty-vt.lock` and listed in `third-party.md`. A bump changes
  both and re-reads each linked package; any change to the lock is fuzzed again (`just fuzz-term`, ReleaseFast and
  ReleaseSafe, an hour each, on the Mac mini, and on Linux) before it lands. `build.rs` never
  downloads; `just ghostty-vt` fetches and checks the tarballs.
- `build.rs` keeps the archive Zig built in the profile directory (`ghostty-vt-cache/<key>`,
  `build/archive_cache.rs`), as cargo runs it once for each set of features in the crate's
  dependency tree: `oso-platform`'s `dev` makes a second one. The key is the sha256 of
  the lock, `build.rs`, the optimize mode, the target, the host and Zig's version: change any
  of them, or what decides Zig's arguments, only in those. The archive is reused only through
  plain directories and files and when its recorded sha256 matches; every other check runs
  each time.
- oso's patch to the library is in `patches/`, with its sha256 and the sha256 of each file it
  changes in the lock. A bump drops a patch the release makes needless, or rebases it and
  updates the hashes. Change the library only through a patch there, never in `OUT_DIR`.
- A restart, `oso dev`'s (ADR 0120, step 11) or `oso-restart`'s (ADR 0133), is in every build:
  a thread stops reading and writes the terminal's state (`terminal/thread/handoff.rs`, `engine/ghostty/carry.rs`),
  and a terminal is adopted from it with its master attached later. The state travels as the
  library's snapshot between instances of the same library build, and as escape sequences
  otherwise: oso's third patch gives a restored page a live page's capacity and caps a
  snapshot's size, and its fourth degrades a reflow that cannot fit a cell's managed memory
  instead of crashing, so `SNAPSHOTS` in `engine/ghostty/carry.rs` is on, the library's snapshot
  having run clean under `terminal::fuzz::restore` (a restored terminal stopping on nothing a
  live terminal fed the same input does not) with and without `OSO_TERM_FUZZ_DAMAGE`, on the Mac
  mini and on Linux. A build with it off refuses an adopted state said to be a snapshot, so the
  decoder reads nothing another instance sent. Only one instance
  reads a PTY at a time: an exported terminal reads nothing and applies no resize until it
  resumes or is released, and a released one hangs nothing up and reaps nothing.
- Terminals exist on Unix only for now: on Windows nothing is built and `Terminal::start`
  returns `Unsupported`.
- Every Rust file opens with its responsibility and a `Must not depend on:` paragraph (ADR
  0041). Anything `pub` is in the API snapshot (`just public-api`).
