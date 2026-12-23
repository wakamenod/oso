# 0344. The font's one-cell forms are drawn

- Status: Accepted (the author, 2026-12-23)
- Date: 2026-12-23

## Context

oso gives a character its cells by its East Asian Width, and one of ambiguous or neutral width,
such as `→` or `…`, one cell ([ADR 0035](0035-sumtree-rope-and-cell-grid.md)). Since the font is a
setting ([ADR 0337](0337-the-font-is-a-setting.md)), a font may draw such a character two cells
wide. Its glyph is centered in its one cell and cut at both edges
([ADR 0052](0052-glyphs-stay-in-their-cells.md)), so `→` loses its head.

Measured on 2026-12-23 with CoreText on an Apple Silicon Mac, at 13 pt and scale 2, over about
12,000 symbols and letters:

- **OpenMono draws 328 one-cell characters two cells wide:** arrows, `…`, `—`, `■`, `○`, `※`, `⌘`
  and others. `→` loses 47% of its ink, `…` 67%.
- **It has one-cell forms of 323 of them,** behind the OpenType feature `NWID`.
- **Menlo, JetBrains Mono and SF Mono draw none** of their own glyphs wider than a cell there.

## Decision

- **oso turns `NWID` on in every font of the family drawn in** (the author, 2026-12-23): regular,
  bold, italic and bold italic, a heading's larger font, and a family `set-font` chose.
- **Always on, with no setting** (the author, 2026-12-23). A font without the feature ignores it,
  so nothing is asked of the font first.
- **It does not depend on `[ui] ligatures`** (the author, 2026-12-23). Without ligatures the four
  features of [ADR 0339](0339-ligatures-are-a-setting.md) are off as before, and `NWID` is on
  either way.
- **Fallback fonts are not touched.** CoreText passes the setting to none of the fonts it falls
  back to, so Japanese and emoji keep their fonts and glyphs.
- **The cells do not change.** Columns still come from the characters, never from the font.

### How it is done

- `coretext/ligatures.rs` sets `NWID` to 1 beside the features it turns off, in the same copy of
  the font (`kCTFontFeatureSettingsAttribute`). With ligatures on, the font is now a copy too.
- **Linux and Windows** have no text backend yet
  ([ADR 0036](0036-text-system-and-glyph-atlas.md)), so nothing changes there. Theirs ask for the
  same feature: DirectWrite and HarfBuzz take it by the same tag.

## Changes to accepted ADRs

- [ADR 0339](0339-ligatures-are-a-setting.md), "On leaves the font as it is opened, with the
  features it turns on itself": on, the font is opened with `NWID` as well.
- [ADR 0337](0337-the-font-is-a-setting.md), "one wider than its cells loses its sides": this now
  holds for a glyph the font has no one-cell form of, and for a fallback font's.
- [ADR 0052](0052-glyphs-stay-in-their-cells.md) and
  [ADR 0035](0035-sumtree-rope-and-cell-grid.md) stay as they are.

## Consequences

- With OpenMono, `→`, `⇒`, `…`, `—`, `■` and the like are drawn whole, in the font's own design.
- **Some are still cut:**
  - `⟵`, `⟶`, `⟷`, `⥈` and `⬰`, which have no one-cell form;
  - `◯`, `⇱`, `⇲` and `⨀`, whose one-cell forms still lose 14 to 23% of their ink;
  - letters that reach past an advance of one cell, nearly all Greek capitals with breathing
    marks;
  - fallback fonts' glyphs, such as `①` from a Japanese font.
- **11 characters of two cells become small** in the middle of their cells, as the font has
  narrow forms of them too: `⌚⌛⏩⏪⏫⏬⏰⏳◽◾❌`. The author wants them at their full size
  (2026-12-23), which is left for a later step.
- OpenMono's printable ASCII and its other one-cell glyphs are the same with the feature on or
  off. So is every glyph of Menlo, Monaco, JetBrains Mono and Go Mono that was tried.
- A Japanese font named as the main font, with the feature, may draw its own glyphs narrower.
- **Cost:** a row of 80 characters with four arrows in OpenMono takes 6.8 µs to shape instead of
  4.0, once for each row that changes. Menlo shows no clear change.
- **Tested with fonts every Mac has:** none has `NWID`, so the tests check which features are asked
  for, that one turned on reaches the glyphs (`hwid` of Hiragino Sans), and that Menlo and its
  fallback fonts draw the same. OpenMono was measured by hand.

## Alternatives considered

- **A setting:** nobody asked to have the glyphs cut. Add one if asked.
- **Shrinking a wide glyph to its cell:** works for any font, fallback fonts too, but an arrow
  comes out thin and small, or squeezed. The author found both a bit off.
- **Two cells for a character the font draws two cells wide:** its full size, but columns would
  depend on the font, so tables and wrapping would shift with it.
- **Drawing over the blank cell after it:** no column moves, but the space after an arrow is lost,
  and its size would depend on what follows it.
- **Placing every glyph at its own advance, in pixels:** the author keeps the grid.
- **Ambiguous width as two cells:** covers only 58 of the 328 characters, and widens Greek and
  Cyrillic letters that fit in one.

## As built

### The characters of two cells keep their full forms (2026-12-23)

- **`⌚⌛⏩⏪⏫⏬⏰⏳◽◾❌` are shaped without `NWID`** (the author, 2026-12-23), so each fills its two
  cells as before. The rest of the row keeps its one-cell forms.
- **How:** the row stays one line of CoreText's. Each of these characters gets, for its range, a copy
  of the style's font with `NWID` off (`coretext/full_forms.rs`), and CoreText splits its run there.
  The copy is made when one is first shaped.
- **The range is the whole grapheme.** With a font change inside one, `⏩` and U+FE0F would no longer
  be an emoji.
- **The list is fixed:** shaping does not know a character's cells, which `oso-core` decides, and
  passing them in would change `TextSystem`. It is exact for the font measured. Another font with
  `NWID` may need more characters in it.
- **Cost:** a row with none of them is only searched for them. A row of 80
  characters with four took 32 µs to shape in a trial outside oso, instead of 15, once for each
  time it changes.
