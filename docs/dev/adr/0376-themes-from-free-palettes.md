# 0376. Themes from freely licensed palettes, and a theme's font

- Status: Accepted (the author, 2026-12-29); "What the eleven others needed, as amended" (the author, 2026-12-30);
  "A theme's font, as built" (the author, 2026-12-30)
- Date: 2026-12-29

## Context

- **oso has three themes, all its own:** `dark`, `light` and `dusk`
  ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)). The author wants more to choose from, most of them dark, among them palettes
  that many people know from other editors, each with a font.
- **Two accepted decisions stand against that.** [ADR 0027](0027-theme.md) (2026-11-03) says that oso ships its own themes with no palette
  data copied, and that a test holds every pair to 7:1. ADR 0089 (2026-11-08) says "No palette is copied from another theme" and holds text
  that is read to 7:1 in every theme.
- **The palettes people know do not reach 7:1.** Of thirteen looked at, none does everywhere. Their comments are the faintest, at 2.7:1 to
  6.6:1 on the background. A palette moved to 7:1 looks like another one.
- **Their licences allow a copy.** Each was read in the palette's own repository on 2026-12-29: MIT for twelve and Apache-2.0 for one.

The author chose from pictures of oso itself drawn in fourteen candidates, and took all of them.

## Decision

**oso takes in palettes whose licence is free, names each one's author and licence, and does not ask 7:1 of them** (the author, 2026-12-29;
proposed by the session that built it). **This undoes ADR 0027 and ADR 0089 on these two points.** They hold as before for oso's own themes.

### 1. The themes

Fourteen beside `dark`, `light` and `dusk`:

| Name | Kind | Palette | Licence | Fonts it names, in order |
|---|---|---|---|---|
| `amber` | dark | oso's own | oso's | Go Mono Square UD, Go Mono |
| `dracula` | dark | Dracula Classic | MIT | JB Mono Square, JetBrains Mono |
| `alucard` | light | Alucard Classic | MIT | JB Mono Square, JetBrains Mono |
| `tokyo-night` | dark | Tokyo Night | Apache-2.0 | OpenMono Square, OpenMono |
| `catppuccin-mocha` | dark | Catppuccin Mocha | MIT | JB Mono Square, JetBrains Mono |
| `kanagawa-dragon` | dark | Kanagawa Dragon | MIT | Go Mono Square UD, Go Mono |
| `rose-pine` | dark | Rosé Pine | MIT | Commit Mono Square, Commit Mono |
| `gruvbox-dark-hard` | dark | Gruvbox, dark hard | MIT | Pencil Mono Square, PT Mono |
| `moonfly` | dark | moonfly | MIT | OpenMono Square, OpenMono |
| `oxocarbon` | dark | oxocarbon | MIT | Oxo Mono Square, IBM Plex Mono |
| `vague` | dark | vague | MIT | OpenMono Square, OpenMono |
| `cyberdream` | dark | cyberdream | MIT | Geist Mono Square, Geist Mono |
| `flexoki-light` | light | Flexoki light | MIT | Go Mono Square UD, Go Mono |
| `everforest-dark-hard` | dark | Everforest, dark hard | MIT | BIZ UDGothic |

- **`amber` is oso's own warm palette,** and keeps every rule of oso's own themes.
- `dark` stays the default, and `<f5>`'s pair stays `dark` and `light`.
- They come in steps: the rules with the first three, then the other eleven, then the fonts.

### 2. What is the palette's, and what is oso's

- **The text, the background, highlighted code and a terminal's colours 1 to 6 are the palette's, unchanged,** as its own editor theme uses them.
- **But comments:** in a dark theme whose comments are under 4.5:1 on the background, they are made lighter, their hue kept, until they reach it
  (the author). A light theme's stay as they are.
- **The rest is oso's:** the bands, the chips, the marks, the small quiet words and the states, for which the palettes have no colour. They start
  from the palette's hues.
