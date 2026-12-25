# 0258. Frames paced by the display

- Status: Accepted, amended by 0262; "A key's frame does not wait behind another's, as
  amended" (2026-12-11); "A motion's frames, as amended" (2026-12-24)
- Date: 2026-12-10

## Context

Frames are drawn on demand ([ADR 0063](0063-modeline-echo-area-and-internal-buffers.md)): a
redraw request is a flag, drained once before the loop waits
([ADR 0070](0070-windowing-and-input-without-winit.md), [ADR 0086](0086-frames-during-a-live-resize.md)).
The surface presents with `Fifo` and a frame latency of 2, which gives three drawables
([ADR 0124](0124-three-drawables.md)). Nothing limits how often frames are drawn, and
`Renderer::render` shapes, rasterizes and uploads a frame before it acquires the drawable it
draws into.

Key-to-present latency was measured on the Mac mini (Apple M2, a 4K display at 2x, 60 Hz,
so a 16.7 ms budget), release build with `dev`, keys over the dev socket, with local timers
for each stage:

- When the display keeps up, typing takes 2.5 ms at p50 and 4.6 ms at p99. The renderer's
  CPU work is 1.5 to 4 ms a frame.
- Every key over 16.7 ms outside CJK paging came from back-pressure. When frames are asked
  for at the display's rate or faster (`C-n` or `C-v` held at 60 a second; a terminal
  flooding output, as `yes` does), the UI thread waits 13 to 16 ms a frame in
  `Surface::get_current_texture`. Keys wait up to 16 ms to be handled, then their own frame
  waits for the next refresh: 21 to 34 ms key-to-present (p50 19.5 to 25.8, p99 about 33).
- With the flood alone, 9 panes, the UI thread is busy 99.8% of the time: about 16.3 ms a
  frame in the wait and 0.4 ms of work.
- A frame latency of 1 instead of 2 changed nothing measurable.
- Since a frame is prepared before the wait, what it shows is a refresh old when it shows.

The wait is the queue of drawables backing up: frames are presented faster than `Fifo` shows
them, two queue, and the third acquire waits for the display. Under `Fifo` a frame queued
behind another cannot show sooner, so drawing it early gains nothing and costs the UI thread.

## Decision

The author accepted this on 2026-12-10, through the coordinator, with the display link's two
feature flags, a flood p99 of about 18 ms as the target, and `just perf`'s thresholds left as
they are until the author has seen the numbers.

### At most one frame a refresh

- **A frame is drawn at once when none was presented since the display's last refresh.**
  Otherwise the request stays a flag, and the frame is drawn at the next refresh, from the
  state at that moment. A frame presented in a refresh is shown at the next one, so at most
  one frame waits in the queue, and acquiring a drawable does not wait.
- **Everything asked for until then goes into that one frame**: keys, the mouse, terminal
  snapshots, workers' results, loads, statuses. Requests are already one flag; nothing new
  is queued. A terminal still gives at most one snapshot a frame
  ([ADR 0120](0120-the-terminal.md)), so a flooding terminal is drawn at the display's rate.
- **The UI thread never waits for the display.** While a frame is owed, the loop waits for
  input or the next refresh, whichever comes first, and handles input at once.
- **A key's frame does not wait behind a frame that was not a key's**, as amended below.
- The rule is one small state machine, `FrameGate`: `presented()`, `refreshed()`, `key()`,
  `configured()`, `may_draw()`, and the deadline of a safety wake. It is pure state with unit tests, in
  `oso-platform`'s window module, used by both window layers.

### Where the refresh comes from

| Layer | Platforms | Refresh signal |
|---|---|---|
| oso's own (AppKit) | macOS 14 and later | A `CADisplayLink` from the view (`NSView displayLinkWithTarget:selector:`), on the main run loop. It follows the window to another display, and its rate (120 Hz on ProMotion). |
| oso's own (AppKit) | macOS 11 to 13 | The frame clock below, at `NSScreen.maximumFramesPerSecond`. |
| winit | Windows (DX12), Linux (Vulkan) | The frame clock below, at the monitor's `refresh_rate_millihertz`, 60 Hz when unknown. |

