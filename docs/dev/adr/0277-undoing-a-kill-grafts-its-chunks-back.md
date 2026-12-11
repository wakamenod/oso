# 0277. Undoing a kill grafts its chunks back

- Status: Accepted (the author, 2026-12-11, through the orchestrator: the plan, and deleting
  `rope.rs`'s size allowlist entry)
- Date: 2026-12-11

## Context

A kill keeps the text it removes as a rope slice, which shares its chunks with the rope it came
from, so a kill copies nothing ([ADR 0053](0053-edit-core.md)). Putting that text back copied it:
`Option<Rope>::replace_in` (`buffer/splice.rs`) made the slice a `String`, and `Rope::replace`
split the string into new chunks and measured each one again. A large splice that an undo puts
back in 1 MiB pieces ([ADR 0119](0119-undoing-large-steps-in-slices.md)) copied each piece into a
`String` in the same way. Undoing an 89 MB kill of a 100 MB buffer took about 50 ms on the UI
thread, and for a moment held the history's slice, the string and the new chunks: three copies.
Redoing a paste copied it back the same way. `open-questions.md` asked for the chunks to be
shared instead, and noted that `rope.rs` was at its size limit (775 lines).

Another editor's text store does this: it puts removed text back by splitting its tree and
joining the removed piece's own subtree in, and copies no bytes.

## Decision

- **`Rope::graft(range, text)`** replaces `range` with `text` and shares `text`'s chunks, which
  are `Arc<str>`, instead of copying them. It is `pub(crate)`: only undo and redo use it.
  - `text`'s first and last chunks go in as an ordinary edit, so the chunk rules of
    [ADR 0035](0035-sumtree-rope-and-cell-grid.md) hold at both seams: the edit takes in
    neighbors until its edges are grapheme cluster boundaries, and one smaller than half a chunk
    takes in a neighbor.
  - The whole chunks between them are joined into the tree at the seam, splitting the chunk the
    seam falls inside. O(log n) for the tree; the bytes are not touched.
  - The chunk boundaries in the two rebuilt ranges, both seams included, are checked again in
    the new context. If one is no longer a cluster boundary, for example a run of flags put after
    half a flag, so that every pair moves by one, the rope is put back as it was and `text` is
    copied. A change of context can move a boundary inside the shared chunks only through a
    seam, so checking the seams is enough, as far as the 8 chunks `Rope::replace` looks back.
  - A `text` under four chunks' bytes (`GRAFT_BYTES`) is copied: finding the chunks to share
    costs more than the copy.
  - The returned `RopeEdit` covers the shared chunks too, so display layers measure all of it, as
    before.
- **Undo and redo graft.** `Option<Rope>::replace_in` grafts, and a splice put back in pieces
  grafts each piece, a slice of the history's rope, instead of copying it into a `String`. A
  piece still holds about 1 MiB, since the display map measures what it puts back.
- **The history holds nothing new.** It keeps the slices it kept before. After an undo, the rope
  holds those chunks; there is no second copy. The kill ring already holds ropes (`kill.rs`)
  and is unchanged; a yank still copies its text in.
- **`rope.rs` is split, with no allowlist entry.** The work of `Rope::replace`, `graft` and the
  chunk splitting move to the private module `rope/edit.rs`. `insert`, `delete`, `push_str` and
  `replace` stay declared in `rope.rs`, so the public API and its snapshot are unchanged.
  `rope.rs` is under 600 lines, so its entry in `guardrails/size-allowlist.txt` is removed.

## Changes to accepted ADRs

- [ADR 0035](0035-sumtree-rope-and-cell-grid.md), "Rope": "An edit rebuilds the chunks it
  touches." A graft rebuilds only the chunks at its two seams, and the chunks between them are
  the inserted rope's own, shared with it.
- [ADR 0119](0119-undoing-large-steps-in-slices.md), Context: "putting it back copies it". It no
  longer copies the text; the display map still measures it. Question 1 (c)'s chunk sharing is
  built, on top of (a)'s slicing, which stays.

## Consequences

- Measured on the author's Mac, release builds, while other work loaded it (load average 5 to
  11), so each figure is the best or the median of several runs, before and after alternating:

  | Case | Before | After |
  |---|---:|---:|
  | `text_perf -- undo`, 89 MB killed of 100 MB, undone at once (best of 4 runs) | 48.2 ms | 31.0 ms |
  | the same in slices: p50, max, whole | 1.97, 2.53, 44.2 ms | 1.38, 1.73, 30.5 ms |
  | 25 undos of an 89 MB kill of mixed text, median (3 runs each) | 37.0 to 41.1 ms | 22.5 to 27.3 ms |
  | peak memory footprint of that run | 361 MB | 256 MB |

  Redoing a kill deletes, about 40 µs, as before. The other cases of `text_perf -- undo`, made
  of small splices that are still copied, moved only with the machine's load.
- What is left is the display map measuring the text again (`TabMap::sync` and the layers after
  it), O(n). Keeping display items with the undo group would make undoing a kill O(log n); it
  stays an open question.
- An undo no longer makes its own copies of the text: about 105 MB less at the peak for an
  89 MB kill, so a large undo no longer risks running out of memory by them.
- The rope and the history share chunks, and tree nodes from the slice's tree. An edit through a
  shared node copies that node first, as for any clone of a rope; a chunk is never changed in
  place.

## Alternatives considered

- **Copy as before:** about 0.55 ms per MB on the UI thread, in 1 MiB slices, with the copies
  held at once.
- **Graft every chunk, with no seams rebuilt:** cheaper by two small edits, but a seam could split
  a grapheme cluster, and chunks would shrink with every undo of a small kill.
- **An allowlist entry for a larger `rope.rs`:** the file was already 175 lines over the limit;
  the edit code is a module of its own.
- **Keeping display items with the undo group as well:** would remove the rest of the cost, but
  each layer of the display map (tabs, prefixes, Markdown headings, folds, conceals) would have
  to keep and graft its own items. Left for later.
