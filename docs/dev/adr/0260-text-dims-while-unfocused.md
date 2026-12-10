# 0260. Text dims while the window is unfocused

- Status: Accepted (the author, 2026-12-10, with ADR 0089's and ADR 0138's contrast floors relaxed while unfocused, as "Readability while unfocused" sets them)
- Date: 2026-12-10

## Context

[ADR 0257](0257-a-translucent-background-while-unfocused.md) makes oso's background translucent
while the window is unfocused, at `[ui] unfocused_translucency` (0.0 to 0.9, default 0.4). Text
stays at full brightness. The author tried it, and the window did not feel inactive while its
text stayed bright. ADR 0257 had turned down "Dimming instead" as a replacement for the
translucency. This ADR adds dimming alongside it.

What the code has:

- **A glyph knows its paper.** Each glyph instance carries the luminance of its face's
  background, or a terminal cell's, which text gamma corrects against (ADR 0089). A fill under
  the glyph, such as the current line's band, may differ from it a little.
- **Faded code** (ADR 0138) already mixes a face's colour toward the background in sRGB, so
  that the same fraction looks the same on a dark theme and a light one.
- **One alpha per frame.** The scene holds the frame's background alpha (ADR 0257). `render`
  passes the window's, and `capture` passes 1.
- **Contrast floors.** ADR 0089 holds text that is read to 7:1 and secondary labels to 4.5:1,
  and ADR 0138 holds faded code to 4.5:1. A test checks every theme.

The author decided three things on 2026-12-10:

1. Each glyph's colour is blended toward the background colour behind it. The text stays
   opaque, so nothing behind the window shows through a letter.
2. There is no new setting. The strength follows `[ui] unfocused_translucency`, and `0` dims
   nothing.
3. All text dims: window bodies, terminals, the modeline and the echo area.

## Decision

- **How far.** With `t` the translucency, text goes `0.75 · t / (t + 0.6)` of the way toward its
  paper. That is 0.3 at the default, 0.4, and 0.45 at the most, 0.9. It rises fast at first, so
  that the default reads as inactive, then slowly, so that 0.9 stays readable. The two constants
  are `UNFOCUSED_DIM_CEILING` and `UNFOCUSED_DIM_KNEE` in `oso-render`'s `theme.rs`, beside
  `FADED`. The author judges the strength by eye, and a change is made there.
- **How.**
  - The mix is in sRGB, as faded code's is.
  - The paper is the one text gamma already corrects against. A glyph instance now carries it
    in linear RGB in place of its luminance, which the vertex shader works out as it does the
    ink's: 8 bytes more a glyph, 56 in all.
  - The dimming is a uniform, in the text uniforms' spare slot. The vertex shader mixes the ink
    before text gamma works out its correction. The fragment shader mixes a colour glyph, such
    as an emoji.
  - At 0 nothing is encoded or mixed, so focused frames are drawn exactly as before.
- **From what.** The renderer takes the dimming from the frame's background alpha: `t` is
  `1 - alpha`. So the app changes nothing. Where the window stays opaque (Linux, Windows, or a
  surface with no alpha mode that is not opaque) the text does not dim either, as ADR 0257 says
  of the setting there.
- **Which text: all of oso's glyphs.** That includes the selection's, the floats' (completion,
  menus, popups, hover, prompts, buffer floats and the calendar), the page line's, a jump
  label's keys and a glyph under the cursor box. One rule reads as "inactive" everywhere. A
  float or a selection whose text stayed at full brightness over a dimmed frame would look like
  the part still in use.
- **The backgrounds stay as ADR 0257 has them.** The modeline, the selection and the floats
  stay opaque. Dimmed text on them reads as part of an inactive window, as it does in other
  apps whose inactive selection goes grey. The author checks this by eye.
- **Not text, so not dimmed.** Pictures, PDF pages and web pages. The cursor. The shapes drawn
  in a face's colour: underlines, strikethrough, waves, rules and box borders. A dimmed
  underlined word keeps a full-brightness underline. It is thin, and it is left until the
  author sees it as a problem.