- **Where a palette's colour is the one oso gives a mark, the mark moves, never the palette.** Dracula's keywords are the pink a shell command has
  ([ADR 0374](0374-a-shell-command-from-the-composer.md)), so the command's pink is another shade there.

### 3. Contrast

- **oso's own words and marks keep 4.5:1 and 3:1 in every theme,** where ADR 0089 asks 4.5:1 or 3:1 of them, and 4.5:1 where it asks more.
- **A palette's code colours keep at least 3:1 on the background.** On the current line and on coloured bands each theme has a floor of its own, as
  measured, written in the test. A new colour or band cannot take it lower unseen.
  - The lowest is `dracula`'s: its comments are 3.1:1 on a review's bands. The author saw them beside a lighter one (`#94a6db`, 4.0:1 there) and kept
    them (2026-12-29).
- **One test asks less of these themes:** code faded as unnecessary by a language server (`faded_text_is_read_on_the_background_and_the_band`) must be dimmer than
  it was, except where the plain colour is under 5.5:1 already. There it must only not fall below 4.5:1, or below the plain colour if that is less.
- **Every rule about what must be told apart holds in every theme:** an escape from code, a question from buffer text, a failure from a warning.

### 4. Notices

- **`crates/oso-render/third-party.md` lists each palette** with its author, its repository, the revision read, its licence and what oso changed. The
  licences' texts are in `crates/oso-render/licenses/`, unchanged.
- **A test fails for a theme with a palette of others that has no entry or no licence text.**
- **A palette whose licence is not clearly free is not taken in.** A value found only where no licence is stated is not copied either: four shades
  of Dracula's and Alucard's panels and current line are on its web site alone, so oso mixes its own.
- The notices do not yet go with a built oso, as those of the terminal's library do not ([open questions](../open-questions.md)).

### 5. Where it lives

- `oso-render`'s `theme/palettes/` has a file per theme: the palette's colours by its own names, then what each of oso's names is. Themes stay Rust
  constants, and nothing is parsed at the start.
- **A frame resolves no theme.** What draws a page's chips after each frame made every theme again to read one. It asks the renderer for the
  theme it draws in instead: `RenderState::theme`.

### 6. A theme's font

- **A theme may name a font, and it wins over `[ui] font`** (the author). `[theme] font = false` leaves the font to `[ui] font` (the author asked for
  one such setting).
- The order is: the family `set-font` chose, the theme's, those `[ui] font` names, SF Mono, Menlo. `dark`, `light` and `dusk` name none.
- **`set-font`'s choice stays through a change of theme,** until the next start or a change of `[ui] font`, as
  [ADR 0338](0338-set-font-picks-an-installed-family.md) says.
- **`load-theme`'s preview shows the colours alone.** The font follows on `RET`: a first load takes up to 11 ms and empties the glyph atlas.
- **oso ships no font,** and fetches a theme's only after a yes ([ADR 0377](0377-a-themes-font-is-fetched-after-a-yes.md)). A family that is not
  installed is passed over for the next in the order, and oso says so once, leaving out a family it cannot fetch.

### 7. What the eleven others needed, as amended

*Accepted, 2026-12-30.* Their palettes were read again, value by value, at the revisions named in `third-party.md`. Unchanged, they do not
meet four of the rules above and of the tests. Each is loosened as little as it must be, for palettes of others alone; oso's own themes
keep every number.

- **`oxocarbon`'s terminal has its red, green and yellow where a program expects them.** Its editor theme gives a terminal a blue for red
  (`#33b1ff`), a purple for green and a green for yellow, so that a failed test would be printed in blue. oso puts the palette's `#ee5396`,
  `#42be65` and `#ff7eb6` there, and its purple `#be95ff` for magenta. In every other theme the colours 1 to 6 are where the palette's author has them.
