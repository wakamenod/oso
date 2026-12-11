# 0276. Fewer round trips for an agent's browser

- Status: Accepted (the author, 2026-12-11, through the orchestrator: every question's option (a))
- Date: 2026-12-11

## Context

An agent drives oso's browser through the `browser_*` tools of the agent channel
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), "The agent", B6a to B6c). A read of
another editor's agent browser tools (2026-12) found that oso takes about two to three times
the calls on common tasks, and that its reads cost far more tokens. Each call is a model turn:
time, tokens and a chance to go wrong.

Where the calls go today:

- **An act answers before its effect.** `browser_click`, `browser_type` and `browser_scroll`
  answer once the fixed act returns (`app/browser/agent/acting.rs`). A click whose load has
  started answers "done; the page loads" with `loading: true` and nothing of the new page. A
  click whose load starts a moment later answers `clicked`, and the agent's next read meets a
  page that is still loading, or a tree that "loaded since". A page that renders its results
  by script gives an early read nothing. So the agent reads again, often more than once.
- **An act says nothing of what changed.** The reply has the page's address, title and
  `loading`. To learn whether a search showed results or a form showed an error, the agent
  reads the whole text or tree.
- **Reads are large.** `browser_text` and `browser_tree` give parts of up to 64 KiB
  (`agent.rs`, `MOST_PART`). The tree is Chromium's whole accessibility tree, every row, while
  an act needs only the elements one can act on. There is no way to ask for a page's outline,
  one section, or the lines that hold some words.
- **One field a call.** A form of three fields and a submit takes four calls, each its own
  round trip.
- **Refs live for one read.** A `[ref=n]` indexes the last tree read: each new read of the same
  page numbers its nodes afresh.

Estimated calls on three tasks, with no retries:

| Task | Today | After steps 1–4 |
|---|---:|---:|
| A. Search a site, open the first result, read it | 6 (open, tree, type+enter, tree, click, text); 7–8 when the results render by script | 3 |
| B. Fill three fields and submit | 6 (open, tree, type ×3, text) | 2 |
| C. Find a fact (opening hours) on a site of several pages | 4 (open, text, open the link, text) | 2–3 |

What stays as it is (ADR 0206): an agent's pages in a context of their own; the list of sites
and the person's question for a host off it; synthetic acts only, never `Input.*` events, so no
act gives user activation; no script, no upload, no download; a page's dialogs dismissed and
its new windows refused (B6a, B6b); on a lent page, no password or payment card field filled,
values left out of reads, and the guard around each act (B6c); every site's text fenced
(`agent/fence.rs`); every act a row in `*Browser log*`; nothing read or shaped on the UI
thread.

## Decision

Five shapes, in four steps, each its own pull request. Every new tool and field is on the
agent channel (ADR 0085); the author approved each, as the questions below record.

### 1. An act waits for its effect and says what changed

- **The wait.** After the fixed act returns, its reply waits; it never blocks the UI thread, as
  `browser_open`'s reply waits today. It waits for:
  1. a load the act started, if one starts while the page settles (2), until the load ends;
  2. then the document to settle: no change to the DOM for `QUIET` (150 ms), at most
     `MOST_SETTLE` (2 s) after the act or after the load's end.
  The whole wait ends at `ANSWER_WITHIN` (8 s) after the call, as `browser_open`'s does, and
  answers with what it has: `settled: false`, `loading` as it is. It never waits for the
  network to go quiet, which a page that polls never does.
- **How the page is watched.** A new fixed act, `settle`, in the same isolated world as the
  others (`oso_browser::scripts`, `agent.js`): a `MutationObserver` the page's scripts cannot
  reach, disconnected when it answers. It answers through one call whose promise the call
  awaits (`Runtime.callFunctionOn` with `awaitPromise`, a new `devtools::Request` shape), with
  its own deadline as every call has (`world::Calls`). A load drops the world, as today; the
  wait then follows the load (`agent_page_loading`) and settles the new document in a new
  world.
