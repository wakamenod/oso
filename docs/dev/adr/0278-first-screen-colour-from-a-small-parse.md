# 0278. The first screen's colour from a small parse

- Status: Accepted (the author, 2026-12-11, through the orchestrator: the plan, and "stay plain
  when an error remains after widening")
- Date: 2026-12-12

## Context

[ADR 0111](0111-tree-sitter-highlighting.md) highlights a buffer only from its tree. After a
parse from nothing, the worker paints nothing until the whole first parse is done: 545 ms for
2 MiB of Markdown in ADR 0111's step 1, and still 240–280 ms to the first coloured screen in
the worker's 20 ms slices today (below). This applies to every first parse, not only to a load:

- **Opening a file.** The loader's first snapshot (its first 64 KiB read) is parsed and
  coloured early, as ADR 0111 says. But the complete snapshot replaces the text, which drops the
  highlights and the splice log (`Buffer::apply_load`), and the worker starts again from
  nothing. So the screen goes plain again until the whole parse lands, or stays plain from the
  start if the load finished first.
- **A mode set again, a reload, a restart's restored buffers:** each is a parse from nothing,
  and a restored window may show the middle of the file.

Another editor's design (read as a survey's summary only) parses the range a window shows on
its own while the whole first parse runs, colours from that, and puts the colours right when
the whole tree lands.

## Decision

While a document has no tree, the worker colours the shown text from a small tree of the range
around it. The whole parse goes on as before, and paints over it.

- **When.** Only during a parse from nothing (no tree yet). In a slice where some shown range
  has not been tried, the whole parse gets the slice less 10 ms. If it finishes, nothing more
  is needed. If not, the small parse takes what is left. A text that parses in one slice never
  makes a small parse.
- **Where.** On the worker, in `Document::highlight` (`document/first_screen.rs`, new). The UI
  thread's work is unchanged: it gets one more report, an O(1) snapshot, and one more frame.
- **The range.** It starts at the first line at most 16 KiB above the shown text that starts a
  block: no indent, not blank, after a blank line or at the text's start. If no line qualifies,
  it starts at the shown text's own line. It ends at the line end at least 4 KiB below the
  shown text. At most 64 KiB of one shown range is painted. The range is parsed with the second
  parser that nested text of the same grammar uses (`set_included_ranges`), so byte offsets stay
  the buffer's, and the existing highlighting runs on the small tree unchanged: pieces, Markdown's
  inline grammar, fenced code, HTML's embedded code.
- **Bounds.** Each small parse has at most 10 ms, inside the slice's deadline. A parse that runs
  out of time is dropped, not resumed, and its range is tried again in a later slice. A document
  tries at most 8 times, so scrolling during a first parse adds at most about 8 × 10 ms of
  parsing to it. A small parse covers at most about 16 + 64 + 4 KiB, 64 + 64 + 4 KiB once
  widened, and its tree is freed as soon as the shown lines are painted. Its time counts toward
  the 2 s highlighting limit.
- **Never a wrong colour, where it can tell.**
  - An error or a missing node of the small tree that meets the shown text means the range
    probably started in the wrong place. It is widened once, to start up to 64 KiB above. If the
    error is still there, the shown text stays plain until the whole parse (the author's choice:
    "never wrong beats early").
  - An error that runs to the range's last line is the cut's, not the start's: constructs open
    at the cut are cut short, such as the one object a JSON file often is. It does not count.
    But the captures of the nodes right in it are dropped, as what a node is often depends on
    its parent (a key on its pair), and the cut broke that parent.
  - Markdown never has errors, so a range there never starts inside fenced code. One pass over
    the text above the range finds whether a fence is open there (backticks or tildes, as
    CommonMark closes them). If one is, the range starts at the fence, or the text stays plain
    if the fence opened more than the range's reach above the shown text.
- **Accepted risk.** Text that parses cleanly but means something else in the whole text, such
  as code inside a block comment or a raw string that opened above the range, can be coloured as
  code until the whole parse lands. That is bounded by the first parse's time, 5 s at most, under
  1 s measured. The colours never outlive it: after a parse from nothing everything is still to
  highlight, the shown text first, so the whole tree paints over each small tree's runs.
- **Reports.** The worker reports a paused slice once the shown text is highlighted from the
  whole tree, as before, or once a small tree has coloured it (`Document::shows_first_screen`).
  The rate (at most one every 50 ms) and the `done` rule are unchanged.
- **No public API change.** Every new item in oso-syntax is private or `pub(crate)`.

## Changes to accepted ADRs

