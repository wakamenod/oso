# 0258. Frames paced by the display

- Status: Accepted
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
- The rule is one small state machine, `FrameGate`: `presented()`, `refreshed()`,
  `may_draw()`, and the deadline of a safety wake. It is pure state with unit tests, in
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
  draws twice (its frame, then a worker's result, ADR 0124's `C-x C-f` case) can see its
  next key's present come later, though it shows no later. `just perf`'s
  `file_prompt_type_p99_ms` and `C-x o` may move; their thresholds are the author's
  (`compare.rs`). Measuring when frames show is still ADR 0025's follow-up.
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
  measured again, if on a 120 Hz display ordinary editing still goes over the frame budget
  (8.3 ms), or input still stalls 16 ms or more.
