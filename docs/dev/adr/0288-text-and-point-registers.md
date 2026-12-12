# 0288. Text and point registers

- Status: Accepted
- Date: 2026-12-12

## Context

oso had no registers. The author asked for Emacs's text and point registers, with Emacs's
keys. Before this:

- The kill ring keeps text as rope slices, one piece per cursor, and a yank puts back a piece
  per cursor if their numbers match, or all of them joined with line breaks at every cursor
  ([ADR 0074](0074-the-kill-ring-and-the-clipboard.md), [ADR 0007](0007-multi-cursor.md)). A
  kill from a buffer that may hold secrets makes a secret entry, which makes the buffer it is
  yanked into secret.
- The global mark ring keeps places, a buffer and an offset each, that follow their buffer's
  edits, undos and reloads as Emacs markers do
  ([ADR 0190](0190-emacs-motion-by-expressions-defuns-paragraphs-and-sentences.md)).
- `M-z` reads one character in a prompt that ends as soon as one is typed
  (`ArgSpec::CountAndChar`, ADR 0190). The agent channel gives it as text.
- A PDF view keeps its own registers on `m` and `'`
  ([ADR 0231](0231-images-and-pdfs.md)); they stay as they are.

## Decision

The author approved the plan on 2026-12-12, through the space's orchestrator, with the reach of
each command, the rule for secrets and the public API below. They chose to have
`list-registers`, and not to carry registers over `oso-restart`.

### Commands

| Keys | Command | What it does |
|---|---|---|
| `C-x r s`, `C-x r x` | `copy-to-register` | Keeps the region at every cursor; with a prefix argument deletes it too |
| (`M-x`) | `append-to-register`, `prepend-to-register` | Adds the region at every cursor to a register's text, at its end or its start |
| `C-x r i`, `C-x r g` | `insert-register` | Inserts a register's text at every cursor |
| `C-x r SPC`, `C-x r C-SPC` | `point-to-register` | Keeps the buffer and the primary cursor's place |
| `C-x r j` | `jump-to-register` | Goes to the place kept |
| (`M-x`) | `list-registers` | Lists the registers in `*Registers*` |
| `C-x r w`, `C-x r f` | `window-configuration-to-register`, `frameset-to-register` | Say that oso keeps no window or frame layout in registers |

- **A register's name is one character**, read as `M-z` reads it: the prompt ends as soon as
  one is typed, `C-g` cancels, and `RET` on an empty prompt does nothing. Names are
  case-sensitive, and any character typed is one.
- **A register holds text or a place**, one or the other. Copying to a register that held a
  place replaces it, and the other way round, as in Emacs.
- **The region** is the one shown at every cursor, or else from each cursor to its mark, as
  `M-w` takes it; with no mark, "The mark is not set now, so there is no region". Ranges that
  overlap are merged as a kill merges them. A copy hides the region. With a prefix argument it
  also deletes the text, in one edit and one undo step; a read-only buffer keeps the copy and
  refuses the deletion, as a kill does. Nothing goes to the kill ring or the clipboard.
- **Appending and prepending** add each cursor's text to its own piece if the register holds
  as many, and otherwise join both sides' pieces with line breaks first. An empty register gets
  the text as it is. A register holding a place says "Register a does not contain text".
- **`insert-register`** follows a yank: a piece at each cursor if their numbers match, or all
  pieces joined at every cursor; a shown region is replaced, as `C-y` replaces it
  (`delete-selection-mode`, ADR 0074). The mark goes before the text and the cursor after it,
  or the other way round with a prefix argument, as Emacs's `insert-register` does. It inserts
  at most `kill::MAX_YANK` (16 MiB) across its cursors, and is one undo step.
- **`point-to-register`** keeps the selected window's buffer and its primary cursor. With
  `C-u`, which in Emacs keeps the frames, it says "oso keeps no frames in registers".
- **`jump-to-register`** shows the place's buffer in the selected window with one cursor, from
  the primary, at the place, clipped to the text and to a display cluster's start. Unless the
  cursor is there already, the region hides and the mark is pushed where the cursor was in that
  buffer, as Emacs's `push-mark` there, so the global mark ring sees it. A register holding
  text says "Register a does not hold a place"; one whose buffer was killed, "That register's
  buffer no longer exists".
- **`list-registers`** shows `*Registers*`, a help buffer (`q` quits it), in another window
  that stays unselected, as `view-lossage` does: a line per register in the order of their
  names, `SPC:`, `TAB:` and `RET:` for those that show nothing. Text shows its first line, cut at
  60 characters with `…` where more follows; a place `a place in NAME:LINE`; a place in a buffer
  that may hold secrets only its buffer's name; a killed buffer's place says so.
- An empty register says "Register a is empty".

### Where they live

- **`Registers`**, a private module `editor/registers.rs` of `oso-core`, is a field of
  `Editor`, as the global mark ring is. No global state. It keeps them in memory until oso
  exits, and an `oso-restart` does not carry them, as the PDF registers are not.
- **Text is pieces of rope slices** (`kill::Piece`), which share chunks with the buffer, so a
  copy costs O(log n) per cursor whatever its size, and appending is as a kill's.
