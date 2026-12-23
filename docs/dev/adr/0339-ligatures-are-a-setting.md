# 0339. Ligatures are a setting

- Status: Accepted (the author, 2026-12-22), amended by 0344 (the font's one-cell forms are
  always on)
- Date: 2026-12-22

## Context

[ADR 0337](0337-the-font-is-a-setting.md) made the font a setting, and a coding font may bring
rules that draw `>=`, `=>`, `!=` or `->` as one joined form. The author asked for a setting that
stops this (the author, 2026-12-22).

What was found on 2026-12-22, with CoreText on an Apple Silicon Mac:

- **The forms come from `calt`,** OpenType's contextual alternates, in the two coding fonts
  checked, OpenMono and JetBrains Mono. OpenMono's do not change with `liga`, `clig` and `dlig`
  off, nor with `kCTLigatureAttributeName` at 0. Menlo and Monaco have none.
- **No characters are merged.** Each still has a glyph of its own, as wide as a cell. OpenMono
  gives the characters of a pair other glyphs, one or both of which reach into the other's cell;
  JetBrains Mono leaves the first empty and draws the whole form in the last, reaching left.
- **oso cuts those forms today.** A glyph paints only the cells of its cluster
  ([ADR 0052](0052-glyphs-stay-in-their-cells.md), which foresaw this in its consequences), and
  each of these is a cluster of one cell. The share of the ink outside the cells, which is lost:

  | | `>=` | `!=` | `->` | `=>` | `===` | `&&` |
  | --- | --- | --- | --- | --- | --- | --- |
  | OpenMono | 47% | 48% | 22% | 12% | 5% | 0% |
  | JetBrains Mono | 52% | 50% | 30% | 42% | 68% | 48% |
  | Either, with the four features off | 0% | 0% | 0% | 0% | 0% | 0% |

## Decision

- **`[ui] ligatures`**, `true` or `false`, says whether the font joins characters by its own
  rules (the author, 2026-12-22, asked for the setting).
- **Off by default** (the author, 2026-12-22): on, the forms above are drawn with parts missing.
  Menlo looks the same either way.
- **Off turns off four OpenType features:** `calt`, `liga`, `clig` and `dlig`. What a script
  needs to be read stays on: `ccmp`, `rlig`, `locl` and the placing of marks. On leaves the font
  as it is opened, with the features it turns on itself.
- **It covers every font of the family drawn in:** regular, bold, italic and bold italic, a
  heading's larger font, a family `set-font` chose
  ([ADR 0338](0338-set-font-picks-an-installed-family.md)), and the family's own Japanese if it
  has any.
- **Fallback fonts keep their own rules.** CoreText passes the settings to none of the fonts it
  falls back to: Japanese, emoji and Devanagari have the same fonts and glyphs either way.
- **A change applies at once,** as `[ui] font` does. It keeps a zoom and the family chosen, and
  says nothing. A restart carries nothing of it: the configuration is read again.

### How it is done

- **`FontRequest` gains `ligatures`.** Without it the CoreText system draws in a copy of the font
  whose descriptor has the features at 0 (`kCTFontFeatureSettingsAttribute`), made in
  `coretext/ligatures.rs`. It needs no new dependency or feature of one.
- **A style's font gets the settings again.** A copy by symbolic traits kept them when tried, but
  nothing documents that.
- **`text::Font` holds it,** so `App::sync_font` loads the fonts again when it changes.
- **Linux and Windows** have no text backend yet (ADR 0036), so the setting is read and changes
  nothing. DirectWrite and HarfBuzz take the same features by the same tags.

## Changes to accepted ADRs

- [ADR 0337](0337-the-font-is-a-setting.md): a font named is drawn without its ligatures unless
  `[ui] ligatures` is on.
- [ADR 0337](0337-the-font-is-a-setting.md), "A known limit": it says that a configured font's
  cluster may be cut where the style changes. Off, the four features form no such cluster. On,
  the limit stays, and the fonts checked meet ADR 0052's wider one instead: their forms are cut at
  every cell's edge, whatever the styles.
- [ADR 0052](0052-glyphs-stay-in-their-cells.md) stays as it is.

## Consequences

- A coding font shows each character as typed, whole and in its cell.
- With ligatures on, a font like those above draws damaged forms until the renderer lets a glyph
  paint the cells of the characters it is joined with. That is a change to ADR 0052, left open in
  `open-questions.md`.
- `calt` also does other things in some fonts, such as raising a colon between digits. Off stops
  those too.
- A font whose Arabic needs `calt` or `liga` to join its letters, rather than `rlig` and the
  positional forms, would lose that where it is the font named. Fallback Arabic is unchanged.
- **Cost:** the copy takes about 13 µs a font. A row of 80 characters in OpenMono takes 7 µs to
  shape without the features and 21 µs with them; in Menlo 1.5 µs either way.
- **Tested with fonts every Mac has:** Helvetica, whose `liga` joins `fi`, in every style, and the
  system's font, whose `calt` raises the colon in `12:34`. No family that can be named on every
  Mac was found with a `calt` that changes ASCII.

## Alternatives considered

- **On by default,** as the font's designer has it: right once the forms are drawn whole; today
  it shows them cut.
- **`kCTLigatureAttributeName` at 0:** simpler, but it leaves `calt` on, so nothing changes in
  these fonts.
- **Drawing the forms whole now:** needs a rule for which cells a glyph may paint beyond its own,
  and what the cursor and a change of color do inside a form. The setting asked for does not need
  it.
- **A list of OpenType features to turn on and off:** more than was asked. Add it if asked.
- **Naming a family without such rules:** some fonts come in a second family without them, but
  not all.
