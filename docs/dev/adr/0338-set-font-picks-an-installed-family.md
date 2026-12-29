# 0338. `set-font` picks an installed family

- Status: Accepted (the author, 2026-12-21), amended by 0376 (picking the font the theme names
  goes back to the settings)
- Date: 2026-12-21

## Context

[ADR 0337](0337-the-font-is-a-setting.md) made the font family a setting, `[ui] font`, that
applies at once. Trying a font still means knowing its family's exact name and editing
`config.toml`.

The author asked for a command that chooses the font from inside oso: `M-x` lists the installed
monospaced fonts and switches to the chosen one at once, and the configuration file is not
written back; the next start uses the setting again (the author, 2026-12-21).

What the survey found, on 2026-12-21, in a release build of a scratch probe on an Apple Silicon
Mac with 262 installed families:

- CoreText lists the families a person sees with `CTFontManagerCopyAvailableFontFamilyNames`, in
  about 11 ms. Making each family's font and reading its widths takes 40 ms warm and 160 ms cold,
  2.4 ms at most for one family.
- CoreText's monospaced trait marks 16 families and misses a composite font whose Japanese is
  twice as wide; ADR 0337 turned it down for this reason.
- ADR 0337's own test counts a font without an `M` as monospaced, so 53 more families pass it:
  fonts of symbols, emoji and other scripts, which have no Latin letters to draw code in.

## Decision

### The command

- **`set-font`** (the author, 2026-12-21), in `M-x`, reads a family in a prompt that completes
  over the installed monospaced families (`ArgSpec::Listed`, ADR 0121). Its reach is `Person`, as
  `load-theme`'s is: it changes how everything looks.
- **Each row is the family's name**, not a sample drawn in it: the completion list is drawn in the
  frame's one font. The families `[ui] font` names come first, in its order, then the rest from A
  to Z, case ignored. The family drawn in says `in use`, and each configured one `[ui] font`.
- **No preview** while moving through the rows (the author, 2026-12-21): each load costs up to
  11 ms and empties the glyph atlas. `RET` switches.

### The list

- **Listed on a thread, `oso-font-list`, at each opening** of the prompt, so that a font installed
  since is offered. The prompt opens at once and waits for its rows, as `review-start`'s pull
  requests do (ADR 0322): what is typed meanwhile stays, and `RET` waits for them.
- **A family is listed when its font has every printable ASCII character, each as wide as its
  `M`** to a thousandth. This is ADR 0337's test without its leniency: a font lacking a
  character fails. A composite font whose ASCII is half an em passes, whatever its Japanese.
- **`oso_platform::text::monospaced_families()`** does it: CoreText's list, then each family's
  font through the same lookup as a load (`font_named`), tested by `monospace::throughout`. Its
  `unsafe` is one block, in `coretext/families.rs`. It needs objc2-core-text's `CTFontManager`
  feature (the author, 2026-12-21), which adds no crate and leaves `Cargo.lock` as it is.

### The choice

- **The family chosen is tried first**, then `[ui] font`'s, then SF Mono and Menlo, each alone,
  as ADR 0337 tries them. It is kept in the editor beside the size zoomed to (`Editor::chosen_font`,
  `Editor::choose_font`), and the host makes the families' list again only when the choice or the
  setting changes, so that comparing fonts after each event stays a pointer's comparison.
- **It applies at once** and the echo area says `Font: X until the next start; [ui] font = "X"
  keeps it`. Nothing is written to `config.toml`.
- **Picking the family `[ui] font` uses** (the default where it names none installed) drops the
  choice: `Font: X, as configured`.
- **A zoom and a display's scale keep it.** A change of `[ui] font` in the file drops it, as a new
  `font_size` replaces a zoom (ADR 0324); a look that finds the same value keeps it.
- **oso's own restart carries it,** as it carries a zoom (the author, 2026-12-21): the state's
  `font` key, a name of at most 256 bytes with no control character, else dropped. It guards
  nothing, so `STATE_VERSION` stays; an older build draws the configured families. A new start
  uses the setting.
- **A family gone since it was listed** is not used: `Font: "X" is not installed`, and the choice
  is dropped.

### Linux and Windows

- `monospaced_families()` gives none where no text backend exists (ADR 0036), and the prompt says
  `Fonts can be chosen only on macOS for now`.

## Changes to accepted ADRs

- [ADR 0337](0337-the-font-is-a-setting.md), "The restart does not carry the family": it still
  does not carry `[ui] font`, which the configuration gives again; it carries the family
  `set-font` chose.
- [ADR 0337](0337-the-font-is-a-setting.md), "The setting": the family `set-font` chose is tried
  before those `[ui] font` names, until the setting changes or the next start.

## Consequences

- A font can be tried in a few keys, and kept by copying the line the echo area shows.
- Each opening of the prompt reads every installed family's font on a thread: tens of
  milliseconds, or more on a Mac with thousands of fonts, before the rows come.
- ADR 0337's lenient test stays for the setting: a font named there without Latin letters is used
  and nothing is said. The list's stricter test does not change that path.

## Alternatives considered

- **Each row drawn in its own font:** needs a text system and atlas per family in the renderer.
- **A preview as the selection moves,** as `load-theme`'s (ADR 0291): a load per row moved. Add it
  if asked.
- **Every family, or those CoreText marks monospaced:** the first offers fonts that cannot draw
  code; the second misses composite fonts.
- **Listing with an empty font descriptor's matches**, which needs no new feature: the same
  families in 60 to 80 ms, by a use Apple documents less clearly.
- **Writing the choice to `config.toml`:** the author chose not to.
- **Dropping the choice at a restart,** as ADR 0337 does with nothing to carry: the author chose to
  carry it, as a zoom is.