- **The frame clock** is a timer: a refresh is due one refresh interval after the last
  present, and the loop waits with `WaitUntil` (winit) or `wake_at` (AppKit) for it only
  while a frame is owed. It is not in phase with the display. It is used where wgpu offers no
  present feedback: wgpu 29 keeps the `MTLDrawable` private, and does not expose DXGI's
  frame-latency waitable object or Vulkan's present wait. These are tier 2 platforms
  ([ADR 0003](0003-platform-tiers.md)).
- **No idle CPU.** The display link is paused while no frame is owed, and unpaused by a
  present, until the next refresh reopens the gate. One wake a frame drawn, none while idle.
- **A safety wake**: if no refresh comes within two intervals of a present (a paused display,
  a display link that stops while the window is hidden), the gate opens anyway. A frame owed
  is never lost.

### The frame is built after its drawable

- `Renderer::render` is split: the drawable is acquired first, then the frame is built and
  presented. The app takes terminal snapshots, polls loads and assembles panes after the
  acquire, so a frame shows the newest state.
- A frame the surface cannot take (occluded, outdated, lost, a timeout) is not built at all:
  no shaping or rasterizing for a skipped frame. Recovery and the retry limit are as before.

### What stays

- `Fifo` and a frame latency of 2 ([ADR 0124](0124-three-drawables.md)). The third drawable
  is headroom for a frame whose GPU work runs past the refresh, or a compositor that holds a
  drawable late; with the gate, the UI thread waits for it only then.
- `ControlFlow::Wait` and frames on demand.
- **Live resize** ([ADR 0086](0086-frames-during-a-live-resize.md)): each step is drawn at
  once, inside its transaction, outside the gate. It counts as a present.
- **Translucency** ([ADR 0257](0257-a-translucent-background-while-unfocused.md)): focus still
  makes the window, the surface and the clear opaque before the next frame. Configuring the
  surface again opens the gate, as wgpu waits for the queue.
- **Occlusion** ([ADR 0070](0070-windowing-and-input-without-winit.md)): a skipped frame is
  owed until the window shows, looked at every 150 ms, as before.
- **Captures and dev or e2e waits**: a capture draws offscreen from the editor's state and
  does not pass the gate. A wait for a frame waits for a present, which comes at the latest
  one refresh later.

### A key's frame does not wait behind another's, as amended

Amended on 2026-12-11, by the author's choice, put through the coordinator, after the first
measurements of the gate as decided above.

- **A key's frame is drawn at once when the frame that shut the gate was not a key's**: a
  worker's match, highlighting, a language server's result, a load's or a terminal's frame.
  A key here is the typing that asks for a frame: a key, typed text or the input method,
  from the person or the dev socket; the mouse and scrolling are not.
- **That frame takes the next refresh's turn**: the gate it went through stays shut for one
  refresh more, so the next frame, a key's or not, waits for two refreshes (signalled), or
  one interval after itself (frame clock). Frames still come at most one a refresh on
  average on a display that signals, so a flood with typing cannot fill the drawable queue
  again.
- **On the frame clock the interval starts again from the key's frame**: the clock has no
  refresh to borrow, and counting two intervals from the frame before the key left a
  worker's frame for that key owed for up to two intervals, so the next key waited behind
  it. On Linux CI (Xvfb, lavapipe) that put 4 to 7 ms on `file_prompt_type_p99_ms`,
  `syntax_type_p99_ms` and the language server's typing at p99, with keys every 25 to
  41 ms; a model of the gate gives 7.0 ms at p99, and 0.5 with the interval started again.
  The cost: a flood with typing on the frame clock draws about one frame more for each key
  (59 to 73 a second in the model, at about 30 keys a second). On a display, `Fifo`
  absorbs one queued frame, and ADR 0262's drain and the back-off below catch a backlog.
- **Keys after keys pace as before**: a frame that showed a key shuts the gate for the next
  key, and for a worker's frame after it.
