# Open questions

Topics raised in design discussions that are not decided yet. When one is
decided, record it in an ADR or design doc and remove it from this list. Each
item notes when it must be settled.

## Needs a dedicated discussion

- **UI of each later feature** (before building it). The M2 UI is decided
  ([`ui.md`](ui.md), [ADR 0026](adr/0026-m2-ui-layout.md)); M3 and later
  features (the menu contents, the git status buffer) are designed when
  they come up.

## M1

- Startup misses its budget: the first presented frame comes 110 to 130 ms
  after the process starts, usually about 118 ms (optimized, warm, the
  author's Mac), against 100 ms. The budget stays for now. Removing AppKit's
  default menu took it down from about 172 ms
  ([ADR 0046](adr/0046-performance-regression-checks.md)). What remains is
  mostly AppKit and the window server: about 30 to 48 ms to build the event
  loop, 10 ms to `resumed`, 37 ms for `create_window`, and about 33 ms until
  macOS reports the window visible, before which wgpu skips the frame as
  occluded. The GPU takes only about 3.5 ms, and starting it in the
  background, showing the window late and starting from an app bundle made
  no measurable difference. Decide whether to look for more in AppKit or to
  change the budget. The "50 ms after window creation" in ADR 0036 counted
  a skipped frame.
- While the window is occluded, no frame is drawn, and what waits for the first frame of a file
  waits with it. A load stays listed until a frame shows its file. A read of the file again that
  started before then was never taken in, until the wake of the loading threads came to reach
  it whatever is listed. In the end-to-end flows, which start windows behind others, a file's
  first frame came after the first keys. Decide whether a load should end when its text and
  verdict are in rather than at its first frame, which also moves when the first-screen timings
  are taken.
- Key latency leaves out the GPU's work. If a frame's GPU cost starts to
  matter, record GPU completion too, in dev builds. Key samples also end at
  the first frame after a key, even if glyphs fill in over the next ones.
- Rendering: a multi-row cluster iterator that keeps one cursor across
  rows, instead of a seek per row. A cached row is reused without a seek
  while the buffer's revision holds. After a change every visible row seeks
  and is read again, which costs about 0.05 to 0.12 ms for a screen of 60
  rows of ordinary text, so this waits until a profile shows it.
- Rendering, since soft wrap draws view rows: key latency is 4 to 9% above main's at p50 and
  p99 on the macmini (about 0.1 to 0.2 ms), and startup 1 to 7%. A frame builds the rows it
  shows (`window::Screen`) and their cells once: 24 to 40 µs on a wrapped 10 MB line, 38 µs on
  100 MB of source, and 85 to 130 µs while composing (`text_perf -- screen`)
  ([ADR 0104](adr/0104-soft-wrap-drawn-in-view-rows.md)). Ways to cut it, once a profile shows
  which:
  - keep the screen while the buffer's revision, the window's top, size and wrap and the
    preedit hold;
  - read the rows by walking the wrap's tree with one cursor, in place of a seek and a column
    lookup a row;
  - on rows that do not wrap, take a line's start from its row, in place of a seek, for the
    trailing whitespace and the cursors on its line.
- A path swapped for a FIFO between the loader's check and its open blocks
  the loading thread (not the UI). M2-18 closes this: the loader opens through
  `oso_platform::file_meta::open_for_reading`, without waiting on the file, as
  `open_for_writing` does for a save
  ([ADR 0067](adr/0067-access-lists-and-the-quarantine-flag-in-a-save.md),
  [ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- UI-thread allocations per frame: every `SumTree` seek allocates a cursor
  stack, and every visible glyph hashes its key in the atlas with SipHash.
  A frame costs 0.07 to 0.5 ms of CPU (p50 to p99) today; an inline cursor
  stack and a cheaper hash are the next steps if a profile shows them.
- `ttf-parser` is unmaintained (RUSTSEC-2026-0192, ignored in `deny.toml`).
  It comes from winit's Wayland decorations, and goes with winit
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- Moving to a display with another scale loads the font synchronously on the UI
  thread (`App::set_scale`), against "never block the UI thread". Measure it, and
  move the load to a background thread.
- After a render error, the comment in `App::draw_frame` says the next frame
  retries, but nothing requests one under `ControlFlow::Wait`, so the window can
  stay stale until another event. Decide on a bounded retry or correct the comment.

## M2

- The visual aids' cost on typing differs by how it is measured. With the aids on by default,
  the benchmark (`perf-remote`) puts `key_p50` 0.28 ms higher (about 17%) on the Mac mini, in
  every pair, the aids alone the difference. Measured key by key on the same machine through
  `take-timings`, they cost about 40 µs at the median, mostly the current line's band, with
  one frame per key and no change in waiting for a drawable or presenting. Find what the
  benchmark's way of driving keys adds ([ADR 0097](adr/0097-visual-aids.md)).
- There is no wall-clock figure for typing with line numbers on: the benchmark runs with them
  off, and its scenarios are in a guard file (`examples/perf/bench.rs`), which waits for the
  author ([ADR 0105](adr/0105-m2-24-part-2-the-flash-and-line-numbers.md)).
- The flash's colour is checked only by eye, as the control socket's screenshots do not include
  the flash ([ADR 0105](adr/0105-m2-24-part-2-the-flash-and-line-numbers.md)).
- An `oso dev` restart from a build whose handoff has visual aids without `line_numbers` is
  refused, as `parse_aids` wants every switch. That fails safe, but ADR 0097 promises
  the defaults only for a handoff with no visual aids at all. Decide whether a missing switch
  takes its default ([ADR 0097](adr/0097-visual-aids.md)).
- Small API tidy-ups in the gutter: `Gutter::rows` gives whether a row is the current line as
  a bare `bool`, `Editor::fit_gutter`'s `bool` result is used only by tests, and text-grid
  snapshots do not mark the current line's number
  ([ADR 0105](adr/0105-m2-24-part-2-the-flash-and-line-numbers.md)).

- Safe save loses a file's extended attributes other than the quarantine flag ([ADR 0067](adr/0067-access-lists-and-the-quarantine-flag-in-a-save.md)). On macOS that includes Finder tags. Decide whether copying them is worth it.
- A control socket's own file is not sealed as a screenshot is. It is a dev tool's, its peer is checked, and an inherited `deny delete` can leave a dead
  socket behind ([ADR 0065](adr/0065-access-lists-on-private-directories.md)).
- Later, before anyone uses oso on Windows: decide what a private directory and a save do about access lists there. It needs `windows-sys` as a direct
  dependency ([ADR 0065](adr/0065-access-lists-on-private-directories.md)).
- A buffer whose load could not tell where its file is still cannot be saved until `C-x C-w`
  (M2-18), and a file owned by another user, or with hard links, cannot be saved at all; decide
  whether a question should offer writing in place
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md), [ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)).
- By M4, with the first real passphrase prompt: a passphrase's rope chunks are freed without being
  overwritten. Overwriting needs `zeroize` or a small `unsafe` outside `oso-core`
  ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)).
