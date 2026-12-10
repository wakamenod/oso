# 0257. A translucent background while the window is unfocused

- Status: Accepted, amended by 0260
- Date: 2026-12-10

## Context

The author wants to see what is behind oso while it is not the window in use:
the desktop, or the app being worked in. Text must stay readable, so only the
background goes translucent, and only while oso is unfocused. On focus it is
opaque again at once.

What the code has today:

- **One clear, then fills.** The renderer clears each frame with the theme's
  `Face::Text` background, opaque (`Painter::encode`). Text panes, gutters,
  the echo area and the frame's margins paint nothing behind themselves, so
  the clear shows there. Some fills use the `Face::Text` background too. They
  stand for the default background, and they would hide a translucent clear:
  - a terminal grid, filled whole (`scene/grid_pane.rs`);
  - the window dividers;
  - the session footers;
  - the half rows of a composer's rules;
  - the "Shown in another window." line of a page;
  - the body of every bordered float (`scene/panel.rs`): completion, menus,
    popups, hover, buffer floats and the calendar;
  - the prompt's field.

  Other fills have colours of their own: the modeline, the region, hl-line,
  diff bands, the cursor, and a terminal cell's explicit colours. A terminal
  cell with the default background paints no rectangle.
- **The surface is opaque.** It takes `alpha_modes[0]`. On Metal that is
  `Opaque`, and wgpu 29 also offers `PostMultiplied`. `Surface::configure`
  sets `CAMetalLayer.opaque` from the mode, so the mode can change at run
  time by configuring again.
- **The window.** On macOS it is oso's own AppKit window (ADR 0070, ADR 0196),
  not winit's. An `NSWindow` composites what is behind it only when it is not
  opaque and its background colour is clear.
- **Focus.** `Event::Focused` and `Event::Unfocused` already arrive, and the
  dev socket's `focus` request plays them in-process.
- **CEF pages.** A page is a child `NSView` over oso's view (ADR 0206), with
  layers of its own that CEF paints.
- **Screenshots.** The dev socket's `screenshot` draws the frame again into an
  offscreen texture (`capture.rs`). e2e flows compare those images.

### What the spike showed

These come from a throwaway branch on Apple silicon, unfocused through the dev
socket. The author looked at the window on their main display.

- **The mechanism works.**
  - Unfocused, AppKit reports the window `isOpaque` NO with a clear background.
    The view's layer is the `CAMetalLayer` itself, with no sublayers, and it
    reports `isOpaque` NO. The surface is `PostMultiplied`, and a new frame is
    presented after the change.
  - At alpha 0.5, with one editor pane filling the window, the author saw the
    desktop and the windows behind through the background, with nothing
    broken.
- **Strength 0.25 was too subtle.** The first look was at alpha 0.75, with a
  dark theme. A third of the window was a terminal and a CEF page, both still
  opaque. The author did not notice any translucency. A click on the window
  during that look also made it opaque for 19 s, as designed.
- **Switching is cheap.** The surface configure took 0.05–0.2 ms, and the
  `NSWindow` calls (`setOpaque`, `setBackgroundColor`, `invalidateShadow`)
  about 0.5 ms. The next frame draws the change.
- **Captures are untouched.** The dev screenshot stayed byte-identical between
  focused and unfocused, with alpha 255 everywhere, as `capture()` keeps
  clearing at alpha 1.

## Decision

- **Setting.** `[ui] unfocused_translucency`, a number from `0.0` to `0.9`.
  `0` turns it off. While unfocused the background's alpha is
  `1 - unfocused_translucency`. The default is `0.4` (alpha 0.6): `0.25`
  went unnoticed and `0.5` showed clearly (Q1). A value out of range is
  reported as a problem in the configuration and clamped. A reload applies
  it at the next focus change, or at once while unfocused.
- **When.** On `Event::Unfocused`, when the setting is above 0, oso makes the
  window translucent. On `Event::Focused` it makes the window opaque again,
  in the same event and before the next frame. Hidden or minimized windows
  change nothing more. The dev socket's `focus` request goes through the same
  path, so flows can check it.
- **How, on macOS.**
  - The window: `NSWindow.setOpaque(false)`, a clear background colour, and
    `invalidateShadow` so that the shadow follows. Focused, these go back to
    `setOpaque(true)` and `windowBackgroundColor`.
    - Through the `NSColor` feature of `objc2-app-kit`, which is already a
      dependency. These calls are safe in objc2, so no `unsafe` is needed.
    - The feature is a `Cargo.toml` change, which the author approved on
      2026-12-10.
  - The surface: `CompositeAlphaMode::PostMultiplied` while translucent, and
    `Opaque` again when focused. Each switch configures the surface again.
  - The clear: the `Face::Text` background at the alpha, premultiplied
    (`rgb * a, a`), as Core Animation composites a non-opaque layer as
    premultiplied.
