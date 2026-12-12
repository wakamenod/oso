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

## PR 2 as built: aligning a table

- `Editor::markdown_align_table` (`editor/indent/table.rs`) finds the run of rows around each
  cursor's line, lines whose first byte past their blanks is `|`, reading at most 256 bytes of a
  line to tell and at most 1 MiB of rows. A table in fenced code is none: motion's line reader
  says whether a fence is open at each table's start (`motion::markdown_fenced_at`), in one pass
  from the buffer's start for all of them, within a walk budget.
- The aligner (`editor/indent/table/align.rs`) is crate-private, text to text, with a `Style`
  that has only `Gfm` so far. Cells are split at pipes, `\` escaping the byte after it; what
  follows the last pipe is a cell unless blank. Widths are display cells through
  `display_map::Clusters`, a tab counting one. Columns are at least 3 wide. A separator row is one
  whose every cell is dashes with optional colons; it is redrawn with its colons, and the first
  one's colons pad the other rows: right-aligned with `--:`, centered with `:-:`, left
  otherwise. Every row gets the widest row's cells and the first row's indentation.
- It sits beside Markdown's other keys in `editor::indent`, as it lays out the blanks between a
  table's pipes, not in a module of its own, so the layers are unchanged and `editor.rs` does not
  grow past its size limit; Org's table editing can call it from there too.
- All tables are one edit, one undo step; one already aligned is left alone. Each row gets the
  table's first row's line break, so a CRLF table stays CRLF. Each cursor in a table goes to
  the same place in its cell's text (from the blanks around it, to the text's edge), and the
  others move with the edit; the selections are made again from those places, the mark ring
  kept.
- **Checked:** proptests that aligning twice changes nothing more, that every row's pipes are
  at the same columns and its cells keep their text, and that a cursor lands on a character
  boundary; unit tests of widths (CJK, a combining mark), colons, escaped pipes, ragged rows
  and cursors; editor tests of several cursors and tables, fences, CRLF, undo, read-only and
  other modes; dispatch tests of the key, undo and the message outside a table.
- **Public items:** `editor::TableError` (`NotInTable`, `TooLarge`, `TooFar`, `Edit`) and
  `Editor::markdown_align_table`.

## PR 3 as built: a code block in its own buffer

- `Editor::markdown_edit_code_block` (`editor/code_block.rs`) finds the block around the primary
  cursor's line with motion's Markdown line reader (`motion::markdown_code_block_at`), which
  reads from the buffer's start to the closing fence within a walk budget, and remembers where
  the open fence opened. The opening and closing lines open it too. A block the text ends in
  has no closing fence to write back before, and is refused.
- The edit buffer is a user's buffer with no file, `*Code: NAME [word]*` (`<2>`… if taken), or
  `*Code: NAME*` with no word. The word is the info string's first, past `{` and `.`, to a
  blank, `,` or `}`; it names the mode as an Org src block's language does (Org's `src_mode`,
  now shared). The code has the opening fence's indentation taken off each line, as much of it
  as the line starts with, and `\n` breaks.
- The link (edit buffer, source, range, text read) lives in the editor. The range follows the
  source's edits, undos and reloads with its start after and its end before text inserted at
  them; writing back first compares the range's bytes with the text read. One edit replaces
  only what differs between the old block and the new, so the source's cursors elsewhere stay;
  the fences grow to one more than the code's longest run of their mark.
- The edit buffer's keys take its mode's place (`dispatch::keymaps`, `Modes::code_block`):
  `C-c '` `markdown-code-block-exit` and `C-x C-s` `markdown-code-block-save` (`Change`), and
  `C-c C-k` `markdown-code-block-abort`, `Person` rather than `Change` as planned: it throws away
  what the person typed, as `kill-buffer` may. Opening is `Look`.
- The edit buffer takes the source's `withhold_from_agents`, `keep_from_agent_changes` and, if
  the source may hold secrets, counts as secret itself. Writing back marks the source secret if
  the edit buffer is. For the agent channel, writing back also refuses a source kept from it,
  withheld from it or secret, as the channel checks only the selected buffer.
- A restart refuses while an edit buffer is open, naming it, as for any buffer with no file to
  read again; nothing new is carried.
- `UndoScope` moved from `editor.rs` to `editor/undo_group.rs` to keep `editor.rs` within its
  size limit.
- **Checked:** proptests that code written back unchanged gives the block back byte for byte
  (indentation, CRLF, any cursor on a char boundary) and that written fences are longer than any
  run; editor tests of the cursor's place both ways, indentation, CRLF, fence growth with
  backticks and tildes, edits around and inside the block, undo, refusals, names, dropping,
  killing the source, read-only, secrets and the agent; dispatch tests of the keys.
- **Public items:** `editor::CodeBlockError` (`NotInBlock`, `Unclosed`, `TooFar`, `NotLinked`,
  `Changed`, `NotForAgent`, `Edit`), `Editor::markdown_edit_code_block`,
  `Editor::write_back_code_block`, `Editor::drop_code_block` and `Editor::code_block_source`.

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