- By M2-14: kills from a passphrase prompt reach neither the kill ring nor the OS clipboard, and a
  yank into it works
  ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)).
- `C-x C-f`'s look at a row follows a symbolic link to say what it leads to, which can reach an
  automounted or slow file system and hold that listing thread until it answers. Decide whether a
  look stops at links that leave the listed tree
  ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- A segment of `C-x C-f` that matches several directories lists each, which can reach an
  automounted or cloud-synced folder the person did not name, and wait there. Decide whether
  expansion stops at such mounts.
- `C-x C-f` leaves out names that are not UTF-8, as a path made from a lossy copy of one would
  name another file. Keep the name as the system gives it if they turn out to matter.
- `C-x C-f` reads a path with `/` between its parts and starts an absolute one at `/`, so on
  Windows a path with a drive, such as `C:/Users`, is read as relative. Decide how a drive or a
  UNC share is typed once Windows draws text.
- `C-x C-f` matches file names code point by code point, so a name stored decomposed (NFD), as older
  macOS volumes and zip archives keep them, does not match the composed form an input method types.
  Normalizing needs `unicode-normalization`, a dependency; decide once it is seen to matter
  ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- The emergency save, small things to settle ([ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md)):
  - `write_copy` drops what `unless_unsupported` returns, so its report says nothing when a file system cannot confirm a sync, as a save's message does.
  - A panic that cannot unwind under a command aborts without the copies, as the hook takes the first panic under a command to be caught.
  - A caught panic does not wait for its printing thread, so these threads can pile up while stderr is blocked.
  - `write_copies_with` records what it wrote only if `try_lock` gives `Ok`, while `select` also takes a poisoned lock. At worst a copy is written twice.
- `saver::write_text` and `emergency::write`'s `write_text` are near copies, as are their checks that the whole text was kept. Join them if a third user arrives.
- By M2-14 and M2-18: `Verdict` gains a variant for a tainting yank, which judging a path again must not clear, M2-14 decides whether a kill from an `Unresolved`
  buffer taints, and `C-x C-w` must give an entry in the emergency state a new identity, as its path changes with no text change
  ([ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md); ADR 0087 decides the last for M2-18).
- Tier 2, before Linux or Windows are daily systems: a logout may not reach `exiting` there, so only a panic writes copies ([ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md)).
  winit on Windows does not handle the end of a session, and on Linux one usually comes as a signal, or a close request that the exit guard refuses.
  oso's own Windows layer brings `WM_ENDSESSION` to `exiting` ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)); Linux's signal stays.
- By M2-22: the exit guard counts modified buffers and running saves, and cannot tell that an unmodified
  buffer's file was deleted, since that needs the disk. `C-x C-s` writes such a file again, but
  `C-x C-c` exits at once, and its text is then gone. The watcher in M2-22 can tell it
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)).
- `loader/resolve.rs` has two walkers along symbolic links: `Walk`, which keeps each target for the secret
  verdict, and `follow_links`, which a save uses. They differ on a link to nothing. Decide whether one can do both.
- By M2-18: two buffers visiting one file can each pass the check while the other writes.
  `C-x C-f` should find the buffer already visiting a file. And `C-x C-w` must decide what writing
  a secret buffer to a new path means over the socket, since `save-buffer` writes only where the
  file was, which is what keeps its text in the editor
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)). M2-18 closes both: one file opens in one
  buffer, found by device and inode, and `write-file` is the person's only, keeping a secret
  verdict wherever it writes ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- By M2-19: a window that shows another buffer loses its marks and its mark ring, as it
  loses its cursors. Decide where a window keeps a buffer's places when `C-x b` comes back
  to it ([ADR 0071](adr/0071-mark-and-region.md)). M2-19 closes this: a window keeps a place
  per buffer ([ADR 0088](adr/0088-switching-and-killing-buffers.md)).
- `kill-buffer` must cancel a load at once (ADR 0022). Today the app drops
  a load's handle only when it next sees the buffer gone; once a command
  can kill a buffer, the app should reconcile its loads right after
  commands. It must also think about a running save: `saving` lives on the
  `Buffer`, so a killed buffer's save no longer counts for the exit guard, a
  guarded `exit` or the wait when leaving
  ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)). M2-19 closes this: a kill cancels
  the load right after the command, and refuses while a save runs
  ([ADR 0088](adr/0088-switching-and-killing-buffers.md)).

- Killing a large buffer (and a load that fails midway) frees its trees on
  the UI thread, which takes tens of milliseconds for a 1 GB file. Drop
  them on a background thread. M2-19 does this for a kill
  ([ADR 0088](adr/0088-switching-and-killing-buffers.md)); a failed load stays.
- Large deletions free part of their trees on the UI thread
  ([ADR 0053](adr/0053-edit-core.md)). Killing 89 MB of a 100 MB buffer takes about
  1.2 ms, nearly all of it freeing the old display map's items. Its text stays in the
  undo group until the history drops it, on the edit that passes the 64 MiB bound, which
  takes about 2.5 ms (one early run took 17.6 ms, not seen again). Undoing an 89 MB paste
  and then typing frees the redo group in the same way, in 2.4 ms. These scale with the
  text: about 25 ms per GB. Decide before M2-14, which brings kills, whether to send
  dropped groups to the background thread above.