- **Bounds:** at most 256 registers, and 64 MiB of text across them (`kill::MAX_BYTES`, the
  kill ring's). A copy past either is refused, "No room for another register" or "Too much text
  for registers", and the register stays as it was.
- **A place follows its buffer** through the same hooks as the global mark ring: each edit's
  steps (`marks_follow`), a sliced undo's batch (`marks_cross`) and a reload's map
  (`marks_reloaded`), with `Bias::Left`, so a place at an insertion stays before it, as an
  Emacs marker. The cost per edit is O(registers) with nothing allocated unless a place is in
  that buffer. A killed buffer's places are kept: buffer ids are never reused, so a jump finds
  the buffer gone and says so, as Emacs's does for a marker that points nowhere.
- `Debug` shows only how many registers there are.

### Secrets and the agent channel

This is a human gate ([`REVIEW.md`](../../../REVIEW.md)): the trust model and the agent channel.

- **Text is never copied to a register from a buffer that may hold secrets** (any verdict but
  `Ordinary`, `Yanked` among them), from a passphrase prompt, or by the agent channel from a
  buffer withheld from it (`Editor::kill_is_secret`): "Not copied to a register: this buffer may
  hold secrets", and nothing is deleted. So a register holds no secret, inserting one never
  makes a buffer secret, and the provenance a kill entry carries is not needed. This is stricter
  than the kill ring, which keeps a secret kill as a secret entry, because a register has no
  concealed path to the clipboard and lives as long as oso.
- **A place in a buffer that may hold secrets is kept**, as the global mark ring keeps one: an
  offset only. `*Registers*` shows its buffer's name without its line.
- **Reach** ([ADR 0085](0085-agent-channel-and-oso-mcp.md)):
  - `copy-to-register`, `append-to-register` and `prepend-to-register` are `Change`: with a
    prefix argument they delete.
  - `point-to-register`, `jump-to-register` and the two that only refuse are `Look`. The
    agent goes to no place in a buffer that may hold secrets, is withheld from it, waits for
    the person's leave or is loading ("That register's buffer is not for the agent"), as
    `pop-global-mark` refuses.
  - `insert-register` is `Person`, as `yank` is: it puts what the person copied, which may have
    come from a buffer withheld from the agent.
  - `list-registers` is `Person`, and `*Registers*` is withheld from the agent, for the same
    reason.
- No register is shown over the control socket or the agent channel: `get-state` gains nothing,
  and nothing logs a register's text.

### What it is made of

- `oso_core::editor`: the private module `registers` and its tests; `RegisterError`, re-exported;
  `Editor::{copy_to_register, insert_register, point_to_register, jump_to_register,
  registers_listing, registers_buffer, keep_registers_buffer}`; the places' hooks in
  `editor/follow.rs`. `editor/kill.rs` shares a yank's insertion at the cursors
  (`insert_at_cursors`) with `insert_register`; `kill::Piece` gains crate-private `joined` and
  `add`.
- `oso`: `commands/registers.rs`, `bindings/registers.rs` (the new `C-x r` prefix), the
  dispatcher's scenario tests in `dispatch/registers_tests.rs`, and one e2e flow,
  `tests/e2e/registers.rs`.
- No new crate, crate edge, public module or dependency; `guardrails/layers.txt` is unchanged.
  `guardrails/public-api/oso-core.txt` gains the lines above.

## Consequences

- Emacs's text and point registers work with their keys, on every cursor where Emacs works on
  one, as kills and yanks do.
- A place costs nothing per edit in a buffer with no place, and at most 256 offsets in one with
  some.
- Text copied to registers pins the chunks of the text it came from, up to 64 MiB in all, as
  the kill ring does.
- Copying from a `.env` file to a register is refused, where a kill from it works. A person who
  needs that text elsewhere kills and yanks it, and the yank marks the buffer secret.
- Registers go when oso exits or restarts.
- The other `C-x r` commands of Emacs (number registers, rectangles, bookmarks) are not bound.

## Alternatives considered

- **Keeping secret text in a register, marked secret, as the kill ring does:** a register lives
  until exit and would need the kill ring's provenance (the `Yanked` verdict on insertion), and
  `*Registers*` would need to hide it. Refusing is simpler and what the author asked for.
- **Carrying registers over `oso-restart`:** text from ordinary buffers could go as kills go
  (ADR 0090), and places by the carried buffers' order; it needs a new `STATE_VERSION` and
  the carried keys. Left out for now, as the author chose.
- **Forgetting a killed buffer's places,** as the global mark ring does: the jump would say the
  register is empty, which hides why. Emacs keeps the register and says the buffer is gone.
- **Inserting a place's position as a number,** as Emacs's `insert-register` does for a marker:
  little use, and the offset is in bytes where Emacs counts characters. It says the register
  does not contain text.
- **Window and frame registers:** oso's window tree and spaces have their own undo of layouts
  ([ADR 0280](0280-layout-undo-for-each-space.md)); keeping them in registers is left out, and
  their keys say so rather than being undefined.
- **A per-cursor place:** Emacs keeps one marker; a jump with one cursor is what
  `pop-global-mark` does too.
