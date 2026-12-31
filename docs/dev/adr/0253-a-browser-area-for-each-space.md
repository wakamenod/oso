# 0253. A browser area for each space

- Status: Accepted (the author, 2026-12-08, through the orchestrator); amended by 0297; amended
  2026-12-28 (`C-x b` in the area, see "Amendment (2026-12-28)"; the list of every page, see "The
  list of pages"); "A session's page while spaces are off, as amended" (2026-12-29);
  by 0292's "A session in no space, as amended" (2026-12-31); "The names of the sides with no
  space, as amended" (2026-12-31)
- Date: 2026-12-08

## Context

[ADR 0234](0234-a-browser-area-at-the-frames-right.md) put web pages in an area at the frame's
right. It has one area for each spaces mode ([ADR 0194](0194-spaces-on-and-off.md)): spaces on
and plain each keep theirs, and a space switch leaves the area as it is. Its width is one share,
written to `oso/browser-area`, common to both modes. `C-c t w` (`window-toggle-side-windows`)
hides and shows it. The list of pages ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md),
"The list of pages") shows every open page, on `C-c b` and `T` on a page, and `C-c w` is
`browser-open` ("`C-c w` for `browser-open`").

On 2026-12-08 the author asked, through the orchestrator, for:

1. **No `C-c t w`.** The browser area is managed for each space, plus one for spaces off. With a
   page open in space A, going to space B shows B's own area, or none if B never showed one.
   Spaces off has its own too.
2. **The list of pages for each space:** only the pages opened in that space, or with spaces off.
3. **`C-c w` a prefix:** `C-c w t` the list of pages, and `C-c t` too inside the area; with
   `C-u`, the pages of every space and of spaces off, each marked with its space, and a page
   picked there that the current space does not have is added to it. `C-c w w` searches the
   web. `C-c w b` lists bookmarks, which `D` on a page adds. `C-c w c` shows Google Calendar in
   a float, wide enough to see all of it. `C-c w q` hides the area, and whether it is hidden is
   the space's.
4. **The area's width kept for each space.**
5. **Icons in the list:** a dark icon on the dark background cannot be seen, and a page whose
   icon has not been fetched shows none, where an icon already fetched for its domain could
   show.
6. **Pages kept over a quit** (added the same day): each space's pages, and spaces off's,
   survive `C-x C-c` and a cold start, not only `oso-restart`. A start loads no page: the lists
   show the saved pages, and one picked opens then, as a carried page does today. A page keeps
   its address, its title and its owners; its icon through the hosts' icons.

What oso has today, read on main at 69bdaa1ab:

- `oso_core::editor::BrowserArea` is an area out of the frame, and `Editor::swap_area` swaps it
  with the frame's, keeping its windows, pages, rows, use order and whether it was hidden. The
  host keeps one, the away mode's, in `sessions::spaces::plain::Switch`.
- `Editor::area_share` and `Editor::set_area_share` are the frame's one share.
  `app/browser/area_file.rs` reads `oso/browser-area` once, on a thread, and writes the newest
  share after a change.
- A space keeps its tree out of the frame in `sessions::spaces::Space::tree`;
  `Spaces::enter` swaps it in. `Spaces::archive` (`space-close`, and `space_close`, which any
  hosted agent may call unasked, [ADR 0219](0219-agents-close-spaces.md)) is reversible:
  `space-reopen` opens the space again.
- A restart carries the front mode's area (`carry/area.rs`, `AreaLayout`) and every person's
  page as its name, address and title (B2c). A quit forgets pages and areas.
- `app/browser/pages.rs` puts each page's view over the text of the tiled window that shows it
  (`page_frame` reads `FrameLayout::regions`, which knows tiled windows only). A float over a
  page hides its view and draws its snapshot (B3c).
- Icons (`app/browser/favicons.rs`) are kept on their pages, in memory, at most 128, and read
  from Chromium's HTTP cache only ("An icon fetched once"). A page not shown since a restart, or
  discarded while hidden, has no browser, so no icon, and its row shows its host's letter.
- `oso_core::editor::Editor::open_terminal_float` shows a terminal in the buffer float
  ([ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md)), the one float that shows a
  buffer that is not internal.

## Decision

### Whose a page and an area are

- **Every side has its own area:** each open space, and **spaces off** (plain). With
  spaces on and no space in front (before the first space), the frame's area is **no space**'s,
  and the space adopted first takes it, as it takes the frame's tree (`Spaces::adopt`).
- **A space switch swaps the area** as it swaps the tree: the space left keeps its area, its
  windows, pages, rows and whether it was hidden, and the space entered shows its own, or none
  if it never had one. `spaces-mode` swaps as today. A zoom and the review layout still leave
  the area alone.
- **A page belongs to sides, not to windows:** a person's page has a set of owners. A page
  opened by the person or an agent goes to the area in front and is owned by the side in front:
  `F`, `RET` on a link, `W` in dired, `browser-open`, `browser_show` after the person's `y`, an
  address in a native session's reply, `o` on a pull request's row; except a page a hosted
  session shows while its space is away ("A page a session shows"). A page's new window
  (B4e-2) is owned by the side that owns its opener and is in front, else by its opener's first
  owner.
- **Closing a window does not drop the page:** `C-x 0` on an area window leaves the page in its
  side's list; `k` in the list or `C-x k` does (below).
- **Agents' pages** (B6a) are listed in the space of the session they belong to, when oso hosts
  it and it has a space; else only in the list of every page (Q7).
- **The calendar's page** (below) is no side's: it is in no list.

### A page a session shows

The author's decision (2026-12-09, through the orchestrator): a session in space A keeps
working while the person is in space B, and the page it shows must not land in B.

- **`browser_show`, asked or unasked, from a session oso hosts whose space is open and not in
  front,** with spaces on, opens the page in that space's area, owned by that space alone,
  placed as a new page is placed there: below its pages, or in place of the one used least
  recently when it has no room for one more; a hidden area shows. The front space's screen does
  not change: no window, selection or area of it moves. The echo area says "Opened HOST in
  space NAME", the host only, never the page's title, the space by the name the person sees.
- **It loads at once,** in a hidden view, and is not discarded past `[browser] hidden_pages`
  until it is first shown, at most 8 such pages; past them, the oldest are discarded as any
  hidden page is, to load again when shown.
- **Going to the space** shows it, as the space's area comes back with it.
- **As before:** a session whose space is in front, a session with no open space or not hosted
  by oso, and spaces off: the area in front and the side in front. The `y` question shows in the
  frame whatever space is in front, unchanged; where the page goes is decided when it opens.
