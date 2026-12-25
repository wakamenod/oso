# 0241. The prompt float opens where completion does, on a fill that stands out

- Status: Accepted, amended by 0299, 0315 (centred on the anchor, under the top row's headers),
  0314 (a top-hanging float hangs below the top row's headers) and 0326 (a
  question's chips); "Where a prompt floats, as amended" (2026-12-07). Amended
  2026-12-25 (the author): completion's top row is a seventh of the way down
  ([ADR 0076](0076-completion-and-m-x.md#smaller-and-higher-as-amended)), and prompts open there with it;
  they hang from the top edge in 16 tiled rows or fewer, not 20. Amended 2026-12-25 (the author, from
  pictures): a prompt is 68 columns wide, and a typed text's answer grows to 3 rows, in "A prompt's
  width and its answer's rows, as amended", below
- Date: 2026-12-06

## Context

The author found the float that stands in for the minibuffer
([ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md)) very easy to miss:

- **It is far from where the eye is.** It hangs from the top edge of the tiled area, while
  point, and the completion float of [ADR 0076](0076-completion-and-m-x.md), are lower down.
- **Its fill hardly differs from the text's.** In the default `dark` theme the panel is
  `#181a22` on `#0d0e12`, its hairline is 5% white and a shadow hardly shows on near-black.
  The step in OKLab lightness between the fill and the text area's background is 0.055 in
  `dark`, 0.031 in `light` and 0.037 in `dusk`.

The floats this concerns are the prompts that read one answer and draw ADR 0075's panel:
text, numbers and passphrases (`M-g g`, `M-g M-g`, `M-%`, a page's find and its JS prompts),
questions (`C-x C-c`, a session's confirmations, a page's confirm) and review drafts
([ADR 0122](0122-agent-review.md)). Completion, the date prompt
([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)), menus
([ADR 0117](0117-menus.md)), buffer floats and the floats at point
([ADR 0138](0138-language-servers.md)) are already centred or at point, and are not changed.

The author chose from screenshots taken in the app, in four rounds:

1. **The position:** the top edge (today), the completion float's top row, or the frame's centre.
   They chose the completion float's top row.
2. **A style:** a frame like the completion float's, a card with a scrim, an accent bar with an
   icon, and coloured fills. They liked a fill that carries the emphasis.
3. **A minimal card** without the field's box, the chips or the accent. They said "the original
   was better": keep ADR 0075's panel as it is and change only its fill.
4. **The fill's shade:** three steps in `dark`. They chose the middle one, and asked for the two
   fixes the screenshots showed: a row of padding above the label, and key chips that stay
   apart from the new fill.

## Decision

### Where it sits

- **At the completion float's top row.** A prompt that reads one answer opens with its top
  on the row where a completion float of the answer's row and 18 candidate rows starts,
  centred in the tiled area (`frame::completion_regions`). In a frame of 34 tiled rows that is
  row 7. Every minibuffer-like float now opens at one place.
- **Its width is unchanged:** 60% of the tiled area's columns, at least 40, never closer than
  2 to an edge, centred across the tiled area whatever the windows' layout
  ([ADR 0112](0112-window-splits.md)).
- **When it does not fit below that row** (a tall question, a growing draft, a short frame),
  it moves up just as far as it must. It never goes above the tiled area's top.
- **Once it reaches the top row it is ADR 0075's attached panel, unchanged:** the top margin
  above the label, square top corners, no hairline at the top, row 0 hidden. A frame of 20
  tiled rows or fewer, where the completion float starts on row 0 too, shows prompts as they
  are today.
- **Off the top edge:** a row of padding above the label, as the top margin pads it when
  attached. All four corners are rounded at ADR 0075's 8 points. The hairline goes all
  around, the shadow is as before, and row 0 of the window beneath stays in view.
- **A small frame gives up rows as ADR 0075 says.** The float moves up first. Once attached,
  the margin takes the place of the padding row above, then the padding below goes, then
  the gap, then the label's rows.
- **A review draft** ([ADR 0122](0122-agent-review.md)) grows downward from that row.
  When its grown float would pass the tiled area's bottom, the float moves up instead. It
  scrolls past `MAX_DRAFT_ROWS` as before.
- **Nested prompts:** only the innermost prompt is drawn
  ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)). A question opened over
  an open completion therefore shows at the same top row, where the list was, and the list
  shows again when the question closes. `[2]` still marks the depth.
- **A preview behind the float**, such as `M-g M-g`'s line
  ([ADR 0233](0233-previews-in-the-window-behind-as-the-authors-consult.md)), puts its line halfway down the window as
  before, which is below the float.

### The fill

- **The prompt's panel has a fill of its own:**

  | Theme | Today (`Face::Float`) | Now | Fill vs text background |
  |---|---|---|---|
  | `dark` | `#181a22` | `#343a52` | 1.72:1 (OKLab L step 0.19) |
  | `light` | `#eff0f5` | `#d8deec` | 1.30:1 (0.09) |
  | `dusk` | `#474959` | `#4f5265` | 1.35:1 (0.07) |

  `dusk`'s step is smaller, as a lighter fill would leave its prompt label below 4.5:1.
- **Everything else of ADR 0075's panel stays:** its corner radius, hairline and shadow, the
  field with its fill of the text's background and its thin accent outline, the key chips
  and the label's faces. On the lighter fill, the field now reads as a well of the text's
  background (1.72:1 in `dark`, against 1.11:1 before). Its outline is less apart from the
  fill than before (2.57:1 in `dark`), and the well's edge now carries its shape.
- **`Face::Float` keeps its colours.** Other surfaces use them: the composer, a session card's
  strip, and highlighted text in `switch-to-buffer`'s preview, which needs 7:1. The fill is
  the panel's own, from the palette, as the completion float's border colour is
  ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)).

### The key chips

- **A question's chips** (`Face::Key`'s background) move one step off the new fill. Today's
  chips almost match it (1.05:1 to 1.20:1).

  | Theme | Today | Now | Chip vs fill | Key letter on chip |
  |---|---|---|---|---|
  | `dark` | `#2b2e3b` | `#4a5170`, lighter, as today's chips are | 1.44:1 | 6.2:1 |
  | `light` | `#dadeea` | `#bfc8de`, darker, as today's are | 1.24:1 | 10.8:1 |
  | `dusk` | `#555769` | `#3a3c4b`, darker | 1.41:1 | 8.5:1 |

  `dusk` turns its chips darker, as a lighter chip would leave the key's letter below 4.5:1.
