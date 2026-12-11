# 0262. A frame queued past its refresh is drained

- Status: Accepted
- Date: 2026-12-11

## Context

[ADR 0258](0258-frames-paced-by-the-display.md) draws a frame at once when none was presented
since the display's last refresh, and otherwise at the next refresh. A frame presented in a
refresh is meant to show at the next one, so that at most one frame waits in the queue and
acquiring a drawable does not wait.

That holds only while every frame makes its refresh. Measured on a MacBook (Apple silicon)
driving a 3440x1440 display at 100 Hz, release build with `dev`, with the display link of
ADR 0258 (the render-timing probe, 9 panes, a terminal flooding output while keys are typed):

- In runs of up to 207 frames, the acquire waited about 4.5 ms every frame: 646 of 1000
  frames waited over 3 ms, and 980 of 1024 with wide panes. With the flood alone, wide
  panes kept the UI thread 65.5% busy.
- Each run began when a frame missed its refresh, which leaves one frame more in the queue
  than the rule allows. With one frame drawn a refresh and one shown, the queue stays that
  deep. A run ended only when a refresh happened to be skipped.
- Typing during the flood took 11.6 ms at p50 and 24.5 ms at p99 key-to-present (14.9 and
  23.6 with wide panes), and 64 and 115 of 300 keys took over 16.7 ms.

The Mac mini at 60 Hz showed the same state, more mildly: with a flood alone, the acquire
waited 0.8 to 1.9 ms a frame in some processes and 0.01 ms in others. Once a key's frame was
drawn early (ADR 0258, as amended on 2026-12-11), that state filled the queue, and the
acquire blocked the UI thread 10.5 ms at p50 and 16.6 ms at p99 while typing during a flood.
wgpu does not say when a frame was shown (ADR 0258's Alternatives), but the acquire's own
wait does say the queue was full.

## Decision

The author accepted this on 2026-12-11, through the coordinator, with the measurements
below. It lands with ADR 0258's amendment on a key's frame, in the same pull request.

- **A frame whose acquire waited a quarter of a refresh or more waits one refresh more**:
  the gate stays shut for two refreshes after its present instead of one. That skips one
  refresh, which drains the frame queued past its refresh. A shorter wait is ordinary, as
  on the Mac mini (under 2 ms at p99 at 60 Hz), and changes nothing.
- **Whoever drew**: a key's frame drawn early (ADR 0258, as amended) goes through the same
  drain. On a display that signals it has already taken the next refresh's turn, so after
  such a wait it waits for three refreshes: one refresh more than it would have, as for any
  other frame. On the frame clock its interval starts again from it, so it waits two.
- On the frame clock the gate opens two intervals after such a present; the safety wake of a
  display link comes one interval after that, as before.
- Configuring the surface again still opens the gate at once, whatever was owed: it waits
  for the GPU's queue.
- The renderer says how long the last presented frame's acquire waited
  (`RenderState::last_acquire_wait`), and the app passes it with the present
  (`Window::frame_presented`). `FrameGate::presented` takes it, and `FrameGate::configured`
  opens the gate for a configured surface, apart from `refreshed`.

## Changes to accepted ADRs

- ADR 0258, "At most one frame a refresh": "A frame is drawn at once when none was presented
  since the display's last refresh" holds, except that after a present whose acquire waited a
  quarter of a refresh or more, it takes one refresh more.
- ADR 0258, "The rule is one small state machine, `FrameGate`: `presented()`, `refreshed()`,
  `may_draw()`, and the deadline of a safety wake": `presented()` takes the acquire's wait,
  and `configured()` is added.

## Consequences

Measured as above, the same session, ADR 0258 alone against with this:

| Case (100 Hz) | p50 / p95 / p99 ms | Keys over 16.7 ms | Frames waiting over 3 ms |
|---|---|---|---|
| Typing during a flood | 11.6 / 20.9 / 24.5 → 6.5 / 10.9 / 13.8 | 64 → 0 | 646 / 1000 → 19 / 1009 |
| The same, wide panes | 14.9 / 20.8 / 23.6 → 6.8 / 11.0 / 11.3 | 115 → 0 | 980 / 1024 → 2 / 1027 |
| 9-pane typing | 0.70 / 2.44 / 2.71 → 0.70 / 0.77 / 0.83 | 0 → 0 | |

- With wide panes and the flood alone, the UI thread is busy 8.4% instead of 65.5%, and the
  acquire waits 0.04 ms at p50 instead of 6.7.
- A refresh is skipped about once a hundred frames in a flood (97.3 frames a second at
  100 Hz instead of 100 with default panes); each skip is a frame that would otherwise have
  queued.
- A wait for another reason, such as the compositor holding a drawable late, also costs a
  refresh. At a quarter of a refresh, the Mac mini's ordinary waits stay under the line.
- The public API of `oso-render` (`last_acquire_wait`) and of `oso-platform`
  (`FrameGate::presented`, `FrameGate::configured`, `Window::frame_presented`) changes.

## Alternatives considered

- **Present feedback** (`MTLDrawable addPresentedHandler`), which says when a frame showed:
  as in ADR 0258, wgpu keeps the drawable private, and a patched `wgpu-hal` is needed.
- **A fixed skip, every N frames**: drains a queue that may not be there, and waits for one
  that builds between skips.
- **A frame latency of 3 (four drawables)**: more room to queue, not less; the wait moves
  but stays.
- **A lower threshold** (any wait over 1 ms): the Mac mini's ordinary waits reach 1.9 ms at
  p99 at 60 Hz, so it would skip refreshes with no queue to drain.
