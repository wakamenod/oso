# 0296. A restart's new instance waits for the oso before to end, and says so

- Status: Accepted (the author, 2026-12-13, through the orchestrator)
- Date: 2026-12-13

## Context

`oso-restart` ([ADR 0133](0133-keeping-terminals-over-an-update.md)) hands the state, the
terminals' masters and the pipes of the native sessions carried running
([ADR 0281](0281-native-sessions-carried-over-oso-restart.md)) to a new instance over a socket
pair. The new one takes the masters and pipes only once the instance before has gone, so that
one process reads each PTY and each pipe. Its browser loads only once the instance before has
gone too, as a Chromium profile is one process's
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "The new instance").

Each of those waits had a limit, and past it the new instance gave up:

- **Terminals and sessions:** `carry::coming` looked for the instance before to go every 50 ms
  for 10 s (`GONE_TIME`). Past that, it dropped the masters and pipes it held. The carried
  terminals ended with their last screen, and the carried sessions failed. Once the instance
  before did go, the last descriptors of those PTYs and pipes closed: the shells were hung up
  and the sessions lost their streams.
- **The UI thread's own wait:** the carried terminals wait 30 s from the import for their
  masters (`MASTERS_TIME`), whatever the pair is doing.
- **The browser:** its loading thread waited 5 s (`BEFORE_GOES`), then failed for the life of
  the instance (`Phase::Failed`). No command starts it again.

None of these said anything to the person: only `log::warn!`, and the log of an oso started
from the Dock or Finder goes to `/dev/null`.

On 2026-12-13 an installed oso's restart hit all three. The old instance's event loop stopped
at once, but the process ended 30 s later. Its GPU helper ended 10 s into that. Every step of
oso's own exit has a limit, and together they take at most about 4 s: the records' flush (1 s,
and 1 s for the sessions), the dictation and jejeje stops (300 ms each), the pages' close (1 s)
and the deletion of Chromium's records (250 ms). `CefShutdown` has no limit (ADR 0206,
"Ending"), nor has the teardown of a process that loaded CEF, after `main` returns. So the
time was spent in CEF's end or after it. Which one cannot be told: oso's own "CefShutdown
starts" and "took" lines went to `/dev/null`, and CEF's `cef.log` was begun afresh by the
next start. At the restart before, the same instance's predecessor ended in 0.2 s, CEF
included.

## Decision

### 1. The new instance waits for as long as the instance before lives

- **Terminals and sessions.** Once the pair has ended with the masters and pipes held,
  `carry::coming` looks for the instance before to go with no time limit: every 50 ms for the
  first 10 s, then every 250 ms. A process that goes makes this one launchd's child at once, so
  the look sees it then, whatever the reason it went.
- **The UI thread is told the wait has begun** (`Asked::BeforeLingers`). From then on the
  carried terminals no longer wait on `MASTERS_TIME`: their masters are held, and they come
  once the instance before has gone.
- **The restart holds until then.** `Asked::Over` still comes last, after the terminals and the
  sessions have taken over, so `restart_holds()` holds the agent channel, the browser's start,
  idle quit and the rest until the instance before has gone, as each of them already assumes.
- **The browser waits with no time limit.** Its loading thread waits while its parent is the
  instance before, with no failure. Past 5 s, it tells the UI thread, and each page's buffer
  says the browser starts once the oso before has ended, naming its process id.
- **What is not changed:** a `stay` from the instance before, masters or pipes that do not
  match, and a pair that fails still give everything up at once. So does a pair that ends
  before the masters came.

### 2. The person is told

- **At 10 s of waiting,** the echo area and `*Messages*` say: `oso-restart: the oso before
  (pid N) has not ended after 10 s. Its terminals, sessions and browser come here once it has.
  Quitting it in Activity Monitor loses nothing carried here.` The new instance holds every
  master and pipe by then, so the instance before's going hangs nothing up.
- **Once it has gone after that,** `*Messages*` says how long it took, and what its exit record
  (section 3) says of its slowest steps: `oso-restart: the oso before took 30.1 s to end:
  cef-shutdown 28.7 s, then 0.9 s after its exit steps.`
- **Anything still given up is said.** When the carried terminals or sessions are given up (a
  stay, masters that do not match, `MASTERS_TIME` before the pair ended), `*Messages*` says how
  many and why, as well as the log.

### 3. The instance going records its exit

