# 0345. Enclosed numbers and letters take two cells

- Status: Accepted (the author, 2026-12-23)
- Date: 2026-12-23

## Context

A character of ambiguous East Asian Width takes one cell
([ADR 0035](0035-sumtree-rope-and-cell-grid.md)), and its glyph is cut to it
([ADR 0052](0052-glyphs-stay-in-their-cells.md)). Fonts for code seldom have `①`, so macOS draws it
with a Japanese font, 1.6 to 1.7 cells wide. `①` loses its sides, and `⑴` and `⒈` lose their
brackets and dot and read as `1`. The one-cell forms of
[ADR 0344](0344-the-fonts-one-cell-forms.md) do not help, as they are only the family's own.

Measured on 2026-12-23 with CoreText, with three fonts for code: all of U+2460 to U+24FF but `Ⓟ` is
drawn by the fallback at its full width, `Ⓟ` at 1.4 cells, and `❶` to `❿` at 1.3.

## Decision

- **U+2460 to U+24FF and U+2776 to U+277F take two cells** (the author, 2026-12-23): `①` to `⑳`, `⑴`,
  `⒈`, `⒜`, `Ⓐ`, `ⓐ`, `⓪`, `⓫` to `⓿`, and `❶` to `❿`, so that `❿` is as wide as `⓫`. A cluster that
  starts with one takes two, with any marks.
- **Everywhere in oso** (the author, 2026-12-23), not only in buffers: the one place that gives a
  cluster its cells, `classify`, has the rule (`display_map/cell/width.rs`).
- **The list is fixed.** It depends on the character and never on the font, so a font change moves no
  column.
- **Roman numerals (`Ⅰ` to `Ⅻ`, `ⅰ` to `ⅹ`) keep one cell** (the author, 2026-12-23). A font for code
  may draw them in one, and two would only add space around them.
- **U+1F100 to U+1F189 (`🄐`, `🄰`, `🅰`) keep their width:** they are rare.

## Changes to accepted ADRs

- **[ADR 0035](0035-sumtree-rope-and-cell-grid.md), "Cell grid":** "A grapheme cluster takes the East
  Asian Width of its text" and "Ambiguous-width characters take 1 cell" hold but for the characters
  above.

## Consequences

- The cursor, clicks, selection, wrapping and tabs follow, as for kana.
- **Tables:** one in a file that was padded for a one-cell `①` is a cell off for each until it is
  aligned again. Aligning it writes a space fewer for each.
- **Other programs:** Emacs gives these characters two cells in a Japanese language environment, but
  `⓪` one, and one cell in an English one. Most terminals give them one.
- **Terminals in oso keep their own widths,** so `①` is still cut there. In a copy of one, a row may
  wrap elsewhere than in the terminal, as
  [ADR 0268](0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md) accepts (S2-5).
- **A font with one-cell forms of them** draws them small in the middle of two cells.

## Alternatives considered

- **Ambiguous width as two cells:** also widens arrows, Greek and Cyrillic, which fonts for code draw
  in one.
- **The width the font draws:** the columns, and what aligning a table writes into a file, would
  depend on the font.
- **Two cells only in buffers:** needs a parameter in about 20 files, and a name with `①` would be cut
  in lists.