- **`gruvbox-dark-hard`'s terminal red is `#cc241d`, at 2.996:1 on the background.** So "at least 3:1" is meant rounded; the test asks 2.99:1.
- **Text in a window without focus, dimmed:** the tests ask 2.3:1 of every colour at the default translucency and 1.9:1 at the most.
  - A palette's code colours are asked 2.2:1 and 1.8:1. `rose-pine`'s keywords (`#31748f`) have 2.29:1 and 1.88:1. `flexoki-light`'s yellow
    (`#ad8301`) has 2.26:1 and 1.87:1, and its comments (`#878580`) 2.29:1 and 1.88:1.
  - The text itself is asked 5.0:1 at the default. `everforest-dark-hard`'s (`#d3c6aa`) has 4.82:1, and a palette's is asked 4.8:1.
- **On a review's bands** the lowest is no longer `dracula`'s: `rose-pine`'s keywords, 3.4:1 on the background, are 2.5:1 there, and
  `flexoki-light`'s comments 2.85:1.

### 8. A theme's font, as built

*Accepted, 2026-12-30.*

- **A theme names a list of families** (the author, 2026-12-29), tried in order, as `[ui] font` may: first a family with Japanese at exactly two
  cells, made from the Latin font, then that Latin font. The table in section 1 has them.
- **Which font follows the theme kept,** not the one `load-theme` previews, and `<f5>` changes it with the theme.
- **What is said, and when.** When none of a theme's families is installed, oso names them and the family it uses instead, once for each theme until
  the next start. When the first is missing and a later one is there, it says nothing. What is wrong with `[ui] font`'s families is said when they are
  tried, so not while a theme's font is drawn.
- **`set-font`** lists the theme's families first, then those of `[ui] font`. Picking the family drawn in without a choice goes back to the settings,
  as ADR 0338 has it for `[ui] font`'s. Picking another in a theme that names a font says that `[theme] font = false` and `[ui] font` keep it, since
  `[ui] font` alone would not.
- **`[theme] font`** is `true` unless the file says `false`. A change applies at once, and does not drop a family chosen.

## Changes to accepted ADRs

**[ADR 0027](0027-theme.md)** (Theme):

- "oso ships its **own** dark and light themes, built on the same principles. No code or palette data is copied from the modus themes." Now oso
  ships others' palettes too, where the licence is free and named.
- "A test computes the WCAG contrast ratio of every intended foreground and background pair and fails below 7:1." Now, as amended by ADR 0089, that
  is so for oso's own themes. A theme with a palette of others has the floors above.

**[ADR 0089](0089-built-in-themes-switched-at-run-time.md)** (Built-in themes):

- "No palette is copied from another theme (ADR 0027)." No longer so.
- "**7:1 for text that is read**" holds for oso's own themes: `dark`, `light`, `dusk` and `amber`.
- "Nothing is shaped or rasterized again, and no cache is cleared", of a switch. This holds for a switch between themes of one font.

**[ADR 0337](0337-the-font-is-a-setting.md)** (The font is a setting): "SF Mono, then Menlo, are tried after the families named". The theme's family is
tried before those named, unless `[theme] font = false`.

**[ADR 0338](0338-set-font-picks-an-installed-family.md)** (`set-font` picks an installed family): picking "the family `[ui] font` uses" goes back to the
setting. Where the theme names a font, it is the theme's that does.

## Consequences

- A person finds a palette they know, and code in it is harder to read than in oso's own themes. The guide says which are oso's own.
- Each theme's colours are tested by the same rules, so a new face needs a colour in seventeen themes.
- A palette changed by its author is not followed. It is updated by hand, with its entry.

## Alternatives considered

- **Holding the borrowed palettes to 7:1:** most of their colours would move, and they would no longer look like themselves.
- **Only palettes of oso's own, in their style:** no notices to keep, but not what a person who asks for one by name wants.
- **The palettes' comments as they are:** true to the source, but 2.7:1 is hard to read, and comments are read all day.
- **Reading themes from files:** a person could add any palette. It is still an open question.
- **The person's font over the theme's:** one font everywhere, but a theme's would then never be seen by a person who set one.
