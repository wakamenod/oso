# 0381. A hidden second end-to-end run on the Mac

- Status: Accepted (the author, 2026-12-31), after the trial in CI that they chose on 2026-12-30
- Date: 2026-12-30

## Context

`just e2e (macos)` runs its flows one at a time, and by the medians of its runs they take about 44 minutes together. The job's
limit is 45 minutes. A change made since then, which ends waits for stand-ins that say nothing, shortens the suite somewhat.

Two flows at a time were tried on 2026-12-30, on one Mac and not in CI, in a scratch copy of oso that never showed a window:

- **It is nearly twice as fast.** 112 flows took 327 s one at a time and 167 s two at a time.
- **It is steady.** 437 flows passed in each of three rounds, two at a time.
- **Two real windows do not go together.** Every oso opens at the same size in the middle of the screen, so the newer window covers
  the older one. Of 874 flows, 165 failed while oso was told that its window was covered, and 28 when it was told that it had lost
  the focus. oso does not count as seen what nobody can see.

`OSO_DEV_NO_ACTIVATE` is not enough: its window still shows, and can be covered.

## Decision

The author chose: one run with real windows and, beside it, one that shows none; first on a branch, with three CI runs, while
`main` keeps today's run.

### The mode

- **`OSO_DEV_NO_WINDOW`, in dev builds on macOS.** It is read once, as oso starts. No setting, command, option or dev socket
  method turns it on. A restarted oso gets it with the rest of its environment; a program that oso starts does not.
- **oso never shows its window.** It does not activate, makes no window key, has no Dock icon and asks for no attention.
- **It is told once that it has the focus,** when its window would open, as a real one is. After that a flow plays the focus over
  the dev socket. Secure input stays off, as it goes by what the system says and not by that.
- **A frame that was built whole counts as shown,** though nobody can see it. "What a shown frame allows" below says what follows.
- **It refuses to start** without the dev socket, as nothing could reach it, and without an `OSO_STATE_DIR` that is an absolute
  path and, links followed, neither the default state directory nor a place in it. So it never works on the person's own sessions.

### What a release build must not have

- **All of it is behind `#[cfg(feature = "dev")]`,** in `oso-platform` and in `oso`. A release build has no field, constant or
  parameter for it.
- **`just release-safety` looks for two markers:** the variable's name, and the log text of the branch that counts a frame as
  shown, `oso-dev-frame-not-shown`. The name alone would not prove that the branch is gone.

### What a shown frame allows

These are all the uses of that fact in the app. The first four are the ones that protect the person.

| What | Where | In this mode |
|---|---|---|
| An agent's question takes an answer | `agent/questions.rs`, `agents_question_drawn` | after a frame built whole |
| A session's request, plan or question takes an answer on its own line or in its float | `permissions/answer/focus.rs`, `place_was_drawn` | the same |
| The rows of a request or plan in view count as read | `permissions/request/read.rs`, `looked` | the same |
| The rows of a session's questions in view count as read | `permissions/request/float.rs`, `look_again_at_questions` | the same |
| The first frame and a file's first screen are logged; a theme's font is looked for only after the first frame | `draw/around.rs`, `loads.rs`, `browser_update/theme_font.rs` | after the first frame built |
| What only a frame asks for: thumbnails, marks that turn, a page's cover | `draw.rs`, `draw_frame` | after each frame built |
| When the next frame is drawn; frame times | `draw/presented.rs`, `dev/timing.rs` | unchanged: no frame was presented |
| The input method learns where the cursor is | `ime.rs`, `give_cursor_area` | unchanged: it does not |
| A device's next live frame is asked for | `device/frames.rs`, `ask_for_a_device_frame` | unchanged |

Wakes, toasts, sounds, notices, a session counted as seen and its recap do not ask whether a frame was shown. Those that ask
whether the person is there go by the focus, a prompt and the window's sight. A dev build plays no sound.

All other conditions for an answer stay: the waits, what lies over the rows, the focus, the prompt, and that every row was in view.
The composer's own keys for a request ask for their wait and not for a shown frame, as before (ADR 0308). `C-c y` there allows a
call only once its rows count as read. Secret buffers, refused screenshots, trust and the agent channel's rules do not change.

