# 0286. Markdown editing: heading motion, table alignment and a code block's edit buffer

- Status: Accepted (the author, 2026-12-12)
- Date: 2026-12-12

## Context

A Markdown buffer binds only `M-RET` (`markdown-insert-list-item`,
[ADR 0115](0115-indentation.md)) and `C-c C-x C-i` (its inline images,
[ADR 0246](0246-variable-row-heights.md)). Org has motion by headings
([ADR 0228](0228-org-mode-showing-org-files-and-tangling.md), step 10d); Org's table editing and
`C-c C-o` are open questions.

Facts that shape the design:

- A fence can hold any line, so only the buffer's start tells whether a line is inside fenced
  code. Markdown's indentation reads from there for that reason (ADR 0115), within a command's
  budget.
- The level-1 headings' scale (ADR 0246, PR 7) already reads fences as markdown-mode does:
  three or more backticks or tildes after blanks, closed by as many or more of the same mark
  alone on a line.
- Org's heading motion reads the display snapshot at the cost of its bytes from the command's
  `WalkBudget` ([ADR 0058](0058-word-motion-prefix-argument-and-secret-positions.md), [ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)),
  and is checked against Emacs case by case. Its reads are Org's: stars, and hidden text.
- Opening a file must never execute anything ([ADR 0001](0001-no-user-scripting.md), AGENTS.md).

## Decision

Three Markdown editing features, each in its own pull request, in the Markdown keymap
(`bindings/markdown.rs`). Their sections as built follow below.

### 1. Motion by headings

- **Keys:** `C-c C-n` `markdown-outline-next`, `C-c C-p` `markdown-outline-previous`, `C-c C-f`
  `markdown-outline-next-same-level`, `C-c C-b` `markdown-outline-previous-same-level` and
  `C-c C-u` `markdown-outline-up`, each with a count, a negative one going the other way. `Look`;
  none pushes the mark. Each cursor moves on its own, the first error said once.
- **A heading** is an ATX heading that starts a top-level block: at column 0, one to six `#`,
  then a space or a tab. A line inside fenced code is none. Indented lines, `> #` and setext
  headings are none.
- **Where they go** is where Org's go over the same outline (ADR 0228, step 10d), Markdown
  having no folds: past the last heading to the end and before the first to the start; the
  same level stops at the first and last under the parent; up says `Already at top level of the
  outline` or `Before first heading` once it has moved.
- **Cost:** each motion reads the lines from the buffer's start at the cost of their bytes from
  the command's `WalkBudget`; a count step that runs out leaves the cursor where the step before
  it left it (ADR 0190). Fences are read by the scale's own rules (`FenceState`), so the two
  agree.

### 2. Aligning a table

- **Key:** `C-c C-c` `markdown-table-align` (`Change`) aligns the GFM table at each cursor, in
  one undo step.
- **One pure text-to-text aligner** in a crate-private `oso-core` module, with a style for
  GFM, written so Org's tables can be a second style later.
- Width by display cells (CJK is two). The separator row keeps its alignment colons. A table in
  fenced code is not one.

### 3. A fenced code block in its own buffer

- **Key:** `C-c '` `markdown-edit-code-block` (`Look`) opens the block at point in a buffer of
  no file, `*Code: NAME [lang]*`, in the mode its info string names, without the fence's
  indentation. In it, `C-c '` writes back and closes, `C-x C-s` writes back and stays, and
  `C-c C-k` drops it (`Change`).
- **Writing back** first checks that the fence and body in the source are still exactly what
  were read, the range following the source's edits; else it refuses and says so. It
  lengthens the fence when the code now holds a run of its mark as long as it. One undo step
  in the source; nothing is written to disk.
- **The edit buffer takes the source's secret verdict**, and a secret yanked into it marks the
  source on writing back.
- **Not included:** running a block's code.

## PR 1 as built: motion by headings

- `motion::move_by_markdown_headings` (`motion/markdown_heading.rs`) reads the lines from the
  buffer's start into the headings it needs, then steps over them. It takes Org's
  `HeadingMotion` and `HeadingError`, and the commands (`commands/markdown/heading.rs`) are
  shaped as Org's.
- A heading's line, and a fence's first 256 bytes past its blanks, are read byte by byte; the
  rest of a line is skipped to its break. A line that ends in `\r\n` reads as one that ends in
  `\n`.
- `display_map::FenceState` gives the scale's fence rules to a reader that goes line by line.
- **Checked:** a property test moves over outlines with no fence and checks that every motion
  goes where Org's goes over the same outline in stars; unit tests cover fences, CRLF, the
  heading rules and the budget; dispatch tests cover the keys, counts, several cursors and the
  errors.
- **Public items:** `motion::move_by_markdown_headings`.

## Consequences

- Markdown and Org move by headings with the same keys and land in the same places.
- A buffer with more than 4 MiB before the heading wanted gets no further, and says so; the
  scale's fence index could answer the state at a line in O(log n) if that ever matters.
- Org's table editing can reuse the aligner of step 2.

## Alternatives considered

- **Reusing Org's walk with a Markdown reader:** its reads are Org's, hidden text included, and
  checked against Emacs case by case; a reader shared with Markdown risks that for little gain.
- **Counting `#` lines at up to three spaces' indentation, as CommonMark does:** the author
  chose column 0, as markdown-mode reads them.
- **Reading fences from the scale's index:** it is held only while the level-1 headings are
  scaled, and a second way to read them would need its own tests for little gain at today's
  sizes.