Each passage stays in ADR 0111 as written; what holds now follows it. ADR 0111's status gains
`amended by 0278`.

- ADR 0111, "Highlighting and the highlight map": "The worker highlights ranges, not the whole
  buffer each time. After a parse, it runs the highlight query…": before the first parse is
  done, the shown ranges may also be highlighted from a small tree, as above, and that colour
  is replaced once the parse is done.
- ADR 0111, "Where parsing runs", **While a file is loading**: the first snapshot's colour is
  still dropped when the complete snapshot comes, but the complete text's first screen is
  coloured from a small tree within a slice or two, not after its whole parse.
- ADR 0111, step 4a as built, **Reports**: "They go only when the highlights changed: at the end,
  when the shown ranges are done, and at most every 50 ms after that": also when a small tree
  coloured the shown ranges, at the same rate.

## Consequences

- **The first coloured screen** of a large file arrives within one or two slices. Measured with
  `cargo run --release -p oso-syntax --example syntax_perf` (its new "first screen" line: a new
  document in 20 ms slices, the top screen and one in the middle shown, three runs each,
  interleaved with a build from before the change, on the author's Mac under load):

  | 2 MiB of | Before | After, top | After, middle | Whole text highlighted |
  |---|---|---|---|---|
  | Markdown (oso's docs) | 240–280 ms | 12 ms | 14–15 ms | unchanged, 0.8–0.9 s |
  | Rust (oso-core) | 140–160 ms | 21–22 ms | 23–24 ms | unchanged, 0.27–0.3 s |
  | JSON (grammar files) | 60 ms | 10 ms | 52–73 ms (stays plain) | unchanged, 0.09–0.1 s |

  No byte was coloured otherwise than the whole parse colours it. In JSON at the top, 7 bytes
  (one key right in the cut's error) stayed plain until the whole parse. In the middle of a JSON
  file no line starts a block, so the range starts inside an object, the tree holds errors, and
  the screen waits for the whole parse, which is short for JSON. Rust takes two slices because
  the first one compiles its queries.
- **The cost:** a parse from nothing ends up to one slice later, as its first slice gives
  10 ms to the small parse, and a try that gives up costs the same. The whole text's time to
  highlighted did not change measurably.
- **Tests** (`document/first_screen_tests.rs`, `worker/tests.rs`):
  - Rust, Markdown and JSON, at the top and in the middle, are coloured early, and never
    otherwise than at the end;
  - a screen inside fenced code under the fence's cap is coloured as code, and one inside a
    fence past the cap, or opened too far above, stays plain;
  - a screen inside a block comment opened above is never coloured as code;
  - late tries are tried again, within the bound, and none is made once a tree exists, nor for
    Org;
  - an edit after the first screen is followed;
  - the first screen is reported before the whole parse ends;
  - a property test checks, for random Rust and Markdown and any screen, that the whole parse
    leaves a fresh document's highlights and that nothing was coloured otherwise.

  Turning off the fence scan, the error check or the dropped captures each makes a test fail.
- **The app benchmark** gains a phase, `first_colour` (`--only first_colour`), report only. It
  opens 2 MiB of Markdown, Rust and JSON in a window that is already up, and gives the time
  from the load's start to the first complete frame that shows colour, once the whole file has
  loaded (`load.first_colour_us`, a dev timing, which skips buffers that may hold secrets, as
  ADR 0078 says). Measured with `perf run --only first_colour` on a release build, on the
  author's Mac with a load average of 20–24 from other builds. Each figure is the median of 5
  opens; there were two pairs, the before build being main with only the timing added:

  | 2 MiB of | Before | After |
  |---|---|---|
  | Markdown | 323 ms, 283 ms | 35 ms, 61 ms |
  | Rust | 146 ms, 140 ms | 23 ms, 25 ms |
  | JSON | 108 ms, 151 ms | 25 ms, 26 ms |
- **Later, not now:** colour for files over 2 MiB, which have no tree at all, and keeping the
  first snapshot's colour through the load's end.

## Alternatives considered

- **Parsing the shown range before the whole parse, in the same slice, every slice until the
  tree lands:** it repeats the same work every slice. One try per shown range, tried again only
  when late, does the job.
- **Painting through errors:** it is early, but wrong where the range started inside a comment,
  a string or an object. The author chose plain.
- **A cheap regex or token pass instead of a parse (stopgap colours):** it gives no structure,
  differs from the tree's colours in many places, and needs a second set of rules per language.
- **Keeping the first snapshot's highlights when the load completes:** this helps only opening
  from the top, and only when the first snapshot was parsed before the load ended. A small parse
  serves every parse from nothing.
