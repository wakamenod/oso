# 0313. A page pane that shows its state

- Status: Accepted (the author, 2026-12-13, through the orchestrator); "The selected page's
  chip, as amended" (2026-12-17); "The selected page's chip, narrowed, as amended" (2026-12-19);
  "The chip over a page's picture, as amended" (2026-12-19);
  "A site is never cut, as amended" (2026-12-20);
  amended by 0323 (under `[ui] messages = "toast"`, a selected
  page's messages, tells and one-row asks are chips over it, and its warnings start its chip) and
  0328 (a header row in place of the status chip, the name pill and the picture's chip; a page is
  not dimmed)
- Date: 2026-12-13

## Context

A web page in oso (ADR 0206) carries more state than most browsers show: the connection's
security, a spoof-checked site, its path and title, and how far it has loaded. But much of
what the person needs to see while using a page is missing or hard to find:

- **Where keys go.** `page_takes` (`crates/oso/src/dispatch/page.rs:29-37`) sends a key to
  the page's field, to oso's page keys, or to oso. Nothing on screen says which, and no key
  leaves a field: `ESC` goes to the page.
- **Failures.** A renderer that ends leaves its native view over the window, blank
  (`crates/oso/src/app/browser/pages.rs:544-555`), although "Pages" promises the page "shows
  so". A load that fails shows Chromium's own error page, in the system's language, and oso
  says nothing (`crates/oso-browser/src/handlers/load.rs` has no `OnLoadError`).
- **Questions.** A question before a page is left is always answered "leave" (B4e-1,
  `crates/oso-browser/src/handlers/dialogs.rs:242-260`), so text typed into a form can be lost
  with one key.
- **Refusals** are said once per kind and load (B4d, `app/browser/refusals.rs`), as "The page
  asked for notifications: refused". The line does not name the site, and once the echo area
  moves on, nothing records it.
- **Keys.** A page has about thirty keys (`crates/oso/src/commands/browser/page.rs:50-84`), and
  nothing lists them where the page is.
- **Zoom.** oso zooms no page (ADR 0206, "Vimium's keys").
- **Downloads** say when they start and end, in the echo area. There is no progress, no list
  and no way to cancel (`app/browser/downloads.rs`).
- **Focus.** Every other pane dims while its window is not in use (ADR 0298). A page does
  not, because oso cannot draw over its native view (ADR 0298, Q6).
- **The address prompt** completes over history only (`app/browser/address.rs:187-191`). An
  open page or a bookmark is not offered.
- **Floats over a page** freeze it: a prompt or a menu over a page hides the view and shows a
  JPEG snapshot under the float (B3c, `crates/oso/src/app/draw/pages.rs:133-198`). The first
  float over a page waits up to 150 ms for it, then shows over the page's background. ADR 0301
  sends messages to the header, not to a toast, while a page is selected, so that a message does
  not freeze the page.

Three accepted ADRs from 2026-12-13 change the frame around a page, and none of them is fully
built yet:

- **ADR 0298:** windows become cards, and windows not in use dim by `D`. PRs 1 and 2 have
  landed.
- **ADR 0300:** each window gets a header row at its top in place of the modeline. Not built
  yet.
- **ADR 0301:** messages can be toasts at the top right of the selected window. Part A has
  landed; Part B has not.

The author chose eleven improvements and asked that layout and placement be designed first,
once, for all of them, before the features that fill the places in.

## Decision

### 1. Layout of a page pane

A page pane is an ADR 0298 card. Under ADR 0300's header layout, a window showing a page has
**no header row, selected or not** (the author's choice, Q1, settled with ADR 0314): the
page's native view fills the whole card, the header's row included, so nothing reflows when
another window is selected. oso's words about the page sit in small chips over the page's corners, and
everything else has a fixed place:

```
 SELECTED (the window in use)
╭──────────────────────────────────────────────────────────────────────────────╮ ← focus edge
│┌────────────────────────────────────────────────────────────────────────────┐│
││                                              ( field  not secure  120% ) ←──┼┼─ status chip,
││                                                                            ││   exceptions only
││               live page (CEF's native view), the whole card                ││   (FQ1)
││                                                                            ││
││        floats go where ADR 0315 places them                                ││
││        (over the live page once section 3 B lands)                         ││
│└────────────────────────────────────────────────────────────────────────────┘│
╰──────────────────────────────────────────────────────────────────────────────╯

 NOT SELECTED
╭──────────────────────────────────────────────────────────────────────────────╮
│┌────────────────────────────────────────────────────────────────────────────┐│
││( *web: example.com* ) ← name pill                                          ││
││                                                                            ││
││          the page, dimmed by D toward the paper, as other panes are        ││
│└────────────────────────────────────────────────────────────────────────────┘│
╰──────────────────────────────────────────────────────────────────────────────╯
```

**Selected:** the page fills its card, and only ADR 0298's focus edge shows. The status chip
at the top right shows only exceptions (FQ1):

- `field` or `C-q`;
- `not secure`, `certificate refused`, `failed` or `ended`, in the error face;
- `loading 40%`;
- the zoom when not 100%;
- the download badge;
- the new site, for 3 s after the main frame commits on another site.

On a plain `https` page whose keys are the page's, it shows nothing. The key card's (`?`)
title row shows the whole line: the site, the path and the security.

**Not selected:** a name pill at the top left, `*web: HOST*`, in ADR 0300's inactive pill
look, and the page dimmed (section 2). The pill adds `not secure`, `certificate refused`,
`failed` or `ended` in the error face when the page is not plain `https`.

**How the chips are drawn before section 3 B.** oso cannot draw over a native view, so the
pill, the status chip and the dim are native layers in one transparent overlay view, a sibling
above the page's view:

- a fill layer for the dim;
- two rounded layers for the chips, with their text drawn by Core Text in oso's font and the
  theme's faces.

The overlay's `hitTest:` returns nil, so clicks, the wheel and the input method pass through
to the page. This is the "equivalent" of the live overlay for these three things. It is
small, with no Metal and no second present. If section 3 B lands, they move into B's layer and
the overlay view goes. The overlay is a new public type in oso-platform (`ChildOverlay` or its
like), which this ADR is the record for.

**What a chip shows comes from `Status`,** as the modeline did. So:

- `get-state`'s `modeline` and the agent's screen (ADR 0294) still carry the whole page line:
  security, site, path, title, `loading`, keys, zoom and downloads;
- under `[ui] window_line = "modeline"`, a page keeps its modeline row as now, with the same
  segments, and no chips;
- each segment can land before ADR 0300's header and the chips are built.

The page line's segments, in `Status` order:

| Segment | Shows | Drops in a narrow modeline |
|---|---|---|
| security | `https`, `not secure`, `certificate refused`, `failed`, `ended` | never |
| site | the spoof-checked site (B2c) | never; cut from its start, as now |
| path | the address's path, dim | 2nd |
| title | the page's title, dim | 1st |
| loading | `loading 40%` (Q2) | never |
| keys | `field`, `page`, `oso`, or `C-q` after `C-q` (Q3), the selected window's only | never |
| zoom | `120%`, when not 100% | 4th |
| downloads | `↓1 45%`, frame-wide (Q11) | 3rd: the percent; the count never drops |

What the site wrote never pushes off oso's words, so the path goes before the downloads'
percent (the author, 2026-12-14, at L2). The buffer's name, beside a site, goes after the
percent and before the zoom, all of it at once. The site keeps its end, so
`accounts.example.com.evil.test` never shows as `accounts.example.com…`.

**When the page cannot show** (the browser is starting or off, the renderer has ended, a load
failed (Q5), or the page was closed while hidden), the view is hidden. The buffer's own text
shows in its place, as oso's words in the comment face, with any key in the key face:

- `The page's renderer ended. r opens it again.`
- `Could not open ADDRESS: connection refused (ERR_CONNECTION_REFUSED). r tries again.`

**Floats.** Where floats appear across oso, what they show and how they are answered is ADR
0315's. This ADR names the family of each of its floats, and 0315's families place them:

| 0315's family | This ADR's floats |
|---|---|
| ⑤ Tell (goes on its own, answers nothing) | the zoom level as it changes; a download that starts, ends or fails; a refusal; a failed load |
| ④ Request (from a page, with a chip naming the host) | `onbeforeunload`; `alert`, `confirm`, `prompt`, an authentication and a file chooser (B4e-1) |
| ① Ask | the key card (a menu), the downloads list, the address prompt |

The key card of section 9 is a menu, an ask; it is not one of 0315's ⑥ cards.

0315's principles hold for pages:

- a float's place never depends on what is beneath it, a page or not;
- a float about another window never reaches over a page;
- a page's dialogs and `onbeforeunload` are requests, with a chip naming the host.

Until floats draw over the live page (section 3 B), a float over a page freezes it into a
snapshot (B3c). So while a page is selected, one-row asks such as the find, and ADR 0301's
messages, go on the echo row, not in the chip (FQ2, settled by the author's answer to ADR
0315's Q7). The chip holds only the status exceptions and the download badge.

### 2. Dimming a page that is not in use (item 8)

- **A page in a window not in use dims by ADR 0298's `D`** toward the paper, as images and PDF
  pages do. With one window, or `D` = 0, nothing changes.
- **How:** the overlay view of section 1 holds a fill layer of the paper colour at opacity
  `D`. This is the same sRGB mix ADR 0260 uses for text. The page's own `alphaValue` was the
  other way: simpler, but under ADR 0257's translucent unfocused background, the desktop would
  show through the page.
- **A spike first** (L3) measures it on a scrolling page at 2x, for frame pacing and the
  browser's GPU time, and checks that clicks, the wheel, hover and the input method pass
  through. The result is written here. The overlay's `unsafe` and Objective-C code and its
  oso-platform public API go to the author as exact diffs before the commit.
- If section 3 B is built, the dim becomes one translucent rectangle in that layer, and the
  overlay view goes.
- **A float's snapshot** over a page that is not in use dims by the same `D`. This changes ADR
  0298's "the snapshot … is not dimmed either".

### 3. Floats over the live page (item 11, the technical enabler)

Where floats go, and how they are answered, is ADR 0315's. This section only makes it
possible for any float to draw over a page that keeps painting. The options were measured against each other in an earlier private survey:

| | What | Effort and risk |
|---|---|---|
| A | **Warm the snapshot:** take one at each load's end and after the page has been idle for 1 s, so that a float never waits or shows the background | XS–S, low |
| B | **A second, transparent Metal layer** (a sibling view with a non-opaque `CAMetalLayer`) over the page views. oso-render draws float panes and their shadows into it, and its `hitTest:` passes through outside the floats | M–L, high |
| C | **CEF's windowless mode, drawing the page as a texture** | L+, very high: it loses the native input method, trackpad, `<select>` and extension popups, which ADR 0206 kept the native view for |
| D | **A borderless child window** for floats | M, high: lag on resize, focus and Spaces edge cases |

- **A is built now (L4).** It removes the visible blank, and the page is still frozen under a
  float.
- **B gets a spike (L6),** a branch that is not merged, with a go or no-go report:
  - whether two layers can present in one Core Animation transaction without tearing on
    resize;
  - pacing under ADR 0258;
  - hit-testing over the page;
  - the input method's candidate window;
  - the cost per frame at 2x.

  On a go, B gets its own ADR, as it changes the rendering pipeline. Then:
  - every float kind draws over the live page, where ADR 0315 places it;
  - ADR 0301's page rule goes;
  - B3c's snapshot is kept only for a page shown in a second window (B3d).
- **C and D are rejected** (see "Alternatives").

### 4. Where the keys go (item 1)

- **A `keys` segment** in the selected page's line, shown by its status chip (FQ1):
  - `field` (in an accent face): keys go to a field in the page, except oso's kept keys;
  - `page`: oso's page keys work (`j`, `f`, `/` and so on), and other keys go to the page;
  - `oso`: oso holds the keys (a prompt, link hints, a menu, a key sequence, a prefix
    argument);
  - `C-q`, after `C-q`: the next key goes to the page as it is.

  The words are Q3's.
- **How it knows:**
  - `field` is the check `page_takes` already uses: whether the first responder has an input
    context, or secure input is on (`embed.rs:398-418`).
  - oso reads it after each event, CEF's own among them (a load, a title, an answer). These
    are a few Objective-C messages on the UI thread.
  - It redraws only when the state changes. A page script that moves the focus on a timer,
    with no event, shows at the next event, at the latest the next key.
- **Leaving a field:**
  - `ESC` goes to the page first. If the page leaves it unhandled in a field (CEF's
    `OnKeyEvent` after the renderer, with `focus_on_editable_field`), oso blurs the field with
    a fixed script in oso's isolated world (ADR 0206, B4b): the element with the focus, in the
    document or an open shadow root, loses it.
  - `C-g` in a field also blurs it when nothing of oso's is open to cancel (Q4).
  - A blur needs no page script and gives no page a new power: the page could blur itself.
- **`get-state`:** the agent's screen (ADR 0294) and `get-state`'s `modeline` gain the
  segment. This is a control-socket gate.

### 5. The address prompt (item 9)

- **Three groups,** in this order:
  - **Open pages:** the person's open pages, most recently shown first. An agent's pages are
    left out.
  - **Bookmarks.**
  - **History,** newest first, as now.

  An address appears once, in its first group.
- **Each row:** the title, then the address dim, and a group header row above each group
  (Q6).
- **Choosing an open page** shows its buffer in the selected window. It does not load the page
  again. This holds for both `o` and `O`.
- **The rest is unchanged:** typed text still wins until a row is moved to, and `M-n` still
  gives the current address.

### 6. Failures and the crash (item 2)

- **A renderer that ends:** the view is hidden, and the buffer's text says `The page's
  renderer ended. r opens it again.` `r` (`browser-reload`) asks CEF to reload, which starts a
  new renderer. The view shows again on the next load's commit. The security segment says
  `ended`.
- **A main frame load that fails** (`OnLoadError`; `ERR_ABORTED`, the person's own stop or a
  download, is ignored):
  - the page line keeps the failed address, with `failed` in the security segment, in the
    error face;
  - a notice says `Could not open HOST: connection refused (ERR_CONNECTION_REFUSED)`, naming
    the host only;
  - what the view shows is Q5.
- **New public items:** `Event::LoadFailed { page, address, code }` in oso-browser.

### 7. A question before leaving (item 3)

- **`onbeforeunload` asks** `Leave HOST? Changes you made may not be saved. (y or n)` through
  B4e-1's questions, under the same rules: it opens only while the page is selected and has
  the keyboard, its first 500 ms of keys are dropped, and it counts toward the three dialogs
  per load. `n` or `C-g` stays.
- **It never asks** for an agent's page, at an exit, at `oso-restart`, or when a hidden page is
  discarded. All of these close with CEF's forced close, as now. Whether `C-x k` asks is Q7.
- **Chromium asks only after the person has used the page** (sticky user activation), so a
  page cannot ask without having been used.

### 8. Naming what was refused (item 4)

- **The notice names the site:** `HOST asked for notifications: refused`, and likewise for the
  other refusals. The host is shown in ASCII. The rule stays once per kind and load.
- **A note on the page** in `*Pages*`: `refused: notifications, location`. It is kept until
  the page loads again (Q8).
- **No asking and no allowing:** refusals stay as B4d has them.

### 9. The key card (item 5)

- **`?` outside a field** opens a built-in menu, `page` (ADR 0117's component), a menu float
  that ADR 0315 places. It groups the page keys:
  - Move: `j k d u g g G`
  - History: `H L r o O`
  - Links: `f F w &`
  - Page: `/ t D T a`
  - Zoom: `C-+ C-- C-0`
  - Downloads

  Each head runs its command, so the card is both help and a menu. `config.toml` can replace it
  as any menu. In a field, `?` is the page's (Q9).

### 10. Zoom (item 6)

- **Keys:** `C-+` (and `C-=`), `C--` and `C-0` zoom in, out and back to 100%. They are oso's
  in a field or not, as `C-s` is ("Find in a page"). None of them is a prefix argument in oso
  (`M--` and `M-0` are).
- **Steps:** Chromium's own: 25, 33, 50, 67, 75, 80, 90, 100, 110, 125, 150, 175, 200, 250,
  300, 400 and 500%. Zoom goes through `CefBrowserHost::SetZoomLevel`.
- **Remembered per site:** Q10 decides where. This writes state, which is a gate.
- **Shown:** the `120%` segment while the zoom is not 100%, and a notice, `Zoom 120%`.
- **What zoom changes in oso** (each gets a test): a CSS pixel is no longer a point, so
  - B4b's hint clicks (`Input.dispatchMouseEvent`),
  - find's highlight boxes,
  - "Vimium's keys"' half-page amount, which is the view's height over the zoom,
  - and the snapshot's scale

  each take the zoom into account. This changes ADR 0206's "points, which are CSS pixels as
  oso zooms no page".
- **Commands:** `browser-zoom-in`, `-out` and `-reset`, all `Person`.

### 11. Downloads (item 7)

- **The badge:** `↓N P%`. `N` counts the running downloads, and `P` is their combined percent,
  or nothing when a size is unknown. Where it shows is Q11.
- **`browser-downloads`** (`C-c w d`, and in the key card) lists this run's downloads in a
  list float, as `*Pages*` does:
  - each row: the name, its state (running, done, cancelled or failed), its size and percent,
    and its host;
  - `k` cancels a running download, through CEF's download item callback, which oso now keeps
    until the download ends;
  - `RET` on a finished one opens its directory in Dired, with point on the file. oso still
    opens nothing it downloaded (Q5 of ADR 0206).
  - The list is kept from agents, as the echo lines that name files are.
- **On cancel,** Chromium deletes its partial file (`.crdownload`). oso deletes nothing itself.
- **New public items:** `Cef::cancel_download` in oso-browser.

### Commands and reach

Every new command is `Person`:

- `browser-zoom-in`, `browser-zoom-out` and `browser-zoom-reset`;
- `browser-downloads` and `browser-download-cancel`;
- `browser-blur-field`;
- `browser-page-keys`, the key card.

None of them reads a page into the agent channel.

## Questions and the author's answers (2026-12-13, through the orchestrator)

1. **The header over a page:** like a calm browser pane. A selected page fills its window with
   no header row, and only the focus edge shows. A page not selected shows a small floating
   name pill at its top left (section 1). *Recommended was a full header row; the author chose
   the calm pane.*
2. **Loading:** `loading 40%` stays as text.
3. **The keys segment's words:** `field`, `page`, `oso`, and `C-q` after `C-q`.
4. **Leaving a field:** `ESC` when the page leaves it unhandled, and `C-g` when nothing of
   oso's is open.
5. **A failed load:** oso's own text in place of the view, `Could not open ADDRESS: … r tries
   again.`, the same look as the crash.
6. **The address prompt's groups:** real group header rows, a completion feature in oso-core.
   Its public-API diff goes to the author before it is merged.
7. **`C-x k`** asks a page's `onbeforeunload`, as navigation does. An exit, a restart, a
   discard and an agent's page never ask.
8. **A refusal** is remembered as a note on the page's row in `*Pages*` only.
9. **The key card** is a `page` menu on `?`.
10. **Zoom** is remembered in oso's own `browser/zoom.json`, after a spike on Chromium's
    per-host store. Writing it is a gate: the exact write code and format go to the author
    with F5.
11. **The download badge** is a frame-wide mark in the selected window's header. When the
    selected window is a page, which has no header (Q1), it shows in the page's status chip.
12. **Floats over the live page:** staged. A now; B as a spike on a branch that is not merged,
    with its own ADR on a go.

### Follow-ups from Q1, settled with ADR 0314 through the orchestrator

- **FQ1. How the selected page's state stays reachable** with no header. *The author chose
  (a).*
  - (a) **The status chip,** at the top right over the page, shows only what is not the
    default:
    - `field` or `C-q`;
    - `not secure`, `certificate refused`, `failed` or `ended`, in the error face;
    - `loading 40%`;
    - the zoom when not 100%;
    - the downloads.

    A plain `https` page in page keys shows nothing. After the main frame commits on another
    site, the chip shows that site for 3 s, so a move to another site is always seen. The key
    card (`?`) shows the whole page line, site, path and security, on its title row.
    **Recommended.**
  - (b) The name pill stays while selected too, with the security and keys words in it: always
    visible, less calm.
  - (c) The echo row shows the page line whenever it is empty and a page is selected. Nothing
    is drawn over the page, but it is far from the page, and ADR 0301's B2 removes the row.
  - (d) Notices only on a change, such as another site or entering a field. Nothing stays.
- **FQ2. A message while a page is selected,** for ADR 0315. ADR 0301 sends it
  to the header, which a selected page no longer has. *Settled by the author's answer to ADR
  0315's Q7: one-row asks and messages go on the echo row until floats draw over the live
  page, which is (b); the chip holds only the status exceptions and the download badge.*
  - (a) The status chip carries it until the next key. It is native, so the page does not
    freeze. **Recommended.**
  - (b) The echo row, as before ADR 0301.
  - (c) A toast that freezes the page into its snapshot while it shows.

## Changes to accepted ADRs

- **ADR 0206:**
  - "Pages", the second window's snapshot and the floats' snapshot: under section 3 B, only a
    second window keeps a snapshot.
  - B4e-1, "A question before a page is left is answered 'leave'": it asks (section 7).
  - "Vimium's keys": "points, which are CSS pixels as oso zooms no page" no longer holds
    (section 10).
  - B4d, "What was refused": the line names the host (section 8).
  - B1d, "the page stays, blank": it is hidden, and its text shows (section 6).
  - "Find in a page": "Frames and closed shadow roots are not searched" no longer holds for a
    frame of the page's own process (As built, "Find in frames").
- **ADR 0298, Q6:** "A page is not dimmed" becomes: a page dims by `D` (section 2), and so
  does its snapshot.
- **ADR 0301, Part B:** while a page is selected, a message goes on the echo row, not to the
  header, which a page no longer has (FQ2, with ADR 0315). Once section 3 B lands, the page
  rule goes. Part B2, which removes the echo row, waits for that too (ADR 0315).
- **ADR 0300, "What it shows":** a page has no header row; its pill floats over it while it
  is not selected, and its segments are as section 1 gives. ADR 0314 (the header's amendment)
  is settled with this through the orchestrator.

## REVIEW.md gates

These need the author's approval, with exact diffs, as each PR comes:

- **New dependencies:** none.
- **`unsafe`:** new CEF calls in oso-browser: `OnLoadError`, `OnKeyEvent` for `ESC`,
  `SetZoomLevel` and `GetZoomLevel`, and keeping and calling the download item callback. In
  oso-platform: the overlay view, its layers and Core Text drawing (sections 1 and 2). Each
  block gets a `// SAFETY:` comment.
- **File writing:** the zoom store (Q10 (a)). Downloads already write (B4d); cancelling adds
  nothing of oso's own.
- **The trust model:** no change. Refusals stay refusals, and `onbeforeunload` asks only after
  the page was used.
- **The control socket and the agent channel:** `get-state`'s `modeline` and the agent's
  screen gain the keys, zoom and download segments and the `failed` and `ended` words. No new
  tool. The downloads list is withheld from agents.
- **`just public-api`:**
  - oso-browser: `Event::LoadFailed`, `Event::KeyUnhandled` or its like, `Cef::set_zoom`,
    `Cef::cancel_download`;
  - oso-platform: the overlay view's type (`ChildOverlay` or its like), for the dim and the
    chips;
  - oso-core: the page line's new fields, and completion groups (Q6).
- **Protected files:** a new e2e flow in `crates/oso/tests/` for the keys segment and zoom
  (shown as a diff first). Nothing else.
- **An accepted ADR's text:** the changes above.

## Pull requests

Layout comes first, then features, with each PR small. Each feature's placement is the one
section 1 fixes.

**Layout**

1. **L1. The keys segment and leaving a field** (section 4). S. The segment is in `Status`,
   so it shows in the modeline today and in the chip once L3 draws it.
2. **L2. The page line's order** (section 1): order, drop order and the empty zoom and
   download slots. S.
3. **L3. The overlay view:** the spike, then the dim, the name pill and the status chip
   (sections 1 and 2), and no header row on a page under ADR 0300's layout. S–M.
4. **L4. The warm snapshot** (section 3 A). XS–S.
5. **L5. Address prompt groups** (section 5). S, or M with Q6's header rows.
6. **L6. The overlay spike** (section 3 B): a branch and a report, not merged. M.

**Features**

7. **F1. A crash and a failed load** (section 6). S.
8. **F2. `onbeforeunload`** (section 7). S.
9. **F3. Refusals named, and the `*Pages*` note** (section 8). XS.
10. **F4. The key card** (section 9). XS–S.
11. **F5. Zoom:** the persistence spike, then the keys, the segment, the store and the
    coordinate fixes (section 10). S–M.
12. **F6. Downloads:** the badge, the list and cancel (section 11). M.
13. **F7. After B's ADR, if it goes:** every float kind over the live page, where
    ADR 0315 places it, and ADR 0301's page rule removed.

## Verification without window runs on the MacBook

- **Unit tests:**
  - the page line's fit and drop order, for each width;
  - the keys state from (`text_field`, `oso_busy`, `quoted`);
  - zoom steps;
  - the address groups' order and deduplication;
  - the refusal line;
  - the `onbeforeunload` question's rules (when it never asks);
  - the download badge's arithmetic.
- **Unit tests of the overlay's model:** what the pill and the chip show for each page state,
  selected and not.
- **In the app, with a window slot:** `verify-in-app` with a scratch HOME, state and
  configuration, CEF fetched into scratch, and pages on 127.0.0.1 only. It checks:
  - the keys segment through a field's focus and `ESC`;
  - a renderer that ends (`chrome://crash` is refused as a scheme, so F1 finds another way
    inside the scratch instance);
  - a refused port;
  - `onbeforeunload` after a click;
  - zoom on a page with hints and find;
  - two downloads and a cancel;
  - the dim, at 1x and 2x.

## Consequences

- A page shows where keys go, why it failed, what it refused, how far it is zoomed and what it
  is downloading, each in one fixed place. Placement is designed once: a calm page with a
  pill when not selected and a chip of exceptions when selected.
- A page joins ADR 0298's dimming.
- Floats over a page stay frozen until section 3 B proves out. That is the one item whose
  effort and risk are large.
- Zoom touches every place oso turns a page's CSS pixels into points.
- The keys segment costs a check after each event while a page is selected.
- While a page is selected, its site and path are not on screen unless they changed recently
  or something is wrong (FQ1). The person sees them in the key card, `*Pages*` and `w`.

## Alternatives considered

- **Modes like a modal editor's** (a normal, an insert and a pass-through state the person
  switches between): oso's per-key routing needs no switching, and the keys segment makes it
  visible. A pass-through toggle can come later if heavy web apps need it.
- **Windowless CEF (section 3 C):** pages would join every pane effect, but it costs the
  native input method, the trackpad, `<select>` and extension popups. ADR 0206 rejected it for
  these reasons.
- **A child window for floats (section 3 D):** it gives the same result as B with worse resize
  and focus behaviour.
- **Allowing permissions once:** out of scope. It changes the trust model and needs its own
  ADR.
- **A tab strip:** pages are buffers (ADR 0206), and `*Pages*` and the address prompt's Open
  pages group cover switching.

## The selected page's chip, as amended

Amended on 2026-12-17, by the author's choice through the orchestrator. FQ1 (a) left the
selected page's address off the screen: on a plain `https` page in page keys the chip showed
nothing, and the person could not see which page they were on. ADR 0300's header layout, the
default since its PR 3, had also left the frame's marks nowhere while a page was selected
(ADR 0300, As built, "A gap until ADR 0313's L3"). What holds now:

- **The selected page's status chip, at its top right, says the whole page line, always,** as
  its modeline did: oso's words (`agent`, `lent` or `read`, and the security), the site bright,
  the path and the title dim, then `loading 40%`, where the keys go, the zoom when not 100% and
  the frame's downloads. It gives way in section 1's order, fitted to the window's columns, as
  the modeline is.
- **It carries the frame's marks too,** before the page line, as a header's right group starts
  with them: `Agent`, or `⚠ Agent asks · C-c C-j`, `● REC` and the sessions' `⚠` and `●`; and the
  space after it. The warnings stay on the echo row.
- **Not plain `https`:** `not secure`, `certificate refused`, `failed` or `ended` are in the
  warning face, in the chip and in the name pill.
- **Unchanged:** the name pill of a page not selected, the dim, and no chip under
  `window_line = "modeline"`, where the page keeps its modeline.

So section 1's "exceptions only" list, its sketch's chip, FQ1 (a) and the Consequences' "its
site and path are not on screen unless they changed recently or something is wrong" no longer
hold. The 3 s chip after a move to another site is not needed: the site is always shown.

## The selected page's chip, narrowed, as amended

Amended on 2026-12-19, by the author's choice through the orchestrator. Section 1 says which
parts of the page line never give way, but not what happens where those do not all fit, nor
where the frame's marks, which the chip carries too, come in the order. On a narrow page the
chip's end was cut with no mark, the security with it: on 24 columns, `Agent`, `● REC`, `⚠ 2` and
`● 3` left nothing of `not secure`. What holds now, for the selected page's chip alone:

- **The chip is fitted to its own room,** the page's columns less four. Each part shows as the
  page line has it, where a site, a path or a title may be cut already, or not at all. They give
  way in this order, the first to go first:
  1. the space, the title, the path, the downloads' percent, the zoom and the site;
  2. the downloads' count, `loading 40%`, and where the keys go;
  3. `● 3`, the sessions that are done;
  4. of `⚠ Agent asks · C-c C-j` its key, then ` asks`, which leaves `⚠ Agent`;
  5. the frame's warnings, then `Agent` while the channel is on, then whose page it is (`agent`,
     `lent` or `read`);
  6. `⚠ 2`, the sessions that need input;
  7. `⚠ Agent`, a question that waits, then `● REC`;
  8. the security, last: it is cut, with `…`, only where it has no room alone, as the name pill's
     is (ADR 0323, "B2e").
- **The cost:** on a page of 24 columns, `certificate refused` leaves no room for any mark, so
  the chip says nothing there of a question that waits or of a recording. The author chose the
  security over both.
- **The order they show in** is as it was.
- **A mark that blinks off** is fitted as if it were lit, and leaves blanks as wide, so nothing
  in the chip moves or changes as it blinks. Before, its blanks were left out of the chip.
- **Unchanged:** the modeline, its order and what `get-state` says of it, which are fitted to
  the window's columns, and the name pill.
- **Public API:** `Editor::session_marks` is public, for the sessions' marks while they blink
  off.

## The chip over a page's picture, as amended

Amended on 2026-12-19, by the author's choice through the orchestrator. With one page in two
windows, its view stays in one of them, and the other shows the page's picture, dimmed (ADR 0206,
B3d). The chips are drawn over the view, and a page's window has no header (ADR 0314), so the
picture's window said nothing of the page: selected, it showed neither whether the page is
secure, nor its site, nor the frame's marks. What holds now:

