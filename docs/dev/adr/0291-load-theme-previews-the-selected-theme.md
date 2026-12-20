# 0291. `load-theme` previews the selected theme

- Status: Accepted, amended by 0329 (web pages are drawn for the theme selected too)
- Date: 2026-12-13

## Context

`load-theme` reads a theme's name through a completion and switches to it on `RET`
([ADR 0089](0089-built-in-themes-switched-at-run-time.md)). Until then nothing shows what a theme
looks like, so picking one means loading it and loading the old one back. Emacs's consult offers
`consult-theme`, which loads each theme as the selection moves and loads the old one back if the
prompt ends without a choice.

oso's themes are data, and drawing in another costs one frame: nothing is shaped or rasterized
again (ADR 0089). [ADR 0232](0232-c-x-b-previews-in-the-window-behind.md) previews `C-x b`'s
buffer with a stand-in that only drawing reads, so no exit has anything to put back.

The author chose this on 2026-12-13, through the space's orchestrator, and approved the public
API below.

## Decision

### What shows

- **While `load-theme`'s prompt is the innermost, the frame is drawn in the theme its selected
  row names:** buffers, floats, modelines, terminals' palettes and the browser's icons, as a
  switch draws them. It follows the selection at once, with no delay.
- **The prompt opens with the current theme selected,** wherever the history puts it in the list,
  so opening it changes nothing drawn.
- **No row selected** (what is typed matches nothing) draws the current theme. So does another
  prompt opened over it, until that one closes.

### Only drawing reads it

- **The choice changes on `RET` alone,** as before: `load-theme` runs, says `Theme: <name>` and
  the choice is remembered on disk (ADR 0089, ADR 0108).
- **So no exit has anything to put back:** `C-g`, an error, the prompt closing any other way, or
  a restart while it is open, leave the theme chosen, and the next frame is drawn in it.
- **A preview writes nothing.** The theme file's writer compares the chosen theme, which a preview
  never changes. `config.toml` is not written, as before.
- **What reads the choice keeps reading it:** the restart's handoff, the menus' mark, the
  configuration's default and the candidates' `current`. The dev socket's `get-state` says the
  chosen theme.

### The agent channel

- `load-theme` stays `Reach::Person`, and the channel opens no prompt, so an agent can neither
  run it nor preview with it. An agent's picture of the frame while the person previews shows the
  theme drawn. Nothing the channel's `state` says changes.

### Cost

- A preview is a switch, so a move costs one frame (ADR 0089): the text uniform and the frame's
  instances. Nothing is shaped, rasterized or highlighted again: syntax spans keep faces, not
  colours. Each terminal takes its new palette on its own thread, and an icon is drawn again once
  per theme drawn.
- The frame compares the theme it should draw with the one it drew, so moving through the list
  faster than frames switches at most once a frame.

### Where it lives

- **`oso-core`** (`editor/themes.rs`): `Editor::open_theme_prompt` opens the prompt over the
  themes with the current one selected and keeps its id; `Editor::drawn_theme` and
  `Editor::drawn_theme_name` give the theme to draw. `Editor::theme_candidates` becomes private.
- **`oso`:** the dispatcher opens `load-theme`'s prompt with `open_theme_prompt`; the frame
  (`app/draw.rs`), a terminal started meanwhile and the browser's icons read the drawn theme.
- **Public API:** `+open_theme_prompt`, `+drawn_theme`, `+drawn_theme_name`,
  `-theme_candidates`. No new crate, crate edge, dependency, module or trait, and no `unsafe`.

### Tests

- `oso-core` (`editor/themes.rs`): the prompt opens on the current theme over its history; the
  selection is drawn and nothing is chosen; `C-g` draws the chosen theme; a prompt over it draws
  the chosen theme until it closes.
- A scenario (`dispatch/complete_tests.rs`): `C-p`, text that matches nothing, `C-g` and `RET`.

## Changes to accepted ADRs

The status of ADR 0089 gains `0291`.

- [ADR 0089](0089-built-in-themes-switched-at-run-time.md), "Commands and the key": "`load-theme`
  reads a theme's name through a completion (ADR 0076), with the current one shown, and switches
  to it" becomes: it reads the name with the current one selected, draws the frame in the theme
  selected while its prompt is the innermost, and switches to it on `RET`.
- ADR 0089, "The choice is editor state": the editor also gives the theme to draw, which is the
  theme `load-theme`'s prompt selects while it is the innermost, else the current one. The app
  draws each frame with that one.

## Consequences

- A theme can be seen before it is chosen, and leaving the prompt any way leaves the theme as it
  was, with no code to put it back.
- What draws must read the drawn theme and what remembers must read the chosen one; a new reader
  picks one of the two.

## Alternatives considered

- **Switching the theme and putting it back on every exit,** as consult does: each exit, a
  restart and the theme file's writer would need to know of the preview, and one missed path
  would leave or write the wrong theme.
- **Previewing only on `C-M-n` and `C-M-p`,** as ADR 0233's keyed previews: a switch costs one
  frame, so following the selection costs nothing worth a key.
- **Opening on the first row, as other completions do:** the history or the order could put
  another theme first, and opening the prompt would change the frame.