- Recovering a large emergency copy ([ADR 0064](adr/0064-recovering-an-emergency-copy.md)) is O(1) to stage, but what it replaces is freed on
  the UI thread, about 13 ms per GB for the display map, and at the first edit after it a file over 64 MiB frees its old rope and loses the
  undo. Undo and redo each put the whole text back: the rope shares its chunks since
  [ADR 0277](adr/0277-undoing-a-kill-grafts-its-chunks-back.md), but the display map measures it again. Keeping a whole-text state in the undo group would make crossing O(1). Decide with the next two items.
- Undoing a kill grafts its chunks back into the rope
  ([ADR 0277](adr/0277-undoing-a-kill-grafts-its-chunks-back.md)) and holds no copy of
  them, but the display map still measures the text again: about 31 ms for 89 MB (48 ms before), in 1 MiB
  slices over turns of the loop ([ADR 0119](adr/0119-undoing-large-steps-in-slices.md)).
  Keeping display items with the undo group, in each layer of the display map, would make it
  O(log n).
- Typing at 1000 cursors, which took 17 to 26 ms a key at p99, takes about 3 ms on 100 MB and
  3.3 to 4.7 ms on a 10 MB line of minified JSON since M2-21 edits a leaf in place and clips only
  what is near an edit, in every window (`text_perf -- cursors`,
  [ADR 0092](adr/0092-edits-in-place-for-many-cursors.md)). On a 10 MB line dense with CJK, emoji
  and combining marks it still takes 5.6 to 9.3 ms, over the edit's 4 ms share: each rebuilt
  chunk's summary walks its clusters through the grapheme segmenter. A faster walk over
  characters that cannot join their neighbours is the next step; the author keeps the bound at
  1000 meanwhile. `just perf` has no scenario of 1000 cursors yet, since its thresholds are guard
  files. A command still clones the selection set for its undo group, and an edit a few times
  more; a profile at 1000 cursors does not show it.
- After M2-25: deleting back leaves `left` where it is, as the fewest columns that show the
  cursor ([ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)), so a row can stay
  scrolled sideways with text hidden to its left. A wrapped buffer never scrolls sideways
  ([ADR 0100](adr/0100-soft-wrap.md)), so this is for unwrapped ones.
- What panes below the frame's top row do with the band above their first row, which they
  lose today: by M3. The modeline and the echo row keep it
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)), which `draw_pane` tells as
  a tiled pane of `Lines` with one row for now, and what a float shows keeps both bands in its
  padding, told by its layer ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)).
- Identical messages are not merged in `*Messages*`, so holding a key that fails evicts its older rows in
  about 35 s. Emacs counts repeats on one row.
- With `*Messages*` at its 1000 rows, each new message moves what someone is reading there, as the
  view's top row is not lowered when the oldest row goes.
- The modeline says `UTF-8 LF` before anything of a file has loaded, when neither is known yet.
- `Status::echo_warnings` depends on a flag that could come from `Editor::frame`, which its callers have.
- `Status` is built twice for a key that redraws, in `draw_frame` and in `about_to_wait`
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
- By M2-19: whether `C-x b` lists `*Messages*`, and whether `kill-buffer` may kill it, which today
  it leaves. `C-h e` going back and the `Place` behind it go then. How the modeline shows long names
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)). M2-19 decides the first three:
  `C-x b` lists it, nobody kills it, and `C-h e` goes back through the window's places
  ([ADR 0088](adr/0088-switching-and-killing-buffers.md)); long names stay cut, as ADR 0063 says,
  and in the pane header in the middle, keeping the extension
  ([ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md)).
- `S-RET`, `S-DEL` and other shifted named keys with no binding do nothing. Emacs falls back to
  the unshifted key, so holding Shift a moment too long still types. Decide whether
  `KeyResolver` does the same, or record that oso differs.

- `Editor::set_frame_size` pulls the view back when the selected window gets taller:
  - The limit should be a pure function beside `window::wheel`, used by both.
  - By M3: "taller" compares the tiled window alone, also beneath a prompt. With splits
    ([ADR 0112](adr/0112-window-splits.md)) it compares each window with its own height.
  - Narrowing and widening do not do the same for `left`. With the cursor far to the right,
    a window made very narrow and wide again stays scrolled sideways, with shorter rows blank.
    Decide whether growing sideways follows the same rule.
- Clipboard on Linux and Windows: their backends come with ADR 0070's stage 4, as
  [ADR 0074](adr/0074-the-kill-ring-and-the-clipboard.md) decides (`wl_data_device` on the native
  Wayland window, Win32 through `windows-sys`).
- An Option key pressed during a composition ends it with no commit, so what was being
  composed is lost, and the Super command does not run. With winit oso cannot commit
  first; a native view sees the key before the input method and can. ADR 0070 commits
  the composition, then runs the key ([ADR 0069](adr/0069-macos-input-method.md),
  [ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- The candidate window stays where a composition started, as winit gives the OS one
  rectangle. Check whether a new area during a conversion moves it at the next key, so
  that it can follow the segment ([ADR 0069](adr/0069-macos-input-method.md)).
- The app still gives the window the cursor's cell on every key that moves the cursor (about
  0.1 ms a key at p99 in `just perf` at M2-12), though oso's own layer only keeps it until
  the input method asks. Measure whether giving it only when a composition may start, or
  when the input method asks, is worth it
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md),
  [ADR 0077](adr/0077-choices-for-the-native-layers-stage-2.md)).
- `oso_platform::window::Held` names the modifiers as the window system does, beside
  `oso_core::key::Modifiers`, and `keys.rs` maps one to the other, as `oso-platform` cannot
  name `oso-core`'s. That only `app/shell.rs` names winit is said in the tip crate's
  `AGENTS.md` and not checked by the guard tests
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- Reconversion: a replacement range outside the marked text is ignored for now, and the text
  goes in at the cursor, though the input method now reads the cursor's line. Decide whether
  to apply one inside the excerpt last given, as ADR 0070 allows
  ([ADR 0077](adr/0077-choices-for-the-native-layers-stage-2.md)).