- **The picture's window has the chip the page itself would have there:** the same text, faces,
  corner, room and order of giving way. Selected, it has the status chip, and while a prompt is
  open the name pill.
- **Not selected,** it has the name pill, as any page not selected has.
- **"Shown in another window."** goes from the window's first row to its second, below the chip,
  whether or not the window is selected. A toast covers it until the next key.
- **The picture** starts below that line, so neither row hides any of it. It is as wide as
  before, so its last two rows are cut where it is as tall as the window.
- **The window with the page's view** is as it was: not selected, its name pill still says
  whether the page is secure.
- **oso draws this chip itself,** as that window has no view for a native one to be over: a
  header's pill, on whole cells, on the window's first row. The native chip is a quarter of a row
  lower.
- **Until the first picture comes,** the chip is over the page's text, which the window shows.
- **Under toasts** the chip starts with the warnings of the window's buffer, as the page's own
  does (ADR 0323). Since ADR 0301's B2e they had shown nowhere while the picture was selected.
- **Unchanged:** `window_line = "modeline"`, where the window keeps its modeline and the line is
  over the picture's first row.
- **Public API:** unchanged. No `unsafe`, dependency or asset.

## A site is never cut, as amended

Amended on 2026-12-20, by the author's choice through the orchestrator. Where a site had no room,
it was cut from its start, so that `accounts.example.com.evil.test` would not show as
`accounts.example.com…`. But its end alone can be another site's name too: `evilexample.com` showed
as `…example.com`. A name pill's name was cut the same way. What holds now, in the modeline, the
selected page's chip and the name pill:

