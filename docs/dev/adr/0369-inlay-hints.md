# 0369. Inlay hints: text in a line that is not in the buffer

- Status: Accepted (the author, 2026-12-27), amended by 0384 (padding, a third kind of run). The author answered the questions below on 2026-12-26.
- Date: 2026-12-26

## Context

The author asked on 2026-12-26 for inlay hints: the types a language server infers and the names of
parameters, drawn faintly inside the line, shown and hidden by a key.

[ADR 0006](0006-display-model.md) planned an InlayMap below the TabMap for text that is no
buffer's. It was never built. The fold layer ([ADR 0229](0229-folding.md)) came first, above the
TabMap: it reads a line as pieces of text with runs between them, and a run shows as a placeholder
or, since [ADR 0244](0244-org-concealment.md), as nothing. ADR 0244 left the InlayMap "for when one
comes". This is that case, and it needs none.

The servers installed here were tried on 2026-12-26, on made-up projects and with no network; see
"What the servers answered".

## Decision

### What the author chose (2026-12-26)

- **Hints are inside the line,** where they belong, not after its end.
- **A line that holds a cursor shows no hints,** as with Org's hidden markup.
- **Off when oso starts,** with a setting to start with them on and a list of languages.
- **Types of variables and names of parameters.** oso turns these on for the servers that have them
  off, and leaves out the rest where a server allows it.

Two more were shown to the author as settled, and the author did not object:

- **The key is `C-c t i`,** in the toggles menu.
- **It changes every buffer; with `C-u`, only this one.**

### 1. A run in the fold layer, not an InlayMap

A hint is a third kind of run, beside folds and conceals: it hides no bytes and shows some cells.

- **Its place is a buffer offset,** its anchor, taken to the start of a display cluster. Hints at one
  anchor show as one, in the order given.
- **It shows as `CellKind::Hint` clusters,** apart from a fold's `Placeholder`: code that steps over a
  placeholder asks for the hidden text around it, and a hint has none.
- **A tab after a hint** goes to the next stop of the column that shows, as after a fold.
- **A hint in hidden text does not show.** One at the edge of a fold or a conceal does.
- **A hint at a line's very start does not show,** so that column 0 is always where a line starts. Only
  an argument that starts its line with no indentation loses its name by this.
- **An edit moves the hints after it.** A hint in the text an edit replaced goes, and so does one at
  that text's start. Text inserted at an anchor goes before the hint.
- **A hint's text** has no control, bidi or invisible character and is at most 240 bytes. A line takes
  at most 64 anchors. What sets the hints cuts and cleans a server's label first; the map refuses the rest.

### 2. Two views of one buffer

- **`Buffer::display()` has no hints.** Motion, columns, search, copying, saving, the modeline and
  what agents read as text all go on as they are.
- **`Buffer::drawn()` has them.** Only what draws, wraps, scrolls or takes a click reads it.
- A window whose rows are read with the view that has none stops a debug build, so that a test finds a
  reader on the wrong view even with no hint set.
- **A range that ends at a hint's anchor ends before the hint;** one that starts there starts after it.
  So a region, a match or a diagnostic covers a hint only if it goes past it.
- **A click on a hint** goes to its anchor.
- A hint joins no lines, so a display line has the same number in both. Only columns differ.
- Text is the default, so a reader left on the wrong view draws wrongly and never edits wrongly. With
  one view that had the hints, `C-b` would stick at one: the cell to the left of the cursor would be
  the hint's, whose offset is the cursor's own.

**Where a line breaks:** never between a hint and the text after it, and before a hint only where the
text could break: after a space, or beside a Chinese or Japanese character. So a parameter's name stays
with its argument and a type with its variable. A hint wider than the window breaks inside, as a long
word does.

**The look:** quiet italics, which the author chose on 2026-12-27 from four pictures. The colour is that
of a fold's placeholder, the same in a line, in a selection and on a match. oso slants no letters
itself, so a font with no italic draws hints upright, and so is Japanese inside one. A row draws at most
32 hints in italics, apart from the bound on bold and italic text; the ones past them are upright.

### 3. The line that holds a cursor

The map keeps such a line's hints and does not show them, so they come back with no new request when
the cursor leaves. It counts for every window on the buffer.

### 4. Asking the server

- `textDocument/inlayHint`, for the lines in view and a screen above and below, only while hints show,
  and only of a server that said it gives them and already has the file.
- 200 ms after edits rest and 100 ms after scrolling does. One request at a time for a buffer: after a
  scroll the next waits for its answer, and for half a second after it. After an edit the next cancels it,
  half a second after it was sent at the soonest. An answer for another revision is dropped.
- `workspace/inlayHint/refresh` asks again for the lines in view, once however often it comes. If the
  hints are then the same, the wait after the answer doubles, up to 4 s, until an edit or hints that
  changed.
- After three requests in a row that failed, a buffer's lines are left alone until its text or view
  changes or the server says to ask again. Nothing is said, as the person asked for nothing.
- A buffer keeps the hints of the lines in view and around them, and lets the others go.
- No `inlayHint/resolve`. A label's tooltip, links, commands and edits are not used.
- **Only hints of kind type or parameter,** and none that says `{unknown}`.
- **Hints outside the lines asked about are dropped first,** as gopls answers for the whole file. Of
  the rest the first 2,000 are kept, in the server's order, whether or not that order is by place, and
  several at one place count one each. Only then are they sorted, those at one place staying in the
  server's order.
