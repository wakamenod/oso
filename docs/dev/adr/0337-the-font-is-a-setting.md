# 0337. The font is a setting

- Status: Accepted (the author, 2026-12-21), amended by 0338 (a family `set-font` chose
  goes first, and a restart carries it), 0339 (ligatures are a setting),
  0344 (the font's one-cell forms are drawn) and 0376 (a theme's font goes before those named)
- Date: 2026-12-21

## Context

oso draws its text in SF Mono, then Menlo, as constants in the tip crate
([ADR 0036](0036-text-system-and-glyph-atlas.md), "Default font"), and
[ADR 0324](0324-font-size-line-height-and-zoom.md) made the size and the line height settings
but kept the families constants. CJK and emoji come from the OS's fallback cascade, each glyph
in its one or two cells ([ADR 0052](0052-glyphs-stay-in-their-cells.md)).

The author is building a composite font whose ASCII is exactly half an em wide and whose
Japanese is exactly one em, so that its Japanese should come from that font, not from the
fallback. Box drawing and block elements stay oso's own shapes, drawn to the cell by `sprite/cells.rs`
(ADR 0324, "What is drawn in a taller row").

Two things made this small:

- CoreText already gives the primary font the first pick of every character, and sends to the
  cascade only what it lacks. A font with its own Japanese is used for it with no change to the
  fallback.
- ADR 0324 already reloads the fonts at run time: a change of what they are loaded for loads
  both text systems again, empties the atlas and the shaping cache, and lays the frame out on
  the new cells.

The author answered the survey's questions on 2026-12-21.

## Decision

### The setting

- **`[ui] font`** takes a font family's name, or a list of them tried in order (the author,
  2026-12-21):

  ```toml
  [ui]
  font = "Go Mono Square UD"
  font = ["Go Mono Square UD", "Menlo"]
  ```

- **Family names only, never a file's path.** A name is matched against the family
  name of the font CoreText finds, case ignored, as the defaults are, so a PostScript name or a
  full name with its style does not match. oso reads no font file of its own: only what the OS
  has installed is used.
- **Bounds:** at most 16 names, each trimmed. An empty name, a value that is no name, and the
  names past 16 are reported as other settings' problems are, and left out. An empty list is
  no setting.
- **SF Mono, then Menlo, are tried after the families named,** and alone without the setting.
- **A change applies at once,** as `font_size` does. A zoom keeps the family.

### When a family is missing or is not monospaced

- **Missing:** the next is tried, then the defaults. Once the fonts loaded, oso says in the echo
  area and `*Messages*`: `[ui] font: "X" is not installed; using Menlo`, or `none of "X", "Y" is
  installed` for a list.
- **Not monospaced:** it is used anyway, and oso says so once: `[ui] font: "X" is not
  monospaced; each character is centered in cells as wide as its M` (the author). A font is
  monospaced when every printable ASCII character it has is as wide as its `M`, to a thousandth.
  Its cells are `M`'s width, as every font's are, and each cluster is centered in its cells
  (ADR 0036).
- **Said once for each value** of the setting: a zoom, a display's scale and a reload of the
  same value say nothing again. Nothing is said without the setting, nor where no text backend
  exists.
- **Other widths:** a full-width glyph exactly two cells wide fills them; one wider than its
  cells loses its sides, as a fallback font's does now (ADR 0052).

### Styles

- **Unchanged:** a style's font is the primary family's own bold, italic or bold italic font,
  found by CoreText's symbolic traits, and a family without the style is shaped regular, with
  nothing synthesized (ADR 0036, as amended by ADR 0165). A composite font's bold Japanese is
  its Bold face's, if it has one.

### How it is done

- **`oso-platform`'s `TextSystem` gains `monospaced()`,** true by default, which the CoreText
  system answers from its primary font (`coretext/monospace.rs`, no `unsafe` of its own). It
  reads the font, so the tip crate asks once a load, and only for a family the setting named.
