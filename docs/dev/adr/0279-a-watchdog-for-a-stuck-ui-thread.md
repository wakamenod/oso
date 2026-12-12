# 0279. A watchdog for a stuck UI thread: stall lines, copies on a hang and a crash record

- Status: Accepted
- Date: 2026-12-12

## Context

- [ADR 0062](0062-emergency-save-and-the-panic-hook.md) writes emergency copies on a panic and on an
  exit the OS asks for. Its consequences accept that a force quit loses text. On macOS a force quit
  is what a person does when oso stops answering: the cursor spins and nothing redraws. A UI thread
  stuck in a loop or a wait therefore loses all unsaved text, the most likely loss in a young
  editor that has no other way out.
- [ADR 0013](0013-persistence.md) rejects periodic auto-save, as it puts text on disk regularly.
  [ADR 0062](0062-emergency-save-and-the-panic-hook.md) repeats this: no writing on a timer.
- AGENTS.md forbids blocking the UI thread on I/O, parsing or processes. A UI thread that does not
  come back for seconds is a bug. Nothing says so today: there is no watchdog and no measure of how
  long an event took, so a stall is noticed only as a spinning cursor, with no command named.
- The panic hook prints the location and the stack to stderr only. `oso.app` started from Finder
  has no stderr, so a crash leaves nothing behind but the copies (architecture.md, "The log").
- What 0062 built makes a watchdog cheap. The UI thread publishes an O(1) rope snapshot of every
  buffer at risk after each command (`emergency/publish.rs`). The state is taken under a lock only
  for moves (`emergency.rs:182-184`), so a UI thread stuck inside a command never holds it. The
  writer runs on its own thread, bounded by progress (`emergency.rs:373-420`). The agreement is an
  atomic (`saver/leaving.rs:74`).

## Decision

### 1. The busy mark

- `emergency::Shared` gains a busy mark beside `in_command` (`emergency/busy.rs`): an
  `AtomicU64`, when the UI thread went into handling an event, in milliseconds after the mark was
  made plus one, or 0 while it waits; and the name of the last command that ran since then, a
  `&'static str` under a lock only the UI thread writes. A name and not a `CommandId`, as the id's
  number is private to `oso-core`, and reading it from the tip crate would need new public API.
- The app takes the mark at its five entry points, which both window layers call:
  `handle_window_event`, `handle_user_event` and `before_waiting` (`app/events.rs`), `open_window`
  (`app/draw.rs`) and `quit_requested` (`app/saves.rs`). A guard (`emergency::BusyScope`) clears it
  on any way out. An entry reached inside another keeps the outer one's mark. `ending` takes no
  mark. `oso-platform` and the window layers do not change.
- `Publisher::enter_command` takes the command's name and records it (`emergency/publish.rs`). It
  stays until the next event, so a stall after the command, in its frame, still names it. A large
  step's slice (ADR 0119) is named `a slice of a large step`.
- Cost per event: two clock reads, an `Arc` clone and two uncontended locks of a few nanoseconds
  each. No allocation, unless a stall line is written.

### 2. Stall lines, written by the UI thread itself

- On leaving an event that took 250 ms or more, the UI thread logs one line at `warn`:
  `the UI thread was busy for 1840 ms in a key event, which ran query-replace`. The kind of event
  comes from a closed list (`emergency::Phase`): the window's start, a key event (keys, the input
  method, modifiers and the input source), a mouse event, a frame, a window event, an event from a
  thread, the end of a turn (`before_waiting`) and the OS's request to end. The command is the last
  that ran in that event, if any.
- It names no buffer, file, path or text, so ADR 0078's gate around a secret buffer has nothing to
  hold back, and ADR 0028 holds.
- No thread watches for these. The UI thread knows the exact time once it comes back, and a stall
  that never ends is the next part's.

### 3. The watchdog thread and copies on a hang

- One thread, `oso-watchdog`, started after the hook is installed (`main.rs:131-132`), in release
  and dev builds. It holds an `Arc` of `Shared`, as the hook does, and reads nothing else.