- **A site shows whole, or `…` in its place** says that it is missing. No part of it shows. This
  replaces "cut from its start, as now" and "The site keeps its end" in section 1, and ADR
  0206's "the site goes last and keeps its end" ("A page's address in its modeline").
- **In the modeline** the site still goes last. `…` then stays, as oso's own words do:
  `%%  Page  not secure  …  loading 30%`.
- **In the selected page's chip** the site goes where it went in the order, and leaves `…`. That
  goes after whose page it is and before `⚠ 2`, so it takes no room from a session that needs
  input, a question that waits, a recording or the security.
- **In the name pill** the name shows whole, or `…` in its place, or not at all where not even
  that fits beside the security. This replaces "cut from its start as a site is" in ADR 0323,
  "B2e".
- **The cost:** a long site goes sooner, all of it at once.
- **Not chosen:** cutting only before the registrable domain. oso has no public suffix list, which
  would be a dependency. Chromium names the domain, but in an experimental field, and the answer
  comes from the page's own process.
- **Public API:** unchanged.

### Elsewhere in oso's own words, as amended

The same holds wherever oso's own words name a site:

- **A message** is fitted as it is said, to the echo row or to the narrowest toast it may get. One
  that has no room for a site says `…` there. A window made smaller while the message shows can
  still cut it.