- On the "Dvorak – QWERTY ⌘" layout, Meta follows Dvorak on oso's own macOS layer: the key
  in the QWERTY `x` position gives `M-q`, where macOS's Command layer would give `M-x`, as a
  printable ASCII reading with Shift alone wins over the Command layer. Decide whether Command
  should follow that layer's QWERTY there ([ADR 0033](adr/0033-key-presses-and-notation.md),
  [ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- The input source's switch, which is made after the frame
  ([ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)), still holds the event loop: with
  Kotoeri, about 35 ms and at worst 70 as the person's Japanese source is given back. The system's
  call must be made on the main thread. Measure a third-party input method (Google Japanese Input)
  from the dev log's `input source for ASCII` lines. The switch as oso goes behind or comes to the
  front is made at once, and was not measured.
- The cursor's line for the input method and typing in one long line: on the native layer,
  typing and deleting in a 10 MB line were about 0.3 ms slower per key once the excerpt was
  given, in every run on a second Mac on 2026-11-09, far under the 5 ms gate. Cutting the
  excerpt there takes about 3 µs, with or without an edit before it, handing it to the window
  is a swap, and motion keys, which give a new excerpt too, did not move. Find where the time
  goes with the same build run against itself with no excerpt given
  ([ADR 0077](adr/0077-choices-for-the-native-layers-stage-2.md)).
- Before ADR 0070's stage 4: show in CI that lavapipe presents under a headless Wayland
  compositor, as Linux CI moves off Xvfb
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- Glyphs under the cursor box take `cursor_color` for their whole quad, including
  pixels outside the box, so ink above or below the row or in a ligature's other
  cells is drawn in the background color. Split the quad at the box
  ([ADR 0052](adr/0052-glyphs-stay-in-their-cells.md)).
- Following the OS's dark or light appearance, as an opt-in entry of `load-theme` that picks
  the pair's dark or light theme. It needs appearance events on both window layers
  ([ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md)), and the system's setting read
  apart from the app's appearance, which oso sets
  ([ADR 0329](adr/0329-web-pages-follow-osos-dark-or-light-theme.md)).
- Remove `Editor::set_view_size` and `FrameSize::holding` from the public API once
  M2-9 has merged. Production uses only `set_frame_size`, and the rest are test helpers
  ([ADR 0057](adr/0057-frame-layout.md)).
- Any input-method report, even an empty preedit or `Disabled` with no composition open,
  counts as the person typing and holds an agent's `run`, `open` and `insert` for 1 s. It could
  count only text or the end of a composition that was open. Kept for now, as the cautious side
  ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)).
- The rule that a channel save of a buffer the agent opened asks the person lives in
  `save-buffer`, the only writer the channel reaches. Move it into `Editor::start_save`, as a
  `SaveRefused` the person's `y` gets past, once the channel reaches a second writer.
  `save-some-buffers` is not one: its reach is `Person`
  ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)).

## M3

- With soft wrap: a fill column to wrap at, narrower than the window, through M3's
  configuration; and scripts that need more than spaces and cluster breaks, such as Thai, which
  wrap at clusters until then ([ADR 0100](adr/0100-soft-wrap.md)).
- A `just perf` scenario with soft wrap on, whose thresholds are guard files and wait for the
  author ([ADR 0100](adr/0100-soft-wrap.md)).
- With soft wrap, a wrapped buffer that loads in many parts, as one carried by `oso dev` or a
  large file turned on before its load ends, is wrapped in full only after its last part, since
  each part starts the wrap over. Following the parts as appends needs the range the rope
  rebuilt, which a load's snapshots do not carry ([ADR 0103](adr/0103-soft-wrap-in-a-window.md)).
- With soft wrap, the input method's rectangle for a preedit that wraps: each character's row,
  so that a candidate window for a segment on a later row sits beside it. Until then the input
  method gets the cursor's cell, and characters' x kept in the text area
  ([ADR 0104](adr/0104-soft-wrap-drawn-in-view-rows.md)).
- A whole wrap is freed on the UI thread when a window drops it or a report replaces it, about
  0.7 ms for 100 MB of prose at 40 columns and 5.5 ms the first time. Hand old trees to a
  thread, as a reload's leftovers are ([ADR 0103](adr/0103-soft-wrap-in-a-window.md)).
- The visual aids' lasting settings: which are on, per buffer or per mode as Emacs's minor
  modes are. They toggle for every buffer by `M-x` (`global-…` names, leaving the buffer-local
  ones for then) and the toggles menu on `C-c t` (ADR 0117), and start from the
  configuration's `[aids]`
  ([ADR 0097](adr/0097-visual-aids.md), [ADR 0108](adr/0108-the-user-configuration-file.md)).

- After query-replace, keyboard macros and whitespace cleanup: the kmacro ring, counters, naming
  and editing; `E`, `C-r`, `Y` and `N` in query-replace; whitespace settings per mode once modes
  exist; and EditorConfig's `trim_trailing_whitespace` and `insert_final_newline`, which ADR 0115
  parses but does not apply yet
  ([ADR 0113](adr/0113-query-replace-keyboard-macros-and-whitespace-cleanup.md)).
- query-replace's search after an answer copies a line longer than a key's budget on the UI
  thread, about 40 ms on a 60 MB line; regexp isearch leaves such a line to the worker, and
  query-replace could too, as a chore
  ([ADR 0116](adr/0116-migemo-and-jumps.md)).
- A project's search and completion each read an input into components with code of their own:
  the splitter, the limits, keeping what a component compiled and migemo's components. Sharing
  it needs a module below both, a change to `guardrails/layers.txt` and an ADR; until then a
  change to either is made to both ([ADR 0116](adr/0116-migemo-and-jumps.md), step 4).
- Migemo in isearch and a project's search matches precomposed kana only: text whose voiced
  kana are decomposed, as `か` and U+3099, is not found by `ga`. Completion's `%` composes a
  candidate's kana first, so file names are found
  ([ADR 0116](adr/0116-migemo-and-jumps.md), step 4). Two cases are left:
  - a half-width voiced mark: in `ｶﾞ`, `ka` matches the `ｶ`, so a search for `か` lands inside
    `ガ`'s half-width form;
  - decomposed kana: in `か` followed by U+3099, `ka` matches the `か`, and `ga` finds nothing.

- After indentation: a query-based indenter on the worker for `indent-region` in more languages;
  fenced code in Markdown indented by its language's rules; detecting a file's indentation when
  nothing gives it; formatting on save with a program the person approved, where no language
  server formats (ADR 0343 formats with the server); a batched splice for
  edits of many thousand lines, which would lift `indent-region`'s 30,000 changed lines (its own
  ADR); `M-RET`'s counts (`C-u` to the parent item, `C-u C-u` a level in) and renumbering the
  items after a new one ([ADR 0115](adr/0115-indentation.md)).