- **The tip crate tries each family alone** (`text::load_used`), the named ones and then the
  defaults, so that it knows which one it used. `text::Font` carries the families, shared, so
  comparing the font in force with the one loaded after each event costs a pointer's comparison.
- **`App::sync_font`** reloads on a change of the families as on one of the size, and says what
  is wrong with them (`App::say_font`) once the view's fonts are of a value not yet said of.
- **The restart does not carry the family** (the author, 2026-12-21): the configuration is read
  again, as for `font_size`.

### Linux and Windows

- They have no text backend yet (ADR 0036), so the setting is read and changes nothing. A
  family's name is what DirectWrite (`FindFamilyName`, then a weight and a style) and fontconfig
  take as well; fontconfig always answers with some font, so its backend checks the family it
  gives, as CoreText's does.

## Changes to accepted ADRs

- [ADR 0036](0036-text-system-and-glyph-atlas.md), "Default font": "`SF Mono`, then `Menlo`, at
  13 pt, as constants in the tip crate until configuration exists". Now `SF Mono`, then `Menlo`,
  are the families tried after those `[ui] font` names, and alone without it.
- [ADR 0036](0036-text-system-and-glyph-atlas.md), "The trait": `TextSystem` has `monospaced()`
  besides `metrics()`, `shape` and `rasterize`.
- [ADR 0324](0324-font-size-line-height-and-zoom.md), "Changes to accepted ADRs": "The families
  stay constants." They are a setting now, and the defaults stay constants.

## Consequences

- A composite font draws its own Japanese, at exactly two cells, with no fallback.
- Each start where the window opens before the configuration is read draws its first frames in
  the default font, then in the configured one, as ADR 0324 says of `font_size`.
- A missing family costs one failed lookup at each load, as SF Mono does on a Mac without it.
- **Cost,** measured on 2026-12-21 in a release build on an Apple Silicon Mac at scale 2: a
  family's first load in a process takes 0.7 to 11 ms, later loads 3 to 18 µs, and
  `monospaced()` 0.3 to 21 µs. A zoom with a named family pays the last once more.
- **Cells are whole pixels** (ADR 0036): a font whose ASCII is half an em wide fills its cells
  exactly where half the size is a whole number of pixels, as 13 pt at scale 2 (13 px cells,
  Japanese 26 px). At scale 1 the cell is 7 px for 6.5, so ASCII has half a pixel to spare on
  each side, and Japanese 13 px sits in the middle of 14.
- **A known limit: ligatures across a style's boundary** (the author: it does not block this).
  `Placer::place` ends a span where the style changes, so a shaper cluster crossing from text
  to a label is cut to its first cell, and the next grapheme's cell stays empty
  (`open-questions.md`, ADR 0052). Menlo forms no such cluster; a configured font with
  programming ligatures may.
- **Tested with fonts every Mac has:** Monaco as a named family, with no bold or italic;
  Helvetica as one not monospaced; a name no font has, alone and in a list; Hiragino Sans for a
  primary font's own Japanese, against Menlo's fallback. No font is installed or registered for
  the tests.

## Alternatives considered

- **One family only:** simpler, but one configuration shared by machines with different fonts
  would fall back to Menlo on those without the first.
- **A separate CJK family:** needs a cascade list of oso's own
  (`kCTFontCascadeListAttribute`); a composite font does not need it. Add it if asked.
- **A font file's path:** oso would read and register a file it is pointed at, beyond the OS's
  installed fonts.
- **Refusing a font that is not monospaced:** the author chose to use it and say so.
- **CoreText's monospaced trait:** it comes from the font's own tables, not from its widths, and
  a composite font whose Japanese is twice as wide may or may not set it.
- **Asking the platform which family it loaded,** by a new method or a field: trying each family
  alone in the tip crate tells the same with no new API.
- **Carrying the family through a restart:** would spare the default font's frames after a
  restart, but not after a start, and adds state to the handoff (the author: not for now).
