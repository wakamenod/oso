# 0196. A macOS window without a title bar

- Status: Accepted (the author, 2026-11-29), amended by 0298
- Date: 2026-11-29

## Context

oso's macOS window ([ADR 0070](0070-windowing-and-input-without-winit.md)) is a standard titled
window: a strip at the top with the title and the three buttons (close, minimize, zoom). The
author wants neither, as in the Emacs they use now: emacs-plus with the frame parameter
`(undecorated-round . t)`, whose patch (`round-undecorated-frame`) keeps a titled window, lets the
content fill it to the top edge, hides the title and hides the three buttons.

oso has no menu ([ADR 0051](0051-m2-plan-scope-safety-and-display-decisions.md)) and Command is
Meta ([ADR 0033](0033-key-presses-and-notation.md)), so Command-W, Command-Q and Command-M are
`M-w`, `M-q` and `M-m` already. Without the strip the mouse loses only what the strip gave: the
buttons, moving the window by its title bar, and a double-click to zoom.

A probe window on macOS 26, made the same way, showed:

- Its corners are round with a radius of 16 points.
- A click anywhere below the top edge's few points of resize border reaches the content view
  (`hitTest:`). Moving the window by a drag in the strip is the window server's, from the region
  AppKit gives it (the window outside `contentLayoutRect`), so in-process events cannot show it.
  Ghostty's hidden title bar takes that region away by giving `contentLayoutRect` the whole window.

## Decision

On macOS, always, oso's window has no title bar to see. There is no setting for it, and
Linux and Windows do not change.

- **The window** is titled, closable, miniaturizable and resizable, with a full-size content
  view, as emacs-plus's is. Its title bar is transparent, its title hidden and its three buttons
  hidden. It keeps its rounded corners, its shadow and its edges to resize by, and the text area
  starts at the top edge. The title is still set, for Mission Control and the accessibility tree.
- **The strip does not move the window.** The window is `OsoWindow`, an `NSWindow` subclass
  private to the window layer, whose `contentLayoutRect` is the whole window, so AppKit gives the
  window server no region to move it by. A press or a drag on the top rows reaches oso as on any
  other row.
- **Command-drag moves the window.** A left press with Command and no other modifier goes to
  `performWindowDragWithEvent:`, and its drags and release do not reach oso. Command is Meta,
  and oso gives `M-drag` nothing; a terminal's program asking for the mouse no longer gets a
  Meta press.
- **Nothing replaces the buttons.** Full screen, minimize and zoom get no command and no key
  in this step, and the window layer gains no call for them. Quitting stays `C-x C-c`, or Quit
  in the Dock.
- **The margin stays** 8 physical pixels at the top and the left
  ([ADR 0057](0057-frame-layout.md)). The 16-point corner leaves the text of the first row
  whole. On a Retina display, where the margin is 4 points, it cuts about 1.4 points off the
  top-left corner of a cursor or region at row 0, column 0. At 1x the margin is 8 points and
  nothing is cut.

## Changes to accepted ADRs

- [ADR 0070](0070-windowing-and-input-without-winit.md): the macOS window is `OsoWindow` with
  the style above, not a plain titled `NSWindow`, and a Command-press moves it.

## Consequences

- The text area grows by the strip's 28 points, one or two rows.
- The window cannot be closed, minimized, zoomed or made full screen with the mouse. A person
  who wants those uses another tool for now.
- Moving the window by the top strip and by Command-drag happens in the window server, so it is
  checked by hand on the author's Mac. Tests cover the style and which press moves the window.
- A restart from an instance with a title bar keeps the content size, so the window comes back
  28 points shorter once.
- Ghostty found that leaving full screen brings the title bar back, and that from macOS 15 on,
  setting a title shows it again. oso sets its title once, before hiding it, and has no full
  screen yet. A step that adds full screen applies the style again after it ends.

## Alternatives considered

- **A borderless window** (`NSWindowStyleMaskBorderless`): no rounded corners or shadow. It
  needs a subclass to become the key window, edges and cursors of its own to resize, its own
  full screen, and it cannot be minimized. Drawing round corners itself makes the window
  transparent, which costs compositing on every frame.
- **Keeping the strip as the place to move the window by:** no code, but the top one or two
  rows would move the window instead of taking a click or a selection, and a double-click there
  would zoom.
- **Control-Command-drag,** as macOS's `NSWindowShouldDragOnGesture` default: two keys where one
  is free.
- **A setting (`[window] title-bar`):** the author wants no title bar and no setting. The
  setting would also arrive after the window opens, as the file is read off the UI thread
  ([ADR 0108](0108-the-user-configuration-file.md)), so a window with a title bar would show at first
  without one.