- **An address** in the lists of pages and bookmarks, and in a completion, is cut after its site,
  or is `https://…`. A download's site is whole or `…`.
- **The key card's line** gives up the site and keeps the security and the path.
- **The question whether to lend a page** closes, and nothing is lent, if its window is made too
  small for all of it.
- **The prompt for a file to upload** names the site: `Upload to example.com:`.
- **A page's title** is left as the page wrote it.

## As built

### L3, the overlay (2026-12-17, the author's answers through the orchestrator)

- **The spike** (section 2), on the MacBook's 2x panel at 120 Hz, a debug oso and the CDN's
  CEF 158, with a page on 127.0.0.1 that scrolled itself 6 px a frame and timed its own
  frames over 20 s. With the most L3 draws (the dim at 0.35 over the whole page and two chips),
  against none, in alternate instances, three runs each, at 312 and at 680 CSS pixels wide:
  2400 frames in each run, a mean of 8.333 ms, p99 9.3 to 10.3 ms with the overlay and without,
  and no frame 1.5 times the median. The CPU time of oso, of CEF's helpers and of the
  WindowServer over each run did not differ beyond noise. A hit test at a chip's middle gave the
  page's own view (`WebContentsViewCocoa`). Clicks, the wheel, hover and the input method were
  not tried with real input, which oso's checks do not send; AppKit routes the first three by
  the same hit test, and the overlay never takes the keyboard.