- Whether users can define their own themes, or override a built-in one's palette entries
  and mappings, and in what format. Themes are data to keep it possible. Configuration
  names the default theme and `<f5>`'s pair
  ([ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md)).

- Which keymaps the configuration reaches after `global`: `minibuffer`, `completion`, `isearch`
  and the major modes' are reserved names, and per-mode settings wait for modes
  ([ADR 0108](adr/0108-the-user-configuration-file.md)).

- With configurable fonts: `Placer::place` ends a span where the style changes,
  so a shaper cluster crossing a boundary between text and a label is cut to its
  first cell, and the next grapheme's cell stays empty. Menlo forms no such
  cluster: no ASCII pair across such a boundary shaped as one. SF Mono has not
  been checked. Fonts are configurable now
  ([ADR 0337](adr/0337-the-font-is-a-setting.md)), which records this as a known
  limit: a configured font with programming ligatures may form such a cluster, only with
  `[ui] ligatures` on ([ADR 0339](adr/0339-ligatures-are-a-setting.md)).
  Shape labels apart from the text around them, or otherwise keep them out of
  shaping context ([ADR 0052](adr/0052-glyphs-stay-in-their-cells.md)).

- With `[ui] ligatures` on, coding fonts that draw `>=` or `->` from one-cell glyphs reaching
  into each other's cells have them cut at each cell's edge. Drawing them whole needs a rule for
  the cells a glyph may paint beyond its own, and for the cursor and a change of color inside a
  form ([ADR 0052](adr/0052-glyphs-stay-in-their-cells.md),
  [ADR 0339](adr/0339-ligatures-are-a-setting.md)).

- User-defined secret patterns ([ADR 0028](adr/0028-secrets-handling.md)) need the
  resolved paths kept, or resolving again, so config reload can judge open buffers
  again.
- Tree-sitter grammars beyond Rust, Markdown, TOML, Go, JavaScript, TypeScript and TSX
  ([ADR 0147](adr/0147-highlighting-go-typescript-and-javascript.md)), and HTML, CSS, JSON and
  YAML ([ADR 0157](adr/0157-highlighting-html-css-json-and-yaml.md)), C, C++, Ruby and
  Bash ([ADR 0192](adr/0192-c-c-plus-plus-ruby-and-bash.md)), Emacs Lisp and Lua
  ([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md)), Dart
  ([ADR 0343](adr/0343-dart-and-flutter.md)), Swift ([ADR 0346](adr/0346-swift.md)), Python
  ([ADR 0347](adr/0347-python.md)), Java ([ADR 0356](adr/0356-java.md)), Kotlin ([ADR 0359](adr/0359-kotlin.md)), OCaml ([ADR 0378](adr/0378-ocaml.md)), XML ([ADR 0362](adr/0362-xml.md)), and Dockerfiles, Makefiles and Justfiles
  ([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)): LaTeX has a mode and no grammar, and
  keeps the line before's indentation.
- Indentation rules for Emacs Lisp and Lua (ADR 0228, step 8): both keep the line before's
  indentation for now, two spaces a level. Lisp's would follow Emacs's `lisp-indent-function`
  and the forms' `indent` declarations.
- Motion by expressions inside a C `#define`'s value (ADR 0192, step 2a): both grammars read
  the value as one token, which the highlights leave plain, so once a C or C++ buffer is
  highlighted a bracket in a string, a character or a `//` comment there counts as code
  (`#define LP '('`), where step 1's lexing of the line had it right. A fix would lex the plain
  runs of a directive's value with C's table.
- SQL's colours read a `FROM`'s list by its words alone ([ADR 0348](adr/0348-sql.md), step 3): a
  table after a `,` stays plain once a join, a subquery or a function came before it
  (`FROM a JOIN b ON a.x = b.x, c`), and in `x IS DISTINCT FROM b, c` both names have a table's
  colour. A fix would keep whether a query's `FROM` is open through brackets and joins.
- After ADR 0192 and ADR 0215's indentation rules for Ruby, C, C++ and Bash: range
  formatting; Ruby's `def … end` as one sexp; a configured table of file
  names to modes, for a C header.
- After ADR 0164's indentation: rules for LaTeX; `style` attributes and Markdown's raw
  HTML as CSS and HTML; the layouts Prettier writes that the rules do not know (a long condition
  broken inside `if (`, a JSX attribute on the tag's line with the rest under it); a `/` after
  `)` that starts a regular expression; a TSX generic written `<T>` rather than `<T,>`
  ([ADR 0164](adr/0164-indenting-the-web-languages-and-go.md)).
- After window splits ([ADR 0112](adr/0112-window-splits.md)):
  - `C-x 4`: `switch-to-buffer-other-window`, `find-file-other-window` and
    `kill-buffer-and-window`, with rules for where a buffer is shown, as Emacs's
    `display-buffer`, each taking up ADR 0245's record so that `q` deletes the windows they
    make, through `Editor::display_buffer`
    ([ADR 0245](adr/0245-q-deletes-a-window-made-for-display.md),
    [ADR 0247](adr/0247-help-in-another-window.md));
  - after ADR 0247's help in another window: `C-h e` in another window (`describe-bindings`
    and `describe-mode` came with
    [ADR 0284](adr/0284-describe-bindings-and-describe-mode-from-the-live-keymaps.md), and
    `describe-function`, `where-is` and `apropos-command` with
    [ADR 0290](adr/0290-describe-function-where-is-and-apropos-command.md)); `RET` on an
    `*Apropos*` row to describe it, and a command's source location in `describe-function`;
  - repeating `C-x o` and the resize keys with their last key alone, as Emacs's `repeat-mode`;
  - drags on dividers and modelines, with mouse focus (with cards, on the gaps between windows,
    [ADR 0298](adr/0298-panes-as-cards.md), and on headers,
    [ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md)) (a click selects a window since ADR 0120's
    step 4b-2);
  - after ADR 0269's drag: scrolling while a drag goes past a window's edge, Shift-click,
    double and triple clicks, a click that acts on a list's row, and selecting a description's
    text with the mouse;
  - one shaped-row cache per buffer shared by its windows, if measuring a buffer shown twice
    says it is needed.
