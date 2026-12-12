# 0282. A time budget for new glyphs

- Status: Accepted (the author, 2026-12-12, through the orchestrator)
- Date: 2026-12-12

## Context

A frame rasterizes at most 64 new glyphs and asks for another frame for the rest
([ADR 0040](0040-buffers-loading-motion-and-scrolling.md)). A glyph takes about 22 µs on the
Mac mini M2, so the cap holds a frame's rasterizing to about 1.4 ms, far below the 10 ms of the
author's 100 Hz display.

The render-thread re-measurement on main 1500e549f (2026-12-12) found that the cap is what
leaves holes after a restart. A new process starts with an empty atlas, so its first screens
need every glyph they show. A 3440 px window of CJK text took 41 frames and 673 ms to fill, with
frames that had time to spare.

ADR 0040 turned down a time budget because it "makes frames depend on timing and tests flaky".

## Decision

- **A floor, then a time.** A frame rasterizes 64 new glyphs whatever the time, as before. Past
  those, it rasterizes more until 5 ms after its drawing started (after the drawable is
  acquired). Then it stops and asks for another frame, as before.
- **Shaping counts.** The time runs from the start of the frame's work, so a frame already slow
  from shaping gets only the floor, and rasterizes no less than it did before.
- **The clock is read only past the floor**, once per new glyph: tens of nanoseconds against
  about 22 µs to rasterize the glyph. A glyph already in the atlas reads no clock.
- **Tests keep a count.** Tests build frames with a budget of a fixed count, so no test depends
  on timing. A capture still rasterizes everything.
- **No larger budget while idle** for now. The renderer does not know whether input is
  waiting. Add one only if a fill is still visible.

## Changes to accepted ADRs

- [ADR 0040](0040-buffers-loading-motion-and-scrolling.md), "A frame rasterizes at most 64 new
  glyphs, and requests another frame for the rest." Now: at least 64, and more until 5 ms after
  the frame started. Its alternative "A time budget for rasterizing" is taken, with the floor
  and the count in tests as the answer to its concerns.

## Consequences

- A screen of new glyphs fills in about three times fewer frames when the frame has nothing
  else to do: about 220 glyphs in a frame instead of 64.
- No frame rasterizes fewer glyphs than before, and a frame stops starting new glyphs once 5 ms
  of its work has passed. The worst frame is as before: slow shaping plus 64 glyphs.
- How many glyphs a frame takes now depends on the machine. Only the floor is the same
  everywhere.

## Alternatives considered

- **A larger count:** simple, but a count can't follow glyph cost. Large color emoji or a
  slower machine would overrun the frame.
- **A budget of rasterizing time alone,** not counting shaping: rasterizing would keep its
  5 ms on a frame already slow from shaping new rows, making the slowest frames slower.
- **No floor:** a frame slow from shaping would rasterize nothing, and text would stay empty
  while paging through new CJK text.