- **Readability while unfocused.** ADR 0089's and 0138's floors hold for focused frames. While
  unfocused the text goes below them, by design, and holds these floors instead. A test checks
  every theme:
  - `Face::Text` on its background: at least 5:1 at the default and 3.5:1 at 0.9.
  - Every face drawn on its own background at 3:1 or more focused, labels such as line numbers
    among them: at least 2.3:1 at the default and 1.9:1 at 0.9.

  | Theme | `Face::Text` focused | At 0.4 | At 0.9 | Lowest label, focused | At 0.4 | At 0.9 |
  |---|---:|---:|---:|---:|---:|---:|
  | dark | 16.6:1 | 8.4:1 | 5.5:1 | 4.4:1 (a field) | 2.7:1 | 2.1:1 |
  | light | 17.4:1 | 6.6:1 | 4.0:1 | 3.7:1 (the current hunk's mark) | 2.4:1 | 1.9:1 |
  | dusk | 9.4:1 | 5.5:1 | 4.1:1 | 3.2:1 (terminal colour 8) | 2.3:1 | 2.0:1 |

- **Captures.**
  - `RenderState::capture` stays opaque and undimmed, whatever the focus. So the dev
    screenshot, the e2e images and the benchmarks do not change. A unit test pins this.
  - A dev-only `RenderState::capture_as_presented` draws the frame as the window presents it:
    translucent, premultiplied as the window server takes it, and dimmed while unfocused. It is
    a new public item.
  - The dev socket reaches it with `screenshot {"as_presented": true}`, and `oso ctl` with
    `screenshot presented`.

## Changes to accepted ADRs

- [ADR 0257](0257-a-translucent-background-while-unfocused.md):
  - Context, "only the background goes translucent". It still does, and now the text dims too,
    opaque.
  - Decision, "What stays opaque", "Every glyph". Every glyph stays opaque, and dims while
    unfocused.
  - Decision, "Captures stay opaque". `capture` still does. `capture_as_presented` is the one
    capture that does not.
  - Consequences, "three public items". There is a fourth, `capture_as_presented`.
  - Alternatives, "Dimming instead". It is now done alongside the translucency, not in its
    place.
- [ADR 0089](0089-built-in-themes-switched-at-run-time.md), "Contrast, in CI for every theme".
  The 7:1 and 4.5:1 floors hold for focused frames. While the window is unfocused, the floors in
  this ADR's "Readability while unfocused" hold instead.
- [ADR 0138](0138-language-servers.md), "Faded text". Its 4.5:1 floor holds for focused frames.
  While unfocused, faded text dims as other text does, toward the same paper. It is held by this
  ADR's floors.

## Consequences

- Focused frames cost what they did, apart from the larger glyph instance: 8 bytes more a glyph
  to upload each frame.
- Unfocused frames encode and mix each glyph's ink and paper in the vertex shader, and a colour
  glyph's pixels in the fragment shader. Plain text pays nothing per pixel.
- The dimming follows the frame's alpha, set on every frame's prepare. A capture between two
  presented frames cannot leave either at the other's dimming. A test draws one painter
  dimmed, undimmed and dimmed again.
- `capture_as_presented` is a public item, in the API snapshot.
- A future change to a theme's colours can trip the unfocused floors' test. That is the point:
  it tells the theme's author how far the colour reaches while unfocused.

## Alternatives considered

- **Translucent text.** Text at the background's alpha would show the desktop through letters.
  The author ruled it out (decision 1).
- **A setting of its own.** One more knob to tune two effects that should move together. The
  author ruled it out (decision 2).
- **Mixing in linear light.** The same fraction would dim a light theme's dark text much less
  than a dark theme's light text, as linear light weights the bright end. sRGB matches faded
  code.
- **A linear mapping, such as `0.75 · t`.** At 0.9 it dims 0.675 of the way, which leaves body
  text near 2.5:1 on the light theme. A curve that flattens keeps 0.9 readable and still makes
  the default clear.
- **Dimming on the CPU, as each quad is built.** It needs the paper's colour at each site that
  makes a quad, and leaves colour glyphs undimmed. The shader has the paper and the glyph's kind
  already.
- **Keeping floats and the selection bright.** It is the part of an inactive window that would
  look focused.
- **Un-premultiplying the presented capture.** A viewer would then show its translucent pixels
  as the window does. The flows read opaque pixels only, so it is left; the docs say that the
  pixels are premultiplied.

## Checks

- Unit tests cover:
  - the curve;
  - readability at the default and at 0.9 in every theme;
  - the sRGB mix;
  - which frame a capture draws.
- Pixel tests check a glyph dimmed by the shader as the Rust mirror (`theme::unfocused_ink`)
  computes it:
  - in a text pane;
  - in a float, on a band of its own colour;
  - in a terminal;
  - for a colour glyph;
  - undimmed at alpha 1;
  - one painter dimmed, undimmed and dimmed again, frame by frame.
- The `translucency` e2e flow checks two things:
  - while unfocused, a glyph's pixel goes toward the background in a screenshot asked
    `as_presented`;
  - focused, that screenshot equals the plain one.