- **Pages the person opens** (`F`, `RET` on a link or in a reply, `W`, `browser-open`, `o` on a
  pull request's row) still go to the side in front.

### The width and whether it shows

- **Each side keeps its own share** of the frame's columns, its own hidden or shown, and its own
  windows. On a swap the host sets the frame's share to the side's (`Editor::set_area_share`).
- **A side that never set a width** takes the share the person set last anywhere, else 2/5 (Q4).
- **`oso/browser-area` keeps a share for each side:** one line each, a key and a share in
  ten-thousandths: a space's id (32 hex digits) or `plain`, and a `last` line for the newest
  share set anywhere. One side a line, at most 300 lines and 16 KiB; a line it cannot
  read is left out. A file of one number, as today's, is read as `last`. It is read once at the
  browser's start, on its thread, and written whole after each change, through its `.part`, as
  now. A space's line stays while the space is in `oso/spaces`, closed ones too, and goes once
  `oso/spaces` no longer names it. A no-space area uses `plain`'s share.
- **What a quit keeps:** the shares, and the pages with their owners ("Pages kept over a quit").
  A quit forgets the areas' windows and whether an area was hidden, as it forgets every layout:
  after a start each side's area is empty until a page is opened or picked (Q17).

### Closing and reopening a space

The author's decision (2026-12-08, through the orchestrator):

- **Closing a space deletes its pages:** `space-close`, `A` in `*Spaces*` and an agent's
  `space_close` drop the space from every page's owners. A page left with no owner closes, as a
  kill of its buffer does, whether it was open, hidden, discarded or only saved; a page another
  side owns stays, in that side's list and area. The space's area goes with it, and its pages
  leave `browser/pages` at the next write, which the close asks for at once.
- **Spaces off's and no space's pages** are never deleted this way.
- **Closing the space in front** takes its area out of the frame with its tree; the frame then
  shows the next space's area, or no space's when none is left (P4 of ADR 0136).
- **`space-reopen`** gives back a space with an empty area and no pages. The space's line in
  `oso/browser-area`, its width, stays while `oso/spaces` names the space, so a reopened space
  keeps its width.
- **What this means with ADR 0219:** an agent that closes a space, which it may do unasked,
  closes the person's pages of that space. The close is refused while a session of the space
  works, as before; nothing about pages refuses it.
- **The person is told first** (the orchestrator, 2026-12-08): before an agent's `space_close`
  closes the pages that only that space had, ADR 0219's notice of the close (the echo area,
  `*Messages*` and `*Agent*`) says how many pages go with it: "SESSION closed space NAME; 3 web
  pages only it had are closed". With none, the notice is as before. The person's own
  `space-close` says the same in the echo area.

### Restarts

- **`oso-restart` and `oso dev`'s handoff carry every side's area:** the restart's state gains
  an optional `areas` field, a list of `{ "side": "<space id>" | "plain" | "none", "layout": …,
  "share": … }`, each layout as ADR 0234's `area` is written, the front side's included; `area`
  is still written for an instance from before. A side whose space the new instance does not
  know is dropped and logged. The state's version is unchanged.
- **A carried page keeps its owners:** a page entry gains an optional `"owners"` list of the same
  keys. An instance from before ignores both fields; a page carried without owners is owned by
  the side in front once taken.
- This carries the away sides' areas, which ADR 0234 did not, but not their trees: an area is a
  few page names, and pages are carried already. The trees stay ADR 0194's follow-up.
- A restart still carries pages in memory, as B2c does, withheld pages included; the file below
  is for a quit and a cold start, and the new instance writes it again from what it took.

### Pages kept over a quit

- **The file:** `browser/pages` under the state directory, beside `browser/history`, mode
  `0600`, in the private directory the history's rules ask for. One JSON object a line, the most
  recently used first: `address`, `title` (as the modeline shows it, at most 256 bytes),
  `owners` (each a space's id, `plain` or `none`) and `used`, a Unix time. No icon: icons go
  through the hosts' icons ("Icons").
- **What is saved:** the person's pages whose address is `http:` or `https:`, printable ASCII,
  at most 2 KiB, with no user or password, without its fragment, as the history keeps them.
- **What is not:** an agent's page (B6a), a file page (`W`), an extension's page, `data:` and
  `about:blank`, a page opened from text withheld from agents (ADR 0198, as the history leaves
  them out), the calendar's page (its address is the configuration's), and a page no side owns.
  A page lent to an agent is saved; the loan is not.
- **Tokens in an address:** a fragment is dropped, as the history drops it. A query may carry a
  token too (an OAuth `code`, a signed download's `X-Amz-Signature`, a sign-in link's `token`):
  an address whose query has a parameter named as a credential is saved without its query, so
  the page reopens at its path (Q18). The names, matched whole and without regard to case:
  `code`, `state`, `token`, `access_token`, `id_token`, `refresh_token`, `auth`, `key`,
  `api_key`, `apikey`, `password`, `pass`, `secret`, `sig`, `signature`, `session`, `sid`,
  `ticket`, and any starting `x-amz-`, `x-goog-` or `oauth_`. The history keeps such queries
  today; the same rule for it is a follow-up for the open questions once this is accepted.