- Fuzzing targets and how long they run. The `SumTree`, the rope, the
  display model under random edits, and the streaming decoder and load
  builder (property-tested since M1-6) are the first candidates.
- URL-opening policy outside terminals: which schemes, and what confirmation.
  Terminals have theirs ([ADR 0120](adr/0120-the-terminal.md)).

## M4

- Check on the current Claude Code CLI, before the step that relies on each
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)): that hooks given with `--settings` merge
  with the person's own, that `--append-system-prompt` applies to interactive sessions, and that
  auto memory is shared by a repository's worktrees. Step 1's run of the CLI settled the rest:
  the `oso` server given with `--mcp-config` is the one started, `claude` is its parent, and both
  `claude`'s environment and the server's `env` reach it. That the registry entry's `sessionId`
  and `name` are the ones oso passed is checked only with a fake `claude` in the end-to-end flows
  (ADR 0121, "Step 1, as built").
- A review in restricted projects, read in-process with `gix` once ADR 0011's check that it skips
  config commands is done ([ADR 0122](adr/0122-agent-review.md)).
- Agent identity in a review: `Author::Agent` names no session yet, so "its own" comments are any
  agent's. Settle it with the agent tools (ADR 0122 step 7): since ADR 0121's step 1, a hosted
  session's bridge connection knows its session ([ADR 0122](adr/0122-agent-review.md)).
- Whether to add native permission dialogs (PermissionRequest hook), a
  read-only transcript viewer, or `claude -p` one-shot features later.
- libghostty-vt's Kitty images through its Wuffs decoder or a pure-Rust one in oso: step 12
  ([ADR 0120](adr/0120-the-terminal.md), step 1 as built).
- Shipping the licence notices of libghostty-vt and what it bundles beside oso's binary, with
  the two texts its tarballs leave out (simdutf's, uucode's Unicode-3.0), when oso is packaged
  ([`crates/oso-term/third-party.md`](../../crates/oso-term/third-party.md)). The same for the
  themes' palettes and the icons
  ([`crates/oso-render/third-party.md`](../../crates/oso-render/third-party.md)).
- Reusing a terminal's shaped rows by what they hold, so that a scroll shapes only the rows
  that came, and a path that places a simple cell's glyph without shaping, for a large
  terminal printing without pause ([ADR 0120](adr/0120-the-terminal.md), step 4a as built).
- A terminal's copy drops a background on trailing spaces that stops short of the row's end,
  with the spaces; only one that reaches the row's end is drawn
  ([ADR 0268](adr/0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md), step 2
  as built). Whether to keep such a run's cells without adding spaces to the text.
- If oso is published with the Claude Code integration, check Anthropic's
  terms for third-party clients that launch the user's own `claude`.
- Verify that `gix` can be forced to skip `core.fsmonitor`, filters,
  textconv and external diff drivers.
- Passphrase/credential prompts via `GIT_ASKPASS`: keep the input out of
  history, the kill ring and macros.
- Replying to or resolving pull request review threads
  ([ADR 0127](adr/0127-source-control-and-github.md)). Conflicts in a file are resolved in
  smerge-mode ([ADR 0335](adr/0335-conflict-markers-shown-and-resolved-in-place.md)).
- Check on the current Claude Code CLI before ADR 0128 step 1: how long an MCP tool call may
  block, and how its agent teams place teammates
  ([ADR 0128](adr/0128-orchestration-and-automations.md)). That a `SendMessage` starts a turn in
  an idle session is settled (ADR 0200), and oso now wakes an orchestrator itself
  ([ADR 0302](adr/0302-a-workers-turn-end-wakes-its-orchestrator.md)).
- Check before ADR 0126 step 3 that a `statusLine` given with `--settings` overrides the person's
  own for that session only ([ADR 0126](adr/0126-sessions-and-worktrees-in-depth.md)).
- After ADR 0121 step 6 lands, rename the hosted session's table entry,
  `sessions::hosted::Hosted`, which shares its name with a terminal's `terminal::hosted::Hosted`
  (for example `sessions::table::Session`), move `SessionKey` out of the worker, and call the
  directory `App::new` takes the state directory. Renaming earlier would churn steps 3 to 6,
  which build on step 1 ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), step 1 as built).
- Check on the current Claude Code CLI before ADR 0151 step 2: that a registry entry's `status`
  turns `idle` when a turn ends, and that `SIGTERM` after an idle turn leaves the transcript
  whole. Step 1's flows use a fake `claude`
  ([ADR 0151](adr/0151-moving-a-session-into-a-space.md)).
- Dictation goes through TypeWhisper ([ADR 0175](adr/0175-dictation-through-typewhisper.md),
  which supersedes 0129): its four steps are built. A disabled entry of TypeWhisper's
  dictionary, which its API does not list, is written over when oso promotes its word: only a
  change of TypeWhisper's API would show it.
- What the third probe of Remote Control ([ADR 0181](adr/0181-remote-control-of-native-sessions.md))
  left unmeasured on 2026-11-24: a message during a turn, the modes the phone offers and one set
  there, what it shows while a request waits in oso, whether the session stays listed after
  `enabled: false` with `keep_session_on_exit`, coming back over `oso-restart`, and what a fork's
  connection attaches to.
- The stdio route's second probe ([ADR 0195](adr/0195-a-native-sessions-requests-over-its-own-stream.md)),
  to run before its S2 merges: P2, with the author's phone, a request answered there and on oso
  first, questions and plans there, and whether it offers "always allow". P1 ran on 2026-11-29
  (ADR 0195, "P1, as measured").

## Later

- The person's own extension in the agents' pages
  ([ADR 0311](adr/0311-the-persons-own-extension-signed-with-their-key.md), Q5 (b), step O4)
  waits for experiment E1: whether an agent's context is an off-the-record profile, whether a
  supported means lets one extension alone into it (never a forged `Secure Preferences` MAC),
  and whether split mode gives each context an instance of its own, with its storage in
  memory. If E1 does not hold, the author is asked again.