- **The overlay** is a view of its own, `OsoOverlayView`, in oso's view just above the page's
  child view: it answers `hitTest:` with nil and counts places from the top left. `ChildView`
  keeps it, and places, hides and removes it with itself, so a page hidden for a float, or
  that cannot show, hides it too. The dim is a plain view whose layer holds a 1 x 1 picture of
  the paper at opacity `D`. Each chip is a plain view whose layer holds the app's picture, its
  corners rounded by its layer. Views' own layers change with no animation.
- **The chips' text** is shaped and drawn by a text system of oso's own font (Core Text), loaded
  for the window's scale, into RGBA on the float's background, each part in its face's colour.
  A chip is a row tall, with a cell of fill at each end and its corners rounded by half its
  height. It goes a cell from the page's side and a quarter of a row from its top, and is no
  wider than the page but those cells.
- **When they change:** after each frame, from that frame's statuses, so a chip says what the
  modeline would have, and blinks with the marks. The window layer is asked again only for a
  page whose dim or chip changed.
- **Made in front only.** A page's overlay is made only while oso's window has the focus, and
  kept from then on. In dev checks, a page opened while the window had just lost the focus
  sometimes never showed a frame once its overlay was made: in 3 runs of 11, against none of 9
  without the overlay. Why is not known. Made in front only, the page showed in 19 runs of 19
  of the same check. A page opened while oso is in the background gets its dim and chip at the
  first frame after oso comes to the front.