- It wakes once a second and reads the busy mark. A callback that has run for **5 s** is a hang.
- On a hang it writes the copies as the hook does, through `Shared::write_copies`, with `why hang`:
  - The same selection, so the same exclusions: a buffer gets a copy only if its verdict
    `may_be_copied` (`Ordinary` or `Unresolved`, `oso-core/src/secret.rs:83-85`). `Unjudged`,
    `SecretName`, `Passphrase`, `Yanked` and `EchoOff` get none, and are counted as left out. What
    the person agreed to lose (`wanted`, `emergency.rs:329-335`) is not written.
  - The same place and form: ADR 0062's directory through `PrivateDir` (`0700`), each file
    `create_new` with mode `0600`, synced and renamed, `.meta` last.
  - What is written is the state published after the last command that ended. The stuck command's
    own changes are not in it, as with a panicking command.
  - `try_lock` on the state. If it is held, the UI thread is stuck while publishing, and the
    watchdog tries again on its next wake. It never waits on a lock the UI thread may hold.
  - Once per hang. A state already written is not written again, which 0062's `written` list
    already ensures, so hang after hang with no edit between writes nothing new.
- It logs one line at `error`, which reaches a terminal with no `RUST_LOG`:
  `the UI thread has been stuck for 5 s in query-replace; 2 emergency copies are in <dir>`. It says
  it through the hook's `say_to`, bounded, so a stopped terminal cannot hold the watchdog.
- This is not auto-save. It writes only when the UI thread has not come back for 5 s, which is
  always a bug, and never because time passed since a save.

#### What the UI thread waits for on purpose

Read on 2026-12-12. Only the ending and the panic hook wait 5 s or more, so the watchdog stands down
for them and for nothing else.

- **The restart's handoff (ADR 0133) does not block the UI thread.** `oso-restart`'s side runs on a
  thread of its own and asks the UI thread through events (`carry/going/start.rs:1-4, 30`). The
  threads wait for the UI thread, not the other way round (`UI_TIME`, 20 s and 30 s,
  `carry/going.rs:50`, `carry/coming.rs:44`). Before it starts, the UI thread flushes the records
  (`app/restart.rs:424`): at most about 1 s for the files (`FLUSH_WAIT`,
  `app/recent_files.rs:47, 235-290`), the sessions' record within the same second
  (`app/sessions/hosting/record.rs:16`). A stall line, not a hang.
- **A frame's wait for a drawable is bounded below 5 s.** The UI thread acquires the drawable
  (`oso-render/src/surface.rs`). ADR 0258 keeps it from waiting for the display while a frame is
  owed, and a frame the surface cannot take (occluded, outdated, lost, a timeout) is not built.
  The longest wait left is the system's own timeout for a drawable, about 1 s on macOS. A stall
  line, not a hang, and a useful one.
- **The browser (ADR 0206):** `CefInitialize` holds the UI thread up to about a third of a second
  (`app/browser/start.rs:48-50`). Waiting for the previous instance to go (`BEFORE_GOES`, 5 s) runs
  on `oso-browser-load`, not the UI thread (`start.rs:91, 119-134`).
- **The renderer's start** (`pollster::block_on`, `app/native.rs:165`) runs once as the window
  opens, before anything is published, so even a hang there would write nothing.
- **The ending waits on purpose, for longer than 5 s.** `ending` (`app/saves.rs:241-259`) writes
  the exit's copies first, waiting as the hook does: 30 s without progress, 5 minutes for a sync
  (`emergency.rs:54-62, 149-154`). Then come the records (about 1 s), dictation and a test (300 ms
  each), and the browser's end: 1 s for its pages (`app/browser/ending.rs:36`), then
  `CefShutdown`, which oso does not bound, then 250 ms.
- **The panic hook** writes copies on the UI thread outside a command (`emergency/hook.rs:79-86`),
  with the same limits, inside the callback that panicked, so the busy mark is still set.

So `Shared` gains one more flag, `standing_down`. The hook sets it before it writes, and `ending`
sets it before anything else. The watchdog reads it before it judges, and once it is set, it never
writes. That keeps two writers off one state, and keeps a long exit, which writes its own copies,
from being called a hang. A debugger stopped at a breakpoint in a dev build is a hang to the
watchdog; with `--hang-after` the copies come and go as for any other.

#### Which buffers it copies

The watchdog takes the published state as the hook does, so it copies what the hook would. Read on
2026-12-12:

- **Terminals:** never. A terminal's buffer holds no text (`oso-core/src/buffer/terminal.rs:9-10`),
  and a terminal's copy (ADR 0203) is an internal buffer (`app/terminals/copy.rs:225`).
- **Internal buffers:** never. `Editor::buffers` leaves them out (`oso-core/src/editor/switch.rs:211-218`),
  and only what it lists is published (`emergency/publish.rs:127`). That covers prompts, a
  passphrase's included (ADR 0072), `*Messages*`, a native session's transcript and the composer of
  an agent's request (`app/agent/requests.rs:244`).