- **The summary**, added to the act's reply:
  - `changed`: `"document"` (a new document loaded), `"address"` (the address changed without
    a load, as a script's route does), `"content"` (the DOM changed), or `"nothing"`.
  - `settled`: whether the page went quiet within the caps.
  - `added`: the text of what the page added while it settled, at most 1,000 characters, cut
    with `…`, fenced as a site's text. Text nodes only: no field's value.
  - `refused`: what the page was refused while the act and its wait ran, as `browser_pages`'
    field says it (a frame or a load off the list, a new window).
  - For a new document with no read asked (step 2), its outline.
- **Reads wait for a load.** `browser_text` and `browser_tree` (and step 2's reads) of a page
  that is loading wait for the load to end, within the same 8 s, instead of reading part of a
  page that is going away.
- **Unchanged:** one act a page at a time, its wait included; an act on a loading page is
  refused; a load that begins during a read ends the read; the lent page's guard runs from the
  act's start to `GUARD` after the fixed act returned, not to the end of the wait, which only
  watches.

### 2. Reads: views, small parts, and a read inside any call

- **A view** is what a read gives of a page:
  - `text`: the page's text, as `browser_text` gives it.
  - `tree`: the whole accessibility tree, as `browser_tree` gives it.
  - `elements`: the rows of the tree one can act on (links, buttons, fields, options, tabs and
    the like), each with its ref, role, name and state. A name that several rows share gets the
    nearest heading or landmark above it, so the agent can tell them apart.
  - `outline`: the page's headings, with their levels, and its landmarks (main, navigation,
    search, form), each with its ref.
  The last two are shaped in Rust from the tree oso already reads (`agent/tree.rs`), off the
  UI thread; no new script.
- **Small parts.** A read gives at most `limit` bytes, 8 KiB unless the call says more, at most
  64 KiB as today; `next_offset` goes on as today.
- **Refs last for the document.** A node keeps its `[ref=n]` across every read of the same
  document, whatever the view: oso numbers each DOM node the first time a read names it, and
  keeps the numbers until the page loads or shows another address. A ref from an act's reply
  still works after a later read.
- **A read inside a call.** `browser_open`, `browser_click`, `browser_type`, `browser_scroll`
  and step 3's `browser_fill` take the read fields (`view`, `limit`, and step 4's `find` and
  `section`). After the wait of step 1, the reply carries that read beside the summary. With
  none, a reply that brought a new document carries its outline, at most 2 KiB.
- **`browser_read`** (`Look`) reads a page with the same fields, and `offset`: one tool for every
  view. It replaces `browser_text` and `browser_tree`, which go (question Q5).

### 3. Several fields, then one act

