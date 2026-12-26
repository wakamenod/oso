# 0244. Org concealment: markup hidden in the fold layer

- Status: Accepted, amended by 0369 (no InlayMap)
- Date: 2026-12-07

## Context

[ADR 0228](0228-org-mode-showing-org-files-and-tangling.md) stage 4 and step 12 hide Org's
markup, "except on a line that holds a cursor, where the text shows as typed" (the author).
[ADR 0006](0006-display-model.md) planned an InlayMap below the TabMap for it, to insert or
replace text for display. The fold layer ([ADR 0229](0229-folding.md)) came first: it hides
ranges, shows a placeholder for each run, and reads the pieces of a line between runs from the
TabMap at the display column, so that a tab after hidden text goes to the next stop of what
shows, as Emacs does for invisible text.

The author's Emacs sets `org-hide-emphasis-markers` to t and leaves `org-link-descriptive` (t),
`org-hidden-keywords` (nil) and `org-pretty-entities` (nil) at Org's defaults. Their
org-modern leaves `org-modern-keyword`, `-footnote`, `-internal-target` and `-radio-target` at
its defaults (t).

What Org 9.8 and org-modern do was probed in `emacs -Q --batch` on synthetic files, the text
each line shows printed with what is invisible left out; nothing of either is copied
(ADR 0020):

- **Emphasis,** with `org-hide-emphasis-markers`: the markers of `*bold*`, `/italic/`,
  `_underline_`, `=verbatim=`, `~code~` and `+strike+` are hidden, in headings, paragraphs,
  items, table cells, property lines, planning lines and the blocks Org reads as Org (quote,
  center, verse, comment); not in src, example or export blocks, fixed-width (`: `) lines,
  comment (`# `) lines or table rules, nor in a table span holding a cell's bar. A span inside
  another hides its markers too (`*bold =verb= bold*` shows `bold verb bold`), but `/` right
  after `*` opens none (`*/bi/*` shows `/bi/`). Inside verbatim and code, emphasis hides as
  well (`=a *b* c=` shows `a b c`), but links there show as typed. A span may
  cross one line break between lines of text or items (`*one` and `two*` show `one` and `two`),
  not into or out of a heading or a table row.
- **Keywords:** the values of `#+title`, `#+subtitle`, `#+author`, `#+date` and `#+email` hide
  their markup; other keywords', such as `#+caption`'s, show as typed.
- **Links,** with `org-link-descriptive`: `[[target][description]]` shows its description,
  `[[target]]` its target. Plain `https://…` and `<https://…>` links show as typed, and so
  does emphasis inside a description. Links in comment lines hide as well.
- **org-modern's keywords:** a keyword line's `#+` (`#+title: T` shows `title: T`); not a
  block's `#+begin_src`, as the author's `org-modern-block-name` is nil.
- **org-modern's footnotes, targets, radio targets and checkboxes** are drawn raised or as
  icons, widths changed.
- Copy and search see the buffer's text.

## Decision

### 1. Conceals in the fold layer, not an InlayMap