- **`Face::Key` is drawn only on a question's chips**, so nothing else changes colour.

### Floors the theme tests hold

For each built-in theme, in `oso-render`'s theme tests:

- the prompt's label faces (`Face::Prompt`, `Face::Question`) and its text (`Face::Float`'s
  foreground) on the fill: at least 4.5:1;
- the fill against the text's background: an OKLab lightness step of at least 0.06, which
  today's fills fail, so that a later change cannot bring the old look back unseen;
- a key's letter on its chip: at least 4.5:1;
- the chip against the fill: an OKLab lightness step of at least 0.06.

### What does not change

- The completion float, the date prompt, menus, buffer floats, the floating terminal, the
  popup and hover at point.
- The echo area, and isearch's and query-replace's lines in it.
- ADR 0072's rules: a masked passphrase, the keys always shown whole, `[2]` for nested
  prompts, no part of a secret buffer over the socket, and the text beneath drawing on.
- The public API: no new public item in any crate. The fill is a field of the theme's
  crate-private panel style, and the placement is inside `frame::float_regions`, whose
  signature stays.

## Changes to accepted ADRs

- **[ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md), "Where it sits":**
  "Attached to the top edge. The float's cells start on the text area's first row …" now
  holds only where the float reaches the top row (a frame of 20 tiled rows or fewer, or a
  float too tall to fit below the completion float's top row). Otherwise the float opens at
  that row, with a row of padding above the label. "Width as before" stands.
- **ADR 0075, the table of a float's cells:** off the top edge, a row of padding takes the
  margin's place above the label.
- **ADR 0075, "The panel":** "a fill in `Face::Float`" becomes "a fill of the prompt panel's
  own colour". "Its bottom corners rounded … Its top edge is the surface's top edge, square,
  with no hairline" holds when attached. Off the top edge, all four corners are rounded and the
  hairline goes all around.
- **ADR 0075, row 0:** "Row 0 of the window beneath is hidden under it" holds only when
  attached.
- **[ADR 0122](0122-agent-review.md), step 3:** a draft grows below its float's place.
  It moves its float up when the tiled area's bottom would cut it, rather than growing only
  into the room below.

## Consequences

- Every minibuffer-like float opens at one place. The eye finds a prompt where it finds `M-x`.
- The prompt reads as a lit card in every theme, without a new shape, border or icon.
- Row 0 is no longer hidden while a prompt is open, except in small frames.
- A question over an open completion takes the list's place for as long as it is open, as it
  did at the top.
- The tests of `frame::float_regions` and `minibuffer::layout` change their expected rows, and
  so does the end-to-end flow that checks the go-to-line float is attached to the top
  (`crates/oso/tests/e2e/prompts.rs`).
- `docs/dev/ui.md` and `docs/dev/display-model.md` describe the new place. `ui.md`'s
  description of the completion float, which still spoke of four rounded corners and a field
  that the float no longer has, is corrected with them.
- Follow-up: none required. A configurable place (top edge, completion's row, centre) waits
  until configuration asks for it.

## Alternatives considered

- **Keep the top edge, with a stronger fill only.** The panel stays far from the eye. The
  screenshots made it plain that the place, not only the colour, made it easy to miss.
- **The frame's centre**, as posframe's default handler. A prompt of four rows sits apart from
  where a completion of nineteen starts, so the two floats would not share one place.
- **The completion float's look** (the text's background framed by a 5-point border). It is
  consistent with `M-x`, but on near-black its border is as faint as today's panel.
- **A card that dims the text behind it (a scrim).** It cannot be missed, but it reads as a
  modal dialog. A light theme needs a different scrim, and the scrim must also cover the
  margins and the modelines.
- **An accent bar and an icon by kind** (Lucide sprites through ADR 0231's pipeline). The
  author found them dated, together with thick outlines and a boxed field.
- **Fills tinted by kind** (blue for an answer, amber for a question). The author preferred
  one neutral fill.
- **A minimal card:** no field box, quiet text hints for `y` and `n`, the label inline or as a
  title. The author found ADR 0075's panel better.
- **Changing `Face::Float`'s colour.** It would recolour the composer, cards and the
  `switch-to-buffer` preview, and its highlighted text would fall below 7:1.

## Where a prompt floats, as amended

Amended on 2026-12-07. The author chose that a PDF's search keeps its match in view. A prompt
whose owner asks for it opens at the bottom of the tiled area instead, one row above its edge,
padded and rounded as off the top edge. A PDF's search does, when the float would hide its
match and no scroll can show it ([ADR 0231](0231-images-and-pdfs.md), step 6b-2); and, since
2026-12-25, the question before Remote Control, always, as its report is read above it
([ADR 0181](0181-remote-control-of-native-sessions.md)).

## A prompt's width and its answer's rows, as amended

Amended on 2026-12-25. In a wide window a prompt was a band of 60% of it, over 900 points for an answer
of 20 characters. From pictures of six widths, the author chose 68 columns with an answer that grows
to 3 rows (the author, 2026-12-25).

- **A prompt with no list is 68 columns wide**, whatever it reads: a text, a number, a passphrase, a
  question, a review's draft. In an anchor with less room it takes what is there, 2 columns from each
  edge. An anchor still has to leave it 44 columns, or the next wider one is taken
  ([ADR 0315](0315-where-floats-appear-and-how-they-are-answered.md)).
- **A typed text's answer grows with it**, a row at a time, to 3 rows, and then scrolls. It wraps as a
  review's draft does, which keeps its 10 rows
  ([ADR 0122](0122-agent-review.md)). It shrinks again as text is deleted, and never
  shows a blank row while rows above it are out of view. What an input method composes counts as
  typed.
- **It grows down.** Its top row, its column and its label stay, unless the anchor is too short below
  it: then it goes up as far as it must, as before.
- **A number and a passphrase keep one row**, and so does an answer on a page's echo row or ask line
  (ADR 0315, Q7). They scroll sideways.
- **Prompts with a list keep their widths**, and so does the date prompt.

It replaces "Its width is unchanged" above, and with it the 60% of
[ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md) (2026-11-08), which ADR 0075, this
ADR (2026-12-06) and ADR 0315 (2026-12-13) kept. For a typed text it also replaces ADR 0072's "The
answer is one row and scrolls sideways". ADR 0072 turned down two parts of the choice, for reasons
that do not hold for a prompt with no list:

- **A fixed 80 columns** was too narrow for the preview beside a list.
- **A prompt that grows in rows** would have moved the candidate rows below it.

What it costs:

- In a wide window a question holds less text before it is cut: half the anchor's rows of 64 cells. In
  a window under about 113 columns it holds more than before. What an agent asks in a question that
  must show whole is refused if it does not fit, as before.
- The path in a review draft's label is cut sooner, at its left, in a wide window.