- **`browser_fill`** (`Change`): `fields`, a list of `{ref, text}`, 1 to 20; then at most one
  of `click` (a ref, clicked once all are filled) or `enter` (the last field's form sent, as
  `browser_type`'s `enter`); and the read fields of step 2. Its reply waits and summarises as
  step 1.
- **All or none.** One call of a new fixed act, `fillAll`, takes every field's element and
  checks each before it sets any: gone, not a field, a select with no such option, a frame,
  or, on a lent page, a password or payment card field (`guarded`, B6c). If any fails, none is
  filled and nothing is clicked; the reply names each field that failed and why.
- **Caps.** Each `text` at most 4,096 characters, as `browser_type`'s; all of them at most
  16 KiB, within the channel's line.
- **The reply** says, for each field, `kept`: whether its value is still what was typed once
  the page settled, which tells a page that reformatted or rejected it. It gives no value back:
  a lent page's values stay out of every read (B6c).
- **The guard** of a lent page covers the whole batch, from before the first fill to `GUARD`
  after the click or the submit.
- **`*Browser log*`** gets one row for the batch: how many fields, each one's character count,
  and its click or submit; never what was typed.
- `browser_type` stays, for one field.

### 4. Find by words, and one section

- **`find`**, a read field: a few words, matched in Rust, ignoring case, over the page's text
  and over the names of the `elements` view. It gives at most 20 snippets of at most 300
  characters around each match, the link marks `[n]` kept, and at most 20 matching elements
  with their refs. A snippet holds the whole phrase where one does, else all the words within
  it. No regular expression is built from the agent's words.
- **`section`**, a read field: a heading's text, matched as `find` matches. It gives the rows
  from that heading to the next of the same or a higher level, as text with the refs of what
  one can act on in it.
- Both are fenced as a site's text, in the same `limit`.

### What this does not add

- **No key presses** (Escape, arrows, Tab). B6b refuses `Input.*` events, which give user
  activation, and a script's key event fails a page's `isTrusted` check. A change would be its
  own ADR amending B6b.
- **No dialogs or new windows.** A page's dialogs stay dismissed and its new windows refused
  (B6a, B6b, B6c). Question Q9 asks only whether the agent should be told of a dismissed
  dialog.
- **No script, raw DevTools, upload or download**, and no search words in `browser_open`:
  B6a's boundary, unchanged.
- **No back, forward or reload**: `browser_open` with the address covers a reload, and the
  tasks above need no history.
- **Refs that survive a re-render** (a node the page replaced, found again by its role and
  name) wait: the refs of step 2 last for the document, which covers the common case.

### The tools' descriptions

ADR 0255's rules hold: the `PAGES` paragraph is said whole only in `browser_open` and
`browser_pages`; `browser_read` ends with `READS`; `browser_fill` ends with `LENT`; an act that
takes a read also ends with `READS`. Each description says its caps and what its reply waits
for, in a sentence.

## Steps

Each a pull request, checked in the app with a test client of the channel on pages served on
127.0.0.1, as B6a to B6c were, in a scratch state directory and configuration.

1. **Settling acts** (M). The `settle` act and the awaited call; the wait in a module of its
   own beside `acting.rs` (`agent/settling.rs`), which is near the 600-line limit; `changed`,
   `settled`, `added` and `refused` in the acts' replies; reads wait for a load. Fixture pages:
   a link to a slow page, a form whose submit redirects, results that render by script after
   a pause, a route changed by `history.pushState`, a page that never stops changing.
   *New public items:* in oso-browser, the awaited `devtools::Request` shape and
   `scripts::Call::AgentSettle`; `just public-api` updates the snapshot, a protected file.
2. **Views and reads inside calls** (M). `browser_read` and its views (`agent/views.rs`); the
   read fields on `browser_open` and the acts; the outline of a new document; refs for the
   document; 8 KiB parts; `browser_text` and `browser_tree` go (Q5). Shapes 2, 5 (outline)
   and 6 of the survey.
3. **`browser_fill`** (S–M). `fillAll` in `agent.js` and its call over several elements
   (`Runtime.callFunctionOn` with several object arguments); `agent/filling.rs`. Fixture: a
   form of twelve fields, one password field and one `cc-number` field, on an own page and on
   a lent page.
4. **`find` and `section`** (M). Matching and snippets in Rust (`agent/finding.rs`), with unit
   tests and a proptest over crafted text; both read fields on every call that reads.

An optional fifth, if Q9 is yes: **a dismissed dialog told** (S): `AgentRefusal::Dialog` in
oso-browser, its kind and at most 200 characters of its message, fenced, in the page's
`refused`.

After step 2 the three tasks take 3, 4 and 3 calls; after step 4, 3, 2 and 2–3.

## Questions

Each is a change to the agent channel, the author's to approve. The recommended option first.
The author's answers (2026-12-11, through the orchestrator): (a) to each, Q1 to Q12; Q12 keeps
the guard as it is.

- **Q1. Acts wait and summarise** (step 1). `browser_click`, `browser_type` and
  `browser_scroll` wait as step 1 says and gain `changed`, `settled`, `added` and `refused`;
  the reply "done; the page loads" goes. (a) Yes. (b) Only when the call asks (`wait: true`).
- **Q2. How long the wait runs.** (a) Within 8 s, as `browser_open`: a longer load answers
  `loading: true`, and the next read waits for it. (b) Hold the reply longer (up to 30 s) with a
  `Hold::Job`.
- **Q3. Reads wait for a load in progress** (step 1). (a) Yes, within 8 s. (b) No: read what is
  there.
- **Q4. `added`** (step 1): the text the page added while it settled, at most 1,000
  characters, fenced. (a) Yes. (b) Only `changed`, no text.
- **Q5. One read tool** (step 2). (a) `browser_read` with `view` replaces `browser_text` and
  `browser_tree`, in the same pull request; nothing outside oso's own tests calls them. (b)
  Add `browser_read` and keep both. (c) No new tool: `browser_text` and `browser_tree` gain the
  fields.
- **Q6. The read fields** `view` (`text`, `tree`, `elements`, `outline`), `limit`, and later
  `find` and `section`, on `browser_open`, `browser_click`, `browser_type`, `browser_scroll`,
  `browser_fill` and `browser_read`. (a) Yes. (b) On `browser_read` only.
- **Q7. Defaults.** (a) Parts of 8 KiB unless `limit` says more (up to 64 KiB); a reply that
  brought a new document carries its outline (at most 2 KiB) unless it asked another view.
  (b) Keep 64 KiB parts and no outline unasked.
- **Q8. Refs for the document** (step 2): a node keeps its number across reads until the page
  loads or its address changes. (a) Yes. (b) Keep today's: each read numbers afresh.
- **Q9. A dismissed dialog told** (optional step 5): the dialog stays dismissed; the agent's
  `refused` says its kind and at most 200 characters of its message, fenced. (a) Yes, after
  step 4. (b) No.
- **Q10. `browser_fill`** (step 3): 1 to 20 fields, then one `click` or `enter`; all checked
  before any is set, so a refused field fills none; each `kept`, no values back; one log row.
  (a) Yes, a new tool, `browser_type` kept. (b) `browser_type` takes a `fields` list instead.
- **Q11. `find` and `section`** (step 4): at most 20 snippets of 300 characters and 20
  elements; a section from its heading to the next of its level. (a) Yes. (b) `find` only.
- **Q12. The lent page's guard** stays from the act's start to a second after the fixed act
  returned, not to the end of the wait. (a) Yes: the wait only watches, and a longer guard
  refuses the person's own acts on their page for longer. (b) Guard until the reply.

## Changes to accepted ADRs

ADR 0206's status names 0276 among its amendments. The passages it changes:

- **"The agent (Q4)", the commands on the agent channel:** `browser_text`, `browser_tree`
  become `browser_read` (`Look`), with views (Q5 (a)); `browser_fill` (`Change`) joins the acts.
- **B6a, "What an agent reads":** parts of 8 KiB unless the call asks up to 64 KiB; the
  `elements` and `outline` views and `find` and `section`; a ref kept for the document.
- **B6b, "How an act is done":** "a load the act's click or form began answers it as done,
  with the page loading" becomes step 1's wait and summary.
- **B6b, "The methods":** the read fields on the acts; `browser_fill`.

ADR 0255's rule for the browser's descriptions is kept and extended to the new tool and the
acts that read (see "The tools' descriptions").

## Consequences

- Common tasks take about half the calls, and a read costs a few KiB instead of up to 64.
- An act's reply comes later: up to 2 s after a page that keeps changing, up to 8 s while a
  load runs. A call the agent made only to act pays that wait; one that would have read next
  saves a call.
- An agent no longer needs `browser_tree` before every act: an act's reply and the `elements`
  view give the refs the next act takes.
- More of a site's text reaches the agent in an act's reply (`added`, an outline). It is
  fenced and capped as every read is, and the tools' descriptions say it is a page's text.
- The isolated world gains an observer for the length of a wait, disconnected when it answers.
  A page that changes without end costs `MOST_SETTLE` of observing, no more.
- `browser_text` and `browser_tree` go (if Q5 (a)): an agent that learned them reads the new
  descriptions, as every session does.
- New public items in oso-browser (steps 1, 3, and 5 if taken), each in the public API snapshot.

## Alternatives considered

- **Wait for the network to go quiet.** A page that polls or streams never does; a DOM that
  stops changing is what the agent reads.
- **A diff of the tree before and after an act.** Two whole trees a call, read and compared, for
  a reply the agent mostly reads as "what is new"; `changed`, `added` and an outline say that
  for far less.
- **Elements found by a script in the isolated world**, as the other editor does. The
  accessibility tree oso already reads reaches shadow roots and names elements as
  assistive technology does; filtering it adds no script and keeps one ref space.
- **Input events for keys, and accepting dialogs.** They give user activation or a page's
  questions to an agent: B6a and B6b refuse them on purpose. Not part of this ADR.
- **A script tool or raw DevTools for what the tools lack.** It ends the fixed acts' boundary
  (B6b); refused as before.
- **Only bigger caps or longer waits.** They save no calls: the calls come from replies that say
  too little, not from replies that are too short.


## Step 1, as built

- **The watch** (`oso_browser::scripts`, `agent.js`): each act that goes ahead starts a
  `MutationObserver` in oso's isolated world before it changes the page (a submit after a fill
  goes on with the fill's), over the DOM's children, text and the attributes `class`, `style`,
  `hidden` and `open`, leaving out the act's own element's attributes. It keeps at most 200
  nodes whose text may be new, and stops itself after 10 s if no `settle` ends it.
- **`settle`** (`scripts::Call::AgentSettle`, the one call `Runtime.evaluate` awaits): the page
  has settled once it has not changed for 150 ms, or for 500 ms while nothing has changed since
  the act, as a page that fetches first changes later, and while no element is
  `aria-busy="true"`; at most 2 s. It answers whether it went quiet, how many changes came, and
  the text the page added or showed: the visible text of each kept node, the outermost only, an
  element kept for its attributes only if its text is at most 2,000 characters, `body` and
  `html` never. oso cuts it again to 1,000 characters.
- **The wait** (`app/browser/agent/settling.rs`): a load told while an act waits, or found
  running when `settle` answers, is followed to its end, then the new document settles in a new
  world. A page that does not answer is answered `changed: "unknown"`, a fifth value beside the
  four above. A new document's reply has no `added`: its outline is step 2's.
- **A script's route is no new document.** CEF tells a `history.pushState` as a load. Every
  fixed act's answer and `settle`'s carry the document's `performance.timeOrigin`; a load after
  which the document's is the same is a route, answered `changed: "address"` with its `added`.
  An act whose load starts before its fixed act answered still awaits that answer, and nothing
  else of the world before the load: after any load, `settle` runs in a world made anew, never
  in one whose context's id may name another's by then.
- **`refused`** in an act's reply is only what the page was refused since the act was asked:
  each refusal now carries a number in the order oso noted it.
- **Reads** (`agent/reading.rs`) of a page that loads wait for the load's end, at most 5 s
  (8 s less the 3 s a page's answer is waited for), then read the page at the address it then
  shows.
- **The tools' descriptions** of `browser_click`, `browser_type` and `browser_scroll` say when
  they answer and what they add; `browser_text` and `browser_tree` say that a page that loads is
  read once its load ends.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.7, a scratch state directory and
  configuration with `agent_sites = ["127.0.0.1"]`, pages served on 127.0.0.1, `oso mcp` driven
  by a test client): results shown 400 ms after a click came in 0.56 s as `content` with their
  text; an error shown by a class came in 0.15 s; an `aria-busy` region held the reply until it
  was done (1.35 s); a click that changed nothing answered `nothing` in 0.50 s; a
  `pushState` route answered `address` with the new heading; a form whose POST answered 303 came
  as `document` at `/done` in 1.03 s; a link to a page served in 1.5 s came as `document` in
  2.02 s, and a tree read at once named that page; a link to a page served in 10 s answered at
  8.0 s with `loading: true` and `settled: false`, and a text read then waited 2.0 s for the
  load and read the new page; a page that never stopped changing answered `settled: false` at
  2.1 s, for a click and a scroll.
- **Known limit.** A page that shows what an act asked more than 500 ms after the act, with no
  change to the DOM before, is answered `changed: "nothing"`: results shown 1.5 s after a click
  came so, and a read after them found them. oso cannot see a page's own requests from its
  isolated world; a page that shows a spinner or sets `aria-busy` meanwhile is waited for.

## Step 2, as built

- **`browser_read`** (`Look`) takes `page`, `view` (`text`, `tree`, `elements` or `outline`,
  required), `limit` and `offset`. `browser_text` and `browser_tree` are gone (Q5 (a)): the
  bridge answers them as unknown tools. A reply says its `view`, and gives the read in the field
  of that name, fenced as before, with `rows` for the three views of the tree, `offset` and
  `next_offset`.
- **`limit`** is 1 KiB to 64 KiB, 8 KiB unless the call says. A `limit` with no `view` is
  refused: it limits nothing.
- **The views** (`app/browser/agent/views.rs`) are shaped on the reading thread from one walk
  of the tree (`agent/tree.rs`); a tree read gives all three, and a later part of any of them
  comes from what was kept.
  - `elements` keeps the rows of links, buttons, fields, options, tabs and their kin that have
    a ref, flat. Rows of one role and name say what holds them: the nearest named row, list
    item, article, region, form, dialog, group, tab panel or landmark, else the last heading
    before them. An unnamed row, list item or article is named by its first text, at most 40
    characters, from a text, cell or heading row and never from inside a field or anything one
    acts on. Chromium gives a table with no header as a layout table (`LayoutTableRow`), whose
    rows are named so too, and said as `row`.
  - `outline` keeps the headings, indented by their level, and the landmarks: `banner`,
    `navigation`, `main`, `complementary`, `contentinfo` and `search`, and `form` and `region`
    only if named.
- **Refs** (`agent/documents.rs`): a page's document is told by the address it was read at, and
  ends when the page starts loading. Each tree read numbers on from what the document's reads
  numbered, at most 20,000 nodes. A new document numbers on from the one before, so a page's
  documents never share a number: a ref of a document gone is refused, "read the page again",
  and never names a node of the next. A read's refs are kept only if its document is still the
  page's once the read is shaped.
- **A read inside a call.** `browser_open`, `browser_click`, `browser_type` and
  `browser_scroll` take `view` and `limit`. Once an act's wait ends, its reply gets the read's
  fields beside its own; with no view, an act whose `changed` is `document`, and every
  `browser_open` once its load ends, gets the outline at most 2 KiB. A read that cannot be made
  (the page still loads, is being read, did not answer) leaves the call's own fields and says
  why in `unread`, as the act was done. It ends 9 s after the call came (at least 1 s after it
  starts), inside the channel's 10 s.
- **An open whose load CEF told no start of**, as one asked while another load ran, is answered
  at 8 s as before; if its page has stopped loading by then, it carries its read too.
- **The descriptions** of the acts end with `LENT` (click and type) and `READS`; `browser_read`
  ends with `READS`; the read fields are one sentence of their own (`READ_FIELDS`).
- **Checked in the app** (as step 1's check, `oso mcp` driven by a test client): an open with no
  view carried the page's outline; an open with `view: "elements"` told three alike `Edit`
  buttons apart by their table rows, `(in row "User 1")`, and two `Buy` buttons by the heading
  before each; refs read by the elements view were the same in the tree and outline views, and
  a `Buy` ref from the open's reply still clicked after two reads; the text came in 8 KiB parts
  whose `next_offset` went on, and whole with `limit: 65536`; a click to a new document carried
  its outline, numbered on from the document before, and a ref of that document was then
  refused; a click with `view: "text"` carried the results shown 400 ms after it (0.56 s); a
  type with `enter` and `view: "outline"` carried `/done`'s outline (1.02 s); a click to a page
  served in 10 s answered at 9.01 s with `unread`; `browser_text`, `browser_tree`, an unknown
  view and a `limit` alone were refused.

## Step 3, as built

- **`browser_fill`** (`Change`) takes `page`, `fields` (1 to 20 of `{ref, text}`, each ref once,
  each text at most 4,096 characters, all at most 16 KiB), at most one of `click` (a ref) and
  `enter`, and the read fields (`view`, `find` or `section`, and `limit`). Its reply waits and
  summarises as step 1's, and carries a read as step 2's and step 4's.
- **One fixed act**, `fillAll` in `agent.js` (`scripts::Call::AgentFillAll`), is called on the
  first field through `Runtime.callFunctionOn`. The texts go as a JSON argument, and the other
  fields' elements and the node to click as object arguments of oso's isolated world, each
  resolved first (`DOM.resolveNode`). Nothing the agent sends goes in the function. It checks
  every field as `fill` does (gone, no field, a frame, a select with no such option, read-only
  or disabled, and on a lent page a password or payment card field), and the node to click as
  `click` does (gone, a frame, hidden, covered). If any fails, it sets nothing. The agent is told
  "no field was filled", with each refused field or click target named by its ref and why.
  `fill` and `fillAll` share the check and the setting (`unfillable`, `put`).
- **Then** the node to click is clicked, or the last field's form is sent as `browser_type`'s
  `enter` sends it, in the same call.
- **`kept`**: `settle` says, for each field the last `fillAll` filled, whether it still holds
  what was put there: an input's or a text area's value, a select's chosen option by value or
  label, or an editable element's text. The reply's `fields` gives each ref and its `kept`,
  `null` after a new document, never a value.
- **`*Browser log*`** gets one row: `browser_fill 3 fields (3, 15, 11 characters), filled and
  clicked`.
- **Code** (`app/browser/agent/filling.rs`): the act's answer, the refusals by ref, the log
  row and the reply's `fields`. The refusals of every act are one table there.
- **Checked in the app** (as step 2's check, with a form page): five fields filled at once
  answered in 0.52 s with `kept` true, but false for a field whose page upper-cased it on
  `change`. A select with no such option, and a read-only field, each refused the batch by
  their refs, and a read after showed the first field's old value. A fill then a click answered
  `filled and clicked` with the text it showed (0.15 s). A fill with `enter`, and a fill then a
  click on the form's button, each came as `document` at `/done` with its outline and `kept`
  null. A password field filled on the agent's own page. A ref named twice, and 21 fields, were
  refused. On a page the person lent through the dev socket (`browser-open`, then
  `browser-lend-page` and `y`), a batch of a name and a password, and one of a name and a card
  number, were each refused as the person's to fill, by the field's ref. A name alone then
  filled, `kept` true. `*Browser log*` had one row per fill, with character counts only.

## Step 4, as built

- **The read fields** are `view`, `find` and `section`, one of them, and `limit`, on
  `browser_read`, `browser_open` and the acts. `find` is at most 8 words and `section` at most
  200 characters. A blank one, two of them, or `limit` alone is refused. The reply's `view`
  says `find` or `section`, and its field of that name carries the fenced part.
- **`find`** reads the page's text and its tree, one after the other, and matches on the reading
  thread (`agent/finding.rs`). The agent's words are lowered and found inside the text's runs
  between spaces; no pattern is built from them. A place holds the phrase, the words in order
  in runs one after another, where the text has it; else, the shortest span ending at a run
  that holds every word, at most 300 characters. One pass over the runs finds either, so
  4 MB of text takes well under a second in a debug build. Each place is a line of at most 300
  characters around it, on one line, with `…` where the text goes on. A place the line before
  shows whole has no line of its own; at most 20 lines. Elements match by their name only, not
  their role or state, at most 20, each as the `elements` view's row with its ref.
- **`section`** finds the first heading whose text holds the phrase, else all the words, and
  gives each row after it until a heading of its level or a higher one. A heading is given as
  `#` marks, its text and its ref; what one acts on as its `elements` row; any other named row
  as its text, a repeat of the line before dropped. With no such heading, it says so and gives
  the outline. It is built from the tree's rows, so on a lent page it gives no value either.
- **Refs**: both read a tree, and its refs are kept for the document as any tree's are, so a
  ref `find` or `section` gives can be clicked, and is the one `elements` gives.
- **Kept for no later call**: a part past the first (`offset`) reads the page again; only a
  view is kept. A kept view drops the rows the tree was made of, so it holds no more than
  before.
- **Code**: `agent/shaping.rs` (new) shapes both answers into the body and gives the fenced
  part; `reading.rs` keeps the calls and the reading's life.
- **Checked in the app** (as step 2's check, with a shop page and step 2's list):
  - `find`:
    - "total price" gave its places and the link that holds it.
    - "DOCS" gave that link and a button named "Search docs".
    - "button" gave nothing, as a role is not matched.
    - "edit" gave three Edit buttons, each with the row that holds it.
    - "lorem" gave 632 places, the first part within its 2 KiB limit and `next_offset` set.
    - `browser_click` with `find` answered `document` with the new page's places.
  - `section`:
    - "pricing" gave its heading, the smaller heading inside it and that one's button, with the ref the `elements` view gives.
    - A heading not on the page gave the outline.
    - A long section came in parts by `offset`.
  - Refused: `find` with `view`, `find` with `section`, blank words, and `limit` alone.
  - On a page the person lent through the dev socket, a marker typed into a field showed in neither the text nor the elements. `find` and `section` gave the fields with no values.
  - The run found two flaws, fixed with unit tests:
    - places close together gave lines that went back into the line before;
    - a form's section said each label's text on its own line before its field's row.

## Step 5, as built

- **Told, still dismissed**: the agent's pages' dialog handler dismisses every JavaScript
  dialog as before. It now tells oso what it was: `oso_browser::AgentRefusal::Dialog`, which
  carries the `Dialog` a person's page asks with (B4e), its message cut to 4,096 UTF-16 units,
  and as the event's address the frame's origin. `AgentRefusal` is no longer `Copy`.
- **What the agent reads**: the page's `refused`, in an act's reply and in `browser_pages`,
  says its kind and what it was answered (an alert closed, a confirm answered no, a prompt
  answered with nothing), and its message on one line, at most 200 characters, between two
  marks with a word oso drew: `a confirm dialog, dismissed (answered no); its message, a web
  page's text: <<<dialog w>>> Leave this page? <<<end w>>>`. A prompt's default text is not
  told.
- **`*Browser log*`** says "dismissed a confirm" and the origin, never the message.
- **A lent page** is unchanged: under the guard of the agent's act, a dialog is dismissed and
  told as "a dialog" (B6c), without its message, as it is the person's page.
- **Checked in the app** (as step 2's check, with a page of four buttons):
  - Each click answered in 0.15 to 0.51 s, with the dialog in `refused`:
    - an alert, whose message held a fake end mark and an instruction, fenced whole;
    - a confirm, answered no, the page showing `false`;
    - a prompt, answered with nothing, the page showing `null`;
    - an alert of 500 characters, cut at 200 with `…`.
  - `browser_pages` listed all four.
  - The prompt's default text was in neither the replies, `browser_pages` nor `*Browser log*`.
  - The log had one row each, "dismissed an alert" and so on, with the page's address and no message.