- **A key's early frame that waited for its drawable stops early key frames for a second**:
  no drawable was free, so drawing early cannot show sooner and only blocks the UI thread.
  On the Mac mini this happens when every drawable is still in use at each refresh; keys
  then pace as before until the second is up.
- The cost: a worker's frame that comes after a key's early frame shows one refresh later.
  Output can so be drawn at a key's moment instead of at the next refresh; no frame is lost,
  as the key's frame shows everything up to then, and frames still come one a refresh.
- A key's early frame whose drawable kept it waiting drains the queue as any other does
  ([ADR 0262](0262-a-frame-queued-past-its-refresh-is-drained.md)).

Why: as decided above, a key after a worker's frame waited for the next refresh, and on the
frame clock for a whole interval after the present. On the Mac mini (60 Hz, display link)
that only moved a wait that was in the queue: `C-x C-f`'s key-to-screen p99 stayed at 41.7
against 42.3 ms, measured through the drawable's `presentedTime`, while its key-to-present
p99 went from 3.5-4.3 to 6.1-8.6 ms over 6 runs each, past `compare.rs`'s gate. On the
runners it failed more: on Linux (llvmpipe, frame clock) `file_prompt_type_p99_ms` went from
2.44 to 19.67 ms, `syntax_type_p99_ms` from 1.33 to 17.02 and `open_first_screen_ms` from
7.31 to 21.88; on the macOS runner `syntax_type_p99_ms` went from 2.77 to 11.03. With no
display to queue behind, those waits may be latency a person sees.

Measured with this on the Mac mini: `C-x C-f`'s key-to-present p99 is 4.6 ms (4.1 before
pacing), and its key-to-screen is unchanged. Typing during a flood is 5.7 to 9.8 ms at p99,
against 17 to 19.5 with keys paced; where every drawable was in use it backed off to 18.9,
with 10 blocked acquires in 10 seconds instead of 189. `just perf`'s gates all pass, with
their thresholds unchanged. `review_refresh_ms` (ungated, one sample a run) went from 1.6 to
12.7 and from 1.4 to 6.4 ms: the cost above, as the refresh key's early frame shows nothing
new and the refreshed review then waits for the refresh it took.

### A motion's frames, as amended

Amended on 2026-12-24, by the author's choice from the measurements below, for the short motion
of floats and toasts ([ADR 0299](0299-one-float-style-with-motion.md)).

- **A frame that only moves a float on is drawn at every second refresh:** one refresh after
  the gate opens for other frames. After a key's early frame, which took the next refresh's
  turn, it so waits for three refreshes.
- **No other frame is slowed.** A motion asks for its next frame apart from other requests
  (`FrameGate::motion`, `Window::motion_frame`). A key's frame, a terminal's output, a spinner
  or a worker's result is drawn when it was before, and shows the motion as far as it is by
  then. The motion's next frame then counts from that one.
- **The display link runs until the motion's frame is due,** one refresh longer than for other
  frames, and rests once nothing moves. If no refresh comes, the frame is due after three
  intervals; on the frame clock, after two.

Why: a motion presents a frame at every refresh, so a key's early frame sometimes found no free
drawable and waited for one. That starts the back-off above, and the keys of the next second
wait at the gate, behind the motion's frames. Typing into `M-x` as it opens, key to present at
p99, on a MacBook driving a display at 100 Hz, with little else running; the median of 5 runs,
and the worst run:

| Rule | Median | Worst |
|---|---|---|
| No motion | 2.4 ms | 2.5 ms |
| A motion's frame at every refresh | 11.0 ms | 11.7 ms |
| **At every second refresh** | 2.4 ms | 2.4 ms |
| At every refresh, and one refresh more after a key's early frame | 2.9 ms | 8.3 ms |
| The first key ends the motion | 7.1 ms | 9.7 ms |
| Paced by the app with a timer, only after a key | 7.9 ms | 10.5 ms |
| At every second refresh, only after a key | 17.8 ms | 19.3 ms |

