# 0274. A store of rows shown before

- Status: Accepted (the author, 2026-12-11, through the orchestrator)
- Date: 2026-12-11

## Context

Each pane caches its shaped rows by logical line and start column
([ADR 0040](0040-buffers-loading-motion-and-scrolling.md),
[ADR 0104](0104-soft-wrap-drawn-in-view-rows.md)). The cache lets rows go in three ways:

- Past six screens' worth of rows, it keeps only the rows near the view, a screen either side.
- When the pane shows another buffer, it drops every row ("Switching buffers or fonts drops the
  cache", ADR 0040).
- When the pane leaves the frame, its cache goes with it.

So text the screen has already shown is shaped again when it comes back: paging back through a
file, switching back to a buffer, or a float that closes and opens again. Shaping CJK text
through a fallback font is the costly case. The frame counts of `take-timings`' `frame_work`
show it: paging back through 6000 lines of ideographs shapes 34 rows a page, as many as the first
pass, while it rasterizes no glyph.

## Decision

- **A store behind the panes' caches.** One store, shared by every pane and peek, keeps rows by
  what the shaper and the placer were given: the text, each cluster's column, cells and face,
  where the row is cut into pieces, its font styles, its marks drawn as images, and whether it is
  a scaled line's. A row's glyphs depend on nothing else but the font, so a row of the same input
  has the same glyphs wherever it came from.
- **What goes in.** A buffer's view row, when its pane's cache lets it go: evicted past the rows
  kept near the view, dropped because the pane shows another buffer or something else, or
  because the pane left the frame. Rows of text that is no buffer's and terminal grid rows stay
  out: a terminal's flood of output would only churn it.
- **What comes out.** A view row about to be shaped is looked for first. The store finds
  candidates by a hash of the text, the pieces and the scale, and takes a row only if all of its
  input is equal, so no hash collision can show another row's glyphs. A row found leaves the
  store for the pane's cache, and its clusters, boxes and looks are read as for any row.
- **Secrets.** A buffer that may hold secrets ([ADR 0028](0028-secrets-handling.md),
  `Buffer::is_secret`) puts nothing in and takes nothing out. The pane says so with
  `TextView::secret`. The previews of a file's lines behind a prompt and of `M-y`'s entry, whose
  source may hold secrets, always say so.
- **The budget.** The store keeps at most 16 MiB of rows, by the bytes each holds, and lets go
  of the rows put in longest ago first. As a row found leaves the store, that is the row least
  recently used. 16 MiB is about 4,000 rows of 60 ideographs.
- **Invalidation.** A change of font, scale or text system empties it, as it empties the panes'
  caches.
- **Counts.** `frame_work` gains the rows taken from the store, as `FrameTimes::rows_restored`,
  and the perf bench's `cjk_page` reports them.

## Changes to accepted ADRs

- [ADR 0040](0040-buffers-loading-motion-and-scrolling.md), "Rendering buffer text": "Switching
  buffers or fonts drops the cache, and rows far from the view are evicted." Now: switching
  buffers moves the old buffer's rows to the store unless it may hold secrets, rows far from the
  view are evicted to it on the same terms, and a font change drops both.

## Consequences

- Paging back, switching back to a buffer and reopening a float shape nothing their rows already
  had. The rows are still read from the display model each time; only shaping and placing are
  saved. Text never shown costs what it did.
- Up to 16 MiB more memory, and a hash and a move per row let go. A row's text outlives its
  buffer in the store until it is pushed out or the font changes: memory only, never written,
  and never a secret buffer's.
- Public API: `TextView::secret` and `FrameTimes::rows_restored` in `oso-render`.

## Alternatives considered

- **A larger per-pane cache:** keeps more rows near each pane's view, but nothing across buffer
  switches or panes, and a budget per pane is harder to bound in all.
- **Keying the store by a hash alone:** cheaper, but a collision would draw another row's glyphs.
- **Caching shaped pieces rather than rows:** the pieces cache (ADR 0068) does this for short
  pieces; a long row of one piece is the costly case, and placing it would still be redone.