- **What fades.** The default background: the clear, and the fills that stand
  for it. They are listed in Context, and they take the same alpha through
  one value the scene holds (`Scene::default_alpha`), not through the theme's
  colours:
  - Rows that only stand for the default background fade: dividers,
    footers, rule half rows and the page line. (As built: the page line
    stays opaque.)
  - Terminals fade (the author's answer): the grid's default-background fill
    takes the alpha, and so do cells with the default background. A cell with
    an explicit colour, inverse or selected stays opaque.
  - A dimmed terminal cell mixes its rgb with the background, never its alpha.
- **What stays opaque.**
  - Every glyph: text blends premultiplied, so full coverage writes alpha 1.
  - Images and PDF pages.
  - CEF page views: oso leaves their views and layers alone.
  - The cursor, and every face with a background of its own: the region,
    hl-line, diff and review bands, isearch and the terminal's explicit
    colours.
  - The modeline and the selection (Q2).
  - Floats (Q3): the bodies of completion, menus, popups, hover, buffer
    floats and the calendar, prompts and their field. They read as on top of
    the frame.
- **Captures stay opaque.** `RenderState::capture` always clears at alpha 1
  and draws every fill opaque, whatever the focus. So the dev screenshot, the
  e2e image comparisons and the benchmarks see what they see today. The dev
  socket's `get-state` reports `"background_alpha"`, so that a flow can check
  the state the screenshot does not show.
- **Other systems.** winit's `Window::set_transparent` and a non-opaque alpha
  mode where the adapter offers one are the same shape. Until a Linux or
  Windows build is checked, the setting does nothing there, and the docs say
  so.

## Consequences

- While focused, nothing changes: the window and surface are opaque, as
  today, so the window server need not blend oso's window.
- While unfocused, the window server blends oso's window with what is behind
  it. That is compositor work, not oso's. oso draws one frame per change.
- A change of focus costs a surface configure (0.05–0.3 ms) and the window
  calls (0.4–0.8 ms). The frame it causes is drawn anyway, as focus already
  redraws the cursor.
- A themed or terminal colour equal to the background, but set explicitly,
  stays opaque: a TUI that paints its own background shows no desktop.
- `oso-platform`'s `Window` gains `set_translucent`, and `RenderState` gains
  `set_background_alpha` and `background_alpha`: three public items, in the
  public API snapshots.
- A fill that stands for the default background and fades is drawn so that it
  replaces what is under it, with the premultiplied clear's value. Blended
  over the translucent clear, it would add its alpha to the clear's. Drawn this
  way, it still hides a neighbour's overhanging glyph, as it does today.
  (As built: such a fill is not drawn at all, with the same result.)

## Alternatives considered

- **`NSWindow.alphaValue`.** It needs no renderer change, but it fades the
  text too, which the author does not want.
- **Dimming instead.** Darken or desaturate the frame while unfocused. It is
  cheap and portable, but nothing behind shows, which is the point.
- **Vibrancy or blur.** An `NSVisualEffectView` behind the Metal layer shows a
  blur of the desktop. It needs a change to the view tree and more
  compositor work. A blur radius of one's own needs private API
  (`CGSSetWindowBackgroundBlurRadius`), which oso does not use. This is
  possible later as a second setting.
- **Always translucent-capable.** A window and surface that stay non-opaque,
  at alpha 1 while focused, would need no switching. But the window server
  would blend oso's window all the time, for nothing. Switching costs under
  a millisecond.
- **Alpha in the theme's `Face::Text` colour.** This reaches every fill at
  once, but it also reaches what reads the colour as a colour: a dimmed
  terminal cell, glyph gamma and the captures. One alpha in the scene, set
  only for the presented frame, is narrower.

## Questions for the author, answered

Answered on 2026-12-10.

1. **Default strength:** `0.4` (alpha 0.6).
2. **The modeline and selection:** they stay opaque.
3. **Floats** (completion, menus, popups, hover, prompts, buffer floats, the
   calendar): they stay opaque.
4. **Terminals:** they fade, for the default-background cells only.

## As built

### PR 2 (2026-12-10)

The fills that stand for the default background fade, terminals included, with these points:

- **Skipped, not replaced.** While the frame's alpha is below 1, a `Face::Text` fill in
  `Layer::TILED` is not drawn (`Draws::fill_unless_clear`, in `scene/fills.rs`). Consequences
  names a replacing pipeline instead. The clear under the fill has exactly the colour and
  alpha the fill would show. The result is the same, as such a fill could hide only the clear:
  - the tiled layer is the first one drawn;
  - within a layer, rectangles draw before waves, rounded boxes, pictures and text, so a fill
    never hid a glyph's overhang;
  - a pane's rectangles are cut to its region, and the panes of a layer never overlap.

  Blended at the alpha instead, a fill would add its alpha to the clear's and show as a
  darker, more opaque band. Nothing new is drawn, so there is no second pipeline.
- **Which fills.** The fills are the terminal grid's whole-pane fill, a pane's `Face::Text`
  background (the dividers and session footers) and the `Face::Text` half of a composer's
  rule. Every other face, every float layer and a float's terminal keep their fills.
- **A terminal's preedit cover stays opaque.** It shows only while composing, and so only
  while focused.
- **The page line stays opaque.** "Shown in another window." is in `Layer(1)`, over the top
  row of the page's picture. Skipped, it would show the opaque picture, not the clear, so it
  stays opaque like the picture.
- **The alpha.** `Scene::set_default_alpha` holds it for the next build. `render` passes the
  background's alpha and `capture` passes 1. `Painter::encode` clears at the scene's alpha, so
  the clear and the fills cannot disagree, and captures and e2e images are unchanged by
  construction.
- **Dim.** A dimmed terminal cell mixes its rgb with the background's and keeps its own
  alpha.
- **Known and accepted.** In the dark and dusk themes, the blame age bands resolve to the
  same colour as the background, through faces of their own. They stay opaque row fills.
- **Checks.** Scene tests cover each fill at 0.6 and 1, and pixel tests check them at 0.6:
  the clear's alpha and colour on a default cell, past a terminal's rows and on a divider,
  and 255 on a cell with its own colour, a glyph, a float's body and a float's terminal. The
  `translucency` e2e flow adds a terminal beside a window. Its screenshot stays opaque and
  byte-equal, focused or not.
- **The flows run on macOS only.** Elsewhere the window stays opaque and `background_alpha`
  stays 1, as Decision says, so `translucency` is built for macOS alone until a winit build is
  checked.