The budget is 8 ms. The rule measured slowed every frame that no key asked for, and waited for
two refreshes after a key's early frame, not three. As decided here and built, it was measured
again on 2026-12-25, on the same display, against main without motion: a median of 2.4 ms and a
worst run of 2.5 ms, main's the same. One `M-x` presented 7 frames, once in ten 8, main's 1.
60 and 120 Hz are not measured.

## Changes to accepted ADRs

- ADR 0070's "a redraw request is a flag, drained once before the loop waits", as ADR 0086
  amends it: it is drained before the loop waits only when the frame gate is open, and
  otherwise at the next refresh. Live resize steps are unchanged.
- ADR 0124's consequence "When frames come faster than the display shows them for a while,
  up to two can queue instead of one" no longer holds: at most one queues. Its decision
  (`Fifo`, frame latency 2) stands.
- `docs/dev/architecture.md`, "GPU rendering", says the above.

## Consequences

- Expected, from the measured stages: keys held at 60 a second and typing during a terminal
  flood go from 21 to 34 ms key-to-present to the time left until the next refresh plus the
  frame's work. A key that finds the gate open (60/s repeat alone, mostly) takes 2.5 to 5 ms;
  one that finds it closed (the flood, mostly) waits for the refresh: about 9 to 11 ms at
  p50 and under 19 ms at p99 at 60 Hz. What shows is newer by one to two refreshes.
- Typing that leaves a refresh between keys finds the gate open, so it is unchanged.
- The UI thread is idle between refreshes during a flood, instead of 99.8% busy.
- Key-to-present now counts a wait that used to sit in the swapchain, uncounted. A key that
  draws twice (its frame, then a worker's result, ADR 0124's `C-x C-f` case) saw its next
  key's present come later, though it showed no later; as amended, that key draws at once.
  `just perf`'s `file_prompt_type_p99_ms` and `C-x o` may move; their thresholds are the
  author's (`compare.rs`). Measuring when frames show is still ADR 0025's follow-up.
- A frame's own time counts its wait for a drawable, which pacing moves to the refresh:
  `sessions_printing_frame_p99_ms` (ungated) went from about 2 to 7 ms on the Mac mini, the
  same with keys paced or not; the sessions still print one frame a refresh.
- On the frame clock, a timer out of phase with the display can let two frames queue for a
  moment; the third drawable absorbs it. Windows and Linux are checked in CI only.
- A display link adds two feature flags to crates already in the tree (`objc2-quartz-core`'s
  `CADisplayLink`, `objc2-foundation`'s `NSRunLoop`); no new crate. It is the author's
  approval.
- `Renderer`'s public API changes (acquire, then draw): the public API snapshot of
  `oso-render` changes, and `FrameGate` is a new public type in `oso-platform`.

## Alternatives considered

- **Present feedback** (`MTLDrawable addPresentedHandler`): the exact time a frame shows,
  but wgpu keeps the drawable private, so it needs a patched copy of `wgpu-hal`
  in `patches/` ([ADR 0157](0157-highlighting-html-css-json-and-yaml.md)) for one call.
- **`CVDisplayLink`** on every macOS: deprecated since macOS 15, runs on its own thread and
  needs a new crate (`objc2-core-video`).
- **`Mailbox`**: replaces a queued frame instead of waiting, but is not offered on every
  backend, and draws frames that never show.
- **A frame latency of 1**: measured, changed nothing.
- **Drawing frames from output late in the refresh** (terminal output, workers' results), so
  a key that comes mid-refresh finds the gate open: lower p99 during a flood, but needs a
  prediction of the frame's cost and of the next refresh. Not needed for the target; it can
  follow if the flood's p99 matters.
- **A render thread**: deferred, not rejected. The measurements show little to gain over
  pacing, since the UI thread's own work is 1.5 to 4 ms a frame; its cost is the
  synchronisation between the threads. It is considered again once pacing has landed and is
  measured again, if ordinary editing still goes over the frame budget, or input still stalls
  16 ms or more. Both are measured on the display oso is used on, not on a 120 Hz panel: at
  100 Hz, a budget of 10 ms (the author's choice, 2026-12-11).
