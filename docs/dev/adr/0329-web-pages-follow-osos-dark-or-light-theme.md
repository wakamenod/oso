# 0329. Web pages follow oso's dark or light theme

- Status: Accepted (the author, 2026-12-20, from pictures of a trial)
- Date: 2026-12-20

## Context

A web page can ask which colours the person wants, dark or light (`prefers-color-scheme`), and many
have both. Chromium answers with the appearance of the app it runs in. oso set none, so its app
looked as the system does, and a page followed the Mac's setting, whatever oso's theme was: beside
code in a dark theme, a page with dark colours of its own still shone white on a Mac set to light.

The author wants pages in their dark colours while oso's theme is dark. A trial came first. It found:

- A page follows the appearance of the app. One set on its window alone does not reach it.
- An open page follows a change at once, without loading again.
- A page with only light colours gives the same picture, byte for byte.
- The snapshot oso keeps of a page, to show under floats, stays in the old colours.

## Decision

### The app looks as oso's theme does

- **oso gives its app macOS's dark or light appearance,** by the kind of the theme the frame is
  drawn in: `dark` and `dusk` are dark, `light` is light. It does so with the first frame and with
  each switch, whatever the system's setting is. The system's own setting is never changed.
- **Every page is told the same:** the person's, an agent's and an extension's, shown or not, as the
  appearance is the app's. So an agent's picture of a page is dark while oso's theme is.
- **A page decides.** One that has only light colours stays as it is: oso changes no page's colours.

### When the theme changes

- **Pages follow with the frame,** to dark and back to light, without loading again.
- **`load-theme`'s list turns them too.** It draws the frame in the theme selected (ADR 0291), and the
  pages go with it. `C-g` turns them back.
- **A snapshot from before is old:** it is taken again, at once under a float and where another window
  shows the page, and otherwise once the page is still. A switch between two dark themes changes
  nothing for a page, so it takes none.

### What else turns dark or light

- **oso opens no menu or file panel of macOS's own.** Its menus, prompts and the choice of a file to
  upload are drawn in its theme already.
- **What the browser opens natively over a page** turns with the theme: the list of a `<select>` and
  the menu of a right click, which macOS draws in the app's appearance. Both were seen dark in a dark
  theme and light in a light one, and every row one can choose is easy to read.
- **The background macOS paints behind oso's frame,** where it shows at all.

### What a page learns

Whether oso's theme is dark or light, and when that changes: not the theme's name. It reads this with
a script or a style, and a site that asks for it gets it with each request
(`Sec-CH-Prefers-Color-Scheme`). A page could read the Mac's setting in the same ways before. It no
longer does: it is told oso's in its place.

### Where it lives

`oso-platform` has one new public function, `Window::set_dark`, on macOS, with `objc2-app-kit`'s
`NSAppearance` feature. The app calls it where the renderer takes a theme. On Linux and Windows
nothing is set, as those builds have no browser.

## Changes to accepted ADRs

- **ADR 0089, "The OS's appearance":** holds: oso does not follow the system's. The app's own
  appearance now follows oso's theme.
- **ADR 0206:** it said nothing of the colours a page is asked for, so a page followed the system's
  setting. It follows oso's theme.
- **ADR 0291, "What shows":** web pages are drawn for the theme selected too.

## REVIEW.md gates

A feature of a dependency oso has (no new crate, `Cargo.lock` as it was), the public API of
`oso-platform`, and a sentence in `security.md`. No `unsafe`, process, file writing or trust change.
The agent channel gains nothing to call or read; an agent's page is told the theme's kind, as above.

## Verification

- **Tests:** each theme's kind; macOS has both appearances under the names oso asks for; a switch
  between dark and light makes a snapshot old, under a float and in another window too, and one
  between two dark themes does not.
- **In the running app,** in a window that is never shown, with pages from 127.0.0.1: a page with both
  colours and one with only light ones, in a dark and a light theme; a switch while the page is open,
  there and back, and from `load-theme`'s list; the page's picture in another window after a switch.
- **In a window in front:** a `<select>`'s list and the right-click menu, in a dark and a light theme;
  `load-theme`'s list over a page, whose snapshot follows.

## Consequences

- A page with dark colours sits beside dark code without glare. One without them stays white, and is
  not dimmed (ADR 0328).
- A site may tell oso from another browser of the same person where oso's theme and the Mac's setting
  differ.
- If oso later offers to follow the system's appearance (an open question), it must read the
  system's setting itself, as its app's appearance is then oso's own.

## Alternatives considered

- **The window's appearance instead of the app's:** it would leave the menus alone, but pages do not
  follow it.
- **Telling each page through DevTools:** it could leave an agent's pages light. It has to be told
  again to every page and pop-up, which is one more thing to miss. Not tried.
- **Recolouring pages that have only light colours:** it changes what a site drew, pictures included,
  and gets some pages wrong.
- **Leaving it to the Mac's setting:** the person would have to switch the Mac whenever they switch
  oso's theme.