- **A native session's composer: yes, while it holds a draft.** It is a buffer of the person's,
  not an internal one (`withheld_draft`, `app/sessions.rs:282-292`), made with the `Ordinary`
  verdict (`oso-core/src/buffer.rs:276, 312`). ADR 0165 makes it modified while it holds text
  (`0165:777-782`), so a panic or an exit copies a draft today, and the watchdog would too, as a
  copy with no file, offered in ADR 0064's `no file` row. Withholding it from agents does not
  withhold it from the copies. A composer that took a yank of secret text has the `Yanked` verdict
  and gets no copy. Q8 asks whether this should stay.

### 4. When the hang ends

- Back on the UI thread, the app sees that copies were written for a hang that has now ended. The
  text is live again, so the copies of that hang are deleted, off the UI thread through
  `CopyWork::Delete` (`emergency.rs:278-280`), and their states leave `written`, so that a later
  panic writes them again.
- The person is told once, in the echo area and `*Messages*`: `oso was stuck for 12 s in
  query-replace. Please report it.` This is how the author learns of hangs.
- A copy is kept only for a hang that never ends: the force quit that 0062 accepted losing to.

### 5. The crash record

- A process-ending panic (the hook's `OutsideCommand`) and a hang each leave a record in
  `<state dir>/crashes/`, made through `PrivateDir` (`0700`), each file `create_new` with mode
  `0600`.
- A panic's record: oso's version, the time, the thread's name, the location and the stack. Never
  the message (ADR 0028, ADR 0051). It is written by the hook's printing thread, after the copies,
  under the same 5 s limit, so it cannot delay them.
- A hang's record: the version, the time, the command or phase and the seconds so far. No stack:
  reading another thread's stack needs Mach calls and `unsafe`, and the command name is enough to
  start from. When the hang ends, the record gains the time it ended, and stays.
- At the next start, the existing check thread (`oso-emergency-check`, `emergency.rs:117-140`)
  lists records not yet announced, and the app says once:
  `oso crashed last time (panic at src/foo.rs:12). Record: <path>`. An announced record is renamed
  with `.seen`. The newest 20 are kept, and older ones are removed by the same thread.
- Caught panics under a command and panics on other threads get no record. Their line on stderr
  stays as it is.

### 6. For tests

- A dev control method, `dev-stall MS`, behind the `dev` feature, makes the UI thread sleep inside a
  command. The agent channel has no dev methods, so it cannot reach it.
- A dev-only first argument, `--hang-after MS`, as `--emergency-dir` is, shortens the 5 s for the
  end-to-end flow. Unit tests drive the watchdog's decision as a pure function of the mark and a
  clock.

### Where it lives

- `emergency/watchdog.rs` (the thread and its decision) and `emergency/record.rs` (the crash record),
  inside the existing `emergency` module. `emergency` still does not depend on `app`, `dispatch` or
  winit. No new top-level module, so `guardrails/layers.txt` does not change.
- No new crate, crate edge, public module or public trait in a library crate. No new dependency and
  no `unsafe`. No process is spawned.

### Steps

Each step is one pull request. Gates are REVIEW.md's.

| Step | What | Size | Gates |
|---|---|---|---|
| 0 | This ADR; the status lines of 0013, 0028 and 0062; architecture.md's emergency save and log sections | S | none (docs) |
| 1 | The busy mark (§1) and stall lines (§2); a unit test of the guard; `type_p99` against `main` | S | input path: run the typing and IME e2e flows; `crates/oso/AGENTS.md`'s emergency line (protected) |
| 2 | The watchdog and copies on a hang (§3), their removal and the notice when it ends (§4), `dev-stall` and `--hang-after` (§6), one e2e flow: stall, see the copy, come back, see it gone | M | file writing (copies, and deleting oso's own); a new thread; the control socket (`dev-stall`, dev only, `just release-safety`); `crates/oso/tests/e2e/` (protected) |
| 3 | The crash record and its announcement (§5) | S–M | file writing (a new directory and files); `crates/oso/tests/` if the e2e flow grows (protected) |

No step touches `Cargo.toml`, `Cargo.lock`, `deny.toml`, `guardrails/` or `examples/perf/`. If
`emergency.rs` would pass 600 lines, the new code stays in its own files rather than growing the
size allowlist.

#### Step 2 as built

Where it differs from the text above, or says more:

- The watchdog writes through `Shared::write_listed`, which `write_copies` now wraps. It is the
  same selection and the same writer; it also returns the stem of each copy, so that only that
  hang's copies are removed.
- It looks every second, or every fifth of a shorter `--hang-after`, so that a flow's hang of
  500 ms is seen within 100 ms.
- The busy mark keeps the kind of event beside the command. The watchdog reads both with
  `try_lock` only, and without them says "an event". Its line on stderr: `oso: the UI thread has
  been stuck for 5 s in a key event, which ran query-replace`, then the hook's report of the
  copies, then `oso removes them if it comes back`.
- Its copies are removed on a thread of their own, `oso-copies`, with the same `remove_copy` the
  offer uses, and not through `CopyWork::Delete`, which would report each one to the offer as a
  person's deletion. The UI thread looks for an ended hang at the end of each turn
  (`before_waiting`). A second hang before that adds its copies to the first's. If the UI thread
  comes back while the copies are still being written, the hang is seen at the end of a later
  turn, the next event's.
- The notice names the kind of event as well: `oso was stuck for 12 s in a key event, which ran
  query-replace. Please report it.`, in the echo area, `*Messages*` and the log at `error`.
- `dev-stall` is a dev command, not a socket method: `oso ctl run-command dev-stall MS` sleeps for
  MS milliseconds, the prefix argument, at most 20 s, below the flows' 30 s wait for a reply. Its
  reach is `Person`, so the agent channel cannot run it, and the socket's protocol does not change.
- `--hang-after MS` comes right after `--emergency-dir`, and an instance it restarts keeps it.
- The flow is `crates/oso/tests/e2e/hang.rs`.

#### Step 3 as built

- A record is `crashes/<seconds>-<process>-<panic|hang>.txt` under the state directory. Once seen it
  is `<…>.seen.txt`, so that it still opens as text. It is `key value` lines after a header,
  `oso-crash-record 1`: `version` (the crate's), `written`, `what`, then a panic's `thread`, `at`
  and `stack`, or a hang's `in` and `seconds`, and `ended` once it ends.
- Each file is made under a temporary name with mode `0600`, sealed, synced and put where nothing
  is, in a directory `PrivateDir` opens (`0700`). A panic's is written on the hook's printing
  thread before it prints, so a blocked stderr cannot keep it from the disk. stderr names it:
  `oso: the crash record is <path>`.
- A hang's record is written by the watchdog after the copies. When the hang ends, it gains
  `ended` and is renamed seen at once, as the notice then tells the person and names it:
  `oso was stuck for 12 s in a key event, which ran query-replace. Please report it. Record:
  <path>`. So the next start announces panics, and hangs that never ended.
- The announcement goes through the startup check's existing notice (`UserEvent::EmergencyNotice`,
  once `NoEmergencyCopies`): the echo area, `*Messages*` and the log at `error`. It names the
  newest record not yet seen, and how many earlier ones beside it, and marks them all seen:
  `oso crashed last time (panic at src/foo.rs:12:5). Record: <path>`, or `oso was stuck last
  time (in a key event, which ran query-replace, for 6 s or more) and did not come back. Record:
  <path>`. What it quotes of a record is cut to one line of 200 characters.
- The same start removes all but the newest 20 records, seen or not, by the seconds in their
  names. Other files in the directory are left alone.
- `Emergency::new` is now for tests only, and writes no record. The app makes its state with
  `Emergency::keeping_records`, so a test never writes into the person's state directory.
- The flows are `crates/oso/tests/e2e/crash_record.rs`, a panic's record and its announcement,
  and `hang.rs`, a hang's record once it ends.

## Changes to accepted ADRs

- **[ADR 0013](0013-persistence.md):** "Emergency save on panic" now reads: on a panic, on an exit
  the OS asks for (ADR 0062), and on a UI thread stuck for 5 s, whose copies are removed if it comes
  back. "No periodic auto-save" stands: nothing is written because time passed. Its consequence
  "Power loss or OS-level kills can lose unsaved work" holds, but a force quit of a stuck oso no
  longer does, once the hang has lasted 5 s.
- **[ADR 0062](0062-emergency-save-and-the-panic-hook.md):**
  - "The format": `why` may also be `hang`. Today's reader takes an unknown `why` as no `why`
    (`emergency/meta.rs:149-155`), so the format stays at version 1 and an older build still offers
    such a copy.
  - "Consequences", "a force quit from the Dock … still lose it" (line 190): a force quit after a hang
    of 5 s or more keeps the text published before the hang. A force quit sooner, a kill signal,
    power loss and running out of memory still lose it.
  - "Consequences", "Text reaches the disk outside a save in those two moments" (line 192): in three
    moments, the third only until the hang ends.
  - "This writes nothing else" (under "The format"): it also writes the crash record, which holds no
    text.
  - "Alternatives considered", "Writing on a timer" (line 219) stands. The watchdog's wake is a
    check, not a write.
- **[ADR 0028](0028-secrets-handling.md):** "Crash reports carry stack traces but no memory
  contents" now has a file: the crash record, with the same content as the stderr report.

## Consequences

- A stuck oso keeps its unsaved text once the hang has lasted 5 s, but for buffers whose verdict
  forbids a copy, as on a panic.
- Text reaches the disk during a hang that a person may yet wait out. It is removed when oso comes
  back, but a crash or a kill in between leaves it, as on a panic. A buffer with a secret name never
  reaches the disk.
- Every stall over 250 ms names its command in the log, and every hang is told to the person, so
  hangs get reported instead of force-quitted silently.
- A crash leaves a record even for `oso.app` started from Finder. The stack holds the build
  machine's source paths, as the stderr report already does.
- One more thread, waking once a second; two clock reads per event. No cost on the typing path
  worth measuring, but PR 1 measures `type_p99` against `main` to show it.
- A legitimate 5 s callback, which AGENTS.md already forbids, now writes and then deletes copies.
  None is known today: the paths that wait on purpose are bounded well under 5 s, or are the
  ending and the hook, where the watchdog stands down.
- If the hook starts writing while the watchdog is already writing for a hang that then panics,
  one state may be copied twice. Both copies are whole, and ADR 0064 lists both.
- A native session's composer draft is copied, as it is on a panic today (Q8).

## Alternatives considered

- **The watchdog samples the mark four times a second and logs short stalls itself:** a thread
  waking four times a second for what the UI thread can measure exactly on return.
- **10 s before copies:** fewer copies for a long stall that ends, but people force-quit a spinning
  app well before 10 s, and the copies are removed when it ends.
- **Keeping a hang's copies after it ends, for ADR 0064 to offer:** the next scan would offer a stale
  copy of a buffer that is still open, and text would stay on disk with no crash.
- **The mark in `oso-platform`'s window layer, around each callback:** covers every backend at once,
  but adds public API to a library crate for what two `Handler` impls in the tip crate can do.
- **Sampling the stuck thread's stack:** Mach thread calls and `unsafe`, for a stack the command name
  mostly makes unneeded.
- **A record for every panic, caught ones included:** noise for panics the editor survived and that
  stderr already reports.
- **Timer-based auto-save:** rejected by ADR 0013, and still rejected.

## Questions, as answered

Each had a recommendation, marked (rec). The author chose the recommended answer to every one,
Q1 to Q8, on 2026-12-12, and approved the gates in "Steps".

- **Q1. When does a stall become a hang that writes copies?** (a) 5 s (rec): macOS shows the spinning
  cursor after a few seconds, people force-quit soon after, and the copies are removed if oso comes back. (b) 10 s,
  as the survey suggested.
- **Q2. Short stalls:** (a) the UI thread logs those of 250 ms or more at `warn` (rec). (b) At
  `error`, so they reach a terminal with no `RUST_LOG`. (c) Not at all.
- **Q3. After a hang ends:** (a) delete its copies and tell the person (rec). (b) Keep them for
  ADR 0064 to offer. (c) Delete them and say nothing.
- **Q4. The crash record:** (a) build it now, in its own PR (rec). (b) Later. (c) Not at all.
- **Q5. Which panics get a record:** (a) those that end the process, plus hangs (rec). (b) Also
  caught ones and other threads'.
- **Q6. The record's announcement:** (a) once, then renamed `.seen`, newest 20 kept (rec). (b) At
  every start until deleted, as ADR 0064 does for copies.
- **Q7. Release builds:** (a) the watchdog runs in every build (rec). (b) Behind a setting.
- **Q8. A native session's composer draft:** (a) copied on a hang as on a panic (rec): it is unsent
  text the person typed, and the panic path already treats it so. (b) Left out of all copies, which
  changes ADR 0062's selection for panics too and needs its own line in this ADR.
