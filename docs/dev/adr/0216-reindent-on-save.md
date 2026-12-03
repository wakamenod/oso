# 0216. Reindent on save

- Status: Accepted
- Date: 2026-12-03

## Context

[ADR 0113](0113-query-replace-keyboard-macros-and-whitespace-cleanup.md) cleans trailing
whitespace on save, as `[save] trim-whitespace` says: `false`, `true` for the lines edited since
the file was read or saved (as `ws-butler`), or `"all"` for the whole buffer (as amended on
2026-12-03). [ADR 0115](0115-indentation.md) reindents lines by each mode's rules, on the UI
thread within a budget: `TAB` at the cursors, `C-M-\` over a region; [ADR
0164](0164-indenting-the-web-languages-and-go.md) and [ADR
0215](0215-indenting-ruby-c-c-plus-plus-and-bash.md) added languages. Lines the rules cannot
place, such as inside a string or a heredoc, are answered `Keep` and do not move.

The author asked, through the coordinator, for a save that reindents too, with the same three
values as `trim-whitespace`.

## Decision

The author chose the setting and its values; the coordinator approved the rest on 2026-12-03.

### The setting

```toml
[save]
indent = true      # reindent the lines edited since the file was read or saved
# indent = "all"   # reindent every line, as C-x h C-M-\ does
# indent = false   # nothing (the default)
```

Any other value, a string such as `"All"` included, is a problem reported with its line, as
`config.toml`'s others are, and the setting is then as if unset. It applies from the next save.

### What is reindented

- **Only in a mode with rules to reindent lines by:** the set `TAB` and `C-M-\` reindent by
  (Rust, TOML, CSS, JSON, HTML, JavaScript, TypeScript, TSX, Go, Ruby, C, C++, Bash). Never
  Markdown, YAML or Fundamental, whose `TAB` cycles stops or moves to a tab stop, nor an internal
  buffer. The mode is the buffer's, set by name or by hand.
- **`true`: the lines the edited ranges touch,** the same ranges and lines the whitespace cleanup
  takes (ADR 0113): a deletion counts its line, and a range that ends just after a line break it
  inserted does not count the line after. **`"all"`: every line.**
- **Each line as `indent-region` sets it:** to the column the rules answer, in the buffer's
  indentation style; a line already right is not touched; a line of only spaces and tabs becomes
  empty. A line the rules answer `Keep` (inside a string, a raw string, a heredoc, or past the
  budget) stays as it is.
- **A blank line with a cursor on it, in any window showing the buffer, keeps its whitespace,** as
  ADR 0113's Q16 keeps whitespace before a cursor: the person can save and type on. A cursor on a
  line reindented follows the edit as `TAB`'s does: one inside the indentation ends at its end
  in the selected window, one in the text keeps its place in it. Marks follow the edit.

### With the save

- **Reindent, then the whitespace cleanup, then the final newline.** The reindent runs on the UI
  thread before the cleanup's scan, so the scan, on the UI thread or on its worker, and its scan
  again after an edit see the reindented text, and the cleanup's own rules (what a cursor keeps,
  the ranges kept edited) stay as they are. A line the reindent changed is an edited line, so
  `trim-whitespace = true` cleans it too, and the line is clean in one save.
- **One undo step.** On the UI thread the three are in the save command's undo group. When the
  cleanup waits for its worker, the reindent is in the command's group and the cleanup and the
  newline in one of their own; the second joins the first when the scan's answer is taken in, if
  nothing came between (the buffer's undo state is still the one the reindent left). An edit
  while the scan runs keeps them apart, as the person's edit lies between them.
- **It runs for `save-buffer` and `C-x C-w`,** and for the agent's saves, for the reasons ADR 0113
  gives for the cleanup: it changes text oso already has and starts nothing. Not for the save of
  an unmodified buffer whose file has gone, which writes its text as it was, nor for the
  emergency save, which writes the text exactly.
- **Not for a review's reject** (ADR 0122, step 5), which saves the text it put back: that text
  is the file's as the review read it, and reindenting it would write something else. The
  whitespace cleanup does run there, as before; that is in `open-questions.md`.
- **It never refuses.** A read-only buffer is refused before anything, as ever. Otherwise the save
  goes on whatever the reindent did: a mode with no rules, a budget spent, nothing to change.

### Cost

- **On the UI thread, within `indent-region`'s budget** (ADR 0115, step 3): the lines are read
  in order, as `C-M-\` reads a region, until their reading would pass `REGION_LIMIT` (6 MiB of
  bytes plus 32 a line, less one lookback); the rules share one budget of that size. Past it,
  lines keep their indentation, as the rules answer `Keep` for an existing line past the budget.
  At most `MAX_CHANGED_LINES` (30,000) lines change and `REGION_INSERT` (4 MiB) is inserted;
  the lines after keep theirs. So with `"all"` a file past about 6 MiB is reindented from its
  start only, and the rest keeps its indentation. `true` reads only the edited lines.
- **Measured** with `text_perf -- indent-save`, release build, Apple M-series laptop, the whole
  save command on the UI thread with no cleanup:

  | Save | p50 | p99 |
  |---|---|---|
  | `"all"`, 1 MiB Rust, already right | 6.1 ms | 6.2 ms |
  | `"all"`, 1 MiB Rust, every line at the margin | 32.6 ms | 34.9 ms |
  | `"all"`, 6 MiB, right / at the margin | 15.8 ms / 44.7 ms | 16.2 ms / 44.8 ms |
  | `"all"`, 100 MiB, right / at the margin (budget reached) | 16.0 ms / 48.8 ms | 18.9 ms / 53.0 ms |
  | `true`, 1000 lines edited in 100 MiB at the margin | 4.2 ms | 4.5 ms |

  The worst, a large file every line of which is wrong, costs what `C-M-\` over the most it
  accepts costs. No worker is needed.

### Files elsewhere

- **Remote files:** oso has none of its own; a file on a network mount is a file. The reindent
  reads only the buffer's text, never the disk, and the save writes as ever.
- **Large files:** as under Cost. A file opened past the large-file question is one buffer like
  another; `"all"` reindents its first part.
- **EditorConfig:** the reindent writes the buffer's indentation setting, which EditorConfig's
  `indent_style` and `indent_size` set (ADR 0115): tabs then spaces with `indent_style = tab`.
  The tab width stays the one the buffer was read with. oso does not read EditorConfig's
  `trim_trailing_whitespace`, so it does not change the cleanup.

### Where it lives

- **`oso-core`:** a public enum `editor::IndentOnSave` (`Off`, `Edited`, `All`) and
  `Editor::set_indent_on_save`; the reindent in a private module `editor/indent/on_save.rs`,
  over the region commands' line reading; the save and the write call it before the cleanup,
  and a waiting cleanup carries the undo states to join.
- **`oso`:** `config` reads `[save] indent` and applies it with `trim-whitespace`.
- `text_perf` gains `-- indent-save`.
- No new crate, crate edge, dependency, public module or public trait.

## Consequences

- With `true`, saving someone else's file changes the indentation of the lines the person
  touched only, so a diff stays the person's.
- With `"all"`, a file in another style is rewritten to the rules' on its first save, and a
  file past the budget only in part. `C-z` puts it back.
- The rules' known limits (ADR 0215's Consequences: an anchor misread inside a heredoc's body,
  one-word lines from a later anchor) now apply on every save, not only at `TAB`; each such line
  is answered `Keep` where the rules are unsure.
- A save whose cleanup could not start its scan leaves the reindent done, unsaved, a step of
  its own, as the save says it did not happen.

## Alternatives considered

- **Amending ADR 0113:** the cleanup's ADR is about whitespace and the reindent's rules are ADR
  0115's; the setting spans both, so it has an ADR of its own.
- **Cleanup first, then reindent:** the reindent would have to wait for the cleanup's worker and
  run when its answer comes, and the ranges the cleanup keeps edited would have to follow the
  reindent's edits. The result is the same but for lines the reindent changes, which would keep
  their trailing whitespace under `trim-whitespace = true`.
- **Refusing to reindent a file past the budget, as `C-M-\` says "Region too large"**: the save
  would have to say so each time; reindenting what fits, and leaving the rest, is what the rules
  already do past their budget for `TAB`.
- **The reindent on the worker, as the cleanup's scan past 256 KiB:** the rules are bounded to
  about 50 ms on the UI thread, as `C-M-\` is; a worker would add a wait and a scan again after
  every edit for no gain within that bound.
- **Emptying a blank line with a cursor on it:** `RET`, `C-x C-s`, typing on would lose the
  indentation `RET` gave.