### The two runs

- **One job starts two test programs,** in a recipe of its own. Each runs its flows one at a time and has its own runtime
  folder; the one with no window has its own temporary folder too. The job fails if either fails.
- **A list in the repository names the flows that run hidden.** Every other flow, and every new one, runs with a real window. A
  test fails if the list names a flow that does not exist, as that would run nothing and look green.
- **A flow may be listed only if** it passes when oso has lost the focus and when its window is covered, and if it reads no pixels.
- **A run that is stopped early** leaves none of its programs behind: the recipe ends every one it started. A cancelled
  job signals only the step's own process, so in CI that process is the recipe's `just`.
- **Linux stays as it is.**

### The trial

Three CI runs on a branch, started by hand, at least one of them beside `just ci (macos)`. `main` calls the new recipe only if they
are green but for faults known on `main`, and if the run beside `just ci (macos)` is at least 10 minutes shorter than `main`'s.

The runs of 2026-12-31, beside `main`'s run of the day before:

| | Run 1 | Run 2 | Run 3 | `main` |
|---|---|---|---|---|
| Beside it on the Mac | nothing | `just ci`, then `release-safety` | nothing | `release-safety`, then `just ci` |
| The step with the flows | 22.8 min | 26.3 min | 22.7 min | 44.0 min |
| Flows passed | 915 of 916 | 916 of 916 | 915 of 916 | 912 of 913 |

- **The time is met:** run 2 was 17.7 minutes shorter. About 1.5 of them were a build that was already there.
- **"Green but for known faults" is not met to the letter.** The red of run 1, a flow of `flutter_simulator`, was a fault known on
  `main`. The red of run 3, a flow of `row_cursor`, was new: a race in the flow, which `main` had too. Both flows are mended. It is
  not known whether two programs at once make such races show more often.
- **A run before these three failed through the recipe:** its folders made a socket's path too long for macOS, and what it started
  ignored SIGINT. Both are mended.
- **Not tried:** that a cancelled job ends all it started was shown with stand-ins, not in a really cancelled job.

## Changes to accepted ADRs

Each passage stays as written. What holds now follows it.

- [ADR 0049](0049-end-to-end-test-harness.md), "**One test at a time** (`--test-threads=1`). Windows would otherwise cover one
  another and compete for the focus": each test program still runs one at a time. On the Mac a second program may run beside it if
  its oso shows no window.
- ADR 0049, "**Tests in parallel:** the suite is short, and windows would overlap on the author's Mac": the suite is no longer
  short. Windows still never overlap, as only one of the two programs shows any.
- [ADR 0166](0166-macos-ci-on-a-self-hosted-mac-and-fewer-jobs-per-pull-request.md), "e2e runs, which open windows, still run one at
  a time on one runner": holds for the jobs. The one job may run two programs, one of them without windows.

## Consequences

- The Mac's step with the flows takes about 23 to 26 minutes instead of 44.
- The Mac is busier meanwhile, so a race hidden in a flow may turn it red now and then.
- For the flows on the list, the Mac no longer proves that a real window opens and takes the keyboard, that frames reach the screen,
  or that nothing goes wrong as the focus really moves. Linux still runs them with real windows, but not on oso's own window layer
  for macOS.
- The list needs care: a flow on it that comes to depend on the window may pass without proving that.
- A dev build can take an answer to a question that nobody saw. That is why the mode is compiled out of a release, and why it refuses
  the person's own state.
- `testing.md` and `ci-runner.md` describe the mode, the list and the two programs.

## Alternatives considered

- **Two real windows that lie apart:** about as fast, and every flow keeps a real window. But each start takes the focus from the
  other run, so the flows that need it must be found and kept apart by hand.
- **Two real windows as they open today, with the failing flows run alone:** about 187 flows would run alone, and which ones fail
  depends on when a window is covered.
- **Only `OSO_DEV_NO_ACTIVATE`:** the window shows and can be covered.
- **A second login or a second Mac:** both runs keep a real window. It needs another session at the console, or another machine, to
  set up and keep.
- **A higher time limit:** the flows would take as long as before, and the limit was meant to stop a run that hangs.