- **Private addresses** (`localhost`, `127.0.0.1`, a LAN's) are saved as the history saves them:
  a saved page loads only when picked, so nothing reaches them at a start.
- **When it is written:** on a thread of its own, 1 s after the last change (a page opened,
  closed, loaded at another address, retitled, or an owner added or dropped), whole, through
  `pages.part`; and before an exit or a restart, with the history's write, waited for within the
  same second. The UI thread never waits on it. Last writer wins: two instances on one state
  directory are not merged, as a closed page cannot be told from one the other never had (Q19).
- **At a start:** a thread reads it once, as the history; nothing loads. Each saved page becomes
  a page buffer with no browser, under its name, as a carried page does (B2c), owned as saved;
  it loads when first shown. A restart's state, when there is one, is taken instead of the file.
  A build without the browser reads nothing.
- **A closed space's pages** are not saved: the close deletes them ("Closing and reopening a
  space"). A saved page whose owners are all spaces that `oso/spaces` names as closed, or no
  longer names, as a file written by another instance may hold, is dropped when read.
- **The cap:** at most 500 pages and 1 MiB; past it, the pages used least recently are left
  out, and `*Messages*` says how many. A file over 1 MiB, or not this user's, is not read, and
  not replaced until a change, which says so.
- **In the lists:** a page with no browser, saved or discarded while hidden, has a row as any
  other, its title and address, drawn in the quiet face, its icon its host's if one is kept
  (Q20). `C-u C-c w t` lists them under their sides as the others.
- **Privacy:** no command of the agent channel reads the file; the page buffers made from it are
  withheld from agents as every person's page is.

### Keys

`C-c w` becomes a built-in menu, `web` ([ADR 0117](0117-menus.md)), in a build with the browser
only, beside `C-c t`, `C-c a` and `C-c j` (Q1):

| Key | Command | What |
|---|---|---|
| `C-c w t` | `browser-list-pages` | the side's pages; with `C-u`, every page |
| `C-c w w` | `browser-open` | an address or words to search for (Q2) |
| `C-c w b` | `browser-list-bookmarks` | the bookmarks |
| `C-c w c` | `browser-calendar` | the calendar in a float, and hides it |
| `C-c w q` | `window-toggle-side-windows` | hides the side's area; shows it while hidden (Q3) |

- **`C-c t w` goes:** the toggles menu loses its "browser area" head. Whitespace goes back to
  `w` and its cleanup to `W`, as the author's Emacs hydra has them, and `C` is free again (Q5).
- **`C-c b` goes:** the list is `C-c w t` (Q6).
- **On a page:** `T` stays the list of pages; `C-c t` is the list of pages too, in the page
  keymap, so on any page buffer, in the area or the tree: the toggles menu opens from any other
  buffer or with `M-x open-menu` (Q8). `D` adds a bookmark. `O` stays `browser-open`.
- **The prefix argument** goes through the menu to its head, as ADR 0117 says: `C-u C-c w t` and
  `C-c w C-u t` both list every page.
- **In a terminal's buffer** `C-c w` is the terminal's, as every global `C-c` key but `C-c a`
  (ADR 0143).
- All are `Person`, as the browser's commands are.

### The list of pages

- **`C-c w t`** lists the pages the side in front owns, the person's then the agents', as now,
  each row marked `here` or `shown` as now. A row's marks are its own: the side's other pages
  in a hidden area are listed all the same.
- **`C-u C-c w t`** lists every page, grouped: the side in front first, then each open space by
  the name the person sees, then `spaces off` and `no space`; a page with
  more than one owner is listed once, in its first group, with its other owners after its
  address. Each group starts with a line naming it.
- **`RET`** on a page the side owns goes to it: the area window that shows it, else it shows in
  the area window selected last, which is selected, and a hidden area shows (Q9). On a page the
  side does not own (`C-u`), the side owns it too, and then the same (Q16).
- **`k`** drops the chosen page from the side in front's list and closes its windows in that
  side's area; once no side owns it, the page closes, as a kill of its buffer does. In the
  `C-u` list, `k` closes the page everywhere. `C-x k` closes it everywhere, as now.
- The list stays withheld from agents, as `*Pages*` is.

*Amended (the author, 2026-12-28): finding a page in a long list.* This reverses two rules above
that the author accepted on 2026-12-08: "a page with more than one owner is listed once, in its
first group", and "in the `C-u` list, `k` closes the page everywhere". A page stood in one space's
group only, so looking for it under another space did not find it.

- **A page is listed under each side that owns it** in the `C-u` list. A row is a page and a side:
  each names the page's other sides after its marks, cut to 24 cells, and the chosen row stays the
  same page under the same side as the list changes. Two spaces with one name are two groups. An
  agent's page stays under its own space alone, and a page no side owns under `other`.
- **`k` takes the page off the side its row is under,** in either list, and closes its windows in
  that side's area, in the frame or out of it. Once no side owns it, the page closes. The echo area
  names the sides that still have it, withheld from agents as the list is. `C-x k` still closes a
  page everywhere.
- **`/` narrows the list in place** (`browser-pages-narrow`). A prompt reads on the float's first
  row, and the list stays below it, a row shorter, with only the rows that have every word typed in
  their title or address, after every letter. The words are read as a review's filter reads them
  (ADR 0122). They are matched against the text a row shows, cleaned as a site's text, and what
  they found is marked. `RET` goes to the chosen page, `C-n`, `C-p`, `C-v` and `M-v` choose, `C-k`
  is the list's `k`, and `C-g` lists every page again. The bottom edge counts the rows, as `8 of 36
  rows`. What is typed goes in no history, and agents learn only that a prompt for a text is
  open.
- **The first and the last row of the list say how many rows are hidden,** as `↑ 8 more rows` and
  `↓ 14 more rows`, where some are. They and the groups' names are no rows: nothing chooses them.
  `C-v` and `SPC` show the next screen of the list, `M-v` and `DEL` the one before. `*Bookmarks*`
  and `*Downloads*` have the same lines and keys, but `/`.
- Only the lines that fit are written, as before, so a long list costs a frame what a short one
  does.

Not taken: narrowing in the minibuffer's own list, which has neither the groups nor `C-k`; and
the counts on the float's edge, where the keys are.

### Bookmarks

- **`D` on a page** (`browser-bookmark-page`) adds its address and title to the bookmarks, the
  newest first. An address already there gets the page's title and moves first. The echo area
  says "Bookmarked TITLE".
- **Refused:** an agent's page, a file page (`W`), and an address that is not `http:` or
  `https:`, has a user or a password, or is over 2 KiB. *Amended (the author, 2026-12-28):* a
  page opened from withheld text (ADR 0198) was refused too, as the history leaves those out; it
  is now bookmarked as any page of the person's. The history and `browser/pages` still leave that
  page out, and the echo stays withheld. Opened again from its bookmark, the address is one the
  person opened, so its page is as any other of theirs. The fragment is dropped, as the history
  drops it (Q10), and the query when a parameter is named as a credential, as `browser/pages`
  drops it ("Tokens in an address").
- **The file:** `browser/bookmarks` under the state directory, mode `0600`, one JSON object a
  line: `address`, `title` (as the modeline shows it, at most 256 bytes) and `added`, a Unix
  time. At most 2,000 bookmarks and 2 MiB. A thread reads it at the browser's start, as the
  history; a write goes whole through `bookmarks.part` 1 s after the last change, reading the
  file first and merging another instance's additions. A deletion is kept as a line with
  `deleted` for 90 days, so another instance's write does not bring it back. A file it could
  not read is never replaced; a change then says so.
- **`C-c w b`** shows `*Bookmarks*` in a buffer float at the completion's place, as `*Pages*`:
  a row a bookmark, its icon, title and address, the newest first. It shares `*Pages*`'s mode
  and keys (`Mode::PageList`): `RET` opens the bookmark in the side in front's area, or goes to a
  page of that side that shows the address already; `k` asks "Delete bookmark TITLE? (y or n)"
  and deletes it; `n`, `p`, `g`, `q` and `C-s` as in `*Pages*`. Bookmarks are the person's, the
  same in every side (Q11).
- **Privacy:** no command of the agent channel reads the file, `*Bookmarks*` is withheld from
  agents, and the float's rows go through `names::one_line`, as `*Pages*`'s. Nothing is sent
  anywhere: the file is read and written on this machine only.

### The calendar

- **`C-c w c`** (`browser-calendar`) shows the calendar's page in the buffer float, selected,
  and hides it again. The address is `[browser] calendar` in `config.toml`, an `https://`
  address of printable ASCII, at most 2048 bytes, `https://calendar.google.com/` by default.
  Its host in `[browser] brave_sites` is refused, as for any page.
- **Its size:** the floating terminal's (ADR 0202), centred on the frame: 62% of its columns,
  at least 100, and 62% of its rows, kept as any buffer float from the edges (Q12, the author's
  answer (b)). On a 14-inch MacBook's full-screen frame (1512 points wide) that is about 940
  CSS pixels, which PR 6's check measures against Google Calendar's week view; if the seven days
  do not fit, the check says so and the share goes back to the author. The page's view covers
  the float's text; the pages beneath show their snapshots, as under any float.
- **One calendar page,** `*web: calendar.google.com*`, owned by no side and in no list of pages.
  It stays open while hidden and is never discarded past `[browser] hidden_pages`, so that it
  shows at once (Q13). `C-x b` reaches its buffer, and shown in a window it follows the area's
  rules, as any page.
- **Its keys** are a page's. Any of oso's keys that the page keymap does not bind hides the float
  and acts beneath, as for the floating terminal (ADR 0202); `C-g` hides it.
- **Sign-in:** in oso's own browser profile, by the person in the page, once; its cookies stay
  in that profile (ADR 0206's Q2). oso reads no other browser's data, cookies or profile, and
  imports none. Google's sign-in falls back from FedCM to its redirect flow ("FedCM"); a passkey
  that asks for Bluetooth is refused as ADR 0206 says, so a password through 1Password, or a
  security key, signs in.
- **Over a restart** the float closes, as every float does, and the page is carried as a page,
  marked as the calendar's (an optional `"calendar": true`), to load when next shown.
- **Agents:** the page is withheld from them, as every person's page is; `browser_show` cannot
  name it, and lending it (`a`, B6c) is refused, as it holds the person's schedule.

### Icons

- **Contrast:** when an icon comes, the host measures it once against the list's background:
  if more than 60% of its opaque pixels have a contrast ratio under 1.5:1 with the background,
  it is drawn on a plate, a square with rounded corners in a light grey on a dark theme, a dark
  grey on a light one, the icon inset by an eighth of its side (Q14). The plate is baked into the
  picture the list draws (`PaneImage`), so `oso-render` changes nothing; a theme change bakes
  again from the kept icon. At most 64 pixels a side, so a measure is at most 4,096 pixels.
- **An icon for each host:** the host keeps the icons of the person's pages by host, in memory,
  at most 256 hosts, the one used least recently dropped first (about 4 MiB). A page with no icon
  of its own shows its host's, else its parent host's, label by label down to two labels
  (`docs.github.com`, then `github.com`). An agent's page adds none, as it fetches none.
- **Carried over a restart:** the icons by host go in the restart's state, so carried pages,
  which have no browser until shown, show their icons at once.
- **Kept over a quit, for the hosts that need them** (Q15): `browser/icons` under the state
  directory, mode `0600`, keeps the icon of each host a saved page or a bookmark names, and of
  no other: one JSON object a line, `host`, `width`, `height` and `rgba` (base64), brought down
  to 32 pixels a side, at most 4 KiB of pixels each, 600 hosts and 4 MiB. It is written with
  `browser/pages`, on its thread, and read with it at a start; a host no saved page or bookmark
  names any more leaves it at the next write. The plate is baked again from it, not stored.

### Public API

`oso-core` (all in `editor`):

```
+pub fn oso_core::editor::BrowserArea::layout(&self) -> core::option::Option<oso_core::editor::AreaLayout>
-pub oso_core::editor::BrowserRequest::ListPages
+pub oso_core::editor::BrowserRequest::ListPages
+pub oso_core::editor::BrowserRequest::ListPages::all: bool
+pub oso_core::editor::BrowserRequest::Bookmark(oso_core::buffer::BufferId)
+pub oso_core::editor::BrowserRequest::ListBookmarks
+pub oso_core::editor::BrowserRequest::BookmarkDeleteConfirmed
+pub oso_core::editor::BrowserRequest::Calendar
+pub fn oso_core::editor::Editor::close_page_windows(&mut self, oso_core::buffer::BufferId) -> bool
+pub fn oso_core::editor::Editor::open_page_float(&mut self, oso_core::buffer::BufferId, oso_core::frame::FloatPlace) -> core::result::Result<(), oso_core::editor::FloatRefused>
+pub oso_core::editor::FloatRefused::NotPage
+pub fn oso_core::editor::Editor::place_page_away(&mut self, &mut oso_core::editor::BrowserArea, oso_core::buffer::BufferId) -> core::option::Option<oso_core::editor::Placed>
```

`oso-render` (PR 5, the list's background the icons are measured against):

```
+pub fn oso_render::theme::Theme::float_background(&self) -> [u8; 3]
```

No new public item in `oso-browser` or `oso-platform`. No new crate, crate edge or dependency.

`oso` (crate-internal): `sessions/spaces/areas.rs` (each side's area and share, the swaps), page
owners in `app/browser/pages.rs` and `carry/`, `app/browser/saved_pages.rs` (`browser/pages`),
`app/browser/bookmarks.rs` and its list, `app/browser/calendar.rs`, the icon plate, host cache
and `browser/icons` in `app/browser/favicons/`, and the `web` menu in `bindings/menus.rs`.

### Pull requests

1. **An area for each space** (`oso-core`, `oso`): `BrowserArea::layout`; `sessions/spaces/areas.rs`
   holds each side's area and share, swapped on `enter`, `adopt`, `archive`, `turn_on` and
   `turn_off` (`plain::Switch::area` moves there); `oso/browser-area`'s lines; `areas` over a
   restart; `C-c t w` off the toggles menu and whitespace back to `w`/`W`. `spaces.rs` is at
   596 lines, so the space's area is kept in `areas.rs` by id, not on `Space`. Unit tests with
   page buffers made by `add_page_buffer`, which needs no CEF.
2. **Pages for each side and the `web` menu** (`oso-core`, `oso`): page owners and their carry,
   a space's close deleting its pages, the side's list and `C-u`'s, `RET` and `k`, the `web`
   menu with `t`, `w` and `q`, `C-c t` on a page, `C-c b` gone, the manual.
3. **Pages kept over a quit** (`oso`): `browser/pages`, its rules and writes, the page buffers
   made at a start, the quiet rows.
4. **Bookmarks** (`oso-core`, `oso`): `D`, `browser/bookmarks`, `*Bookmarks*`, `C-c w b`.
5. **Icons** (`oso`): the plate, the hosts' icons, their carry, and `browser/icons`.
6. **The calendar** (`oso-core`, `oso`): `Editor::open_page_float`, a page's view over the float,
   the float exempt from hiding its own page, `[browser] calendar`, `C-c w c`.

Each PR updates `docs/user/daily-use.md` and this ADR's "As built".

### Checks

- **No new e2e flow:** the e2e builds have no browser, so no page and no area (ADR 0234, PR 4's
  erratum). `just e2e` runs for PR 1 (the space switch and the restart handoff), PR 2 (keys)
  and PR 3 (what a start reads). The spaces' switch, owners, a close's deletion, the files'
  lines, the credential names, the caps, the carry, bookmarks' merge, the plate's measure and
  the host fallback are unit tests.
- **Checked in the app** (`just dev-bundle`, a scratch `OSO_STATE_DIR` (0700) and
  `XDG_CONFIG_HOME`, `[browser] update = "off"`, pages on 127.0.0.1, keys over the dev socket),
  each frame kept in the scratchpad:
  - PR 1: two spaces, a page in A's area at a width set with `C-S-h`; B shows no area; back in
    A the area and its width; spaces off shows its own (none), then a page there; `C-c t` shows
    no "browser area" head; `oso-restart` brings back A's and B's areas.
  - PR 2: `C-c w` shows the menu; `C-c w t` in A lists A's pages only; `C-u C-c w t` lists both
    spaces with their names; `RET` on B's page in A adds it to A's list; `k` in A leaves it in B;
    `C-c t` on a page lists pages; `C-c w q` hides and shows A's area while B's stays.
  - PR 2 also: `space-close` of B with a page only B has and one A has too: the first closes,
    the second stays in A's list; spaces off's pages stay.
  - PR 3: pages in A, B and spaces off, one with `?code=` in its address; `C-x C-c`, a start:
    the server on 127.0.0.1 logs no request, `C-c w t` lists each side's pages quiet, `RET`
    loads one; the `code` page reopens at its path; `browser/pages` is `0600`.
  - PR 4: `D` on two pages, `C-c w b` lists them; `k` asks and deletes; the file is `0600`;
    after a quit and a start the list is the same.
  - PR 5: a black icon and a white icon on 127.0.0.1 in a dark and a light theme, plated where
    they should be; a second page of the same host, not yet shown after a restart, shows the
    host's icon; after a quit and a start, saved pages show their hosts' icons.
  - PR 6: a page on 127.0.0.1 set as `[browser] calendar`: `C-c w c` shows it centred at 62%,
    the pages beneath as snapshots; `C-c w c` and `C-g` hide it. The frame at 1512 points wide,
    a 14-inch MacBook's: the test page logs its `innerWidth`, and the frame says whether it
    reaches the width Google Calendar's week view needs for seven days. The author signs in to
    Google once, by hand, to check the real calendar; no check signs in.

## Changes to accepted ADRs

- **[ADR 0234](0234-a-browser-area-at-the-frames-right.md):** "One area for each spaces mode"
  becomes one for each side (each space, spaces off, no space); "A space switch … leave the
  area as it is" now swaps it; "One share serves both spaces modes" becomes one a side;
  `oso/browser-area` holds a share a side; "Toggling: `C-c t w`" moves to `C-c w q`, and the
  toggles' whitespace keys go back to `w` and `W`; "The other mode's area is not carried" now
  is.
- **[ADR 0206](0206-a-browser-in-a-pane-through-cef.md):** "`C-c w` for `browser-open`" becomes
  `C-c w w` in the `web` menu; "The list of pages" lists a side's pages, on `C-c w t`, with
  `C-c b` gone, and `k` drops a page from the side; its icons get a plate and a host's icon.
- **[ADR 0194](0194-spaces-on-and-off.md),** "Two sides": each space has its own area, as amended
  by 0234 for the modes.
- **[ADR 0219](0219-agents-close-spaces.md):** "Closing is reversible" no longer holds for a
  space's pages: an agent's `space_close` deletes the pages only that space had, for good, and
  its notice gives their count (PR 2).
- **[ADR 0117](0117-menus.md):** a new built-in menu, `web`, bound to `C-c w` in a build with
  the browser.
- **ADR 0206,** "An agent shows the person a page": a hosted session's `browser_show` opens in
  its space's area, in the background, when that space is not in front ("A page a session
  shows", 2026-12-09).

## Consequences

- Each space's web pages stay with its work: a space's pull requests and docs do not show in
  another's area, and its list holds only them.
- A space switch swaps one more thing; it costs what the area's windows cost, a handful.
- `oso/browser-area` grows from one line to one a space. The restart's state grows by the away
  areas, the owners and the icons by host (at most about 4 MiB of icons).
- A space's close deletes its pages, an agent's `space_close` too; a page another side owns
  stays.
- The calendar is one more live page, kept open while hidden.
- `C-c t` on a page is the list of pages, so the toggles menu needs another buffer there.
- `browser/` gains three files: `pages` (the saved pages, addresses on disk, as the history
  has them, with credential queries left out), `bookmarks` and `icons` (only the hosts those
  two name). A start makes a page buffer for each saved page, with no browser: up to 500
  buffers, which `C-x b` lists.

## Alternatives considered

- **A page owned by the window that shows it, not by sides:** `C-x 0` would drop a page from its
  space's list, and a hidden area's pages would be in no list.
- **Closing a space keeps its pages for `space-reopen`:** the first draft's choice, as closing
  is reversible and an agent may close a space unasked (ADR 0219); the author chose deletion.
- **The shares in `oso/spaces`:** the sessions worker writes that file, and spaces off has no
  record there.
- **Saved pages in `oso/spaces`:** the same, and a page may have more than one owner.
- **Saved pages as entries with no buffer until picked:** `C-x b` would not reach them, and the
  lists would need two kinds of row; a page buffer with no browser is what a restart makes now.
- **Merging two instances' `browser/pages`, as the history merges:** a page one closed cannot be
  told from one the other never had, so closed pages would come back.
- **Never saving a query:** a search's results page and most sites' pages need theirs.
- **`C-c w` as a prefix keymap with no menu:** works, but `C-c t`, `C-c a` and `C-c j` are menus,
  which show their keys.
- **The plate behind every icon:** most icons read on either background, and a plate behind
  each makes the list heavier; only those that need it get one.
- **An eTLD+1 rule for the host's icon:** needs the public suffix list, a dependency; parents
  down to two labels cover a site's subdomains, and the list shows the address beside the icon.
- **Icons on disk for every host:** Chromium's own icon database is deleted at each start and
  end ("Chromium's own records"); oso keeps only bookmarked hosts' icons.
- **A completion prompt for the bookmarks:** it filters as one types but draws no icons;
  `*Bookmarks*` takes `C-s`.

## Questions

Each with the recommendation first. **(seen)** marks those that change what the person sees.

### The answers (2026-12-08, through the orchestrator)

- **The author:** Q7 (a), Q11 (a), Q12 **(b)**, the calendar at 62%, checked against the week
  view on a 14-inch screen, and Q14 (a).
- **The orchestrator:** every other question (a). Q2 (a) as `browser-open` already sends what
  is not an address to the search engine (B4a); Q8 (a) as a page shown outside the area is the
  same buffer. And: an agent's `space_close` tells the person how many pages it closes ("Closing
  and reopening a space").

### The questions as asked

- **Q1 (seen).** `C-c w`: (a) a built-in menu that shows its keys, as `C-c t`; (b) a plain
  prefix, no menu.
- **Q2 (seen).** `C-c w w`: (a) `browser-open`, an address or words, as `C-c w` is now; (b) a
  new `browser-search` that always searches, `browser-open` on `C-c w o`.
- **Q3 (seen).** `C-c w q`: (a) hides the side's area and, pressed while hidden, shows it again,
  keeping the name `window-toggle-side-windows`; (b) only hides; a page opened or `RET` in the
  list shows it.
- **Q4 (seen).** A side's first width: (a) the share set last anywhere; (b) 2/5 always.
- **Q5 (seen).** The toggles menu without `w`: (a) whitespace back to `w`, cleanup to `W`, as
  the Emacs hydra; (b) leave `W` and `C`, `w` free.
- **Q6 (seen).** `C-c b`: (a) unbound, the list only on `C-c w t` and `T`; (b) kept as well.
- **Q7 (seen).** Agents' pages: (a) in their session's space's list, else only with `C-u`;
  (b) only with `C-u`; (c) in every side's list, as now.
- **Q8 (seen).** `C-c t` as the list of pages: (a) on any page buffer, the area's or the
  tree's; (b) only in an area window, the toggles menu in a page in the tree.
- **Q9 (seen).** `RET` on a page not shown: (a) in the area window selected last, which is
  selected; (b) a new window at the area's bottom, as a new page; (c) the selected window, as
  now.
- **Q10.** A bookmark's fragment: (a) dropped, as the history drops it; (b) kept, as the person
  chose the address.
- **Q11 (seen).** Bookmarks: (a) one list for all sides; (b) one a side.
- **Q12 (seen).** The calendar's float: (a) 96% × 94% of the frame, over the area too; (b) the
  floating terminal's 62%; (c) over the tree only, beside the area.
- **Q13.** The calendar while hidden: (a) kept open, never discarded, so it shows at once (one
  renderer more); (b) discarded as any hidden page, loading again when shown.
- **Q14 (seen).** Icons' contrast: (a) a plate only for an icon that needs it, measured; (b) a
  plate behind every icon; (c) an outline of the opposite colour around dark icons.
- **Q15.** Icons kept: (a) by host in memory, carried over a restart, and on disk only for the
  hosts saved pages and bookmarks name; (b) in memory and over a restart only, a letter after a
  quit; (c) on disk for every host the person visits.
- **Q16 (seen).** A page shared from another side with `C-u`: (a) both sides own it, its live
  view in whichever area is in front; (b) it moves to the current side.
- **Q17 (seen).** After a start: (a) every area empty, saved pages only in the lists; (b) each
  side's area shows its most recent saved page, unloaded until the side is in front.
- **Q18.** A query that may hold a token: (a) the query left out when a parameter has a
  credential's name; (b) kept, as the history keeps it; (c) never any query.
- **Q19.** Two instances on one state directory: (a) the last write wins; (b) the file locked by
  the first instance, the second saving none.
- **Q20 (seen).** A page with no browser in the lists: (a) its row in the quiet face; (b) as any
  row; (c) as any row with a `saved` mark.

## As built

### PR 1 (2026-12-08)

Each side's area and width (`sessions/spaces/areas.rs`, `app/browser/area_file.rs`,
`carry/area.rs`), as decided, with these points:

- **`AreaSide`** (`Space(id)`, `Plain`, `NoSpace`) names a side; its key is the space's id,
  `plain` or `none`. `Spaces::area_side` is the side in front. The areas out of the frame are
  kept by side in `Spaces`, not on each `Space`, as `spaces.rs` had no room (its candidates moved
  to `spaces/candidates.rs`).
- **The swaps:** `Spaces::enter`, `turn_off`, `turn_on` and `archive` swap the frame's area for
  the side coming in front; a swap between two sides with no window costs nothing, and a side
  left with no window keeps none from before. A space adopted with none in front takes the
  frame's area with no swap, as `adopt` takes no editor; one entered so (`enter`) shows its own
  area instead while the frame's is empty, and gives it up, logged, while not. `space-new`
  with no space in front sets the frame's area aside as no space's, as it sets the tree aside,
  so the new space starts with none.
- **A close** drops the space's area (`Spaces::drop_area`); its pages stay buffers until PR 2
  closes those only it had.
- **The widths:** the host sets the side's width in the editor after the event that brought the
  side in front, and takes a change the person made as the side's. A width read late, once the
  area showed, gives the sides not in front theirs and leaves the frame's, so nothing jumps.
  Nothing is written before the read is taken. A space's line is dropped once the spaces are
  recalled and none of them is it.
- **A restart** carries the other sides' areas as `areas`, each with its `side`; the width is
  not carried, as `oso/browser-area` holds it. The new instance lays each out in the frame's
  empty area and takes it out (`Spaces::keep_carried_area`), before the front side's. One for the
  side the new instance has in front is kept too, as a space adopted while the record was read
  gives way to the restart's front one (`adopt_instead`, with no swap); one for a space recalled
  as closed is left out, logged. The sides' lists are cut short by spaces' entries first: spaces
  off and no space sort before them. The other sides' windows together are at most 1024.
- **Measured:** nothing yet. A switch with both areas showing lays the frame out three times, and
  the width's change a fourth; a follow-up may set the width inside the swap.
- **The toggles menu:** `w` is whitespace and `W` its cleanup again. `window-toggle-side-windows`
  has no key until PR 2's `C-c w q`; `M-x` reaches it.

### PR 2 (2026-12-08)

- **Owners:** `Page::owners`, a list of sides, first the first (`app/browser/owners.rs`). A page
  made by `open_page_buffer`, the one place a person's page is made, is the side in front's; a
  page's new window takes its opener's by `popup_owners_of`; an agent's page has none. An
  agent's page is listed in the space of its session, looked up when the list is built
  (`by_connection`, `space_of_session`, an open space only); once that session is gone or
  archived, or its connection is not a hosted session's, it is in the `C-u` list alone, under
  `other`.
- **A close** (`App::archive_space`) takes the space from every page's owners and kills the
  person's pages left with none (`without_side`), and gives their count, which `space-close`'s
  echo and ADR 0219's notices, now and after the caller's turn, say (`pages_said`). Spaces off's
  and no space's pages are never closed so. `archive_space` gives the count where it gave a
  bool.
- **The lists:** `BrowserRequest::ListPages { all }`, `all` from `C-u`. The side's list shows
  the pages it owns and its space's agents' pages; `C-u`'s groups them by the first side that
  lists each, in the order the ADR gives, a group's line before its first row shown (and again
  at the top when scrolled into it), each row naming its other sides after `also`. A group's
  line takes a row's room, so the float shows that many fewer rows. `RET` adds the side in front
  to the page's owners, then goes to it; with no window showing it, it is placed in the area
  (`place_in_area`) and selected, which is where a new page goes rather than the area window
  selected last (Q9). `k` in the side's list takes the side from the page's owners and closes
  its windows in the frame's area (`Editor::close_page_windows`, a public item the ADR's list
  lacked), and kills it once none is left; `k` in the `C-u` list kills it.
- **A restart** carries each page's owners as `owners`, keys in the page's entry
  (`carry/format/page.rs`, at most 64 of at most 64 bytes); a key that names no side is left
  out, and a page left with none is the side in front's once the windows are in
  (`own_unowned_pages`).
- **Keys:** the `web` menu (`bindings/menus/web.rs`), only in a build with the browser, after
  the other built-in menus so that their ids are the same in every build
  (`BROWSER_BUILT_IN`), bound to `C-c w` (`BROWSER_MENU_KEYS`); `C-c b` and the old `C-c w` go;
  the page keymap binds `C-c t` to `browser-list-pages`. `C-u` reaches a head through the menu
  as ADR 0117 has it, before the menu's key or before the head.
- **A page in two sides' areas:** a page's view moves to the front side's window that shows
  it even when that window has the same pixels as the away side's window it left
  (`place_pages`, which compared the pixels only), as `RET` from the `C-u` list makes common;
  before, it stayed with the away window, and the front one drew it dimmed as shown elsewhere.
- **In a terminal's buffer** `C-c w` stays the terminal's, as decided; a session's space needs
  another window, or `M-x browser-list-pages`, to list its pages.
- **Measured:** nothing; the lists are built as before, once more for the sides, and a close
  walks the pages once.

### PR 3 (2026-12-08)

`browser/pages` (`app/browser/saved_pages.rs`, its file, lines and thread in
`saved_pages/file.rs`), as decided, with these points:

- **What changed, found by a pass:** after each event `sync_saved_pages` compares each page's
  stamp, its buffer, its count of address and title changes, a hash of its owners' keys and
  whether a window shows it, with the last pass's, in place and with no allocation while nothing
  changed; no mark is set where pages open, close, load, retitle or change owners. On a change,
  the kept pages, the most recently used first, go to the thread, unless they are what it was
  handed last. A page is used when it is made, shows again, or its address or title changes; a
  saved page keeps the file's time until then. An owner swapped for another in one event
  changes the hash, so it is seen.
- **The writes:** 1 s after the last hand-over; at once after a space's close
  (`close_space_pages` asks, with the killed pages already left out); and in `flush_records`,
  after the history's, waited for within the same `FLUSH_WAIT`. The cap is the thread's: at most
  500 lines and 1 MiB, the pages used least recently left out, and `*Messages*` says the count
  each time it changes. Nothing is handed over before the read is taken, so a page opened before
  it came does not replace the file; such a page, or a restart's, is written once the read is
  taken.
- **The start:** the read is taken after an event once the spaces are recalled
  (`Spaces::recalled`) and no restart's state may still come (`App::restart_may_come`: the pair
  not yet read, or the import not yet over). Each saved page is a page buffer named as a page of
  its address, the least recently used made first, owned by its sides that are open; a page left
  with none is dropped and logged. A restart's import calls `saved_pages_give_way`: a read not
  taken is dropped, and pages already made from the file that no browser or window showed are
  killed, as `oso dev`'s `import-state` may come after the read was taken.