The fold layer takes a second kind of hidden run: a **conceal**, a range inside one buffer line
that shows nothing, with no placeholder. Concealment inserts nothing (a link's description is
the buffer's own text), so it needs only hiding, which the fold layer does, with the tab rule
Emacs has for invisible text, and the TabMap keeps its rule that a cluster depends only on its
chunk. Conceals are kept apart from the person's folds: `fold`, `unfold`, `folds_in`,
`is_folded` and `hidden_run` see none, so motion that steps over folds does not step over them.
They are derived from the text: the mode sets each line's conceals, and an edit drops those
whose text it changes until the mode sets them again; text inserted at a conceal's edge shows,
so what an edit changes on screen stays inside the range the windows wrap again. An InlayMap proper, for text that is no buffer's such
as inlay hints, stays for when one comes.

### 2. What Org conceals

In an Org buffer of the person's, on lines that hold no cursor (section 3), as Org does with
the settings above:

- with `[org] hide-emphasis-markers`, emphasis's markers as above, a span reaching from one
  line into the next;
- with `[org] link-descriptive`, a bracket link's brackets and, when it has a description, its
  target;
- with `[org] modern`, a keyword line's `#+`.

A line is read for conceals up to 16 KiB, as glyphs are (ADR 0240); past that it shows as
typed. An Org buffer larger than 1 MiB, the most of an outline a command reads on the UI thread
(ADR 0228), hides nothing: finding its conceals as it opens would cost more than a frame.
org-modern's footnotes, targets, radio targets and checkbox icons are not drawn. A link with an
empty description or target, `[[x][]]` or `[[][y]]`, is no link to oso and shows as typed,
where Emacs hides part of it.

### 3. A line that holds a cursor shows as typed

After each command, every line that holds a cursor of any window on the buffer shows as typed,
as Emacs's invisibility is the buffer's, not a window's. So a cursor never sits in hidden text
on its own line: `C-f`, `C-b`, word motion, the region and typing work on the line as typed, and
a concealed link's target shows on the cursor's line. Only lines whose state changes are read
again.

### 4. Motion, search, copy and the agent

- `C-n` and `C-p` land on the line they reach as it will show, as typed: the goal column and
  wrapped rows are counted as typed there. Emacs lands by the columns of the concealed line,
  which stays concealed there; oso's follows from the cursor's line showing as typed.
- A mouse click on a concealed line lands on the character under the pointer; the line then
  shows as typed and moves, as org-appear's does.
- isearch and query-replace find concealed text, as Emacs's isearch opens it: the match's line
  holds the cursor, so it shows. A lazy highlight draws only what shows of its match.
- Copy, kill, words, and the agent channel's text are the buffer's text, always.
- With point on a link, the echo area shows its target (ADR 0228's T3), in part 3: once the
  cursor has stayed 300 ms on it, as a diagnostic's message is said (ADR 0138, Q14), a
  diagnostic first, `LINK: ` and the target, for every link Org reads, its target hidden or not.
  The text is Org's help text for a link, but Emacs shows it only on a mouse hover: saying it at
  point is oso's own, for T3, as point's line shows the target only while it fits the window.
  oso draws no hover text.

### 5. Settings and commands

- `[org] hide-emphasis-markers`, false unless set, as Org's `org-hide-emphasis-markers`.
- `[org] link-descriptive`, true unless set, as Org's `org-link-descriptive`: links show their
  descriptions by default, as in Emacs.
- The `#+` follows `[org] modern` (ADR 0240).
- `org-toggle-link-display`, as Emacs's, and `org-toggle-emphasis-markers`, oso's: both `Look`,
  for the selected buffer.

### 6. Cost

A conceal costs O(log c) to find, c the buffer's conceals, and a display line with conceals is
read in pieces, as one with folds is (ADR 0229, 8). The conceals of an Org buffer are found when
its look turns on, line by line within the 16 KiB a line. The display map then follows the
edits: the ranges they made, and the section from heading to heading around a block's line or a
heading that came or went, which may change what is in a block. After each command only those
lines, and the lines whose cursor state changed, are read again, each with up to 32 lines before
it for a span that comes into it and, after an edit, up to 32 after for one that went on. On an
Org file of nearly 1 MiB dense with markup (a release build), finding all its conceals took
about 65 ms, as it opens or a toggle changes them, and a cursor going from one line to another
about 20 µs, 1.5 ms at most.

A change of the conceals changes the display's conceal revision, not its fold revision: a
renderer reads its rows again and shapes only those whose text to show changed, two rows when
the cursor goes from one line to another. The dev socket's state gives each row as it shows,
`shown`, where a row conceals.

### Steps

1. Conceals in the fold layer: hidden runs inside lines, the tab rule, edits, line mapping with
   conceals and no folds, the windows' rewrap of the lines whose conceals change. Checked
   against a model of the text with the conceals taken out. No Org yet.
2. Org's conceals: emphasis (with the line before), links and `#+`, in their contexts, checked
   against what Emacs shows in a corpus with and without org-modern; the settings and
   commands; the cursor lines shown as typed; `C-n` as typed; an e2e flow.
3. The link target in the echo area, and the details of the mouse and isearch if step 2 leaves
   them.

## As built

- Step 1 (#919): conceals in the fold layer. An edit drops a conceal only if it changes the
  conceal's own text; two that a deletion brings together are joined, keeping the map's
  conceals apart (found in step 2).
- Step 2: Org's conceals as section 2 says, checked line by line against Emacs 32.0.50's Org
  (9.8.10; "Emacs 30" in step 2's notes was wrong) on a corpus of 101 lines, with and without
  the author's org-modern (`org-modern-block-name` nil). Emacs, probed again, hides emphasis's markers inside verbatim and code too, but not links
  there; oso does the same. `[[x][]]` and `[[][y]]` show as typed in oso, where Emacs hides part
  of them. A buffer larger than 1 MiB hides nothing. The renderer reads a conceal revision apart
  from the fold revision. The dev socket's state gives concealed rows as `shown`.
- Step 3: the link at point in the echo area, as section 4 says, read where the line's links
  hide (none in src, example or export blocks, verbatim or code, or other keywords' values).
  A click and isearch needed nothing new: a click lands through the display map on the character
  under the pointer, the match's line holds the cursor, and a lazy highlight's cells are only
  those its match shows; tests hold each.

## Changes to accepted ADRs

- ADR 0006: concealment goes in the fold layer, above the TabMap, not in an InlayMap below it.
- ADR 0228, step 12: built by this ADR.

## Consequences

- Moving the cursor from line to line changes what two lines show: their rows are wrapped again
  and drawn again.
- A table row with concealed markup draws narrower than its separator, as in Emacs.
- `C-n` onto a concealed line keeps the goal column as typed, where Emacs's differs.

## Alternatives considered

- **An InlayMap below the TabMap,** as ADR 0006 planned: a new coordinate space under every
  other for text that only hides, and the TabMap's chunk rule lost.
- **Drawing only:** hiding cells but keeping their columns would leave gaps.
- **Each window its own lines:** Emacs's invisibility is the buffer's; the windows of one buffer
  share one display map.
- **Revealing only the span at point,** as org-appear does: the author asked for the line.