- The UI polish ADRs' loose ends:
  - a page is not rounded while it is a native view
    ([ADR 0298](adr/0298-panes-as-cards.md)); ADR 0206's options B or C would change that;
  - two Lucide SVGs to add, each after the author's yes: `circle-x` for errors
    ([ADR 0301](adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md)) and a lock for
    read-only buffers ([ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md));
  - whether toasts become the default, once the author has tried them (ADR 0301).
- A log the person can find for an oso started from the Dock or Finder, whose standard error is
  `/dev/null`: `log::warn!` and `log::error!` lines are lost there, as were an `oso-restart`'s
  slow exit and its given-up terminals ([ADR 0296](adr/0296-a-restart-waits-for-the-oso-before-to-end.md)
  records that exit's steps only). Decide where such a log goes (a file in the state directory,
  macOS's unified log), its size and rotation, and what the log gate keeps out of it
  ([ADR 0078](adr/0078-load-times-and-log-lines-around-a-secret-buffer.md)).
- The picture flows' tolerance (`PICTURE_LEVELS` in `crates/oso/tests/e2e/png.rs`, 8 levels)
  was measured only on macOS, where a solid picture is drawn exact: 0 levels. Measure Linux's
  lavapipe from a CI run with `Png::stray`, then tighten the tolerance to what both show.
- Since when macOS's WindowServer keeps a Mach port for each process that connected to it
  ([ADR 0049](adr/0049-end-to-end-test-harness.md), "WindowServer's Mach ports, as amended"). On
  macOS 26.7.5 it does so on both Macs, on one of them soon after a restart, but on 2026-12-08, on
  26.7.1, 30 starts of oso on the author's Mac left almost nothing. After each macOS update, count
  again: once the fault is gone, `window-server-ports.sh` can go too.
- The nightly CEF job ([ADR 0267](adr/0267-a-nightly-self-built-cef-and-a-one-command-release.md),
  decision 7) runs in the account that also runs agent sessions. The author decided that a
  separate macOS user for the build, run by a LaunchDaemon with `UserName`, comes before a
  self-built CEF has been in dists for 90 days in total. Count from the first dist that took one.
- A self-built CEF ([ADR 0266](adr/0266-shipping-a-cef-we-build-ourselves.md)) is rebuildable
  but not byte-reproducible. Whether a second build, on another Mac, re-checks each one before
  its first dist is left to the author, build by build.
- The browser's history (`browser/history`, ADR 0206, B4a) keeps a query that may hold a token
  (an OAuth `code`, a signed download's `X-Amz-Signature`). `browser/pages` leaves such a query
  out when a parameter is named as a credential
  ([ADR 0253](adr/0253-a-browser-area-for-each-space.md), "Tokens in an address",
  `saved_pages::file::saved_address`). Decide whether the history takes the same rule, and what
  then becomes of the entries it holds already.
- A filter for `*Pages*` and `*Bookmarks*` ([ADR 0253](adr/0253-a-browser-area-for-each-space.md)):
  `C-s` in either is the global isearch over the rows written, and the list puts the cursor back
  on its chosen row after each event, so it chooses nothing. A filter as one types, over every
  row, not only those shown, would make `C-s` find a bookmark among 2,000.
- A review's reject (ADR 0122, step 5) saves the text it put back with `[save]
  trim-whitespace` on, so trailing whitespace the file had is cleaned from the lines it reverted
  and the file is not quite what the review read; `[save] indent` does not run there
  ([ADR 0216](adr/0216-reindent-on-save.md)). Decide whether the reject's save skips the
  cleanup too.
- A directory's identity that a restart keeps on Linux and Windows
  ([ADR 0204](adr/0204-a-directorys-identity-that-a-restart-keeps.md)): Linux's `st_dev` can
  change at boot too (btrfs subvolumes, device-mapper, NVMe order), where `statfs`'s `f_fsid`
  derived from the file system's UUID (ext4, btrfs) and `statx`'s birth time (ext4 reuses
  inodes) could serve; Windows keeps the path alone, where its volume serial number and 128-bit
  file ID (`FileIdInfo`) would need `windows-sys`.
- A pull request's review saved on the main checkout reopens there, its head's commit shown
  read-only ([ADR 0321](adr/0321-a-reviews-source-is-its-root.md), A). Decide whether a review
  moves, with its comments and its saved file, to its head's worktree once one holds the head.
- The review layout's toggle: another ratio, or the slot below the review so that two panes
  side by side get the frame's width; and carrying the trees kept behind a frame's (a space's
  other trees, a zoom, the review layout's tree from before, and the side of the spaces switch
  not in front) across a restart, all together
  ([ADR 0160](adr/0160-the-review-layout.md), [ADR 0194](adr/0194-spaces-on-and-off.md)).
- Search tests that read a result before isearch's worker runs: 16 in `oso-core`'s
  `isearch_regexp_tests`, `isearch_migemo_tests` and `cursors/isearch_tests` assert right after
  `isearch_repeat` or `isearch_mark`, which search a few bytes with a pattern already built, so
  only a thread paused for 3 ms (`KEY_TIME`) fails them. They fail with `KEY_TIME` at 0; the
  dispatcher's search tests do not since they run the worker's jobs first. Finish them the same
  way if one ever flakes.
- Notification banners: on macOS they need an app bundle (and `objc2-user-notifications`), on
  Linux a D-Bus notification client; oso has neither, so a notice is the echo area and, but on
  macOS, the window's urgency for now. Also Desktop's coordinator routing, suggested threads
  and preset space layouts ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)).
- A row's branch in `*Spaces*`, which needs git on a trusted project off the UI thread; and
  finding a session's trusted project without one of its buffers open
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), step 3). [ADR
  0131](adr/0131-an-orca-style-sessions-pane.md) puts the branch on worktree rows from
  `git worktree list` on the git pool, and since [ADR
  0132](adr/0132-a-session-mode-for-hosted-sessions.md) a session's own buffer is in its project,
  so only a session with no buffer still lacks one.
- An option for all East Asian Ambiguous characters to take 2 cells
  ([ADR 0035](adr/0035-sumtree-rope-and-cell-grid.md)), as enclosed numbers and letters do
  ([ADR 0345](adr/0345-enclosed-numbers-and-letters-take-two-cells.md)). It needs the
  `cjk` feature of `unicode-width`.

- Dev control socket and agent channel on Windows: a named pipe restricted to the current
  user ([ADR 0032](adr/0032-control-socket-transport.md),
  [ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)). Needed when agents test or drive oso on
  Windows.
- Linux text-rendering backend: cosmic-text or FreeType + HarfBuzz. Until
  then Linux (and Windows, until DirectWrite) draws no text
  ([ADR 0036](adr/0036-text-system-and-glyph-atlas.md)). Each must keep cells in logical
  order and show no mirrored form
  ([ADR 0066](adr/0066-text-stays-in-logical-order.md)).
- The agent channel's `run`, `open` and browser tools where the agent's program asks the person
  before the call, as opencode does by oso's rules
  ([ADR 0341](adr/0341-agent-drivers-per-session.md)) and Claude Code with no rule that allows the
  tool. The key that allows the call counts as typing, and the channel runs nothing within a second
  of a key. So the call is refused with "try again in a moment", and a new try needs a key again.
  Ten session tools wait that second out
  ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md), "A session tool waits the typing out, as
  amended"); these do not. Decide whether they should, and which of them.
- A right-to-left file in the `just perf` inputs, so its rows are measured
  ([ADR 0066](adr/0066-text-stays-in-logical-order.md)).
- Org beyond [ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md)'s display and
  tangle: editing commands (`M-RET`, list and table editing, TODO cycling; Markdown's table
  aligner takes another style for Org's tables, [ADR 0286](adr/0286-markdown-editing-headings-tables-and-code-blocks.md)), opening a link
  (`C-c C-o`, which would be `Person` and follow `browser_show`'s rules), `:tangle yes` with a
  fixed extension table, `:comments`, and whether `[org] startup-folded` is needed.
- PDF on Linux and Windows: pdfium, a pure-Rust renderer (hayro) or the person's `mutool` or
  `pdftoppm` ([ADR 0231](adr/0231-images-and-pdfs.md)). The image helper's sandboxes there are
  [ADR 0251](adr/0251-the-view-helpers-sandboxes-on-linux-and-windows.md)'s.
- PDF annotations (the author's `h`, `t`, `D`), links (`f`, `F`), selecting text with the mouse,
  and the modeline's marks as images after a screenshot review
  ([ADR 0231](adr/0231-images-and-pdfs.md)).
- OS-level sandboxing of child processes such as language servers.
- `subsecond` hot-patching proof of concept with a plain winit app, or with oso's own
  window layer once winit is gone
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)).
- Generated command reference and the Japanese edition workflow.
- Encodings other than UTF-8 (Shift_JIS, EUC-JP), when they are needed:
  detection, and conversion at the load and save boundary
  ([ADR 0022](adr/0022-text-buffer-and-file-loading.md)).
- `C-m` and `C-[` as `RET` and `ESC` in oso's own keymaps, as Emacs reads them. `C-i`, and all
  three in a terminal, are decided in [ADR 0214](adr/0214-case-commands-and-c-i-as-tab.md).
- Typing during a terminal flood draws at once
  ([ADR 0258](adr/0258-frames-paced-by-the-display.md), as amended), but where every drawable
  is still in use at each refresh, as on the Mac mini at times, keys back off and wait for the
  refresh, about 18 ms at p99 at 60 Hz. Drawing frames that only output asked for late in the
  refresh would leave a drawable free for a key; it needs a prediction of the frame's cost.
  On Windows and Linux the frame clock is not in phase with the display, and present feedback
  (DXGI's waitable object, Vulkan's present wait) would replace it once wgpu exposes one.
- A render thread is deferred ([ADR 0258](adr/0258-frames-paced-by-the-display.md)).
  Measure again once pacing has landed, and reconsider it if ordinary editing still goes over
  the frame budget, or input still stalls 16 ms or more, on the display oso is used on: at
  100 Hz, a budget of 10 ms, not a 120 Hz panel's 8.3 ms.
- A frame clock in phase ([ADR 0258](adr/0258-frames-paced-by-the-display.md)): the clock
  opens a full interval after each present, where a display opens at its next refresh, half
  an interval later on average. A first screen drawn in stages waits that long for each
  stage where no display queues behind, as on Linux CI (`open_first_screen_ms` 7.2 to
  21.8 ms, the review's first screens alike), and its gate's floor was widened by one
  interval for it. Opening at the next tick of a clock of fixed phase would halve the wait;
  it needs measuring with the key rule, on the runners and on a display.
- Perf to the screen: the benchmarks stop at the present, so a wait the gate of
  [ADR 0258](adr/0258-frames-paced-by-the-display.md) moves out of the drawable queue shows
  as latency, and one in the queue does not. `MTLDrawable`'s `presentedTime` gives when a
  frame reached the screen; wgpu does not expose the drawable, so it needs a `wgpu-hal`
  patch in `patches/`, as [ADR 0157](adr/0157-highlighting-html-css-json-and-yaml.md) keeps
  others. Measured once by hand, `C-x C-f`'s key-to-screen p99 was the same with and without
  the gate (41.7 and 42.3 ms at 60 Hz) while its key-to-present p99 doubled.
- Whether an agent may read what a run of a project's builds or tests wrote, or how its tests did
  ([ADR 0361](adr/0361-running-builds-and-tests.md)). Until then the output and the failures are withheld, as a command may print
  a token. The author put it off on 2026-12-26, for a question of its own over all languages. Needed when an agent should act on a run that
  the person started.
- An agent's picture of a buffer no window shows is decided for buffers of text
  ([ADR 0263](adr/0263-a-picture-of-a-buffer-no-window-shows.md)). Left open: a terminal at
  its own size, pictures and PDF pages, a file loaded for a picture, the worker highlighting a
  peek's rows first, and a renderer without a surface for headless tests.
- Modelines in an agent's picture ([ADR 0259](adr/0259-a-picture-of-osos-window-for-agents.md)):
  painted over. The segments an agent may read are decided for `screen`'s text
  ([ADR 0294](adr/0294-the-screen-as-text-for-agents.md), `sight::modeline`); drawing those
  alone in a picture would need each segment's cells, which the modeline's spans have.
- `screen` describes no float but prompts, the buffer float and the menu
  ([ADR 0294](adr/0294-the-screen-as-text-for-agents.md)): the completion popup, a description
  at point and the terminal float say nothing, not even that they are there.