- **What an address keeps:** the history's rule (`history::entry`, now `pub(super)`), then the
  query is dropped whole when a parameter's name, split on `&` and `;` and with its `%XX`s
  decoded, is a credential's. The calendar's page is to be left out where the kept pages are
  chosen (`saved_of`), in PR 6.
- **An unreadable file** (over 1 MiB, not the person's, not a regular file) is logged and left
  until the first write, which `*Messages*` tells ("browser/pages could not be read, so it now
  holds this instance's pages only").
- **The lists:** `Row::quiet`, set for a page with no browser, draws its title in the quiet face
  as its address already was.
- **Measured:** nothing; the pass costs a compare a page after each event, and a hand-over
  clones the kept pages' addresses and titles, at most 500.

### PR 4 (2026-12-08)

The bookmarks (`app/browser/bookmarks.rs`, `bookmarks/list.rs`, `commands/browser/bookmarks.rs`),
as decided, with these points:

- **The file:** a deletion's line is `{"address": …, "deleted": <Unix seconds>}`; `added` is in
  Unix seconds too. Each address is kept once, at its latest change; on a tie between two
  instances, the writer's own wins. The 2,000 count bookmarks only; deletions are bounded by
  their 90 days and the 2 MiB. A time past now in the file is taken as now. A page bookmarked
  again while it has no title yet keeps the title it had.
- **The list in memory** takes another instance's additions only at the next start; its writes
  merge them on disk, so none is lost.
- **`k`'s question** has its own `y` command, `browser-bookmark-delete-confirmed`, which asks
  the host through `BrowserRequest::BookmarkDeleteConfirmed`, as the lend question's
  `LendConfirmed` does: a public item the first list lacked. The question and the echo of `D`
  and of a deletion are withheld from agents, as they name a page's title. The question asked
  is dropped once it is no longer open, so a later `y` deletes nothing.
- **The shared keys:** `page_list_act` hands each act to `*Bookmarks*` while it is the float;
  `*Pages*` and `*Bookmarks*` replace each other's float. `RET` goes to a page of the side in
  front that shows the address, its fragment aside, by `go_to_page`, else opens it as
  `browser-open` does, which also sends a `[browser] brave_sites` host to Brave.
- **`C-s`** is the global isearch in both lists, which chooses nothing; a filter is in the open
  questions.
- **The row's icon** is its host's letter until PR 5.
- **A credential's query** is dropped by PR 3's rule, `saved_pages::file::saved_address`, which
  the bookmarks call (`saved_pages::file` is now `pub(super)`), also on a line read from the
  file, so a bookmark made before the rule loses such a query at the next start. The longest
  address is the history's `MAX_ADDRESS`.
- **Measured:** nothing; the list writes only the rows shown, and `D` sends one line to the
  thread.

### PR 5 (2026-12-08)

The icons (`app/browser/favicons.rs`, `favicons/plate.rs`, `favicons/hosts.rs`,
`favicons/carry.rs`, `carry/format/icons.rs`), as decided, with these points:

- **The measure** is taken once, when an icon comes: of the pixels at least half opaque, their
  colour taken out of the premultiplied pixel, how many fall in each of 128 steps of
  `ln(L + 0.05)`. A ratio is a distance of those logarithms, so a theme change decides again
  from the steps alone, within 1.2% of the ratio, and bakes only the icons whose plate
  changed, each as a new version of its picture.
- **The plate** is the icon's longer side and an eighth of it on each side, the icon at its own
  pixels in its middle, with no scaling, its corners rounded at a sixth of the side:
  `#c8cad0` on a dark theme, `#50525a` on a light one. The list's background is the float's,
  which `oso-render` now gives (`Theme::float_background`, the one public item PR 5 adds).
- **The cache** (`HostIcons`, its own type in `favicons/hosts.rs`) is owned by `SavedPages`,
  not by `Browser`, as `app/browser.rs` was at its line limit and PR 6 needed its last lines. A
  host's key is its host with its port when the address gives one other than its scheme's;
  only a name of three labels or more has parents, never an IP address or `localhost`, and a
  parent keeps the port. A page's own icon still goes on the page, at most 128, and a row
  shows it first.
- **The restart** carries the icons at 32 pixels a side, as the file keeps them, not at 64: the
  state is one line of at most 1 MiB, so the icons take at most 512 KiB, and no more than the
  room the rest of the state leaves (`carry::room`), added last. The carried pages' hosts go
  first, then the others, the most recently used first: about 90. The rest come again with
  their pages. An entry that is not whole is left out, never the restart.
- **`browser/icons`** is read by `browser/pages`' thread at its start and handed to the UI
  thread on a channel of its own, taken whenever it comes, so it fills the cache even when a
  restart's state is taken instead of `browser/pages`; an icon already in memory stays. The
  UI thread hands the thread the hosts to keep, those of the pages `browser/pages` keeps and
  then of the bookmarks, with their parents, once both files are read and after a change to
  either or a new icon (`Job::Icons`), with the icons memory has of them. The thread holds the
  file's icons itself, so a host that left the cache of 256 stays on disk while a saved page or
  a bookmark names it, and brings an icon down to 32 pixels only once. A file it could not read
  is replaced at the next write.
- **`*Bookmarks*`** draws a row's icon as `*Pages*` does: the row leaves its letter's cells
  blank for the picture, and `page_list_icons` gives its float's pictures while it is in front.
  It is written again when an icon comes or the theme changes.
- **Measured:** nothing; a measure reads at most 4,096 pixels once, and a theme change reads
  128 steps an icon, for at most 384 icons.

### PR 6 (2026-12-08)

The calendar (`app/browser/calendar.rs`, `commands/browser/calendar.rs`), as decided, with these
points:

- **The float's kind:** `BufferFloat` records what it shows, an internal buffer, a terminal or a
  page, in place of its `terminal` flag. A page's float closes when its buffer may hold secrets,
  as an internal buffer's does; a page buffer is withheld from agents but not secret, so it
  never does. No public item beyond the ADR's list.
- **Its keys:** in `Keymaps::active` a page in the float has the page keymap as its major and
  `page_float` as its own: `C-g` (`buffer-float-close`) and the web menu on `C-c w`, so that
  `C-c w c` hides it rather than hiding it and showing it again beneath, and `C-c w t`, `w`,
  `b` and `q` work from it. Every other key oso takes from the page closes it and acts beneath
  (`float_unbound`); the keys oso leaves to the page never reach oso, as in a tiled window.
- **The one page:** `calendar.rs` makes it itself, not through `open_page_buffer`, which gives
  a page the side in front; it is found by `Page::calendar`. `own_unowned_pages` leaves it
  without owners after a restart, `page_rows` lists it nowhere, `saved_of` keeps it out of
  `browser/pages`, `discard_hidden_pages` never counts it, and `lend_or_end` refuses it ("The
  calendar is not lent").
- **Its view:** `page_frame` falls back, for a window with no tiled regions, to the buffer
  float's text while the float is the selected window and no menu is open, so a prompt or a menu
  hides the view with the float. `draw/pages.rs`'s `covered` already skipped a window with no
  tiled regions, so the float never hides its own page: a test says so, with no code.
  `page_place` gives the view to the float first, before the window that had it: with the page
  also in a tiled window (`C-x b`), the view stayed there and the float said "Shown in another
  window", which the in-app check found.
- **Its place** is `FloatAt::Centre`'s, the floating terminal's: `FloatPlace::Centred` centres
  on `FrameLayout::tiled`, the frame's full width, browser area included.
- **Refused:** an address that is not `https://` with a host, or longer than the history's
  `MAX_ADDRESS`, and a host on `[browser] brave_sites`, which the echo area says; nothing goes
  to Brave. A changed `[browser] calendar` applies once the calendar's buffer is killed, as the
  page is made once; a carried calendar page keeps its address.
- **`app/browser.rs`** was at 599 of its 600 lines: `whole_pixels` and `points` moved, as they
  were, to `app/browser/pixels.rs`.
- **Measured:** on a page at `127.0.0.1` in the float, at an 800-point frame (99 columns of
  8 points), the page read 744 by 336 CSS pixels: the float's least 100 columns are more than
  the frame holds, so it takes the frame less its edges, 93 columns. At 1512 points the same
  rule gives 188 columns, 62% of them 116, so 928 CSS pixels, near the 940 the decision
  guessed; a larger font makes it narrower. The week view at that width is the author's to
  judge.

### Follow-up: a session's page in its space (2026-12-09)

"A page a session shows", as decided, with these points:

- **Which opens:** only `browser_show`'s (`agent_shown`, after `y` or unasked), which now takes
  the caller's connection. An address in a native session's reply and `o` on a pull request's
  row are the person's keys, so they stay with the side in front.
- **The side:** `Spaces::away_side`, the session's space (`by_connection`,
  `space_of_session`) while it is open, spaces are on and another side is in front, decided when
  the page opens, after `y`.
- **The placing:** `Spaces::place_page_away` hands the side's area out of the frame, a new one
  if it had none, to `Editor::place_page_away`, which places the page in it as
  `Editor::place_page` would in the frame's: its windows are kept aside, as an area out of the
  frame keeps them, and the area is marked shown. A window reused there is given a new
  `Window` for the page. Nothing in the frame changes and nothing is laid out.
- **The loading** (`app/browser/background.rs`): `Page::unseen`, set for such a page and cleared
  once a window shows it. After the pages are placed, an unseen page with no browser gets one in
  a hidden child view the size of the front area's first window, else of the selected window,
  else 1280 by 800 pixels, and CEF is told it is hidden. `discard_hidden_pages` leaves out the
  newest 8 unseen pages (`kept_unseen`). `pages.rs` was at its 600 lines: `hidden_past`, which
  picks the hidden pages to close, moved there as it was.
- **The logs:** `*Agent*` and the browser's log add " in space NAME" to "HOST shown to the
  person"; the agent's reply is unchanged.
- **Not carried:** `unseen` does not survive a restart or a quit; such a page is carried, or
  saved, as any page with its owners, and loads when shown.
- **Measured:** nothing; two more passes over the pages after each event, short ones, as
  pages are few.

## Amendment (2026-12-28): `C-x b` in the area gives a page to this space too

`C-x b` in the browser area lists the pages of all spaces (the author, 2026-12-28,
[ADR 0234](0234-a-browser-area-at-the-frames-right.md)). `RET` there on a page the side in front
does not have makes it that side's too, as `RET` in the list of every page does (Q16). The page is
then in both spaces, so a later `C-x k` closes it for both, as a kill does today; `k` in a space's
list takes it from that space alone. A page only previewed changes no owner.

## A session's page while spaces are off, as amended

Amended on 2026-12-29, the author's choice. "A page a session shows" (2026-12-09) left spaces off
"as before": the page went to the frame's own area, in the view of a person who was doing
something else. That is reversed:

- **With spaces off, a page a hosted session shows goes to its space's area,** asked or unasked,
  as it does while another space is in front. That holds for the space the person was in as they
  turned spaces off too, as no space is in front then. The frame does not change.
- **The echo area** says "Opened HOST in space NAME; C-c t s turns spaces on", with the keys
  `spaces-mode` is bound to. The person finds the page in the space once spaces are on, and in the
  list of every page (`C-u C-c w t`) before that.
- **As before:** a session in no space or whose space is closed, an agent from outside oso, a
  site for Brave, what the person opens, and the `y` question, which shows in the frame.
- **As spaces come on with none to go back to** (a start or a restart with them off, or that
  space closed meanwhile), the first session's space comes in front with its own area, if the
  frame's is empty. Before, the frame's empty area took its place.

## The names of the sides with no space, as amended

Amended on 2026-12-31, the author's choice of that day. The list of every page and `C-x b` in the
area called the side of spaces off `spaces off`. Sessions there are in `no space` now ([ADR
0194](0194-spaces-on-and-off.md), "Sessions started while spaces are off, as amended"), and a page
their agent shows is said to be in no space, so one place had two names.

- **The side of spaces off is called `no space`** in both lists, as in `*Spaces*`.
- **The other one,** for pages opened with spaces on and no space to be in, was called `no space`
  and is now `no space in front`. The two stay two sides, each with its own pages.
- This goes for "`spaces off` and `no space`" in "The list of pages", and in
  [ADR 0234](0234-a-browser-area-at-the-frames-right.md), "Amendment (2026-12-28)".