- **Only a restart's exit, in every build.** As `App::ending` runs for an `oso-restart` this
  instance agreed to, it times each of its steps. A thread of its own writes them to
  `restart/last-exit.txt` in oso's state directory (`oso_platform::privacy::state_dir()`).
  The UI thread only sends: it never waits on that file, but at the end of `ending` it waits at
  most 100 ms for the last write.
- **The file is rewritten after each step,** whole, through a temporary file and a rename, mode
  `0600`, in a directory made private (`PrivateDir`). A step that has begun and not ended is
  written as such, so a step that hangs is named even if the process never gets further.
- **It holds only step names and times:** a version line, the writer's process id, then one
  line per step: its fixed name and its milliseconds, or `-` for one under way. Never a path, a
  buffer's name or any text.
- **The steps:** `emergency`, `clipboard`, `records`, `servers`, `git`, `shell`, `dictation`,
  `jejeje`, `browser-pages`, `cef-shutdown`, `browser-records` and `trial`, in that order.
- **The new instance reads it** on `carry::coming`'s thread, only after a wait that reached the
  10 s notice, and only once the instance before has gone. It reads a small regular file of
  this user's, at most 4 KiB, and only if its process id is the instance before's; anything
  else is ignored. What `ending` does not cover (the drops after it and the process's
  teardown) is the time left over.

## Changes to accepted ADRs

- **ADR 0133, "Order", step 5:** "looked for every 50 ms, for 10 s; otherwise they are given
  up". Now they are looked for every 50 ms, then every 250 ms past 10 s, with no time limit
  while the instance before lives. The UI thread's 30 s wait for the masters ends once the
  pair has ended with them held. "The agent channel is held off in both instances while the
  restart is under way" now runs until the instance before has gone.
- **ADR 0281, "Held until gone":** the pipes are held with no time limit while the instance
  before lives, as the masters are.
- **ADR 0206, "The new instance":** "at most 5 s; past that, the browser says that the oso
  before has not ended its browser yet". Now the loading thread waits with no time limit, and
  past 5 s each page's buffer says it waits for the oso before, by process id. "Ending" is
  unchanged: `CefShutdown` still has no limit, and its time is now in the exit record.
- **ADR 0230** is unchanged: an agent's restart goes as the person's. While the oso before
  lingers, the new instance holds its channel off as before, and the bridge answers a held
  call `not executed` after its 20 s hold.

## Consequences

- A slow exit no longer loses anything carried: the shells are not hung up and the sessions do
  not fail. The browser starts once the profile is free.
- An instance before that never ends keeps the new one's restart under way: no agent channel,
  no browser, no terminals running, until the person quits it. The notice says so and how,
  and nothing carried is lost by quitting it.
- The exit record is a new file in the state directory, written on each restart (REVIEW.md:
  file writing). It names steps only. A person or agent can read it after any restart.
- The new instance's notice and its reading of the record add one event and, past 10 s, one
  small file read off the UI thread. Nothing changes for a restart whose instance before ends
  in time.
- The cause of the 30 s is still unknown. The record names the step next time; if it is
  `cef-shutdown`, bounding the exit (below) is the next decision.
- Tests: `Coming::ended` takes its waits as parameters, so its tests no longer sleep the real
  10 s. The browser's wait and the record's writing and reading are tested without processes.
  An end-to-end flow with a dev-only slow exit is follow-up work, under the protected tests.

## Alternatives considered

- **A longer limit** (60 s, 120 s) instead of none. Rejected: any limit loses the terminals and
  sessions of a slower exit in the same way, and holding them longer costs nothing.
- **Starting the browser again later** (a `browser-start` command, or a retry once the parent
  changed) instead of waiting. Rejected: a wait in the loading thread needs no new phase or
  command, and the person has nothing to do.
- **Clearing the restart's hold once the pair ends,** letting the agent channel and the rest
  start while the instance before lingers. Rejected for now: each of the dozen users of
  `restart_holds()` assumes the instance before has gone, and each would need checking.
- **Bounding the old instance's exit:** a watchdog that ends the process with `_exit` some
  seconds into `ending`. Deferred by the author: it needs `unsafe`, may cut Chromium's profile
  writes short, and contradicts ADR 0206's "Ending". The exit record says first whether it is
  needed, and how long a bound would be.
- **A general log the person can find** for an oso started from the Dock. Left open (see
  `open-questions.md`): it is wider than a restart, and the exit record answers this case.
- **The record over the pair** instead of a file. Rejected: the pair ends before `ending`
  begins.