- **A snapshot under a float** of a page in a window not in use is dimmed by `D`, as the page
  is (section 2). The chips are not drawn over a snapshot: the float is over the page then.
- **Public API:** in oso-platform, `window::OverlayChip`, `ChildView::set_dim` and
  `ChildView::set_chips`; in oso-render, `Theme::face_srgb`, a face's colours in sRGB bytes.
  The `unsafe` is the overlay view's class, its `initWithFrame:`, CoreGraphics' `CGImageCreate`
  and the sRGB space's constant, and a layer's `contents` set to a CGImage; each has a
  `// SAFETY:` comment. No dependency, feature, process or file writing.

### Find in frames (2026-12-15, through the orchestrator)

Not in the plan above. A find (ADR 0206, "Find in a page") searched only the main frame, so a
page that shows its content in a frame found nothing. It is built in two steps, the first here:

- **Frames of the page's own process.** `Page.getFrameTree` lists them (at most 16 frames, the
  main one counted, and 3 deep). Each is searched by the same script in an isolated world of its
  own (`Page.createIsolatedWorld` on its frame's id), which draws its own marks. Each frame's
  element is found in its parent (`DOM.getFrameOwner`), resolved in the parent's world and
  tagged there, so the parent's text keeps a slot where the frame is. The prompt counts all the
  frames' matches in document order, each frame's where its element is. A step within a frame is
  that frame's own. A step into another frame clears the current match in the frame before,
  makes the new one current, and scrolls each frame above so that it shows. `C-g` scrolls every
  frame back. A page with no child frame is searched as before, with one more call, for its
  frame tree. A frame that fails or does not answer is left out of the find.
- **Frames of other sites,** which Chromium runs in processes of their own, are not searched
  yet. The spike showed that the page's target does not list them in its tree. They are
  reached through `Target.attachToTarget` sessions, but CEF does not pass a session's answers to
  `OnDevToolsMethodResult`. Reading them needs `OnDevToolsMessage`, which is new `unsafe` and
  waits for the author's answer. The find's frames keep how each is reached, so these frames
  join the same order when that comes.
- **Public API:** in oso-browser, `devtools::Request::FrameOwner`; in `scripts::Call`,
  `FindAt`, `FindTag`, `FindShow` and `FindSet`'s `pick`. No new `unsafe`, dependency or file
  writing.

### Zoom (2026-12-15, the author's answers through the orchestrator)

Section 10 as planned, with what the check in a scratch instance found:

- **Keys and steps:** `C-+` (and `C-=`), `C--` and `C-0` run `browser-zoom-in`, `-out` and
  `-reset` (all `Person`), along Chromium's 17 steps. The level is `ln(percent / 100) / ln 1.2`,
  through `CefBrowserHost::SetZoomLevel` (new `unsafe`, approved). At 110% and 125% the page's
  `devicePixelRatio` was 1.1 and 1.25 times the display's.
- **Per site:** a page's exact host, `http` or `https` only. A zoom changes every open page of
  the person's at that host. A page that comes to another host shows that host's zoom, or 100%,
  and shows its own again when it comes back. An agent's page is always at 100% and keeps
  nothing; this has unit tests, and no window check, as the agent channel was off.
- **Kept:** `browser/zoom.json` under the state directory, mode `0600`, one JSON object of
  version 1 (new file writing, approved). It is read once at start on a thread of its own, and a
  host this instance chose wins over what was read. The writer waits 1 s after the last change,
  and is flushed within `flush_records`' wait before oso goes or restarts. A reset to 100% takes
  the host out. With another instance's file, for each host this instance changed, the newer
  change wins. Changes are timed in whole seconds, so two instances that change one host within
  the same second keep this instance's on its next write, whichever came last. There are no
  tombstones: a host another instance reset can come back from an instance that had it zoomed
  and writes later.
- **Chromium keeps its own:** the profile's `Preferences` records each host's level too
  (`partition.per_host_zoom_levels`), and Chromium applies it to every page of that host by
  itself. So oso sets the host's level on every move to another host, also when it thinks the
  page shows it already, and oso's record is the one that counts. With `zoom.json` removed and
  the profile's 125% left, a page of that host came back at 100%.
- **Shown:** the page line's zoom segment, `125%`, while the zoom is not 100%, and `Zoom 125%`
  in the echo area. In a narrow window the segment gives way after the site is cut, by L2's
  drop order.
- **What zoom changed in oso** (section 10's list, checked at 125%):
  - The page keys' half-page amount (ADR 0206) is now the view's height in CSS pixels, its
    height in points over the zoom. Before the fix, `d` scrolled 264 CSS pixels in a view 422
    high; with it, 211.
  - B4b's hint clicks needed nothing: a small link 180 CSS pixels from the left took the
    click at 125%, as Chromium takes `Input.dispatchMouseEvent`'s place in CSS pixels under
    zoom.
  - Find's boxes needed nothing: they are drawn in the page's own CSS pixels.
  - The snapshot needed nothing: a page's snapshot is the view's surface, and the clipped one
    (B6b) is only for an agent's page, which is never zoomed.
- **Public API:** in oso-core, `editor::PageZoom` and `BrowserRequest::Zoom`; in
  oso-browser, `Cef::zoom_level` and `Cef::set_zoom`.

### Downloads (2026-12-15, the author's answers through the orchestrator)

Section 11, as built (F6):

- **Sizes, not percents.** CEF's percent is −1 while a size is unknown, which oso had read as
  0. So `DownloadState::Progress` carries the bytes received and the total, `None` while it is
  unknown, read with `GetReceivedBytes` and `GetTotalBytes`. The badge's `P` is the running
  downloads' bytes received over their totals, so a big file weighs more than a small one. It is
  left out while any running download's size is unknown, and it never passes 100.
- **Where the badge shows.** It is the last segment of the page line of the page the selected
  window shows, so its modeline or its status chip says it, as Q11 asks. A selected window that
  is not a page shows no badge until ADR 0300's header is built.
- **`*Downloads*`** keeps this run's downloads, at most 100. Past that the oldest that ended goes;
  a running one never goes. The rows are the newest first. It shares `*Pages*`' mode and keys, as
  `*Bookmarks*` does, and is withheld from agents. The amount says `1.0 MiB of 4.0 MiB  25%`
  while the size is known, the bytes so far while it is not, and the size once done. A failed
  download's row says `failed`, for CEF's interrupted.
- **Keys.** `C-c w d` is the web menu's `d`. The key card's head and the page's key is `J`, a
  page key that was free; the author chose it. `browser-download-cancel` cancels the row chosen
  in `*Downloads*` while it shows, else the newest running download.
- **Public API:** in oso-browser, `Cef::cancel_download`, and `DownloadState::Progress`'s
  `received` and `total` in place of `percent`; in oso-core, `BrowserRequest::ListDownloads` and
  `BrowserRequest::CancelDownload`. The `unsafe` is the approved `f6-gated.patch` and two more
  calls on a valid download item, of the same kind.

### Find in frames of other sites (2026-12-15, the author's answers through the orchestrator)

The second step of "Find in frames" above: a frame of another site, which Chromium runs in a
process of its own, is searched too.

- **Listed by its parent.** Once the main frame's tree is read, the browser's frame targets
  are listed (`Target.getTargets` of type `iframe`). The list holds every page's, so a frame
  joins the find only when its parent frame (`parentFrameId`) is the main frame or one of the
  find's frames; nothing else of the list is kept. An agent's page is never searched, as before.
  The same bounds hold: 16 frames in all, 3 deep.
- **A session of its own.** oso attaches a flat session to each (`Target.attachToTarget`).
  Its world is made, and the find's calls go, in that session. Its element is found, resolved
  and tagged the way its parent is reached: through the page for a frame of the page's process,
  through the parent's session for a frame inside another site's frame. Its matches join the
  same order.
- **Answers.** CEF does not pass a session's answers to `OnDevToolsMethodResult`. The
  observer's `OnDevToolsMessage`, the new `unsafe` the author approved, reads only a message
  whose last 128 bytes name a session and whose id oso awaits, within the same bounds; every
  other message is left to CEF.
- **Sessions end with the find.** Each is detached (`Target.detachFromTarget`) when the find
  ends or drops its frames, `C-g`, `RET`, a load or an answer that does not come included. One
  whose answer comes after that is detached as it comes.
- **Public API:** in oso-browser, `devtools::Request`'s `FrameTargets`, `Attach`, `Detach` and
  `InSession`. `InSession` carries only a find's requests: the frame tree, an isolated world, a
  frame's owner, and oso's scripts in its isolated world.