- A label is a string or at most 16 parts, of which at most 1 KiB is read. Its controls and line breaks
  become spaces, and its bidirectional controls and invisible characters go. It is cut at 30 cells with
  `…`, and a blank the server asks for on a side is added after that.
- An answer is waited for 10 s, as a definition's is: a late one costs nothing on screen.
- **No hints at first for a language that only some versions of its server read, as `.vue`:** nobody
  has tried hints there. It can be allowed after a trial.
- **Nor for a library's class** ([ADR 0356](0356-java.md)), which is no document open with a server. Only
  the servers for Java and Kotlin give classes, and neither has been tried for hints.

### What the servers answered

| Server | With its defaults | What oso sends |
|---|---|---|
| rust-analyzer 1.96.0 | types, parameter names | method chains off |
| gopls 0.24.0 | none | `hints`: `assignVariableTypes`, `rangeVariableTypes`, `parameterNames` |
| TypeScript 7.0.2 and 7.1.2 | none | `inlayHints`, which it reads only in the answer when it asks for the section `typescript` |
| typescript-language-server 6.0.1 | none | `preferences.includeInlay…`, which it reads at the start |
| clangd 21 | types, parameter names, and labels of no kind | nothing |
| sourcekit-lsp of Xcode 27.3 | types | nothing |

The two TypeScript servers share an entry of oso's table, so each is sent both; both were tried so.
`null` stays the answer for every section oso does not know. rust-analyzer puts the type of each step
at the end of its line in a method chain over several lines, as a hint of kind type; its setting turns
off just those. sourcekit-lsp gives no parameter names. It was tried with Xcode's in-process
`sourcekitd`, as the usual one, a service of its own, did not start in the sandbox. The servers for
Dart, Python, Java, Kotlin, Ruby and LaTeX were not tried.

### The command and the setting

- **`lsp-inlay-hints-mode`,** on `C-c t i`, reads its argument as Emacs's minor modes do: none toggles,
  a positive number turns hints on and zero or a negative one off, in every buffer. `C-u` alone toggles
  the current buffer, until the command is used without it.
- **`[lsp.inlay-hints]`** has `show`, false by default, and `modes`, every mode if left out. The command
  reaches the buffers of those modes; `C-u` shows hints in any buffer. A `config.toml` read again changes
  what the person switched only if `show` changed.
- The command is `Person`: an agent has no use for it.

### 5. Safety

- No server starts for hints. The only new thing sent is which lines are in view, to a server on this
  machine that has the text already.
- A buffer that may hold secrets is never sent to a server, so it has no hints.
- A label can quote another file, so it goes to no log, no file and no `Debug` output.
- Agents get no hints as text: `screen` leaves them out and closes the gap. A `screenshot` is a picture
  of the window and shows them.

### Steps

One pull request each, after one that only moves code.

1. The runs, the two views and their tests. Nothing uses them.
2. Windows read the drawn view: wrapping, scrolling, clicks, regions, matches and diagnostics.
3. The face, after a page of pictures for the author.
4. The protocol in `oso-lsp`.
5. The command, the key, the setting, the servers' settings and the agent's screen.
6. An end-to-end flow and a benchmark.

## Changes to accepted ADRs

No InlayMap is planned any more. Three reasons: it would put a new coordinate under every other; it
would break the rule that a display cluster depends only on its rope chunk, which clipping cursors
after an edit relies on; and the bidi count and the invalid bytes would have to move out of the
TabMap. A run in the fold layer has none of these costs.

- **[ADR 0006](0006-display-model.md),** "buffer → FoldMap → InlayMap → TabMap → WrapMap → BlockMap →
  display rows" and "an InlayMap stays for inserted text": inserted text is a run in the fold layer,
  above the TabMap.
- **[ADR 0035](0035-sumtree-rope-and-cell-grid.md),** "FoldMap and InlayMap will sit below the TabMap":
  neither does. ADR 0229 moved the FoldMap above it, and there is no InlayMap.
- **[ADR 0063](0063-modeline-echo-area-and-internal-buffers.md),** "when the FoldMap or InlayMap goes
  below the TabMap it moves to the rope's summary": neither goes there, so the count of bidi controls
  stays in the TabMap's summary, which sees the buffer's text alone.
- **[ADR 0229](0229-folding.md),** "InlayMap, when it comes, goes below the TabMap as ADR 0006 says":
  none comes, and the FoldMap's and the WrapMap's offsets stay the buffer's.
- **[ADR 0244](0244-org-concealment.md),** "An InlayMap proper, for text that is no buffer's such as
  inlay hints, stays for when one comes": hints are runs beside the conceals.
- **[ADR 0343](0343-dart-and-flutter.md),** Settings, "`inlayHints` false, as oso shows none of them":
  the setting goes in step 5.

## Consequences

- With no hints, a display reads as before.
- With hints, a line's text sits further right than its column, and shifts sideways as the cursor comes
  and goes.
- Each reader of a display has to be on the right view. Step 2 goes through those that draw.
- A debugger's values, or a note at a line's end, could be the same kind of run later.

## Alternatives considered

- **An InlayMap below the TabMap:** see above.
- **Hints after the line's end:** no column moves and it is less work, but a parameter's name is away
  from its argument. The author chose the line.
- **Splicing hints in as the renderer draws,** as an input method's preedit is: wrapping would not know
  their cells, and each reader of columns would have to correct for them.
- **One view with hints for everything:** every command would have to step around text that is not there.
- **A hint that knows which side it belongs to,** so that text typed at its anchor goes before a type and
  after a name: it matters only until the next answer.
