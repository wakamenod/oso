# Architecture

oso is an Emacs-like GUI text editor written in Rust. This document describes
the overall structure. Individual decisions and their rationale live in
[`adr/`](adr/README.md); open topics are tracked in
[`open-questions.md`](open-questions.md).

## Goals, in priority order

1. **Speed.** Opening a file or typing must never stutter. See the budgets in
   [`roadmap.md`](roadmap.md#performance-budgets).
2. **Security.** Opening a file or a repository never executes anything.
   See [`security.md`](security.md).
3. **Extensibility for the developer.** Many commands will be added over time,
   so adding one must be cheap. There is no user scripting
   ([ADR 0001](adr/0001-no-user-scripting.md)).
4. **Fast iteration.** Code changes reach the screen in 2–3 seconds during
   development ([ADR 0002](adr/0002-dev-hot-reload.md)).

The primary user is the author. Others may use oso as-is. Documentation is
kept thorough regardless.

## Platforms

Linux, macOS and Windows are supported by design. macOS is Tier 1 (daily use,
visual QA); Linux and Windows are Tier 2 (CI build and tests). OS-specific code
sits behind traits in `oso-platform`. See [ADR 0003](adr/0003-platform-tiers.md).

## Crate layout

```
crates/
├── oso/            bin, "tip" crate: commands, default keymaps, config,
│                   app glue
├── oso-core/       buffers, selections, display model, command registry,
│                   keymaps; no GPU, #![forbid(unsafe_code)]
├── oso-render/     wgpu pipeline, glyph atlas, marks drawn as images
│                   (ADR 0231)
├── oso-syntax/     tree-sitter, its C grammars and oso's queries; only the
│                   tip crate uses it
├── oso-term/       the terminal: libghostty-vt behind an engine trait, the
│                   escape-sequence policy, a thread per terminal and its
│                   snapshots; the key encoder and search from steps 4 and 5;
│                   only the tip crate uses it (ADR 0120)
├── oso-lsp/        the language server client: framing, bounded JSON,
│                   `file:` URIs, positions, the protocol of a server's
│                   life, each server's threads and every bound; the tip
│                   crate uses it, and oso-dap its framing and JSON
│                   (ADR 0138)
├── oso-dap/        the debug adapter client: the protocol's messages and
│                   their bounds, over oso-lsp's framing and JSON, and a
│                   session's threads and its end; the tip crate uses it
│                   (ADR 0371)
├── oso-browser/    the browser in a pane: CEF's C API, generated for one
│                   API version, loading CEF's framework after its checks,
│                   starting, pumping and ending CEF and its pages,
│                   fetching and verifying new builds, and the helper
│                   processes' life; only the tip crate and the helper
│                   use it, with their `browser` features, on macOS
│                   (ADR 0206)
├── oso-browser-helper/
│                   bin: the executable of the browser's two helper apps
│                   in oso.app; only `main`, which runs oso-browser's
│                   helper, built only with its `browser` feature
├── oso-view/       the view helper's protocol: requests, replies, the
│                   limits both sides check, the channel over a control
│                   stream's pair, and oso's client thread that drives and
│                   kills the helper; used by the tip crate and the helper
│                   (ADR 0231)
├── oso-view-helper/
│                   bin: the view helper, which decodes pictures in the
│                   system's sandbox, out of oso's process; the only crate
│                   with image decoders (ADR 0231)
├── oso-device/     the device helper's protocol: messages, the limits both
│                   sides check, the channel over a control stream's pair,
│                   and oso's side: one live picture a device, which starts
│                   the helper, checks what it says and keeps the newest
│                   frame (ADR 0357)
├── oso-device-helper/
│                   bin, macOS only: the device helper, which gets a
│                   simulator's picture through CoreSimulator, or an
│                   Android emulator's through curl (ADR 0380), out of
│                   oso's process; the only crate that loads a private
│                   framework (ADR 0357)
└── oso-platform/   OS abstractions: the text-system trait and its
                    shaping/rasterizing backends, the window layer,
                    clipboard, filesystem and paths (the home
                    directory among them), process spawning, PTY,
                    random bytes, a thread's CPU time
```

Commands live in the tip crate because it changes most often and rebuilds
fastest. Stable foundations live in library crates. See
[ADR 0004](adr/0004-crate-layout.md).

Files are read with portable `std::fs` calls in the tip crate's
loader ([ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)),
and opened through `oso_platform::file_meta::open_for_reading`, which does
not wait on a special file
([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
What needs `libc` stays in `oso-platform`. Saving uses `std`'s Unix file calls in the tip crate
([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)), and for what a file
holds beyond its mode, and for opening it without waiting,
`oso_platform::file_meta`
([ADR 0065](adr/0065-access-lists-on-private-directories.md),
[ADR 0067](adr/0067-access-lists-and-the-quarantine-flag-in-a-save.md)).

Dependencies point one way: `oso` depends on the libraries, `oso-render`
depends on `oso-core` and `oso-platform`, `oso-syntax` on `oso-core`, and neither of
those two depends on another workspace crate. Only `oso-render` uses wgpu, only
`oso-platform` uses OS bindings, but for the device helper below, and only `oso-syntax` uses tree-sitter
([ADR 0111](adr/0111-tree-sitter-highlighting.md)). From
[ADR 0120](adr/0120-the-terminal.md)'s step 3, `oso-term` depends on `oso-core` and
`oso-platform`, and only the tip crate uses it. It alone links libghostty-vt, which Zig 0.17
builds from the release `crates/oso-term/ghostty-vt.lock` pins, with oso's patch in
`crates/oso-term/patches/` applied and checked: run `just ghostty-vt` once to
fetch and check its tarballs, with Zig 0.17, minisign and `patch` installed. Some grammars,
as tree-sitter-yaml, tree-sitter-ruby, tree-sitter-bash, tree-sitter-lua, tree-sitter-dart,
tree-sitter-swift, tree-sitter-python and tree-sitter-c-sharp, are built from oso's copies in `patches/` through
`[patch.crates-io]`: each the published crate with its scanner changed, each file's SHA-256
listed beside it and checked by `crates/oso/tests/architecture`, and the directory gated as
dependencies are ([ADR 0157](adr/0157-highlighting-html-css-json-and-yaml.md),
[ADR 0192](adr/0192-c-c-plus-plus-ruby-and-bash.md),
[ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md),
[ADR 0343](adr/0343-dart-and-flutter.md), [ADR 0346](adr/0346-swift.md),
[ADR 0347](adr/0347-python.md), [ADR 0390](adr/0390-csharp.md)). All of its `unsafe` is in
`engine/ghostty`'s `ffi` and `raw`. `oso-lsp` depends on `oso-core` and `oso-platform`, and only the
tip crate and `oso-dap` use it ([ADR 0138](adr/0138-language-servers.md)): `app/servers.rs` starts one
server per project root and entry, and the fake server the tests run against is a binary of
dev builds only. `oso-dap` depends on `oso-core`, on `oso-platform` for the adapter's process and the socket of one that connects to oso, and on `oso-lsp` for its framing and its reading of
JSON, and only the tip crate uses it ([ADR 0371](adr/0371-a-debugger.md)): `app/debug.rs` starts one session per project root, two in all. `oso-browser` depends on `oso-platform` only, and only the tip crate and
`oso-browser-helper` use it, each with its `browser` feature, on macOS
([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)). `oso-browser-helper` is the
executable of the helper apps CEF starts, and `OSO_BROWSER=1 just install` and `just dev-bundle`
put it into `oso.app` with CEF's framework (`packaging/macos/browser-bundle.sh`). `oso-browser`
calls CEF through function pointers that `oso_platform::library` finds with `dlsym`, after
`oso_platform::signature` has checked the framework; it has no `extern` block and links
nothing. `oso-view` depends on `oso-platform` only; the tip crate and `oso-view-helper` use it
([ADR 0231](adr/0231-images-and-pdfs.md)). `oso-view-helper` holds every image decoder (`image`,
`moxcms` for a colour profile, `resvg`, and ImageIO through `oso-platform`'s `view-decoders`
feature, which only it turns on).
`oso-device` depends on `oso-platform` only; the tip crate, on macOS only, and `oso-device-helper`
use it ([ADR 0357](adr/0357-a-device-pane.md)). The helper's `simulator.rs` calls
Objective-C itself, the one place outside `oso-platform` that does: it holds a private framework's
calls, which no other program of oso's is to have. It is built only with the crate's `helper` feature,
and `crates/oso/tests/architecture` lists the bindings it may declare. The helper's `emulator.rs` has no
binding and is built on any Unix ([ADR 0380](adr/0380-an-android-emulator-in-the-device-pane.md)). These rules, and the allowed layers of
modules inside each crate, are listed in
[`guardrails/layers.txt`](../../guardrails/layers.txt) and enforced by
`crates/oso/tests/architecture`
([ADR 0038](adr/0038-architecture-guardrails.md),
[ADR 0039](adr/0039-architecture-guardrail-mechanics.md)).

Only the tip crate uses winit, and in it only `app/shell.rs`: the rest of the app
works on oso's own events, keys and window calls, `oso_platform::window`'s, so that a
window layer of oso's own can replace winit there
([ADR 0070](adr/0070-windowing-and-input-without-winit.md)). On macOS that layer is the
window system since stage 3: `oso_platform::window` runs `NSApplication`'s loop with a view
of its own, in a window with no title bar to see
([ADR 0196](adr/0196-a-macos-window-without-a-title-bar.md)), and `app/native.rs` gives the app the same loop, window and waker over it.
winit is built only for Windows and Linux. The
tip crate owns the window and hands `oso-render` a `wgpu::DisplayAndWindowHandle` and the
size in pixels; the renderer reports back when it needs a redraw instead of calling into
the window.

## Layers

```
OS events (oso_platform::window through app/native.rs on macOS,
           winit through app/shell.rs elsewhere)
   │
   ▼
Input: key translation into oso_core::key::KeyPress
       (Command = Meta, Option = Super on macOS; ADR 0033), IME
   │
   ▼
Keymap lookup: keymap-at-point > minor modes > major mode > global
   │           (the key resolver keeps a pending prefix such as C-x)
   ▼
Command registry: commands are plain functions over host-owned state
   fn(&mut Ctx, Args) -> Result<(), CommandError>
   (run once per command, across all cursors)
   │
   ▼
oso-core state: buffers (rope), per-window selection sets, decoration layers
   │
   ▼
Display model: buffer → tabs → folds and inlay hints → wraps → blocks → display rows
   │
   ▼
oso-render: lay out only visible rows on a monospace cell grid, draw with wgpu
```

### Text core

- **Rope buffer** built on oso's own `SumTree` (`oso_core::sum_tree`), the
  same tree the display model uses. The rope (`oso_core::rope`) holds UTF-8
  chunks of up to 1 KB that end on grapheme cluster boundaries. Offset and
  line conversions take O(log n), byte offsets are the primary coordinate,
  and snapshots are cheap to clone and share with background threads. Text
  is UTF-8; files in Shift_JIS and EUC-JP are turned into it as they are read, and cannot be saved yet. See
  [ADR 0022](adr/0022-text-buffer-and-file-loading.md) and
  [ADR 0035](adr/0035-sumtree-rope-and-cell-grid.md).
- **Buffers and windows** live in `oso_core::editor::Editor`. A buffer
  (`oso_core::buffer`) holds the rope, its display map (which holds the
  invalid bytes), its file information, its loading progress and its undo
  history. A window
  (`oso_core::window`) shows one buffer with its own selection set and
  scroll position. While its buffer wraps (M2-25) it also holds its wrap of
  the buffer, which it drops when it shows another, and its top is an offset
  ([ADR 0100](adr/0100-soft-wrap.md), [ADR 0103](adr/0103-soft-wrap-in-a-window.md)).
  The app runs the wraps' jobs on one thread, as it runs isearch's. A frame holds a tree of
  windows, split side by side or stacked, each with its own selection set, scroll, wrap and places
  over a shared buffer ([ADR 0112](adr/0112-window-splits.md)). See
  [ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md). A pure function,
  `oso_core::frame::layout`, divides the frame into whole cells: each
  window's text area, with a gutter for a language server's signs and line numbers at its
  left, under its header row (above its modeline row under `[ui] window_line = "modeline"`,
  [ADR 0300](adr/0300-a-pane-header-in-place-of-the-modeline.md)), a
  divider column between side by side windows, and the echo area, which a frame under `[ui] messages = "toast"` has none of ([ADR 0057](adr/0057-frame-layout.md), [ADR 0301](adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md), [ADR 0097](adr/0097-visual-aids.md), [ADR 0112](adr/0112-window-splits.md)).
  The browser area's windows are stacked at the frame's right, outside the tree as the side
  window is at its left, a share of the frame's columns wide, and show page buffers only
  (`editor/windows/area.rs`, [ADR 0234](adr/0234-a-browser-area-at-the-frames-right.md)).
- **Selections** are per window and support multiple cursors
  (`oso_core::selection::SelectionSet`). Each selection has a cursor, a
  goal column for vertical motion and its own mark. The set says whether the
  regions show, for all of them, and keeps the primary's mark ring. See
  [ADR 0007](adr/0007-multi-cursor.md) and [ADR 0071](adr/0071-mark-and-region.md).
  Every window's cursors follow an edit of the buffer it shows, and those in the
  chunks the edit rebuilt are clipped to display clusters (`display-model.md`). In the selected window a cursor at an insertion ends after
  it; in others it stays before, as an Emacs marker. In a native session's transcript a cursor
  at the end stays there in every window, and the view goes with it (ADR 0165). Marks follow as markers in
  every window, and an edit hides the regions.
- **Edits** go through `Editor::apply_edits`, but for an internal buffer's, which have no undo
  ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)), and a recovered emergency copy's whole text
  (`Editor::replace_text_from`, [ADR 0064](adr/0064-recovering-an-emergency-copy.md)): one replacement per cursor, for
  one buffer, applied in descending offset order. Overlapping ranges become
  their union. The rope, display map, undo record, revision and every window's
  cursors change together: the work is done on clones, O(1) to make, and
  committed by moves that cannot panic, so a panic caught at the command boundary
  leaves nothing half applied. Read-only buffers refuse edits. See
  [ADR 0053](adr/0053-edit-core.md).
- **Motion and scrolling** are pure functions in `oso_core::motion`,
  `oso_core::word` and `oso_core::window`. Motion steps over display clusters, and what a
  command reads is limited by a `WalkBudget`, which several cursors share
  ([ADR 0058](adr/0058-word-motion-prefix-argument-and-secret-positions.md),
  [ADR 0101](adr/0101-word-checks-by-offset-and-reading-shared-by-cursors.md)). After every
  command the dispatcher scrolls the window by the fewest rows and columns
  that show the cursor (`scroll-conservatively` 101). A jump to a place
  follows first with `Editor::follow_jump`, which centers a place out of view
  or in a buffer newly shown
  ([ADR 0317](adr/0317-a-jump-centers-a-place-out-of-view.md)). `C-v`, `M-v`
  and the mouse wheel set the window's top row with `Window::set_top`, the one
  place that moves cursors left behind into view. `Editor::restore_positions`
  puts back cursors and a view saved together and then follows the cursor.
  The top is an offset, which follows edits as a marker; scrolling counts view
  rows, which are logical lines unless the buffer wraps, while motion stays on
  logical lines ([ADR 0100](adr/0100-soft-wrap.md),
  [ADR 0103](adr/0103-soft-wrap-in-a-window.md)). A
  selected window that gets taller also pulls its top row back by at most the rows
  it gained, to fill empty rows below the last one, so one that was short at the
  end of a buffer shows its text again. `Editor::scroll_view_sideways`, for the wheel,
  moves the view and leaves the cursor, even out of view, until the next command in
  that window or one that moves it; `Editor::scroll_view` leaves it too beneath a
  prompt or a composition (ADR 0069, ADR 0072). The wheel scrolls the window under the pointer
  without selecting it (over a terminal it may go to the program instead, ADR 0120): the app turns the pointer's pixel into a cell with
  `FrameLayout::cell_at`, through each window's own grid under cards (ADR 0298), and
  `Editor::wheel_window` into a window
  ([ADR 0112](adr/0112-window-splits.md)). A click finds its window the same way, so
  over a float it gets the tiled window beneath, and selects it; a left press on a text
  buffer's text also moves point to the cell under it, read through the rows the frame draws
  (`Editor::click_point`, [ADR 0183](adr/0183-a-click-moves-point.md)). A left press in the
  gap after a card, or on a divider, finds no window: it drags that window's edge
  (`FrameLayout::gap_at`, `Editor::move_split`, ADR 0298). In a terminal, a drag selects cells, and the release copies their text
  with `Editor::kill_new`, which puts text from outside any buffer in the kill ring as
  `M-w` does ([ADR 0120](adr/0120-the-terminal.md), step 4b-2).
- **Undo** is linear (`oso_core::undo`, [ADR 0030](adr/0030-m2-editing-commands.md)):
  an edit after an undo discards the redo groups. A group holds one command's
  edits across all cursors, and the selected window's cursors before and after.
  The dispatcher opens it before a command and closes it after, and on the panic
  path. Consecutive self-inserts join one group, up to 20. Removed text is kept as
  rope slices, so killing a huge region copies nothing. History is bounded in
  bytes, 64 MiB per buffer, not counting the group last recorded or crossed, which
  always stays. It is not persisted to disk. A batch of more than 4096 splices is
  kept in parts. An undo or a redo crosses a slice a turn on clones and commits each
  step once ([ADR 0119](adr/0119-undoing-large-steps-in-slices.md)): the command runs
  the first slice, `app/slices.rs` the rest, back to back and drawn as the share moves
  on, keys and the wheel wait as for `!` and `C-g` cancels it, and what each commit lets
  go is freed off the UI thread.
- **The kill ring** (`oso_core::kill`, [ADR 0074](adr/0074-the-kill-ring-and-the-clipboard.md))
  is owned by `Editor`. A kill takes one piece per cursor as rope slices, merging ranges
  that overlap, so it copies nothing on the UI thread, and appends to the newest entry
  when the command before also killed. It keeps 120 entries and 64 MiB, and a yank
  inserts at most 16 MiB. An entry killed from a buffer that may hold secrets is secret,
  and yanking it makes the target buffer secret (`Verdict::Yanked`).
- **isearch** (`Editor::isearch`, [ADR 0082](adr/0082-isearch.md)) is a mode of the selected
  window, with its own keymap in place of the others. The matcher (`oso_core::search`, private to
  the crate) runs Knuth–Morris–Pratt over the rope's chunks, or a regexp one line at a time
  (`search/regexp`, [ADR 0116](adr/0116-migemo-and-jumps.md)). A romaji string searches for
  `oso_core::migemo`'s pattern of its kana, a regexp the matcher compiles; `migemo` is pure, on
  the crate's lowest layer, and the editor keeps the last 32 compiled (`editor/migemo.rs`, which
  jumps share). Its `Dictionary` is built from a file's text, one sorted table over the text
  itself, and gives the words of the readings a string's kana start, at most 4096 a pattern,
  which a prompt's components share;
  the editor reads no file, but says when a search wanted a dictionary, and the host's
  `oso-migemo` thread (`app/migemo.rs`) reads the one `[search] migemo-dictionary` names, checked
  as `config.toml` is, and hands the table over, kept for the session. A project's search and
  completion's `%` compile their components' patterns with it themselves
  (`migemo::compile_with_budget`), each keeping a component the input before had. Each key
  searches 256 KiB, and a regexp's 3 ms counted from the key's start, a
  compile on the key included, on the UI thread, and one worker thread of the host's
  (`app/searches.rs`) goes on with a far match, a long line and a regexp too large to compile on
  a key, and counts the matches over an O(1) snapshot, superseded by the next job through a
  generation. A frame searches only the rows in view for the highlights. A search ends when its window shows another
  buffer or a prompt opens.
- **Jumps by label** (`Editor::jump`, `oso_core::jump`,
  [ADR 0116](adr/0116-migemo-and-jumps.md)) are a mode of the selected window too, with their own
  keymap. A key finds the candidates in every tiled window's rows in view, within 256 KiB a window
  and 1 MiB a jump, its matches within a key's 3 ms, nearest the window's primary cursor first, and labels them with avy's tree; a
  frame draws only those found. The tip crate runs the timer that shows the labels
  (`app/jumps.rs`). An action's key at the labels acts on the target instead
  (`editor/jump/actions.rs`), through the kill ring's own kill and yank, so its kills reach the
  clipboard as any kill does.
- **The clipboard** (`oso_platform::clipboard`) runs on two threads of its own: one owns
  the system's clipboard, and one answers each read within 500 ms. The host hands it what
  a command killed, joined there with line breaks, and `yank` waits for its read through
  the dispatcher, which holds the keys that come meanwhile. oso reads it only on a yank,
  and reads an image only for `session-yank-image`, whose bytes the same worker copies and
  `sessions::images` keeps in a private file under the cache
  ([ADR 0142](adr/0142-attaching-the-clipboard-s-image-to-a-session.md)).
  macOS uses `NSPasteboard`; Linux and Windows have none until their window layers.
- **Dictation** (`dictation`, [ADR 0175](adr/0175-dictation-through-typewhisper.md)) asks
  TypeWhisper, on the person's Mac, for the text of their speech over its loopback API,
  through curl (`loopback`, shared with enghi, [ADR 0191](adr/0191-local-tools-and-services.md))
  on a dictation's thread (`dictation::state`), with the port and token from its
  discovery file (`dictation::discovery`). `dictation-toggle` (`s-d`) asks the host through
  the editor; `app/dictation.rs` takes the place at the start (the editor's
  `dictation_target`), shows `● REC` then `…` in the modeline, and types the text there in one
  undo step, or keeps it in the kill ring. The text typed is a provisional span, kept by the
  editor and drawn in its own face, until `app/dictation/fix.rs` has the person's `claude -p`
  fix it (`dictation::fix`, through `sessions::oneshot` as a space's naming is) and makes the
  fixes inside the span, in one more undo step; `C-u s-d` types it plain. Once settled, the
  span stays, undrawn, and `app/dictation/learning.rs` watches the person's own commands that
  change it, a few minutes at most; what a fix and the person's rewrites taught goes to the
  learning record (`dictation::learning`) on a thread of its own, and each later fix is given
  it as history. The same thread adds what was learned often enough to TypeWhisper's dictionary
  and takes back only what oso added (`dictation::dictionary`, `app/dictation/promoting.rs`); `dictation-learning-log` shows the log of it
  (`app/dictation/log_view.rs`). While the text is due, the dispatcher holds an `M-v`
  (`dispatch/paste_guard.rs`) and drops it when the clipboard's types-only look finds
  TypeWhisper's marker, as TypeWhisper pastes the same text itself with Command-V.
- **jejeje** (`app/jejeje.rs`, [ADR 0191](adr/0191-local-tools-and-services.md), step 3)
  drives `je`, the person's competitive programming CLI. Its thread, `oso-jejeje`, looks for
  `je` (`app/jejeje/je.rs`) at start and at each new look at `config.toml`, and the host hides
  `jejeje-*` and the `C-c j` menu until one is found (the editor's hidden names). The commands
  (`commands/jejeje.rs`) ask the host through the editor's `JejejeRequest`; the thread runs
  `je`, bounded, reads `.je-meta.json` from the buffer's directory up (`app/jejeje/meta.rs`),
  and opens only a judge's `https` page. `[jejeje]` is `config/jejeje.rs`. `jejeje-test` and
  `jejeje-info` (J2) show their output in `*jejeje*` (`Mode::Jejeje`, whose `t` tests again)
  in a buffer float ([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)),
  written at its end only with `Editor::append_internal_text` (`app/jejeje/float.rs`): the
  thread plans the run (`plan.rs`), runs the compile and `je test` (`testing.rs`), streams
  their output in whole lines and ends each run with its process group (`stream.rs`), and
  cleans, paints and sums up the lines (`results.rs`). `jejeje-prepare` (J3) lists a judge's
  contests and runs `je prepare` on the thread (`prepare.rs`); the host opens the contest's
  prompt as the judge is read, with `open_host_prompt` and `await_rows`, and fills it with
  `give_rows` once they are listed, or lets it take any text (`preparing.rs`).
  `jejeje-submit` ([ADR 0227](adr/0227-filling-a-judges-submit-page.md)) takes the buffer's
  text (`submitting.rs`), finds the AtCoder task's submit page on the thread (`submit.rs`), and
  hands both to the browser (`app/browser/submit.rs`), which reads the page's languages in a
  world of oso's, asks for one, and fills the form with `oso-browser`'s `judge.js` in the
  page's main world.
- **The list of a file's previews** (`app/previews.rs`, [ADR 0360](adr/0360-previews-beside-the-code.md)) is brought up
  to date after each event, while a window shows it, from the definitions the editor has. `previews/choice.rs` says which
  one is chosen as the code changes, and `previews/lines.rs` lays the rows out.
  The chosen one's picture is a block below the rows, fitted before a frame as an inline image is
  (`previews/shown.rs`) and decoded by the view helper. `previews/picture.rs` keeps the old picture until the new one is
  decoded. `previews/draws.rs` says when one is drawn, on the UI thread: by the person's acts alone, which is why the list
  is looked at again after the agent channel's turn. `previews/asks.rs` asks before a project's first drawing. `previews/compose.rs` is the one place that starts `android`, on
  `oso-preview-draw`; `previews/names.rs` names the function and tells its pictures apart, `previews/answer.rs` reads the
  answer, and `previews/waiting.rs` ends Gradle and the renderer, on `oso-preview-end`. The files are in a directory of
  this process's (`previews/pictures.rs` over `app/process_dir.rs`, which a device's stills use too).
  For SwiftUI, `previews/scheme.rs` finds the schemes on `oso-preview-look`, and `previews/swift.rs` draws on
  `oso-preview-draw`: `copies.rs` and `copy.rs` write the changed copies, `build.rs` is the one place that starts Apple's
  tools and the app's copy, with `family.rs` to end all they started, and `drawing.rs` makes that copy. `shelf.rs` keeps
  the build folders, and `oso-preview-sweep` removes old ones 30 s after oso's start.
- **Runs of builds and tests** (`app/runs.rs`, [ADR 0361](adr/0361-running-builds-and-tests.md)) are `M-&`'s commands with a
  reader: `shell_command/run.rs` starts, reads and stops each on `oso-shell`, and gives its text to `runs/read.rs`, whose
  rules find the places it names. The editor (`oso-core`'s `editor/runs.rs`) keeps each root's last run, its places and
  its buffer; `runs/read/trace.rs` tells which places are the calls of one failure. `runs/places.rs` finds a place's file
  on `oso-run-place`, only when it is asked for, `runs/choose.rs` offers several of one name, and `runs/list.rs`
  lists a run's errors in the list of a server's places. `runs/moved.rs` tells where a line is after edits, by the texts
  that `editor/runs/texts.rs` keeps. The commands
  (`commands/runs.rs`) ask the host through the editor's `RunRequest`.
- **Flutter** (`app/flutter.rs`, [ADR 0343](adr/0343-dart-and-flutter.md)) finds the SDK
  (`flutter/find.rs`, with `near.rs` for the file's package and a worktree's main repository) and
  chooses a package's device. `flutter/tool.rs` is the one place that starts the SDK's `flutter`, and
  `pipes.rs` reads what it writes. `flutter/daemon.rs` keeps one `flutter daemon` on `oso-flutter`,
  its protocol read by `wire.rs` and `talk.rs`; `devices.rs` is the prompt on the UI thread, filled
  with `give_rows` as the daemon tells; `kept.rs` keeps the choices in `flutter/projects`, on
  `oso-flutter-kept`. `simulators.rs` joins the simulators of `simctl` to these rows by their
  UDID, and holds the run that waits for one to turn on. `runs/start.rs` settles the arguments (`arguments.rs`) and the device of
  `flutter-run`, and `runs.rs` keeps one app a project root and its log; `runs/on_save.rs` has the person's saves reload it; `run.rs` starts, reads and stops each `flutter run --machine` on a thread of its own,
  `oso-flutter-run`, and `run/heard.rs` turns its lines into text for the log, its errors marked (`run/piece.rs`).
  `places.rs` finds the file a place in the log names, on `oso-flutter-place`. `gets.rs` has `run.rs`
  run `flutter pub get`. `visited.rs` looks for a package on `oso-flutter-package`; until one is found,
  `configuration/hidden.rs` hides the commands and their menu. The commands
  (`commands/flutter.rs`) ask the host through the editor's
  `FlutterRequest`.
- **The device pane** (`app/device.rs` and `app/device/`, [ADR 0357](adr/0357-a-device-pane.md)) is on macOS only. The
  thread `oso-devices` (`worker.rs`) does what `simctl` is asked for (`simctl.rs`, `stills.rs`). The pane goes by the ID
  in `which.rs`, whatever kind of device it is. `shown.rs` decides,
  with no editor or thread in it, when a still is due, when the live picture runs, and what the header and the text say.
  `choose.rs` is the prompt, `asked.rs` lists and turns on simulators for the Flutter commands, `picture.rs` draws, and
  `carried.rs` takes the buffers over a restart. `lending.rs` holds the loans to agents: whom, by `agent/borrowers.rs`
  as for a page, the question, and each end. `asking.rs` is an agent's `device_ask`
  (ADR 0382), from the list to the loan, with its limits and the choice of a device below it. `look.rs` answers an agent's `device_look` (`channel/protocol/device.rs`):
  it finds the loan, and makes the answer on a thread, with the elements fenced by `app/fence.rs`, as a page's text is.
  `act.rs` does an agent's `device_act`: it waits for the person, has the helper look again (`live/kept.rs`), and taps,
  scrolls (`act/scroll.rs`) or presses a button. `act/doing.rs` says which kind of device has which act. The helper itself types a text (`act/typing.rs`), as each key needs a look
  at the focus: `search/typing.rs` in `oso-device-helper`, with `search/keyboard.rs` for the device's keyboard.
  The thread `oso-device-frames` (`live.rs`) owns `oso-device`'s `Lives`: it
  looks for the helper and the Xcode, starts and stops the helpers, and writes each newest frame into a buffer of the
  GPU's (`oso_render::LiveFrames`). The UI thread (`frames.rs`) gets a handle to it, copies no pixel, and asks for a
  frame at every second refresh ([ADR 0258](adr/0258-frames-paced-by-the-display.md)). Each start has a number, its run,
  by which a frame that comes after its device was hidden is known and dropped. A look (`live/looks.rs`) holds the same
  helper, or one of its own while no window shows the device.
- **enghi** (`app/enghi.rs`, [ADR 0191](adr/0191-local-tools-and-services.md), step 4) is the
  client of the person's local wiki and GTD server. `app/enghi/api.rs` holds the calls of the first
  milestone and what an answer is taken to say; `app/enghi/route.rs` the pages oso opens. The
  commands (`commands/enghi.rs`) ask the host through the editor's `EnghiRequest`; its thread,
  `oso-enghi`, makes one call at a time through `loopback` and opens a page through
  `open_loopback_link`. Until `[enghi] url` (`config/enghi.rs`) is read, the host hides
  `enghi-*`, and `C-c n c` is unbound. A capture's tidy (`app/enghi/tidy.rs`) runs the
  person's `claude -p` through `sessions::oneshot` on an `oso-enghi-tidy` thread, in the state
  directory's `enghi-tidy`; its change goes back through `oso-enghi`.
  The task list (`C-c n p`, step 4, E3) is `*enghi*` in a buffer float
  ([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)): the host keeps the
  lists and the chosen rows (`app/enghi/list.rs`), writes only the rows shown
  (`app/enghi/draw.rs`) and carries out each key (`app/enghi/tasks.rs`,
  `app/enghi/task_list.rs`); the thread (`app/enghi/jobs.rs`) brings the lists and makes the
  changes (`app/enghi/fetch.rs`), and lists the list no longer holds go back to it to be freed.
  The keys that ask (E4) walk a chain (`app/enghi/asking.rs`): the host opens each prompt
  through `Dispatcher::read_for_host`, its answer comes back as `enghi-list-answer` or a
  question's `y` as `enghi-list-confirmed`, and once every answer is in the thread makes the
  change, a few calls in order (`app/enghi/changes.rs`). `s` and a project's `m` (E5,
  `app/enghi/asking/dates.rs`) open the date prompt in the same chain, and a question's `n`
  comes back as `enghi-list-declined`.
- **The CEF updater** (`app/browser_update.rs`, [ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md),
  step B7a), with the `browser` feature on Apple silicon only, runs `oso_browser::update::check` on a
  thread of its own, `oso-browser-update`, about once a day unless `[browser] update`
  (`config/browser.rs`) is `"off"`, and when `browser-update-check` (`commands/browser.rs`) asks
  through the editor. The check takes `browser/lock` under the state directory, starts
  `/usr/bin/curl` and `/usr/bin/tar` through `oso-platform::process` with fixed arguments and
  bounds, and keeps a verified build in `browser/cef/<version>/`. A dev install first tries the
  self-built build that the `packaging/cef/self-builds.txt` compiled into it names, when it is
  newer than every CDN build: from the private repository of dists, with the same token, read
  only when there is such a build to fetch and, in the daily check, only in a Developer-ID
  build (`oso_browser::update`'s `self_list` and `self_fetch`,
  [ADR 0271](adr/0271-dev-installs-fetch-the-self-built-cef.md)); then it asks the Chrome Web
  Store for new versions of the extensions `[browser] extensions` lists
  (`app/browser_update/extensions.rs`, `oso_browser::extensions::check`, B5a) and keeps those
  that verify in `browser/extensions/`. In a dist, it then looks for a newer dist
  (`app/browser_update/app.rs`, `oso_browser::update::check_app`,
  [ADR 0212](adr/0212-a-dist-updates-itself.md)), also when `dist-update-check` asks: the token
  from the keychain (`oso_platform::keychain`), the index and the zip from the private repository
  with `/usr/bin/curl`'s configuration on its standard input, the app unpacked and checked
  against this process's team (`oso_platform::signature::{own_team, check_notarized_by_team}`)
  and spctl, and kept waiting in `browser/dist/<N>/`. What a look found goes to the UI thread in
  one message at its end, which says it in `*Messages*`, the dist's answer last; only a dist about
  to be downloaded is sent before. The UI thread holds whether an ask waits for its answer
  (`app/browser_update/asks.rs`), so that a second one starts no second check. A dist's check
  that failed is tried again by itself after three hours (`DistRetry`). B7b's question then
  offers the dist (`app/browser_update/install/offer.rs`), `update::stage_app` moves it to `oso.app.new`, and
  B7b's swap, trial and rollback install it, the note naming it `dist-N`.
  The same thread looks for and fetches a theme's font
  (`app/browser_update/theme_font.rs`, `oso_browser::update`'s `fonts`,
  [ADR 0377](adr/0377-a-themes-font-is-fetched-after-a-yes.md)): the UI thread asks once a run for
  each family, after a theme is picked and once after a start; on `y` the archive comes as a dist
  does, against sums compiled in, and its four fonts go into `~/Library/Fonts`, or none does.
  macOS then tells that the fonts changed (`oso_platform::text::on_fonts_changed`), and
  `App::reload_missing_font` tries the theme's families again.
  Where an install or the start after a rollback would remove a bundle that a process still
  runs from, a session's host of the build before, `update`'s `aside` keeps it in
  `browser/kept/` until none does (`oso_platform::process::running_from`, ADR 0320).
- **CEF itself** (`app/browser.rs`, `app/browser/`, ADR 0206, steps B1d and B2), with the same
  feature: the first page asked for starts `oso-browser-load`, which checks and loads the
  framework of `oso.app` while `oso-browser-extensions` verifies and unpacks the extensions
  afresh (`oso_browser::extensions::prepare`, B5a), leaving out the declarative rulesets they
  do not enable (`extensions::rulesets`, B5c); the UI thread starts CEF in
  `before_waiting`, when no event waits, and B1c's pump gives it time. Pages are made once CEF
  says its context is ready (`Event::ContextReady`). A browser CEF makes itself, as for an
  extension's new window, gets oso's foreign client (`GetDefaultClient`), loads nothing and is
  closed, and what it would have loaded comes as `Event::Opened` (B5b). A page is a buffer of its own (`app/browser/pages.rs`, oso-core's
  `Buffer::is_page`), made by `browser-open`, whose page is a child view over the text of the
  window that shows the buffer, hidden while none does, and closed when the buffer is killed.
  On exit, the pages close and CEF ends in `Handler::exiting`, given time there, at most 1 s;
  an `oso-restart` ends CEF that way too, or, when it swaps a CEF build in, just before the
  swap. No CEF starts while a restart holds. `browser-open` and `browser-go` ask the host for an
  address, which it reads with `Dispatcher::read_for_host` in a prompt that completes over the
  history (`app/browser/address.rs`, B4a); what was typed becomes an address, or a search on
  `[browser] search`'s engine, and loads in a new page or with `Cef::load`. Link hints
  (`app/browser/hints.rs`, B4b) ask the page with `Cef::devtools` for its main frame, an
  isolated world and calls of `oso-browser`'s fixed hint script there, whose answers come as
  `Event::Answered`; while they are up, the dispatcher reads every key with their keymap
  (`Keymaps::hints`) and the page does not have the keyboard. A page's text (`app/browser/text.rs`,
  B4c) is read the same way, built into `*Page: TITLE*` on `oso-page-text`, and its marks open
  links in new pages. A find in a page (`app/browser/find.rs`, "Find in a page") reads its
  string in a prompt opened through `Dispatcher::read_for_host`, on the echo row while the
  page is selected (`Editor::prompt_on_echo_row`, ADR 0315), or under toasts on the page's ask
  line (`Editor::prompt_on_ask_line`, ADR 0323), whose keys are
  `Keymaps::page_find` while `Dispatcher::set_page_find` names it, and gives the strings
  `Editor::page_find` makes of it to `oso-browser`'s fixed find script, in an isolated world
  made the same way. They, an agent's reads and acts, and jejeje's submit (`app/browser/submit.rs`, ADR 0227,
  which also asks for the page's own world's document and fills it there), make the world and
  await its answers through one `world::Calls` (`app/browser/world.rs`): each keeps only its
  own steps. What a page asks (`app/browser/questions.rs` over `questions/state.rs`,
  B4e) is held by `oso-browser` with CEF's callback and asked in a prompt opened through
  `Dispatcher::read_for_host` or `Editor::ask` while the page is selected and oso has the
  keyboard; a file's path is checked on `oso-page-file`, and the answer goes back through
  `Cef::answer_dialog`, `answer_auth` or `choose_files`. A page's new window
  (`app/browser/popups.rs`, B4e-2) is made by CEF in the hidden spare view the app sets aside
  through `Cef::set_popup_parent`; `Event::Popup` gives it to the app, which keeps that view as
  the new page's in a page buffer of its own and sets aside another. The sites for Brave
  (`app/browser/brave.rs`, B4f) are given CEF through `Cef::set_brave_sites` when
  `[browser] brave_sites` changes; `OnBeforeBrowse` and `OnBeforePopup` stop a page going to
  one and send `Event::BraveSite`, and the app opens it in Brave through
  `oso_platform::process::open_in_brave` on `oso-brave`, as it does an address typed at one and
  the page `&` asks for.
  An agent's pages (`app/browser/agent.rs`, B6a) come from the channel's browser methods
  (`channel/protocol/browser.rs`, answered from `app/agent/browser.rs`): page buffers marked as
  the agent's, opened with `Cef::open_agent` in a hidden view, in the agent's own request
  context once CEF says it is ready (`Event::AgentReady`), with `[browser] agent_sites` given
  through `Cef::set_agent_sites`, and the hosts the person let agents open when one asked
  (`agent/start.rs`, kept by `agent/remembered.rs`) through `Cef::set_agent_hosts`; their text and their accessibility tree are read over
  `Cef::devtools`, shaped on `oso-agent-read` and fenced (`agent/fence.rs`, over `app/fence.rs`); its clicks,
  fields, scrolls and pictures (`agent/acting.rs`, B6b) are `oso-browser`'s fixed acts called
  on a node in an isolated world, never input events; and each act is a row of
  `*Browser log*`. A person's page lent to an agent (`agent/lending.rs`, B6c) keeps its
  `Page`, with a `Loan` of a connection and a site; the agent reaches it as its own, and each
  act on it guards it in CEF for a second (`Cef::guard_page`, `Refusal::Guarded`).
  `app/agent/borrowers.rs` says whom it can be lent to, sessions with no connection too, and
  reads which; it knows nothing of pages. The person's pages on the sites
  `[browser] agent_read_sites` lists are read, and pictured, by every connection, unlent (`agent/readable.rs`, ADR 0293): the launch's list applies once the
  person said `y` to it, kept by `agent/remembered.rs` as `browser/read-sites`. The person's
  own extensions (`own.rs`, ADR 0311) are asked about the same way, before CEF starts, which
  waits for the answer; those let in are kept as `browser/own-extensions` and given to
  `extensions::prepare` with the pinned names.
  An agent's `browser_show` (`agent/show.rs`) asks, as `browser_open` does (`agent/start.rs`),
  and opens a page buffer of the person's on `y`, which is no agent's, in the browser area
  (`open_page_in_area`). Every new page of the person's goes there (`App::place_in_area` in
  `app/browser/other.rs`, ADR 0234): a link's, a reply's address, a page's new window, an
  extension's page, `W`'s file page and `browser-open`'s; a judge's pages stay in the tree.
  The area's width, a share of the frame, is remembered in `oso/browser-area`
  (`app/browser/area_file.rs`), read and written on a thread of its own as `oso/theme` is.
  Each side, each space, spaces off and no space (ADR 0253), keeps its own area and width
  (`BrowserArea`, `Editor::swap_area`; `sessions/spaces/areas.rs` keeps the sides out of the
  frame and swaps them as a space switch, `spaces-mode` and a space's close swap the trees),
  and `oso/browser-area` holds a line a side. A restart carries the front side's as `area` in
  the state and the others' as `areas`, each with its side's key (`carry/area.rs`,
  `Editor::area_layout` and `Editor::set_area_layout`). A person's page is owned by sides
  (`Page::owners`, `app/browser/owners.rs`): the side in front when it opens, its opener's for a
  new window; an agent's page by none, listed in its session's space as the list is built. The
  list of pages (`page_list.rs`) shows the front side's, or with `C-u` every page by side; a
  space's close (`App::archive_space`) takes the space from every page's owners and kills the
  pages left with none, and its notices say how many. A restart carries each page's owners as
  `owners` in its entry (`carry/format/page.rs`).
  The person's pages are kept over a quit in `browser/pages` (`app/browser/saved_pages.rs`, the
  file and its thread in `saved_pages/file.rs`): after each event `sync_saved_pages` compares
  each page's stamp (its changes, its owners' hash, whether it shows) with the last pass's, and
  hands the thread the kept pages when one changed, which writes them 1 s after the last, at
  once after a space's close, and within `flush_records`' second at an exit or a restart. At a
  start the read is taken once the spaces are recalled and no restart's state may come, each
  saved page made a page buffer with no browser as a carried page is; a restart's import takes
  its pages instead (`saved_pages_give_way`). A page with no browser is a quiet row in the list.
  The lists' icons (`app/browser/favicons.rs`, ADR 0253, "Icons") are a page's own, else its
  host's or a parent host's from `favicons/hosts.rs`' `HostIcons`, which `SavedPages` owns, as
  `app/browser.rs` has no room: by host, at most 256, the least recently used going first. Each
  icon is measured once when it comes (`favicons/plate.rs`, a histogram of its opaque pixels'
  luminance) and drawn on a plate where most of it would not read on the float's background
  (`oso_render::theme::Source::float_background`); `sync_icons`, after `sync_saved_pages`' pass,
  draws them again when the theme changes, and hands the pages' thread the hosts the saved pages
  and bookmarks name with their icons, which it writes to `browser/icons` in the same passes as
  `browser/pages` and reads with it at a start, giving the cache what it read on a channel of
  its own. A restart carries the icons as the state's `icons` (`favicons/carry.rs`,
  `carry/format/icons.rs`), at 32 pixels a side and at most 512 KiB, the carried pages' hosts
  first.
  A page's Edit menu keys (`M-c`, `C-w`, `M-v`, `M-a`, `M-z`, `M-Z`) are oso's in a field or
  not (`dispatch::page::edit_key`): oso has no Edit menu, which Chromium on macOS runs them
  through, so the page buffer's keymap asks the host, which does them with `Cef::edit` in the
  frame with the page's focus, never on an agent's page.
- **Installing a CEF build** (`app/browser_update/install.rs`, ADR 0206, step B7b): the updater's
  thread, at start and after a check that kept a build, sends what waits (`update::startup`,
  `update::waiting`). The UI thread asks "Install CEF <version> (SHA-256 …) and restart?" through
  `Dispatcher::read_for_host`, one of the two questions that open on their own (ADR 0072 as
  amended, with a page's, below), once
  the window has the keyboard and nothing was typed for 3 s; `app/input.rs` and `app/ime.rs` drop
  what is typed in its first 500 ms and key repeats. `yes` comes back as
  `browser-update-install-answer`, and a thread, `oso-browser-install`, runs `update::stage`:
  the list fetched again, the kept tarball's copy checked against it, the framework taken out of
  the copy, `oso.app` cloned to `oso.app.new` (`file_meta::clone_tree`), signed again with
  `/usr/bin/codesign` as the running install is (`signature::own_signer`) and checked
  (`signature::check_entitlements`); then `oso-restart`. Its thread runs the `Before` step the
  UI gives it (`carry/going/start.rs`), `update::swap_in` (`file_meta::swap`), and undoes it if
  this instance stays. The note `browser/install` follows the build: staged, swapped, trying at
  its first `CefInitialize` (the loader calls `update::Trial`), ok; `update::startup` rolls back
  one left trying, and `browser-rollback` (`update::roll_back`) the person's own.
- **Modified state** compares content ids. Each edit gets a new id, undo and redo
  restore the stored one, and a buffer is modified when its id differs from the
  saved one. So undoing to the saved state is unmodified, and a buffer whose saved
  state left the history stays modified until it is saved.
- **Messages** (`Editor::message`) are written to the log, so they must not quote buffer
  text. The echo area shows the newest until the next key, and `*Messages*`, an internal
  buffer, keeps the newest 1000. The dispatcher marks where a command begins and ends, and
  inside that span a message around a secret buffer reaches only the echo area. `Editor::echo` reaches the
  echo area alone. `Editor::buffers` leaves internal buffers out, so whatever goes through
  a user's work does too ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
  A server's description at point is drawn by the host as a conversation's reply is, and its
  highlights put in with it ([ADR 0138](adr/0138-language-servers.md)). The band behind fenced
  code ([ADR 0351](adr/0351-how-markdown-looks.md)) is drawn from the highlight of a code line's
  break in a reply, and from the ranges the host keeps in a description.

### Command registry

Every command is registered with a name, a docstring, an argument spec, a reach and a
function. The reach says whether the agent channel may run it
([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)). The registry drives `M-x` completion,
`describe-function`, `describe-key`, the control socket's `run-command`, the agent channel and
the generated command reference. Commands never keep global state: the host owns all state and
passes it in. This keeps commands testable, restartable and hot-patchable.
See [ADR 0034](adr/0034-command-registry-and-keymaps.md).

- `oso_core::command`: `Command`, `Registry`, and `Ctx`, which lends a
  command the host's `Editor` and collects its requests to the host
  (redraw, exit). A request that carries data waits on the `Editor`, as a save
  does. `Args` carries the numeric prefix argument, which the dispatcher holds between
  keys ([ADR 0058](adr/0058-word-motion-prefix-argument-and-secret-positions.md)).
- Commands live in the tip crate, one module per feature under
  `crates/oso/src/commands/`, each with a `const` table. `TABLES` in `mod.rs`
  lists the tables. Registering a name twice is an error, and the tests build
  the full registry.
- A command asks for a redraw only when it changed something visible.

A panicking command is caught at the command boundary
(`Registry::execute`). The editor reports the error and keeps running
([ADR 0014](adr/0014-panic-strategy.md)).

### Keymaps

- `oso_core::keymap::Keymap` maps a key press to a command, a menu of `oso_core::menu`
  ([ADR 0117](adr/0117-menus.md)) or a nested prefix keymap. Bindings refer to commands by id, resolved from names
  once, when a keymap is built from a table in Emacs notation
  ([ADR 0033](adr/0033-key-presses-and-notation.md)). Default bindings are
  in `crates/oso/src/bindings/`, with a table for each module of commands.
- A keymap may have a text command, which runs for a key that types a character
  (no Control, Meta or Super) and that it does not bind. The command reads the
  character from `ctx.input()`. Other text goes to the same command through
  `Dispatcher::insert_text`, and an input method's commit through
  `Dispatcher::commit_text`, which keeps it an undo step of its own
  ([ADR 0051](adr/0051-m2-plan-decisions.md), [ADR 0056](adr/0056-typing.md),
  [ADR 0069](adr/0069-macos-input-method.md)).
- The input method is the window layer's, reported through `app/shell.rs` on winit or
  `app/native.rs` on oso's own layer, and handled in `app/ime.rs`
  ([ADR 0070](adr/0070-windowing-and-input-without-winit.md)). oso keeps its own state of
  it, and turns it off where the next key is read as a key or cannot type: a pending
  prefix or prefix argument, a read-only buffer, one that may hold secrets, the list of
  emergency copies and a prompt that takes no Japanese. A prompt that reads text or completes one, and isearch,
  which shows what is composed on its own line, have the window
  choose an ASCII input source while open (`Window::set_ascii_input`, done after the frame), and allow the IME
  once the person chooses a Japanese input mode there, which oso's macOS layer hears from the
  system as `Event::InputSource`; a review comment's draft allows it at once, as a buffer does;
  neither while a buffer that may hold secrets is shown
  ([ADR 0106](adr/0106-the-input-source-turns-japanese-on-in-a-file-name-prompt.md),
  [ADR 0158](adr/0158-japanese-in-prompts-and-review-drafts.md)); `terminal` and the floating
  terminals' keys have it choose one and keep it when they show a shell
  (`Window::choose_ascii_input`, [ADR 0336](adr/0336-a-terminal-opens-with-ascii.md)). The kind of source the person types
  with, oso's own switch apart, is `app/ime/source.rs`'s, for a native session's request
  ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md)). Turning
  off during a composition commits it first, where
  typing goes then, on oso's own layer if it would go in as typed there
  (`Dispatcher::types_text`), and otherwise waits for it to end, as always on winit, which
  cannot commit one ([ADR 0069](adr/0069-macos-input-method.md),
  [ADR 0077](adr/0077-choices-for-the-native-layers-stage-2.md)). The app gives the window
  the cursor's cell when it moves and, during a composition, where it is drawn: its first
  cell, and where each of its characters is (`Editor::preedit_layout`). On oso's own layer
  the view only keeps them, and answers the input method's question about a range with that
  place, so the candidate window follows the segment being converted. While the IME is off
  it gives no input context, so no text service reads it, and Writing Tools are off for it.
  While the IME is on, the app also gives it an excerpt of the cursor's line, at most 2000
  bytes each side of the cursor (`Editor::cursor_excerpt`), from a buffer whose verdict is
  `Ordinary` and not internal, and none in a prompt; again when the buffer, its text or
  verdict, or the cursor changed (`Editor::excerpt_stamp`). The view answers the input
  method's questions about text and ranges in that excerpt's coordinates, with the
  composition at the cursor, and drops the excerpt when the IME goes off.
- `Layers` holds the active keymaps, highest priority first: keymap at
  point, minor modes, major mode, the user's, the selected window's for the jumps it keeps
  ([ADR 0138](adr/0138-language-servers.md)), global. The first keymap that binds the
  whole key sequence, or leaves it undefined, decides. A sequence none binds is read again
  without Shift on its last key ([ADR 0071](adr/0071-mark-and-region.md)), then with a last
  `C-i` as `TAB`, as Emacs reads it ([ADR 0214](adr/0214-case-commands-and-c-i-as-tab.md)). So far the global layer exists, a
  minor mode layer of digits while a prefix argument is typed, another while the layer of
  `C-x TAB` is open, whose arrows shift the region until another key closes it
  ([ADR 0115](adr/0115-indentation.md)), or in its place while a server's description shows at
  point, whose `C-v` and `M-v` scroll it ([ADR 0138](adr/0138-language-servers.md)), a major mode layer in the buffers that show emergency
  copies, in a prompt, in a Markdown buffer (`M-RET`), in a directory listing
  ([ADR 0134](adr/0134-a-directory-editor.md)), in a git status
  ([ADR 0127](adr/0127-source-control-and-github.md)) and in a terminal, whose keymap holds session
  mode's keys too in a terminal that hosts an agent session ([ADR 0132](adr/0132-a-session-mode-for-hosted-sessions.md)), with the user's
  `[keys.session]` as a minor mode layer above it there, the `lsp` minor mode layer in a buffer a
  language server follows (`M-g d`, `M-.`, `M-?`, `C-M-i`, `C-c C-d`, `C-c C-r`, [ADR 0138](adr/0138-language-servers.md)), above it while one is open the layer of `C-x TAB`, the completion popup's or a description's, which any other command closes, and a layer for the user's keys, which
  the configuration file fills ([ADR 0108](adr/0108-the-user-configuration-file.md)). A question's keys
  take the global layer's place, so that no other key reaches a command. While a jump is on, its
  keymap comes before every other but a question's ([ADR 0116](adr/0116-migemo-and-jumps.md)).
- `KeyResolver` keeps the pending prefix between key presses: `C-x` waits,
  `C-x C-c` runs, an unbound sequence is reported and clears the prefix,
  and `C-g` cancels a pending prefix.
- The tip crate's `Dispatcher` wires the resolver to the registry. Keys from
  the window and from the control socket's `send-keys` both go through it.

### Display model

The display model maps buffer positions to screen rows and back, in O(log n),
through a stack of transforms. It supports folding, virtual text, soft wrap
(off by default), block decorations and variable row heights. Today only
the TabMap exists (`oso_core::display_map`): it expands tabs, measures
grapheme clusters on the cell grid and shows invalid bytes as `\xNN`, and
rows are buffer lines. Soft wrap (M2-25) keeps a `DisplayPoint`'s row a
logical line and adds each window's WrapMap, whose view rows are what the
window shows ([ADR 0100](adr/0100-soft-wrap.md)). See
[`display-model.md`](display-model.md),
[ADR 0006](adr/0006-display-model.md) and
[ADR 0035](adr/0035-sumtree-rope-and-cell-grid.md). The M2 screen layout is in
[`ui.md`](ui.md).

### Text rendering

Text shaping and rasterization use OS-native APIs behind the `TextSystem`
trait in `oso-platform`: CoreText on macOS, DirectWrite on Windows later. The
Linux backend is still open. Until a backend exists, Linux and Windows use a
null text system: the cursor is drawn on the grid, and no text. See
[ADR 0005](adr/0005-text-rendering.md) and
[ADR 0036](adr/0036-text-system-and-glyph-atlas.md).

- **The log** is `env_logger`'s on standard error, at the levels `RUST_LOG` sets, nothing by
  default. For `oso.app`, quit it and start it again with
  `open -a oso --env RUST_LOG=… --stderr /path/to/oso.log`: an app launch keeps a name it was
  given over the login shell's ([ADR 0187](adr/0187-oso-starts-as-a-macos-app.md)). `RUST_LOG=warn`
  shows each event the UI thread took 250 ms or more over, with the command it ran
  ([ADR 0279](adr/0279-a-watchdog-for-a-stuck-ui-thread.md)). While a buffer
  that may hold secrets is shown, only warnings and errors are written
  ([ADR 0078](adr/0078-load-times-and-log-lines-around-a-secret-buffer.md)). A line holds no
  buffer text, and no message to a session. One target of its own:
  `RUST_LOG=oso::native_queue=debug` says why a native session's queued message does not go:
  a line each time what holds its queue changes (a turn under way, the process not running, a
  restart under way, a pause, an edit), with the count and the flags `Queue::held` reads, and
  each turn's start and end; `=trace` adds a line for each look, after every event
  (`app/sessions/hosting/native/composer/queue_log.rs`, ADR 0165, part 2a).
- **Fonts** are loaded at the window's scale factor, so sizes are physical
  pixels; a change of the scale, the families, the size, the line height or `[ui] ligatures`
  loads them again
  (`App::sync_font`, [ADR 0324](adr/0324-font-size-line-height-and-zoom.md)): the editor holds the
  size, configured or zoomed to, and the host follows it after each event. Fallback for CJK and
  emoji is the OS's cascade list, for what the primary font lacks. The font is the first
  installed of the families the theme names, unless `[theme] font` is off
  (`Source::fonts`, [ADR 0376](adr/0376-themes-from-free-palettes.md)), then of those `[ui] font`
  names, then SF Mono, then Menlo, each tried alone so that the one used is known, at `[ui] font_size`, 13 pt by default. A family named that is missing,
  or is not monospaced (`TextSystem::monospaced`), is said once (`App::say_font`; of a theme's
  families, only those the person or this oso can get,
  [ADR 0337](adr/0337-the-font-is-a-setting.md)). A family `set-font` chose is tried before
  them, until the setting changes or the next start; its prompt's rows are listed on a thread
  (`app/fonts/listing.rs`, `text::monospaced_families`,
  [ADR 0338](adr/0338-set-font-picks-an-installed-family.md)). Without `[ui] ligatures`, the
  family's fonts are opened with `calt`, `liga`, `clig` and `dlig` off
  (`coretext/ligatures.rs`, [ADR 0339](adr/0339-ligatures-are-a-setting.md)). They always have
  `NWID` on, a font's one-cell forms of symbols it draws two cells wide, but for a few characters
  that have two cells (`coretext/full_forms.rs`, [ADR 0344](adr/0344-the-fonts-one-cell-forms.md)).
- **Shaping** returns glyphs with their cluster's byte offset and pen
  position. `oso-render` places them on the cell grid with the display
  model's cluster widths, so drawing and cursor motion agree: half-width
  clusters take one cell, full-width two, and a column's x is
  `column × cell_width`. Cells are whole pixels. A glyph is placed by its cluster, so
  cells stay in the logical order of the text, and no character is shown as its mirrored
  form ([ADR 0066](adr/0066-text-stays-in-logical-order.md)).
- **Rasterizing** gives coverage bitmaps for text and premultiplied RGBA for
  color emoji. They are cached in a glyph atlas (one texture per format,
  packed in shelves, doubling when full), so a glyph is rasterized once
  while its font is loaded. Box drawing and block elements (U+2500 to U+259F)
  are not the font's: `sprite/cells.rs` draws each as a shape the size of its
  cell, so that lines meet at any row height, and the atlas keeps it as it does
  a glyph.
- **Per frame**, only visible rows are drawn, and of each only the visible
  columns, widened to 64-column steps, are shaped. The rows in view are a
  `window::Screen`, built once a frame, which the renderer, the frame's cells,
  the visual aids, isearch's highlights, the input method's rectangle, the dev
  socket and the text-grid snapshots all read: each a part of a logical line, so
  that soft wrap's view rows and unwrapped lines are drawn alike
  ([ADR 0104](adr/0104-soft-wrap-drawn-in-view-rows.md)). Shaping is cached by
  a row's logical line and the column of it where the row starts. An entry is
  reused without looking at the buffer while the revision holds, its columns
  and its wrap mark are as they were. After a change, the row's shaped columns are read again
  and it is reused if the shaper's input is the same: the text and each
  cluster's column, cells and face. That is what "the bytes it covers and
  its start column" in [ADR 0051](adr/0051-m2-plan-decisions.md) comes to,
  because the rope's bytes alone cannot tell invalid bytes, tab widths or a
  cluster that starts before the first column apart. It replaces the offset
  check in [ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md) too.
  Nothing in an entry is a buffer offset, so an edit leaves the rows below
  it alone wherever they now are in the buffer, and undo, reload and skipped
  frames need no record of what changed. Rows wrapped above the view change no
  row's key. A row's clusters count their columns from its first one, and a row
  with no entry takes the one its place on the screen had for the same line, so
  the rows after a character typed in a wrapped line, which move along it, shape
  nothing again. A row that went to another line, after a line break or a deleted
  line, is shaped again. A row that continues ends with the wrap mark `↩`, a
  piece of its own in `Face::WrapMark` ([ADR 0100](adr/0100-soft-wrap.md)). A
  row the window's edge cuts gets `›` or `‹` in the same face, drawn after its
  glyphs over one cell, and never shaped with it (`scene/cut.rs`, ADR 0104).
  Scrolling reshapes only rows that come into view, and a 10 MB line costs
  one screen. Only glyphs inside the pane become quads. Each pane has its own
  cache, by a `PaneId` that the caller gives it
  ([ADR 0061](adr/0061-panes-clipping-and-layers.md)). Behind them all, a store keeps the
  buffer rows they let go of, evicted, or dropped when the pane shows another buffer or goes,
  by the shaper's whole input, within 16 MiB, so text the screen has shown before is not shaped
  again; a buffer that may hold secrets keeps out of it
  ([ADR 0274](adr/0274-a-store-of-rows-shown-before.md)).
- **Clipping** is done on the CPU. A glyph's quad is cut to its cluster's cells, its
  row with the bands of [ADR 0052](adr/0052-glyphs-stay-in-their-cells.md), and its
  pane, moving the atlas position along with the corner.
- **Colours** come from the current theme, which the app hands the renderer each frame
  ([ADR 0089](adr/0089-built-in-themes-switched-at-run-time.md)). Shaped rows and rasters
  hold none, and the text shader corrects coverage by the foreground's luminance with the
  theme's gamma terms, so a switch shapes and rasterizes nothing again.
- **Text that is no buffer's,** such as a modeline row, comes as `Span`s with a `Face`
  and goes through `display_map::text_clusters`, so its control characters, tabs and
  line breaks are escapes.
- **Pieces:** a row is shaped in pieces wherever the face changes, and at each span, so
  nothing forms across them. A row of one face is one call to the shaper, which may split
  it by direction ([ADR 0066](adr/0066-text-stays-in-logical-order.md)) into at most two
  lines ([ADR 0068](adr/0068-cut-clusters-short-pieces-the-cursor-box-and-lines-by-direction.md)).
- **Escapes** for control characters, invalid bytes and invisible
  characters come from the display model and are shaped as ASCII labels
  in an escape color; the raw characters never reach the shaper
  (security.md, T3). Invisible characters also get a box, as do characters
  past a display cluster's limits
  ([ADR 0054](adr/0054-limits-on-a-display-cluster.md)) and clusters cut past the
  budget of characters, each shaped on its own
  ([ADR 0068](adr/0068-cut-clusters-short-pieces-the-cursor-box-and-lines-by-direction.md)).
  Pieces of up to 64 bytes are kept by their text, so a label or a name is shaped once.
- **New glyphs** are rasterized 64 per frame at least, then more until 5 ms
  after the frame started, and the frame asks for another; uploads are batched
  per run of neighbors on an atlas shelf. See
  [ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md) and
  [ADR 0282](adr/0282-a-time-budget-for-new-glyphs.md).

### GPU rendering

wgpu with one backend per OS: Metal, DX12 and Vulkan. Only that backend is
compiled in, through per-target wgpu features, and there is no GL fallback.

A frame is a list of panes, each with a region of cells, a layer and what it shows
([ADR 0061](adr/0061-panes-clipping-and-layers.md)). One render pass draws the layers
from the back, each with one draw per pipeline, whatever the number of panes and
glyphs:

```
for each layer, back to front:
  rectangles: backgrounds, boxes, cursors, selections,
    lines along a pane's edges                          (shape renderer)
  wavy lines: diagnostics under text                    (shape renderer, one quad a run)
  rounded boxes: a float's panel, field and key chips   (shape renderer, one quad each)
  glyphs from the atlas                                 (text renderer)
```

A layer with no rounded box draws none, so a frame with no float costs nothing more
([ADR 0075](adr/0075-a-float-as-a-panel-attached-to-the-top-edge.md)), and the same goes for
wavy lines, whose pipeline is made the first time a frame has one
([ADR 0138](adr/0138-language-servers.md)).

`scene` builds those ranges with no GPU, and `paint` uploads and records them, for the
window and for a screenshot alike. A frame's instances and vertices are copied out of
staging buffers kept from frame to frame (`wgpu::util::StagingBelt`), recorded in the frame's
encoder before its render pass, so a frame makes no new GPU buffer to upload them. Panes
are built front to back, so the caps on quads
and rectangles and the budget of new glyphs run out behind what is in front. A text pane
holds one rectangle back for its cursor box, so nothing of its own takes its place. A frame is
clipped to pixels on the CPU, so there is no scissor; a rounded box's quad is cut to its
pane there too. Only the background is drawn in the margins and in what is left over of a
cell at the right and bottom, apart from the band that glyphs on the frame's top row keep
above it, and a float's panel, which covers the top margin above it.

The event loop uses `ControlFlow::Wait`. Frames are drawn only on demand:
on input that changes the view, on resize, when the window becomes visible, and when
what the modeline or the echo area says has changed, which the app compares after each
batch of events ([ADR 0063](adr/0063-modeline-echo-area-and-internal-buffers.md)).
The surface presents with `Fifo` and a frame latency of 2, which gives it three
drawables ([ADR 0124](adr/0124-three-drawables.md)). Fifo is always
supported and never tears, and on-demand drawing means it costs nothing while
idle.

Frames are paced by the display ([ADR 0258](adr/0258-frames-paced-by-the-display.md)).
A frame is drawn at once when none was presented since the display's last refresh;
otherwise the request waits, and everything asked for meanwhile goes into one frame drawn
at the next refresh, from the state then. At most one frame waits to be shown, so acquiring
a drawable does not wait, and the UI thread handles input between refreshes. A key's
frame does not wait behind a frame that was not a key's (a worker's result, a load, a
terminal's output): it is drawn at once and takes the next refresh's turn (on the frame
clock, the interval starts again from it), unless one so drawn lately waited for its
drawable. A frame whose acquire waited a quarter of a refresh or more shows one queued past its refresh, and the
gate waits one refresh more, which drains it
([ADR 0262](adr/0262-a-frame-queued-past-its-refresh-is-drained.md)). `FrameGate` in
`oso-platform` holds the rule for both window layers; the app tells its window when a frame
was presented, when typing asked for one, and when the surface was configured again, which
opens the gate. A frame that only moves a float or a toast on (ADR 0299) is asked for apart, with
`Window::motion_frame`, and drawn at every second refresh; any other frame is drawn when it would
be without it, and shows the motion as far as it is by then. The
refresh comes from a `CADisplayLink` on macOS 14 and later, and elsewhere from a frame
clock, a timer at the display's refresh rate, run only while a frame is owed. If no refresh
comes within two intervals of a present, the gate opens anyway. A frame acquires its
drawable first and is built after, so a frame the surface cannot take is never built. Live
resize steps are drawn at once, outside the gate ([ADR 0086](adr/0086-frames-during-a-live-resize.md)). The
third drawable is headroom for a frame whose GPU work runs past the refresh. The adapter is
requested with low power preference, which keeps dual-GPU machines on the
integrated GPU.

The surface is opaque, except while the window is unfocused with `[ui] unfocused_translucency`
above 0 ([ADR 0257](adr/0257-a-translucent-background-while-unfocused.md)). Then the app makes
the window not opaque with a clear background, the surface is configured again in a mode that is
not opaque, and the frame is cleared with the `Face::Text` background premultiplied at the
alpha, so only the background shows what is behind. Every glyph's colour is mixed toward its
paper in sRGB by a dimming that follows the alpha, through the text shader's uniforms
([ADR 0260](adr/0260-text-dims-while-unfocused.md)). Focus makes all three opaque again, and the text
undimmed, before the next frame. A screenshot always clears at alpha 1 and dims nothing, unless
it asks for the frame as presented.

A tiled window not in use is dimmed by its panes' `Pane::dim`, `[ui] inactive_dim`
([ADR 0298](adr/0298-panes-as-cards.md)). The scene mixes a coverage glyph's colour toward its
paper as the shader mixes the unfocused dim, so the two add up as `1 - (1 - D)(1 - u)`; a
colour glyph carries its dim in its instance's `kind` for the shader, and a picture in its own
dim. Each face goes no further than its theme's cap, which keeps it one contrast tier under its
floor on its background and the fills text is read on. Each card's edge is a pane of its own,
`PaneContent::Edge`, in `Layer::EDGE` between the tiled windows and the floats: one rounded
outline with no fill, drawn by the rounded-box pipeline (ADR 0075) as a float's panel is.

Surface errors are mapped to typed recovery actions: an outdated surface is
reconfigured, a lost one is recreated, a timeout retries the frame, and an
occluded window skips it until it is visible again: the renderer says the frame is owed, and
oso's own macOS window layer looks at the window again every 150 ms until it shows, so the
frame does not wait for a notice that may never come
([ADR 0070](adr/0070-windowing-and-input-without-winit.md)). At most three failed frames
in a row are retried, so a surface that does not recover cannot spin the event
loop. Render errors are logged and are never fatal.

### Views and buffers

| Buffer kind | Backing | Examples |
|---|---|---|
| File | rope loaded from disk | source files, notes |
| Generated | rope produced by a mode, read-only by default | git status ([ADR 0127](adr/0127-source-control-and-github.md)), directory listings ([ADR 0134](adr/0134-a-directory-editor.md)), compile output, help |
| Internal | rope the editor keeps for itself, not the user's work | `*Messages*`, `*Emergency Copies*` and a copy being looked at |
| Terminal | `oso-term` cell grid, owned by the terminal's thread | shells, project terminals, the floating terminal, compile output |

A window shows a view. A text view renders a buffer through the display model.
A docked window (`editor/sessions/docks.rs`, `frame/docks.rs`) is a window the
split tree does not hold, laid out inside the tiled window that shows its host
buffer, from that window's bottom rows: a native session's to-do strip, card or
request's line, and composer
([ADR 0170](adr/0170-docked-windows-under-a-sessions-transcript.md), ADR 0182), the card and the
line on a face of their own. A call's questions are answered in a buffer float over that
window instead (ADR 0310). A session's footer (`FrameLayout::footer`), inside its composer's float or
under its docks while the float is hidden, is no window: the host draws it
(`app/draw/tiled/composer/said.rs`, `footer.rs`). So is the row above it that says what goes with a
draft (`FrameLayout::attached`,
[ADR 0373](adr/0373-references-in-a-composers-message.md)).
A terminal view renders a cell grid that the terminal's thread publishes as
snapshots, at most one in flight, so the UI thread never parses, searches or
touches the PTY. `C-s` searches the screen and scrollback on that thread, and
copy mode (`C-c C-j`) freezes them into a read-only buffer for every other
text command. The PTY is `oso-platform::process::pty`, spawned through the
process module's rules ([ADR 0015](adr/0015-terminal.md),
[ADR 0120](adr/0120-the-terminal.md)).

The minibuffer is a buffer shown in a floating window, and editing
commands work inside it unchanged. See [ADR 0008](adr/0008-floating-ui.md). The completion popup
at point is no buffer: it is the editor's state of a server's items, drawn as a float under or
over the cursor's row, and typing goes on into the buffer beneath
([ADR 0138](adr/0138-language-servers.md), step 9). A language server's description at point is
a buffer in a float with no window, which `C-v` and `M-v` scroll and any other key closes
(step 10). A float that shows a buffer is a window of its own, after the tiled ones and before
the prompts', selected while it shows, at a place and size its owner gives
([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)): its mode's keys come
first, then its own, and any other key closes it and goes to the tiled window beneath, which
`Editor::tiled` and `get-state` speak of. In one of text to read, as a test's results, the commands
that move and read act as in a tiled window, a move to another window closes it, and any other does
nothing. A menu (hydra/transient-style) is a float with no window or
buffer, whose heads act on the window beneath ([ADR 0117](adr/0117-menus.md)). The open menus are
the dispatcher's, a stack over the set the first came from, and their keys come first while one
is open; the app draws the one on top over the tiled panes. A command never
waits for an answer: the dispatcher reads what its `ArgSpec` asks for in a prompt
before running it, and a command that has to ask leaves a question whose `y` runs a
command of its own, which checks again. `C-g` does one thing at a time, in
`Editor::quit` ([ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md)). A prompt that
completes keeps its candidates in the editor (`oso_core::complete`): orderless matching in an
order fixed as it opens, matched once each command ends, on the UI thread up to 5000 candidates
and on a worker past that, in a float at the center of the frame.
`M-x` reads a command's name through `ArgSpec::Command`, and the dispatcher runs that command
with `M-x`'s prefix argument ([ADR 0076](adr/0076-completion-and-m-x.md)). A date prompt
(`Kind::Date`, `ArgSpec::Date`) floats at the completion float's place with a month's calendar
under its answer; its input is read once each command ends, with the pure date arithmetic and
parsing of `oso_core::date`, and today is the host's, from the clock and the local offset that
`oso-utc-offset` reads off the UI thread once a minute
([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)).

### Background work

The UI thread never blocks on I/O or parsing:

- Files load on a background thread (`crates/oso/src/loader.rs`). It reads
  64 KB at a time and builds the rope, the display map and the
  invalid-byte table there (`oso_core::load::Builder`), so the UI does no
  O(n) work. O(1) snapshots go to a one-entry slot: the first after the
  first read, then at most one per 50 ms, then the complete one. The thread
  wakes the UI with a user event, and the UI takes the latest snapshot
  when woken and before each frame. The buffer stays read-only until
  loading finishes. Invalid UTF-8 and binary files stay read-only, with
  `\xNN` for invalid bytes, and so do files in Shift_JIS and EUC-JP, as text
  ([ADR 0384](adr/0384-csv-and-tsv-as-a-table.md), step 8)
  ([ADR 0022](adr/0022-text-buffer-and-file-loading.md),
  [ADR 0040](adr/0040-buffers-loading-motion-and-scrolling.md)).
- The local time zone's offset from UTC is read by `oso-utc-offset` at start and once a minute,
  as reading it may read the time zone's file, and sent to the UI thread when it changes; a date
  prompt's today is the clock plus the offset last read
  ([ADR 0193](adr/0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)).
- Open files are looked at once a second, and when the window gains the focus, by a
  thread that only `stat`s them (`loader::Watcher`). A file that changed under a buffer
  with no unsaved edits is read again on a loading thread, which compares the new text
  with the old one there. The UI puts it in as one undo step and maps every window's
  cursors through the one changed span. A buffer with edits keeps them and warns. A reload
  waits while a prompt is open (`Editor::reload_waits`)
  ([ADR 0029](adr/0029-file-changes-on-disk.md),
  [ADR 0083](adr/0083-reloading-files-changed-on-disk.md)).
- A file's project is found on a thread of its own once the loader knows where its path leads
  (`crates/oso/src/project.rs`): the metadata of `.git`, `.jj` and `.hg` from its directory up,
  following no link and stopping at the home directory, another user's directory and a change
  of file system. A worktree's `.git` file is read, and what it names is kept by its words;
  only when those words name a trusted root is the main repository's record of the worktree
  read, by the record's spelling of that root, to check the claim. The editor keeps a table of
  projects that buffers point into (`oso_core::project`), and each request carries the trusted
  roots of its moment, so the thread never reads the record itself
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)). A hosted
  session's terminal has no file: it is asked about by its session's directory, under a stand-in
  file name, which the thread resolves to its real place first; a directory that does not exist
  is in no project ([ADR 0132](adr/0132-a-session-mode-for-hosted-sessions.md)). A dired listing
  is asked about the same way, by the directory it lists, when it is made and each time it lists
  another ([ADR 0213](adr/0213-a-listing-s-project.md)).
- `C-c p p` looks for projects on a thread of its own, `oso-scan` (`crates/oso/src/project/scan.rs`,
  glue in `app/project_lists.rs`; [ADR 0197](adr/0197-switching-projects.md)): it checks the
  roots oso knows and finds the recent files' projects by detection's rules, then looks under
  `[projects] search-path` as deep as `search-depth`, entering no link, hidden directory, other
  user's directory or other file system, and no project, level by level over every directory
  named. At most 4096 directories, 65,536 entries and 1000 roots.
  Roots come back every 50 ms with the list's generation (`UserEvent::Scanned`), and the editor
  adds them before the current project's row (`editor/project_list.rs`).
- A project's files for `C-x p f` are walked on a thread of their own, `oso-walk`
  (`crates/oso/src/walk.rs`, glue in `app/walks.rs`): a depth-first walk of its own, each
  directory opened from its parent by name and listed from the descriptor
  (`oso_platform::file_meta::Directory`, at most 32 held, at most 256 deep, `walk/tree.rs`),
  matching
  with a stack of the `ignore` crate's gitignore matchers in ripgrep's order, built from ignore
  files it reads itself (regular, no link, no wait, at most 1 MiB, none above the root). Hidden
  files are in, the markers and nested projects out, links are not followed, at most 100,000
  files and 32 MiB of paths listed, 1,000,000 entries and 16 MiB of ignore files read. A host
  timer adds what waits once a walk has been quiet for 250 ms. Paths come back in batches every 50 ms with the listing's
  generation (`UserEvent::Walked`), and a newer listing or the prompt closing moves a shared
  generation on, which stops the walk. The editor merges each batch into the list
  (`editor/walks.rs`, `complete/merge.rs`): sorted on its own and put in place by binary search,
  and only its paths matched. Up to 5000 rows that runs on the UI thread, moving the list rather
  than copying it; past that a merge job on `oso-complete` does, and batches that come while it
  runs wait for the next, so a slow job is never started over
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
- A project's search for `M-s r` runs on `oso-grep` (`crates/oso/src/grep.rs`, glue in
  `app/greps.rs`): it walks with `walk::walk_files` and hands each file, with its open directory,
  over a bounded queue of 16 to `min(cores - 1, 8)` searching threads, at least one
  (`grep/files.rs`). A searcher reads 256 KiB blocks cut at a line's end (`grep/read.rs`) and
  matches them with its own copy of `oso_core::project::LineQuery`, completion's orderless
  components over each line on the `regex` crate's byte engine: the longest component that is
  not excluded is found through the block by its earliest end, and only the line of that end is
  matched whole. A file's rows go together into the search's batch, which `oso-grep` sends at
  most every 30 ms in batches of at most 1000 rows (`UserEvent::Grepped`, glue in
  `app/greps.rs`), with the request's generation, which every thread reads before each file and
  each block. The editor (`editor/project_search.rs`) puts the rows after those shown,
  never filtering them by the input, and each changed input asks for a new search; one that
  narrows a whole search's input sends that search's generation, and `oso-grep` looks through
  the lines it kept, at most 16 MiB, instead of walking
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
- A list of search results (`editor/results.rs`) asks for a search of its own, with the texts and
  real places of the files open with unsaved edits, each text a rope's O(1) clone. `grep/whole.rs`
  runs it on a thread of its own, `oso-results`, which tells by the root's real place which of them
  are the project's. It has that search's walk and searchers, which end with it, keeps
  whole lines, at most 16 MiB of text, and builds the list's text, display model and highlights there
  (`editor/results/page.rs`). It comes back as `UserEvent::ResultsFound`, and the editor puts it in at
  O(1) (glue in `app/results.rs`,
  [ADR 0368](adr/0368-search-results-that-can-be-edited.md)). While its lines are edited
  (`editor/results/editing.rs`) each has a field, as a listing's names do, and no page is put in. A list
  of one open file's lines, which `M-s l`'s prompt makes, hands over that buffer's text alone
  (`editor/results/file.rs`): `oso-results` reads no file for it, and its changes go to that buffer. A list
  of a language server's places (`editor/results/places.rs`) hands over the places of the float's rows, each
  file with its buffer's text if it is open. `oso-results` reads the other files, each once
  (`grep/placed.rs`), as the float's rows are read, and walks nothing. The diagnostics' and a run's rows give their places the same
  way, with their messages, which `editor/results/page/messages.rs` alone lays out. So do the breakpoints of a project
  (`editor/breakpoints.rs`, [ADR 0371](adr/0371-a-debugger.md)). `g` in the diagnostics asks for the
  float's rows with no float (`DiagnosticsRequest`), and the thread that makes them narrows them.
- The debugger (`app/debug.rs`, [ADR 0371](adr/0371-a-debugger.md)) goes on as runs do: commands leave requests in the editor,
  and the host takes them after each event. A start waits for its prompts, its build and the looks at the disk, one at a time
  (`app/debug/start.rs`); the build is a run whose end the start is told of (`app/runs/debugged.rs`). A Go program is built into a directory of oso's own that goes with the session (`app/debug/place.rs`). A program in a terminal is started by oso, halted (`oso-platform`'s `pty::Slave::halting`,
  `oso-term`'s `Terminal::start_halted`), on the session's thread, and the adapter attaches to it (`app/debug/terminal.rs`). No restart carries that terminal. The looks are made on a
  thread, `oso-debug-look`, as is the one at the file of a stop. The one after the build also asks `rustc` where the toolchain is, for
  what shows Rust's values (`app/debug/rust.rs`). The marks' rows are worked out from the text built from when a file, a
  breakpoint or the adapter's word on one changed (`app/debug/shown.rs`), and kept in the editor (`editor/debugging/marks.rs`). A breakpoint's condition is the buffer's, as the breakpoint is, and is laid out behind its line for each frame
  (`editor/debugging/line_ends.rs`), with the values for its line after it, which the host picks once the debugger said where each variable is declared (`app/debug/behind.rs`). The session's own threads are `oso-dap`'s.
- Applying a list's changes (`editor/results/applying.rs`, host half `app/results/applying.rs`) opens the
  files unshown, eight at a time, and judges each on the UI thread. A thread, `oso-apply`, finds each
  line's place in a snapshot of its buffer (`editor/results/place.rs`), by the file's stamp and number or
  by keyed hashes of the lines around it. The UI thread then changes one buffer a turn of the loop, the
  saver saves them, eight at a time (`app/results/applying/saving.rs`), and `oso-apply` builds the list
  again ([ADR 0368](adr/0368-search-results-that-can-be-edited.md)). A list keeps which state each buffer was in
  before and after its last apply (`editor/results/taking_back.rs`); taking that back goes through the same steps, from the
  question on (`app/results/applying/job.rs`).
- `consult-line`'s search of a buffer's lines (`M-s l`) is a third source of that prompt
  (`editor/project_search/lines.rs`): each changed input hands a snapshot of the buffer's text,
  a rope's O(1) clone, with the query to `oso-lines` (`grep/lines.rs`, glue in `app/greps.rs`),
  which runs `LineSearchRequest::run` over 256 KiB blocks with `LineQuery::find_in_block`, from
  the cursor's line round to it, and sends the rows as `UserEvent::LinesFound`, the first at
  once and then at most every 30 ms. Its preview is the buffer from memory; nothing is read
  from disk ([ADR 0154](adr/0154-consult-line.md)).
- The selected row's preview is read on `oso-preview` (`grep/preview.rs`): the editor asks once
  per row selected (`Editor::take_preview_request`), with the row's byte offset, or for a
  diagnostic of `M-g d` or a place of a server's answer its line, which the thread finds by
  counting line breaks within 64 MiB ([ADR 0138](adr/0138-language-servers.md), steps 6b and
  8b), unless the row's file may hold secrets
  or an open buffer of it shows; the thread reads the newest request waiting, opening the file
  from the root a directory at a time, and builds an `oso_core::editor::Excerpt`, the lines
  around the row with their display model, which comes back as `UserEvent::Previewed`. The
  editor shows it as `Preview::Excerpt`, drawn as a text pane of its own whose revision is the
  excerpt's, or an open buffer of the same file by device and inode in its place
  (`editor/file_preview.rs`, one for each list that previews files). A list that previews only
  on `C-M-n` and `C-M-p`, a project's search, a server's places or `C-x C-r`, draws the read in
  the window behind its float instead (`editor/behind/keyed.rs`,
  [ADR 0233](adr/0233-previews-in-the-window-behind-as-the-authors-consult.md)).
- The rows of `M-g d`'s list are built on `oso-diagnostics`, and those of a list of a language
  server's places, `M-.`'s several and `M-?`'s, on `oso-xrefs`, one thread per list, each from a
  snapshot the UI thread takes; `oso-xrefs` reads each file's lines as `oso-preview` reaches the
  file (`grep/preview/lines.rs`), and the rows come back as `UserEvent::DiagnosticsListed` and
  `UserEvent::XrefsListed` ([ADR 0138](adr/0138-language-servers.md), steps 6b and 8b).
- `M-.` goes on from an interface's method to its implementation (`app/servers/onward.rs`,
  [ADR 0365](adr/0365-find-definition-goes-on-to-the-implementation.md)): each look at the places a server
  answered runs on a thread of its own, `oso-onward`, from a snapshot the UI thread takes. It reads each file as
  `oso-xrefs` does, parses it (`oso_syntax::Document::declares_only`), and comes back as `UserEvent::Looked`.
- Directories for `C-x C-f` are listed on worker threads (`crates/oso/src/lister.rs`),
  one per directory and at most 4, and their names come back as a snapshot with the
  input's generation, which the prompt takes only if it is still the newest
  ([ADR 0087](adr/0087-finding-files-writing-under-a-new-name-and-large-files.md)).
- The recent files are kept in `oso-core` (`editor/recent_files.rs`), with no clock or I/O: a
  person's command, load or save puts a file first. `app/recent_files.rs` stamps what moved,
  reads `oso/recent-files` on `oso-recent-read` at start, taken after an event once done, and
  writes it on `oso-recent` 1 s after the last change, merging another instance's. Every exit or
  restart's start waits for it with the sessions record, at most 1 s in all
  ([ADR 0148](adr/0148-recent-files.md)).
- What the person chose from the completion popup and answered at some prompts is kept by `app/stamped`: a history's entries with their
  stamps, a merge, a clear, and a file with a thread of its own, `oso-completion-history` and `oso-input-history`
  ([ADR 0295](adr/0295-completion-history.md), [ADR 0395](adr/0395-input-histories-kept-over-a-quit.md)). Which prompts' answers are kept is
  one list, `app/input_history/kept.rs`; whether a path named at a prompt is there is looked for on `oso-input-places`.
- The breakpoints of files are kept the same way (`app/debug/kept.rs`, [ADR 0371](adr/0371-a-debugger.md)): `oso/breakpoints` is read and
  written on one thread, `oso-breakpoints`, which also makes the lines' marks. `app/debug/sources.rs` reads the files with breakpoints that
  are not open on the thread of a start's first look.
- The PDFs' saved places (`app/images/host/places.rs`, ADR 0231, step 5c-2) are `oso/pdf-places`
  under the state directory, read on `oso-pdf-places-read` at start and written on
  `oso-pdf-places` as the recent files are, merged with another instance's and waited for with
  them at an exit or a restart's start.
- The browser's history (`app/browser/history.rs`, ADR 0206, B4a) is `browser/history` under the
  state directory, read on `oso-browser-history` at start and written there 1 s after the last
  change, merging another instance's and keeping the last clear's time, before which no visit
  counts. Exits wait for it with the recent files.
- The bookmarks (`app/browser/bookmarks.rs`, ADR 0253) are `browser/bookmarks` under the state
  directory, read on `oso-browser-bookmarks` at the browser's start and written there 1 s after
  the last change, merging another instance's by each address's latest change, a deletion kept
  90 days. Exits wait for them with the recent files. `*Bookmarks*` (`bookmarks/list.rs`) shares
  `*Pages*`'s mode and keys: `page_list_act` hands the acts over while it is the float.
- The calendar (`app/browser/calendar.rs`, ADR 0253) is one page, `Page::calendar`, made by the
  host with no owner, so in no list and never in `browser/pages`, and never discarded while
  hidden. `Editor::open_page_float` shows it in the buffer float; `page_frame` puts its view over
  the float's text, which is in no tiled window, so a float never hides its own page. The
  person signs in to it in oso's own browser profile; a restart carries it as a page marked
  `"calendar"`.
- What the person sent native sessions is one history (`sessions/prompt_history.rs`, pure), which
  `app/sessions/hosting/native/prompt_history.rs` holds and `oso-prompts` reads, once the configuration's first look
  applied, and writes 1 s after the last send, merging another instance's under a lock
  (`prompt_history/file.rs`). Exits wait for it as for the recent files. `oso-core`
  (`editor/past_prompts.rs`) lists it
  ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), "The composer's history, as amended").
- The directory editor's listings are read on the same threads, a request kept per listing
  buffer (`crates/oso/src/dired.rs`, glue in `app/dired.rs`): each entry's metadata from the
  descriptor, following no link (`getattrlistbulk` on macOS, `fstatat` on Linux, the
  names' own metadata on Windows), sorted, and
  built there into a rope with its display map, highlights and a table of what each row names,
  a partial one every 50 ms while a large directory is read. The UI swaps it in at O(1)
  (`Editor::set_listing_text`), each window's point kept on its name. The watcher looks at the
  directories of shown listings once a second, and a stamp that differs from the one read
  before the listing lists it again
  ([ADR 0134](adr/0134-a-directory-editor.md)).
- The directory editor's file operations run on `oso-files` (`crates/oso/src/dired/ops.rs`,
  glue in `app/dired/ops.rs`), one at a time: copying, moving, deleting and making directories
  from the listed directory's descriptor, after the questions the UI asked. It reports how far
  it got and how it ended (`UserEvent::FileOps`), and `C-g` stops it between two entries
  ([ADR 0134](adr/0134-a-directory-editor.md)).
- A listing's `E` judges and opens its rows on a thread of its own, `oso-open-external`
  (`app/dired/open.rs`): the directory checked again by its identity, each row judged where
  its links lead (`oso_platform::process::judge_external`), then a question back on the UI if
  a type is not listed, or each opened in the system's app (`open_external`) and waited for
  within 2 s, the rest reaped on `oso-opener-reap`. It hands back what the echo area says or
  the question (`UserEvent::OpenedExternally`)
  ([ADR 0319](adr/0319-e-opens-listed-files-in-the-systems-apps.md)).
- A git status is read on a thread of its own per status buffer, `oso-vcs`
  (`crates/oso/src/vcs.rs`, glue in `app/vcs.rs`), only for a trusted project's root, through
  the shared git runner (`crate::git`): `git status --porcelain=v2 -z`, `git diff --numstat -z`
  and an open file's patch, each bounded, then laid out there into a rope with its display map, highlights,
  outline and a table of what each line is about. The UI swaps it in at O(1)
  (`Editor::set_git_text`), each window's point kept on its hunk, file or section. Staging runs
  there too, with paths on standard input and a hunk as git's own patch, with no time limit in
  a process group of its own that `C-g` stops
  ([ADR 0127](adr/0127-source-control-and-github.md)). A region inside a hunk stages a patch cut
  to its lines (`vcs/cut.rs`), a hunk's words are refined there with `review/refine.rs`, which a
  review's thread shares as it reads each file, and `k` discards after keeping copies (`vcs/discard.rs` plans it,
  `vcs/keep.rs` runs it and writes copies back, `vcs/discarded.rs` is their record, glue in
  `app/vcs/discard.rs`; the record is read and copies written back on `oso-vcs-run`), step 1c.
  Its hunks on screen take their file's syntax colours there too (`vcs/colours.rs`, glue in
  `app/vcs/colours.rs`): each side of a hunk, its own lines, is a document no buffer owns on
  the syntax threads under `SyntaxKey::Hunk`, whose reports the UI hands back to `oso-vcs`, and
  its runs go in as a paint at O(1) (`Editor::set_git_highlights`), step 1d.
- A commit runs on its repository's thread, `oso-vcs-run` (`crates/oso/src/vcs/run.rs`, glue in
  `app/vcs/runs.rs` and `app/vcs/commit.rs`), with the repository's hooks and no time limit, in
  a process group of its own (`crate::git`'s `long`), which `C-g` sends `SIGTERM` and then
  `SIGKILL`. What git writes streams, cleaned and in whole lines, into `*git log: NAME*`
  (`Editor::append_git_log`, the last 4 MiB), and the echo area counts the seconds. A stopped
  run's group gets `SIGKILL` once git has ended, before git is reaped (`Child::exited`), so a
  hook that ignores `SIGTERM` goes too. Quitting sends each run's group `SIGTERM`, then `SIGKILL`,
  and waits for nothing
  ([ADR 0127](adr/0127-source-control-and-github.md), step 1b). Both threads look at git's
  `index.lock` before a run or a staging (`vcs/lock.rs`); a lock a stop left, or one a failure
  names, is noted, and `M-x git-remove-stale-lock` takes it away after `y`, only if it is still
  the same file (`app/vcs/lock.rs`; ADR 0168).
- Pushes, pulls and fetches run on the same thread (`vcs/run/remotes.rs`, glue in
  `app/vcs/remote.rs`): a push is planned there first from `for-each-ref`, and with no target
  the host gives the remotes to a prompt it opens as its keys would
  (`Dispatcher::run_from_host`); a forced push asks first. `vcs/run/stream.rs` streams every
  long run, a remote's progress too, and `vcs/remote.rs` holds what needs no git. The status's
  thread reads the unpushed, unpulled and recent commits (`vcs/history.rs`) with the rest
  ([ADR 0127](adr/0127-source-control-and-github.md), step 2).
- A stopped merge, rebase, pick, revert or `git am`, a sequence in the code as magit calls it
  (step 3a): `vcs/sequence.rs` judges it from the files in the work tree's git directory and
  says when a step is refused, pure functions; the status's thread reads it (`vcs/read.rs`) and
  the head shows it; `vcs/run/sequence.rs` continues, skips and aborts on `oso-vcs-run`,
  judging it again first, and `app/vcs/sequence.rs` asks the questions.
- The graph (step 4): `vcs/graph.rs` reads `git log`'s records into commits and their labels,
  `vcs/graph/lanes.rs` lays out the lanes, a pure function, `vcs/graph/write.rs` the text, and
  `vcs/graph/work.rs` runs the reads, a page at a time, on `oso-vcs-graph`, one thread per graph
  buffer; `app/vcs/graph.rs` keeps the buffers, asks the next page as point nears the end and
  carries out the keys, and `app/vcs/graph/acts.rs` what they do with a commit (step 4b): its
  tags, picks and reverts run on `oso-vcs-run` (`vcs/run/graph.rs`), its checkouts and branches
  through the branches' runs.
- Pull requests (step 5a): `vcs/pr.rs` reads `gh`'s answers by shape, `vcs/pr/write.rs` lays out
  the head line's parts, `*pr: #N*` and the list, and `vcs/pr/work.rs` runs `gh` on
  `oso-vcs-gh`, one thread per repository, through `git/gh.rs`'s runner; `app/vcs/pr.rs` keeps
  the buffers, puts the head line in the status's view and carries out the keys, and
  `commands::vcs::pr` holds the menu's heads and the buffers' keys. Making and merging (step
  5a-2): `vcs/pr/create.rs` is the message's start, its title and body and the runs' arguments,
  `vcs/pr/work/create.rs` reads what they start from on `oso-vcs-gh`, `vcs/run/pr.rs` runs them
  on `oso-vcs-run` through `Gh::start_long`, and `app/vcs/pr/create.rs` and
  `commands::vcs::pr::create` carry them out. Issues (step 5b-1): `vcs/pr/issue.rs` reads them
  and makes a brief, `vcs/pr/write/issue.rs` their texts, `vcs/pr/work/issue.rs` the `gh` thread's
  reads, `app/vcs/pr/issue.rs` the keys, opening `*Brief*` through
  `app/sessions/worktrees/brief.rs`'s `start_brief`, and `commands::vcs::pr::issue` the commands.
  Each worktree's open pull request (step 5b-2) is read by `sessions/worktree/git.rs`, the
  first use of `vcs::pr` from `sessions`, on the worktree jobs' pool, as described under the
  worktree jobs.
  Checks and threads to the agent (step 6b): `vcs/pr/send.rs` composes the message,
  `vcs/pr/work/send.rs` reads what it is made of on `oso-vcs-gh`, `app/vcs/pr/send.rs` the
  keys, and ADR 0122's `app/reviews/send.rs` shows and pastes it, its pull requests' part in
  `send/pull.rs`.
- Stashes and branches (step 3b): `vcs/stash.rs` reads the stash list into the Stashes section
  and `vcs/branch.rs` holds what branches need that runs no git; `vcs/run/stash.rs` and
  `vcs/run/branch.rs` run them on `oso-vcs-run`, finding a stash again by its id and planning a
  delete first; `app/vcs/stash.rs` and `app/vcs/branch.rs` open their prompts in turn and ask
  the questions, as a push's do.
- What a commit asks of the worktree's agent session (step 6a): `vcs/agent.rs` writes the
  requests, a draft's and a failed commit's fix, as pure functions; `app/vcs/agent.rs` reads the
  last subjects on `oso-vcs-run` and pastes the requests through `send_to_session`; and
  `app/vcs/draft.rs`, which pastes nothing, puts the draft `draft_set` gives back into the
  message buffer. A run's own output is kept, its last 128 KiB, for the fix.
- A prompt's list past 5000 candidates is built and matched on a thread of its own
  (`app/completions.rs`), from a job `oso_core::complete` makes over `Arc` snapshots, superseded
  by the next through a generation. The rows shown stay and the count says `…` until the result
  comes, and the dispatcher holds `RET` and `TAB` until then (`dispatch/held.rs`), as it does
  while the directory a path names is not listed yet: the rows shown are then the listing before,
  and the core gives and puts in none of them (`editor/files/submit.rs`). In a prompt
  for a directory it holds `RET` and `M-RET` until the listing or the look at a link that decides
  the answer has come
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)). A look at a
  row patches it, with no new list, and a long list replaced or closed is dropped on that thread
  ([ADR 0096](adr/0096-completion-on-a-worker-past-5000-candidates.md)).
- Files save on a background thread (`crates/oso/src/saver.rs`), from an O(1)
  snapshot of the rope. The thread frees what only the snapshot held, then sends
  its report ([ADR 0059](adr/0059-safe-save-and-the-exit-guard.md)).
- The event loop's user event is an enum: loader wake-ups, save reports, the watcher's
  reports and what threads find of emergency copies in every build, and control socket requests in dev builds.
- Tree-sitter parsing runs on two worker threads of the tip crate (`app/syntax.rs`), each on an
  8 MiB stack, which share one schedule of every buffer's document (`oso_syntax::Scheduler`):
  shown buffers first, and at most one thread on a buffer no window shows, so a slice that runs
  long never holds the shown ones. The time limits count each thread's CPU time, from
  `oso_platform::thread_time` (ADR 0172); a slice ends on the wall clock. The UI thread never calls tree-sitter, and nothing under the
  lock makes or frees a document; the UI sends a job after each command and drops a buffer that
  turned secret at once. A buffer's highlights are a map of runs
  in `oso-core` (`syntax::Highlights`) that follows edits with the buffer, and the worker's
  reports replace it, mapped through the edits made since. Until a parse from nothing is done,
  the shown text is coloured from a small parse of the range around it, which the whole tree
  then paints over ([ADR 0278](adr/0278-first-screen-colour-from-a-small-parse.md)). Colour is applied when glyph
  instances are built, so a highlight never reshapes a row, and a report draws a frame only
  if a window shows runs it changed. Markdown's inline text and its fenced Rust, TOML, Go,
  JavaScript, TypeScript, TSX, HTML, CSS, JSON, YAML, C, C++, Ruby, Bash, Emacs Lisp, Lua,
  Dart, Swift, Python, Java, C#, Kotlin, SQL, Dockerfiles, Makefiles and Justfiles, HTML's
  `<script>` and `<style>` as JavaScript, JSON or CSS, and the build files' shell commands as Bash,
  are parsed again, with their own grammars,
  wherever the worker highlights; a fence's, an element's or a command's grammar's query is
  compiled at the first one of it ([ADR 0147](adr/0147-highlighting-go-typescript-and-javascript.md),
  [ADR 0157](adr/0157-highlighting-html-css-json-and-yaml.md),
  [ADR 0192](adr/0192-c-c-plus-plus-ruby-and-bash.md),
  [ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md),
  [ADR 0343](adr/0343-dart-and-flutter.md), [ADR 0346](adr/0346-swift.md),
  [ADR 0347](adr/0347-python.md),
  [ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md), [ADR 0356](adr/0356-java.md),
  [ADR 0359](adr/0359-kotlin.md)). Buffers that may
  hold secrets, files over 12 MiB, or over 2 MiB in Markdown
  ([ADR 0111](adr/0111-tree-sitter-highlighting.md), as amended 2026-12-18) and 64 MiB in CSV
  ([ADR 0384](adr/0384-csv-and-tsv-as-a-table.md)), and text with a
  line longer than 16 KiB (ADR 0147) are not parsed. The same schedule takes documents no
  buffer owns, texts of at most 2 MiB that never change such as a review's sides, opened with
  the verdict of where they came from (a text that may hold secrets is refused). They run only
  where buffers no window shows do, at most 4 hold a tree at once, and a finished one gives its
  tree to a thread to free ([ADR 0122](adr/0122-agent-review.md), step 8). A native session's whole
  replies are such documents too, their runs put on each reply's row, over its code and
  what is drawn as written ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), part 2g).
- `.org` files open in `Mode::Org`, and `oso_core::org` reads Org with no tree-sitter grammar
  ([ADR 0228](adr/0228-org-mode-showing-org-files-and-tangling.md)): each line's kind, a line's
  inline markup and a document's outline of headings, src blocks and drawers. It is pure, on
  the rope, and linear in the text on any input. A block or drawer a line opens is closed by
  the first matching line before the next heading, found through an index that is read forward
  once, and a line's markup through cursors that only move forward. oso-syntax highlights it
  on the worker as an engine with no grammar, and a src block of at most 32 KiB whose language
  word names a grammar with that grammar, through `document/nested` as a Markdown fence is
  (steps 3 and 4). SQL is read so too, by `oso_core::sql` ([ADR 0348](adr/0348-sql.md)), XML by
  `oso_core::xml` ([ADR 0362](adr/0362-xml.md)), Groovy by `oso_core::groovy` ([ADR 0363](adr/0363-groovy.md)), `.cabal` files by `oso_core::cabal` ([ADR 0375](adr/0375-haskell.md)), SCSS by `oso_core::scss` ([ADR 0386](adr/0386-scss.md)), HCL by `oso_core::hcl` ([ADR 0387](adr/0387-terraform.md)), GraphQL by `oso_core::graphql` ([ADR 0388](adr/0388-graphql.md)), Perl by `oso_core::perl` ([ADR 0391](adr/0391-perl.md)), LaTeX by `oso_core::latex` ([ADR 0389](adr/0389-latex.md)), dune's files by `oso_core::dune` and opam's by `oso_core::opam` ([ADR 0378](adr/0378-ocaml.md)), CSV and TSV by `oso_core::csv`, of which
  only what windows show is painted ([ADR 0384](adr/0384-csv-and-tsv-as-a-table.md)), and
  Objective-C by `oso_core::objc` ([ADR 0364](adr/0364-objective-c.md)), one line
  from the state the line before left; the worker keeps that state every 4 KiB, and after an edit
  reads on only until it is the same again. Folding is a later step of ADR 0228. `oso_core::org::tangle` plans a tangle,
  pure; the tip crate's `app/org.rs` asks the person, remembers their yes in
  `org/tangle-files` and writes the targets through the saver's steps (`saver/tangle.rs`), on
  `oso-tangle`, never the UI thread (step 6).
- A hosted agent session's state is read from its screen on `oso-sessions`
  (`crates/oso/src/sessions/`, glue in `app/sessions.rs`), never on the UI thread
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)). `sessions::screen::Evidence` is the last 40
  non-empty rows, the title and the OSC 9;4 progress, cut to fixed sizes; `sessions::rules`
  compiles the bundled `claude.toml` and the local `agent-rules/claude.toml` over it; and
  `sessions::engine::evaluate` gives the first rule that holds, highest priority first, within a
  deadline of 5 ms checked between matchers, past which the state holds. A tracker
  per session (`sessions::state::Tracker`) turns verdicts into the taxonomy with the debounce and
  the 3 s grace period, from instants it is given, so its tests need no clock. The thread judges
  a session's screen only after it changed, at most 10 times a second, and wakes on its own only
  while a debounce or grace period waits. It sends the UI thread only changes
  (`UserEvent::Sessions`). Step 3's screen feed (`app/sessions/feed.rs`, its pass in
  `app/sessions/watch/feeding.rs`) hands it a session's screen from ADR 0120's kept grid after
  a snapshot is merged, or, while the person has the terminal scrolled back, the live screen's
  rows its terminal read apart from the view (ADR 0121, "A scrolled-back terminal's state, as
  amended"), at most every 100 ms and only on a change, into a slot of one screen per session;
  step 2 built
  it against recorded screens, and `session-explain-file` explains a saved one in
  `*Session explain*`, a buffer the agent channel cannot read.
- What follows a session's change is made once after the event that brought it
  (`app/sessions/watch.rs`, ADR 0121 step 3): `*Spaces*` (`sessions/list.rs`, rendered only
  while shown) in the side window, which oso-core keeps outside the window tree
  (`editor/sessions/side.rs`); the modeline's `SessionMarks` and the space in front's name
  (`Editor::set_front_space`, ADR 0159); the lists `ArgSpec::Listed`
  completes over (`Editor::set_listed`); the session buffers' modeline notes; and the
  notices (`sessions/attention.rs`, pure), which ask for attention by the window's urgency, but
  not on macOS. Issue spaces
  (`sessions/spaces.rs`, ADR 0136) swap oso-core's opaque `WindowTree` whole; the worker
  keeps them in the `spaces` file beside `sessions` (`sessions/spaces/record.rs`), and the pull
  requests their worktrees' branches opened in `space-pulls-2` (`sessions/spaces/pulls.rs`, fed by
  the tree's reads and the merged tests in `app/sessions/watch/pane/pulls.rs`, ADR 0243, with
  whether each merged one landed, judged by `sessions/worktree/merged/promotion.rs`, ADR 0275; the
  `*pulls: SPACE*` list is a buffer float, `app/sessions/watch/pane/pulls/list/float.rs`, laid out by
  `list/laid.rs` and `sessions/spaces/pulls/view.rs`, and what `+` names is told by
  `sessions/spaces/pulls/named.rs`), and
  `app/sessions/watch/placing.rs` puts each session in one; a new space's names come from the
  person's `claude`, run on an `oso-space-naming` thread (`sessions/spaces/summary.rs`, ADR
  0159). A turn's end takes a
  fresh tree on a review's thread (ADR 0122) to find changes. The worker looks at Claude
  Code's registry once a second for other programs' sessions (`sessions/worker/externals.rs`).
- A hosted session (`claude`, ADR 0121 step 1) gets ready on a short `oso-session-start`
  thread of its own (`sessions/start.rs`): the id from `oso_platform::random`, the directory and
  `[sessions] claude` checked, Claude Code's registry read before a resume and again 5 s after
  (`sessions/registry.rs`, liveness by `oso_platform::process::start_time`, checked in
  `sessions/start/live.rs`), the shell found, and in a trusted project ADR 0122's baseline,
  waited for at most 2 s (`sessions/start/baseline.rs`). Its command line is built by
  pure functions (`sessions/command.rs`, `sessions/launch.rs`). The same thread starts its
  `oso_term::Terminal`, with the shell ADR 0120's terminal finds (`terminal::hosted::find_shell`)
  and that terminal's environment, and waits at most 5 s for its child's spawn
  (`Terminal::wait_started`), so that the record has the child's id from the start; the app installs it in the buffer as it installs a
  terminal's (`app/terminals/start.rs`). The app's table of hosted sessions (`sessions/hosted.rs`, glue in
  `app/sessions/hosting.rs`) holds each session's buffer and its `claude`'s process id
  (`oso_term::Terminal::pid`); the set oso remembers, `sessions` in the state directory
  (`oso_platform::privacy::state_dir()`, which `OSO_STATE_DIR` moves, ADR 0146)
  (`sessions/record.rs`), is read and written on `oso-sessions`. A bridge's claim of a session is
  judged on the UI thread by one pure function (`sessions/bridge.rs`) when the channel's server
  asks (`Event::Claims`).
  `session-adopt`'s list of conversations oso does not host is made on a short
  `oso-session-adopt-list` thread (`sessions/adopt.rs`, `sessions/transcripts.rs`, glue in
  `app/sessions/hosting/adopt.rs`), and its pick resumes through the same start thread.
  The float `claude` opens over the sessions of where it starts
  ([ADR 0333](adr/0333-claude-offers-the-sessions-of-where-it-starts.md)) reads the names Claude
  Code gave them on a short `oso-session-titles` thread (`sessions/titles.rs`, through
  `sessions/transcripts.rs`, glue in `app/sessions/watch/picker.rs`), and keeps them in memory.
  `session-search` ([ADR 0145](adr/0145-searching-past-agent-conversations.md)) reads what was
  said in them on its own `oso-history` thread, with `oso-history-read` threads for a cold read
  (`sessions/history.rs`, `history/held.rs` holds the conversations, `history/scan.rs` reads a
  line, `history/preview.rs` makes a preview's text; glue in `app/sessions/conversations.rs`).
  Its prompt is the project search's (`oso-core`'s `editor/project_search/conversations.rs`),
  and its `RET` adopts through `session-adopt`'s start.
  A session started outside oso that asks to move into a space with `move_to_space`
  ([ADR 0151](adr/0151-moving-a-session-into-a-space.md)) is known by the registry entry of its
  bridge's parent, found with its repository on a short `oso-session-move` thread
  (`sessions/moving.rs`); the channel's server reads when that parent started as the
  connection comes (`Event::Asks`), and the app keeps it with the connection
  (`app/agent.rs`). The call's checks and question are `app/sessions/tools/moving.rs`'; on the
  person's `y`, `oso-session-move-wait` watches the outside process, and once it has ended
  `app/sessions/hosting/moving.rs` resumes the conversation through `session-adopt`'s start,
  in that space. That thread also reads the session's registry entry, and once its turn has
  ended it answers the bridge's held `move_wait`, after which `oso mcp` sends its own parent
  `SIGTERM` (`channel/mcp/moving.rs`, `oso_platform::process::terminate_parent`).
- Sending to a session ([ADR 0121](adr/0121-agent-sessions-and-spaces.md) step 5) goes through
  one module on the UI thread, `app/sessions/watch/sending.rs`: `App::paste_into_session`, the
  one delivery path, escapes what is sent once (`sessions/send/escape.rs`, pure; ADR 0121,
  "Composed text, as amended"), refuses a session that cannot take a paste
  (`sessions/send.rs::refusal`, pure) and pastes with the terminal's own paste, not submitted,
  or puts it into a native session's composer at point, not sent
  (`app/sessions/hosting/native/composer/composed.rs`, ADR 0165 part 2f);
  `@cursor`, `@region`, `@diagnostics`, `@stack` and `@variables` in a composer's draft are found by `sessions/send/names.rs`
  and put in by `sessions/send/expanded.rs`, both pure, as the message is sent, from what
  `commands/agent_sessions/references.rs` reads of the editor. What a debugged program gives is put together by
  `app/debug/hand_over.rs` at each change of its window and kept in the editor (`editor/debugging/handed.rs`).
  `composer/references.rs` stops a send whose names the person was not told of (ADR 0373). The project's files in the same list are the walk's
  (`oso-core`'s `editor/reference_list/files.rs`), and `commands/agent_sessions/references/file.rs`, pure,
  says what each puts in the draft. The thread that watches open files looks at those a draft names,
  and the row says their sizes;
  a draft that begins with `!` is no message but a shell command
  ([ADR 0374](adr/0374-a-shell-command-from-the-composer.md)): `dispatch/slash/sign.rs` marks a typed `!`, `sessions/send/shell.rs`, pure, says
  what a press does, and `composer/shell.rs` runs it by `app/shell_command.rs` and keeps its row;
  `App::send_to_session` does so and shows the session. The submits, for a review's question
  the person confirmed in oso's prompt (`review-ask`, ADR 0163), are `App::submit_paste`, an
  Enter of its own after the same refusals, and a native session's `App::send_confirmed`, which
  sends it as a message or queues it; the session shows beside the review instead. Commands only describe
  what to send (`SessionRequest::Send`); the text is put together by pure functions
  (`sessions/send.rs::compose`). ADR 0122's review comments call the same path, their message
  composed from the review's model by `review/message.rs` and shown in `*review message*`
  first (`app/reviews/send.rs`, step 12). A pull request's review resolves its sides
  through `gh` and a fetch on the review's own thread (`review/pr.rs`, step 12b), and its
  comments go to the session of the worktree its head is checked out in, which `git/pull_head.rs`
  finds, by name, by what `git/ties.rs` reads of the branches, or by its commit (ADR 0321, A), for the
  review, the look before it opens and the messages of `*pr: #N*`; where none holds the head, it
  names the worktree tied to its branch, whose file `RET` compares (`app/reviews/visit/plan.rs`). ADR 0127's
  drafts take the same path, and so does `session-yank-image` (`C-c C-y`, ADR 0142), which
  checks the same refusals first (`paste_target`, or a native composer's `composer_takes`), has the clipboard's worker read the image, and keeps it on
  `sessions::images`' one `oso-images` thread, after `sessions::images::strip` walked its container
  and took its metadata out (ADR 0264), which also removes a session's images when the
  person archives it (an agent's archive keeps them, ADR 0179) and sweeps old ones (`app/sessions/watch/images.rs`). The dispatcher notes whether
  each run came through the dev socket. The worker finds message lines' senders with `[[message]]` rules
  (`sessions/messages.rs`) after each verdict, and tells the app when a session is first judged
  and when a hold rule starts or stops matching (`Out::Judged`).
- Worktree sessions (`crates/oso/src/sessions/worktree/`, glue in `app/sessions/worktrees.rs`
  and its children, the brief's in `brief.rs`,
  [ADR 0121](adr/0121-agent-sessions-and-spaces.md) step 4) run as jobs on `oso-sessions-git`,
  at most 2 threads, beside the sessions worker so that its rules never wait on git.
  - The jobs list branches, make a worktree (`create.rs`: brief and hand-off facts, `git
    worktree add`, `.worktreeinclude`'s copies), list worktrees row by row (`checks::look`,
    rendered by `list.rs`), and check and remove one (`checks.rs`, `merged.rs`). A listing
    ends with the merge forecast of each row not merged (`forecast.rs`, `git merge-tree` with
    an object directory of its own, cached by the pair of tips; [ADR
    0287](adr/0287-a-merge-forecast-for-worktrees.md)), for the person's listing and an
    agent's.
  - Every git run is the shared runner (`crate::git`, ADR 0127 as built); `gh` runs through
    its bounded collector. A removal's `git worktree remove` alone has no time limit and runs
    on a thread of its own, `oso-sessions-remove`, so that a kill never leaves a worktree half
    removed (ADR 0121, "Worktree removal, as fixed"). A removal holds its worktree until git
    ends, and at most 4 run at once. The person's `worktree-remove-stop`
    (`app/sessions/worktrees/stop.rs`) stops one through the jobs' `Removals`. Once git removed
    it, `App::forget_removed_worktree` archives the sessions that were in it
    (`hosted::Table::archive_under`); as oso starts, the sessions worker finds the records a
    gone worktree left behind (`sessions::record::stranded`, on its own `oso-sessions-stranded`
    thread, waited for at most 250 ms) and the app archives them (ADR
    0121, "Removal archives its sessions, as amended").
  - Each job takes the project's trust when it is asked for (`jobs::Trust`), checks it again
    before it runs, and refuses a repository whose main checkout is not trusted too. What
    touches the disk, the new worktree's trust included, is made on the job's thread. That
    trust names the main repository it holds through, which the UI judges it by.
  - A job reads the repository's remotes, main branches, GitHub repository and the registry's
    sessions once (`facts.rs`). A listing (`jobs/list.rs`) sends every row without `gh`, then, for the person's
    listing only, the repository's open pull requests (`Report::Pulls`, ADR 0127 step 5b-2),
    then what `gh` says of the rows that need it (`Report::Merged`); a newer listing stops an
    older one. The tree's listing sends its worktrees, then, when asked, the open pull requests
    (`Report::TreePulls`), which the pane keeps apart from the listing, with the worktrees that
    those no branch's name says may be of (`open_pulls/tie.rs`), then the reviews and
    checks of those a row shows (`open_pulls.rs`, `Report::TreeChecks`) and what `gh` says of
    those the record follows up (`Report::TreeFollowed`, ADR 0243, as amended).
  - What only the UI thread knows (unsaved buffers, unsent briefs, hosted sessions) goes with
    each job as a `Snapshot`, and is checked again before the removal's question and its `y`,
    whose job runs every check again before it removes.
  - The dispatcher waits for the branches before `session-worktree`'s prompt opens, as it
    waits for the clipboard (`dispatch/branches.rs`); `app/sessions/worktrees.rs` asks for them
    (`sync_branch_wait`), and the listing goes ahead of other jobs.
- The agents' session tools ([ADR 0121](adr/0121-agent-sessions-and-spaces.md) step 6): the
  rules are `sessions::tools` (reach, refusals, the rate of
  [ADR 0178](adr/0178-a-rate-limit-on-the-session-tools.md), the questions' wording), and
  `app/sessions/tools/` carries a call out with the hosted table, the start thread and the
  worktree jobs; `draft_set` is handed on to `app/vcs/draft.rs` (ADR 0127, step 6a). A call
  that asks is looked at first by a job (`worktree::prepare`), then its
  question waits for the person as the connection's own does, unless the person's
  configuration lets the caller start sessions without asking
  ([ADR 0135](adr/0135-agents-start-sessions-without-asking.md)):
  `sessions::tools::starts_without_asking` decides where the question would open, and
  `app/sessions/tools/starting.rs` runs the plan. A job's reports for a tool's call are taken
  by token before the person's own worktree commands see them. In an issue space
  ([ADR 0136](adr/0136-issue-spaces.md) step 4), `sessions::tools::repo` says which repository
  a call's `repo` names, and `app/sessions/tools/space.rs` gives a caller its part in its space
  and scopes an orchestrator's calls to the space's sessions and repositories. An
  orchestrator's `session_resume` ([ADR 0153](adr/0153-agents-resume-sessions.md)) is
  `app/sessions/tools/resume.rs`: `sessions::tools::resumable` says which session it takes, an
  archived one brought back first (`App::bring_back_closed`) and archived again if it does not
  start, and
  `App::resume_hosted` (`app/sessions/hosting/resume.rs`), the body of `session-resume`, resumes it; the start thread's live check
  refuses it, with no fork offered (`App::session_tool_live`). `session_rename` and the
  person's `session-rename` ([ADR 0155](adr/0155-renaming-sessions.md)) are
  `app/sessions/tools/rename.rs`: `sessions::tools::renamable` and `rename_clash` say who may
  rename which session and to what, and the rename changes the record's name and the buffer's
  (`Editor::rename_terminal_buffer`); a running `claude` keeps its own until it is resumed,
  kept as `Hosted::launched_as` and carried over a restart. What Claude Code's registry calls
  oso's running sessions, from each one's own `claude`, is `app/sessions/hosting/naming.rs`'.
  `session_answer` ([ADR 0186](adr/0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md))
  is `app/sessions/tools/answer.rs`, over `sessions::tools::answer`'s rules and the accessors of
  `app/sessions/hosting/native/permissions.rs`, which hold the request's input.
  `session_archive` ([ADR 0179](adr/0179-agents-archive-sessions.md)) is
  `app/sessions/tools/archive.rs`: `sessions::tools::archivable` says which session it takes,
  over what `App::reach_over` says the caller reaches, as a rename's, and whether it stops it
  first; one that runs has its own registry entry read on a short `oso-session-idle` thread
  (`sessions/registry_look.rs`), judged by `sessions::tools::registry_idle` over
  `registry::activity`, which check 4 reads too, then is stopped as `k` stops it
  (`App::stop_quietly`, in `app/sessions/watch/requests.rs`, outside the tools' files) and its
  row archived. Check 4 names a
  session busy only by a background shell apart (`Check::Shell`, `RepoFacts::hosted_shell`), and
  refuses for a session of a driver this oso does not know (`Check::Foreign`, ADR 0341).
  `space_close` ([ADR 0219](adr/0219-agents-close-spaces.md)) is
  `app/sessions/tools/close.rs`, its rules and words `sessions/tools/close.rs`': the running
  sessions of the space are read in one `oso-session-idle` look (`registry_look::spawn_looks`),
  judged as an archive's stop, and the space closed by `App::archive_space`
  (`app/sessions/spaces/closing.rs`), which `space-close` uses too; a close of the caller's own
  space waits in `Closes` until the caller's turn ends (`close/waiting.rs`).
  `space_new` ([ADR 0265](adr/0265-agents-make-spaces.md)) is `app/sessions/tools/space_new.rs`,
  its rules, limits and words `sessions/tools/space_new.rs`': its repository is looked at as
  `space_add_repo`'s is (`AddLook`'s `NewFirst` and `NewAgain`), the space made by
  `Spaces::new_space` with ADR 0159's fallback names and `Stored::made_by`, never entered, and
  its orchestrator started by `launch_orchestrator` as the caller's start, from
  `SpaceWork::agent_made`, with `Then::MadeOrchestrator` holding the call's reply. `Guard`
  keeps each caller's spaces of the last hour.
  `space_pull_add` ([ADR 0275](adr/0275-finishing-a-space-landed-work-leftovers-and-one-question.md))
  is `app/sessions/tools/pull_add.rs`, which admits the current orchestrator only and hands
  the read to the person's `+` (`app/sessions/watch/pane/pulls/list/hand.rs`): one
  `Jobs::pull_view` (`gh pr view` on the worktree jobs), then `SpacePulls::add_by_hand`
  (`sessions/spaces/pulls/hand.rs`), whose rules, record mark and agents' rate it holds.
  `space_finish` is `app/sessions/tools/finish.rs`, which admits the call and hands it to
  `space-finish`'s plan (`app/sessions/spaces/finish/agent.rs`): the plan is the request,
  `Finishing::agent` holds the call, `sync_agent_finish` refuses it once the plan is left or its
  question answered `n`, and `run::finish_close` answers it; an own space's finish waits in
  `Phase::Waiting` for the caller's turn.
  A space's issue (ADR 0275, section 8) is `sessions/spaces/issue.rs`, its forms, address and
  names, and `app/sessions/spaces/issue.rs`, `space-issue-to`'s prompt, the read of a remote for
  `#N` on the worktree jobs' pool (`Jobs::github_of`) and `o` and `y` on a space's row.
  A closed space's deletion (ADR 0275, section 7) is `sessions/spaces/delete.rs`, its plan's
  rows and words, `sessions/spaces/delete/disk.rs`, the look and the move aside on a thread
  apart (`SpaceJob::LookAside`, `SpaceJob::MoveAside`), `sessions/spaces/forget.rs` and
  `deleted.rs`, the record's deleted spaces, and `app/sessions/spaces/delete.rs`, the plan's
  buffer, its question and what is forgotten once a move is done.
  A space's duplicates are `sessions/spaces/duplicates.rs`; the person's question is
  `app/sessions/spaces/duplicate.rs`, and the marks are `sessions/list/tree/space.rs`'s
  `Noted` and the worktree row's `branch_of_space`, over `Tree::branch_space`. `M`, moving a
  worktree to another space (step 9), is `app/sessions/spaces/move_worktree.rs`: its prompt,
  its question and the move of the records, the pull requests' through
  `SpacePulls::move_worktree`.
  An orchestrator's `space_add_repo`
  ([ADR 0161](adr/0161-an-orchestrator-adds-a-repository-to-its-space.md)) is
  `app/sessions/tools/add_repo.rs`, its rules `sessions/tools/add_repo.rs`': its looks are
  `space-add-repo`'s repository check, with `probe::main_checkout_as_named` and
  `probe::known`, kept with the space commands' pending checks (`app/sessions/spaces/agent.rs`).
- Project search (in-process and ripgrep-style,
  [ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)),
  git status and language servers stream results in asynchronously.
- An agent review's git and diffing run on a thread per review, `oso-review`
  (`crates/oso/src/review.rs`), started only from a trusted project's root. It lists the
  scope's files with `git diff --raw -z` (untracked files through a copy of the
  index, in a private `reviews/tmp/` under the state directory), reads old sides through one
  long-lived `git cat-file --batch` fed on a piped standard input, reads work tree files from
  the top a directory at a time following no link, and diffs each file with `similar` into
  `oso_core::review`'s hunks. A file whose signature did not change is not read again, and
  shown files go first. Each listing, the readings after it and the `Read` that ends them
  share a generation; refreshes asked for meanwhile are answered as one. Each file's hunks are
  refined there as it is read, within 50 ms a file. `RET`'s jump to the source waits with the
  comments' carries, the latest alone: it carries a line of the reviewed new side to the file's
  text now, the open buffer's or the work tree's, or builds a side as a text for a read-only
  buffer (`review/jump.rs`, glue in `app/reviews/visit.rs`). Before each request
  the root's identity is looked at again, and git never looks above the root
  ([ADR 0122](adr/0122-agent-review.md)).
- Each review also has a view thread, `oso-review-view` (`crates/oso/src/review/view.rs`),
  which lays out each file's section and builds the review buffer's whole text through
  `load::Builder`, compared with the text before, and builds the next only once the UI put
  the last in, so one text is in flight; with nothing changed it lays out nothing. The UI
  thread (`app/reviews.rs`) puts each text in at O(1), in order, while no prompt holds it, and
  frees what it replaces, the text, rows and highlights (`ReviewLeftover`), off the UI
  thread. The review menu's counts come from at most two `oso-review-count` threads
  (`review/count.rs`), an epoch per opening of the menu. A start in a space (ADR 0163) asks
  the project detector's thread for a repository's or worktree's project with no buffer, and
  one `oso-review-head` thread per pull request asked for `gh`'s head and the worktree holding
  it, before the review opens there. Its `p` asks the worktree jobs for the space's pull
  requests as its prompt opens, and each answer's rows go into the open list
  (`app/reviews/start/pulls.rs`, ADR 0322, as amended). A review buffer's added, removed and
  changed lines, headers and cards are bands the window fills behind its text for the rows in
  view (`Editor::review_cells`), and its gutter numbers the files' lines from its rows
  (`editor/gutter.rs`; ADR 0199).
- While the person chose two panes and an area shows the review, the view thread also lays
  out its old and new sides as two panes in step, filler rows padding the shorter side
  (`review/view/panes.rs`), and the UI puts both in as two more buffers of the review just as
  `app/reviews/layout.rs` switches each area to them, side by side from 104 columns, stacked
  below (ADR 0199). The editor carries the cursor across a switch by place, moves it off filler rows after
  each command, and drops the panes once no window shows them
  (`oso_core::editor` `reviews/panes.rs`; ADR 0122, step 11).
- The view thread also highlights each side of a text reading (`review/view/highlight.rs`):
  it opens each as a document no buffer owns on the syntax threads, through the
  `Documents` handle the app gives it (`app/reviews/highlight.rs`), keyed
  `SyntaxKey::Side`, files on screen first and at most 8 at once. The UI hands each report on
  to its review's view in O(1); the view projects its runs over the review's lines
  (`review/view/project.rs`) and sends a paint that lays out nothing, which goes in through
  `set_review_paint` at O(1), and the panes' through `set_review_panes_paint`. An open
  buffer whose text a file's new side is, handed to the view as an O(1) copy after each report
  it takes, gives that side's runs: all of them once the buffer is highlighted whole, when the
  side's own document closes; before that, those of its lines on screen (ADR 0122, step 9).
- A review is saved as it changes to `reviews/` under the state directory, one JSON Lines file
  per project and scope (`review/saved.rs`), by one `oso-review-store` thread
  (`app/reviews/store.rs`), which also reads a saved review back and builds its model with
  `Review::restore`, so that the UI thread puts it in at O(1), while the review's own thread
  lists and reads, its reports waiting; the first readings then carry it as any refresh does. The UI thread
  (`app/reviews/keep.rs`) hands over a snapshot, references to the model's readings and
  comments, a second after the last change, when a review closes (`Editor::take_closed_review`)
  and before oso goes or restarts. A restart's state names the reviews its windows show, which
  the new instance opens again once their projects are known and trusted
  (`app/reviews/handed.rs`; ADR 0122, step 6).
- A review's files pane is a narrow window at the left of its area, one row a file, whose
  text the view thread builds beside the review's while a window shows it
  (`review/view/files.rs`) and the UI puts in at O(1) (`app/reviews/files.rs`); the editor
  makes, follows and drops it (`oso_core::editor` `reviews/files.rs`). The view is told the
  review's filter and lays out only the files it matches (`review/view/filter.rs`; ADR 0122,
  step 6).
- A pull request's review lists its commits on its own thread once its sides resolve
  (`review/commits.rs`), and the app keeps them as a walk (`app/reviews/walk.rs`): each step
  opens or shows an ordinary review of one commit, linked to the pull request's, at most eight
  kept open, and the marks of the commit list are counted from them. The editor lays the list
  out above the review from the commits handed in (`oso_core::editor` `reviews/commits.rs`), and
  a commit's review shows its message under its title as `RowKind::Message` rows (ADR 0167).

### Configuration

User configuration is TOML: key bindings, menus, theme, fonts and per-mode
settings. It reloads on file change. Inside repositories, only EditorConfig is
read. See [ADR 0019](adr/0019-configuration.md).

- One file, `config.toml` in `$XDG_CONFIG_HOME/oso/` or `~/.config/oso/`
  (`%APPDATA%\oso\` on Windows). oso never writes it, and `--no-config` starts
  without it, without the record of trusted projects, and without the local agent rules,
  so the bundled rules apply.
- A thread in the tip crate's `config` (`config::Reader`) reads, parses and builds it at
  start and when a `stat` once a second, on focus or after a save sees it change, and the UI
  thread swaps the result in between keys (`app/configuration.rs`), dropping the old keymap
  on another thread. A bad file leaves the last good one, with messages.
- Until its first look is applied, nothing starts that reads `[sessions]`, `[terminal]` or
  `[spaces]` as it starts: sessions, terminals' shells, new spaces and agents' changing session
  tool calls wait in `app/held_starts.rs`, in order, for at most five seconds, and language
  servers wait in `app/starts.rs`
  ([ADR 0173](adr/0173-starts-wait-for-the-configurations-first-look.md), ADR 0138). A
  native resume, a fork or an adoption with no open file or terminal of its project waits there too,
  for the record of trusted projects' first report, within the same bound (ADR 0165, parts 4a
  and 4e); a resume in a worktree is then judged by its claim on its start thread; one in an issue space's own directory waits for `[spaces] root`, its space's gate
  judged once the configuration is read (ADR 0176).
- The record of trusted projects, `trusted-projects` beside the file, has a thread of its own
  (`config::TrustFile`, `oso-trust`): it reads the record with the file's checks, refusing a
  group too, and makes what `trust-project` and `untrust-project` changed in the file as it is
  then, through a part file renamed over it, and reads it back. The editor holds the record
  (`Editor::set_trust_list`) and asks it in `Editor::project_trusted`
  ([ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)). A root is
  kept by its `DirIdentity` (`git::dir_identity`): on macOS its volume's UUID and inode, which
  a restart keeps, and on Linux its device, inode and birth time
  ([ADR 0285](adr/0285-a-directorys-birth-time-on-linux.md)); a line of a device and inode written before is migrated once, on a thread
  of its own, `oso-trust-rekey` (`config/trust/migrate.rs`), as the spaces' and sessions'
  records are at recall on `oso-sessions-rekey` (`sessions::spaces::rekey`,
  `worker::rekey_recalled`, [ADR 0204](adr/0204-a-directorys-identity-that-a-restart-keeps.md)).
- `config::parse` is a pure function from the file's text to the user keymap, the menus
  in force, the settings and the problems, with their lines. The user keymap also leaves
  undefined each default key of a built-in menu the file removes
  ([ADR 0117](adr/0117-menus.md)). A syntax error rejects the file; a bad entry is skipped
  and the rest applies. See [ADR 0110](adr/0110-adr-0108-as-built.md).
- User keys are a keymap directly above the global one, which can also leave a
  key undefined. A setting applies at start and when its value in the file
  changes. See [ADR 0108](adr/0108-the-user-configuration-file.md).
- The app keeps the settings in force (`config::InForce`: the file's, or the compiled-in
  value of each it leaves out) and applies only those a look changes, so a choice made at run
  time stands. The theme shown last is remembered with the configured default then, in
  `oso/theme`, and wins at start while that default is the file's.
- The local agent rules file, `agent-rules/claude.toml` beside the file, is read on the same
  thread with the same checks and at most 256 KiB, compiled there over the bundled rules
  (`config/agent_rules.rs`), and handed to the sessions worker for every session at once; a
  file that fails to parse keeps the rules in force. Its format is in
  [agent-rules.md](agent-rules.md) ([ADR 0121](adr/0121-agent-sessions-and-spaces.md)).
- `[sessions]` says how a hosted session's `claude` starts: `claude`, its absolute path, and
  `env`, the names of more variables a session takes from oso's environment; the start thread
  reads them as they are in force when the session starts
  ([ADR 0121](adr/0121-agent-sessions-and-spaces.md), step 1). `steer_worktrees` puts the
  steering hook into a session's `--settings` (step 4); a native session's also turns Remote
  Control off ([ADR 0165](adr/0165-native-claude-sessions-the-route.md)).
- Indentation ([ADR 0115](adr/0115-indentation.md)): each buffer has an indentation setting,
  property by property from what the person set for it (`set-indentation`), then the EditorConfig
  files that apply to it, then its file's own text
  ([ADR 0392](adr/0392-the-indentation-of-a-file-from-its-own-text.md)), then the configuration's
  `[modes.<mode>]`, then the defaults, and knows where each came from (`describe-indentation`).
  The text is read on a thread of its own once it is all in and judged, or by the first command in
  the buffer, and never where it may hold secrets.
  The loader reads the EditorConfig files from the file's directory up, through the stop checks
  it shares with project detection (`project::upward`), before it builds the display map, and a
  thread reads them again after `C-x C-w`; parsing and matching are pure functions in
  `oso_core::editorconfig`. Indentation itself is computed on the UI thread at the key by
  per-mode rules in `oso_core::indent`, from the text alone, within a budget: no tree and no
  worker. CSS, JSON, HTML, JavaScript, TypeScript (JSX among them) and Go share one lexer with
  a dialect each, and YAML has rules of its own that never reindent a line
  ([ADR 0164](adr/0164-indenting-the-web-languages-and-go.md)). Ruby has a lexer and rules of
  its own, as Emacs's ruby-mode indents, and `RET` reindents a line it leaves that starts with
  `end` or a middle word such as `else`; C and C++ share one, as cc-mode's Stroustrup style
  at two spaces indents; Bash has its own, as sh-mode indents, and `RET` reindents a line it
  leaves that starts with `fi`, `done`, `esac` or a middle word such as `then`
  ([ADR 0215](adr/0215-indenting-ruby-c-c-plus-plus-and-bash.md)). In Ruby, `RET` after a line
  that opens a block with no `end` of its own adds one on a line of its own, judged by the
  lexer's nesting and the lines' indentation within the command's budget
  ([ADR 0217](adr/0217-ruby-s-end-on-ret.md)). Dart has a lexer and rules of its own, as
  `dart format` writes: a statement that goes on is laid out by how tightly its operators bind
  ([ADR 0343](adr/0343-dart-and-flutter.md)). So has Swift, as `swift-format` writes at four
  spaces, a chain's line after a closer going under it ([ADR 0346](adr/0346-swift.md)), Java, as its
  language server's formatter writes ([ADR 0356](adr/0356-java.md)), and Kotlin, as its official conventions
  say ([ADR 0359](adr/0359-kotlin.md)). Python's
  never move a line that starts a statement: they answer the levels it could have, which `TAB`
  cycles through and `DEL` goes back through ([ADR 0347](adr/0347-python.md)). A Makefile's
  recipe lines keep the TAB they start with, whatever the setting says: `indent` tells which lines
  they are, and `RET`, `TAB`, `M-i` and `C-x TAB` keep it
  ([ADR 0349](adr/0349-makefile-dockerfile-and-justfile.md)). SQL's rules go by the pieces
  `oso_core::sql` reads, and `RET` reindents a line it leaves that starts with a clause's word
  ([ADR 0348](adr/0348-sql.md)); XML's go by those of `oso_core::xml` ([ADR 0362](adr/0362-xml.md)), and
  Groovy's by those of `oso_core::groovy` ([ADR 0363](adr/0363-groovy.md)). Objective-C's are C++'s with its own added, in the
  same code ([ADR 0364](adr/0364-objective-c.md)).

### Persistence

There is no periodic auto-save and there are no backup files. If oso panics
outside a command or, on macOS, the OS ends it, unsaved buffers are written to a private
directory (mode `0700`, files `0600`, and on macOS access lists count, through
`oso_platform::file_meta`), skipping secret-looking files. See
[ADR 0013](adr/0013-persistence.md), [ADR 0051](adr/0051-m2-plan-decisions.md),
[ADR 0062](adr/0062-emergency-save-and-the-panic-hook.md) and
[ADR 0065](adr/0065-access-lists-on-private-directories.md).

The panic hook cannot read the editor, so the UI thread publishes to it (`emergency::Publisher`): after each
command, a save's report and a load's event, an O(1) rope snapshot of each buffer that is modified or
being saved, for only what changed. What a panicking command left is held back until a command ends normally, but for a save it started. The hook owns an `Arc` of that, and nothing is global. It tells where the panic
happened: outside a command on the UI thread it writes the copies before unwinding, on threads of its
own so that a panic in the writer costs one buffer and a blocked stderr holds nothing up. `exiting` writes the same
way unless the app agreed to the end (`saver::Agreement`). A copy is `<stem>.txt`, the exact text, and `<stem>.meta`, which says where it
belongs and is renamed in last. Recovery only ever offers one ([ADR 0064](adr/0064-recovering-an-emergency-copy.md)): threads read the directory, `emergency::Offer` holds what they found and what comes of an answer, commands only queue what a person asked, and a path in a `.meta` is never used to touch a file.

The UI thread also marks how long it has been handling an event (`emergency::BusyScope`, taken at
the app's entry points in `app/events.rs`, `app/draw.rs` and `app/saves.rs`), with the last command
that ran there, which `Publisher::enter_command` records. An event of 250 ms or more leaves a `warn`
line naming the kind of event and the command, and never a buffer or text
([ADR 0279](adr/0279-a-watchdog-for-a-stuck-ui-thread.md), step 1). A thread, `oso-watchdog`
(`emergency/watchdog.rs`), reads that mark once a second. When the UI thread has been in one event
for 5 s, it writes the copies as the hook does, with `why hang`, and says so on stderr. The hook and
the ending stand it down before they write, as they wait on purpose. Once the UI thread is back, at
the end of its turn, it removes that hang's copies, as the text is live again, and tells the person
to report it (step 2). A panic that ends the process, and a hang, also leave a crash record in
`crashes` under the state directory (`emergency/record.rs`): where and the stack, or what hung and
for how long, and never text. The next start's check thread announces one not yet seen, once, and
keeps the newest 20 (step 3).

Saving never touches the file until the whole new text is safely beside it. A
command checks the buffer, ensures its final newline as an edit, and queues a job
with an O(1) snapshot of the rope (`Editor::start_save`). The host takes the job
after the command and runs it on a thread (`saver`): a temporary file in the file's
own directory, the file's owner, access list and mode, fsync, a check that the file on disk is
where and what the buffer last read or wrote (its real location, modification time and
size, and its device and inode where the system has them, the baseline on `Buffer`), rename, and fsync of the directory. A file changed by
anything else is kept, and the buffer stays modified. A symbolic link stays a link, and hard links
break. `C-x C-c` and the window's close button ask before exiting while a buffer is modified
or a save runs, and on oso's own macOS layer so does a person's request to quit, from the Dock
or another app, while the end of the session is never refused
([ADR 0084](adr/0084-a-persons-quit-asks-as-c-x-c-c-does.md)), and a save still running at exit gets to finish. A save that found its file
changed asks before going over it, and replaces it only if it is still what that save found.
In a mode of `[save] format`, the person's save first waits at most 1 s for the buffer's language
server to format it, on a deadline of the event loop, and is written whatever comes
(`Editor::save_formatted`, `app/servers/format/on_save.rs`,
[ADR 0343](adr/0343-dart-and-flutter.md)). See
[ADR 0059](adr/0059-safe-save-and-the-exit-guard.md) and
[ADR 0072](adr/0072-floating-windows-the-minibuffer-and-questions.md).

The exit's question also names the work under way in terminals and native sessions, which the
host notes on each buffer and `oso-core` judges (`Buffer::is_busy`): a hosted or native
session's turn, or a question it asks, from the sessions' worker (`Editor::set_session_turn`),
and in another
terminal a job, which `oso-term` reads from the PTY's foreground process group when it looks at
its flags (`Editor::set_terminal_job`). `w` (`quit-when-idle`) leaves a flag on the editor; the
host exits as a confirmed `C-x C-c` once no terminal or session has been busy, no session has printed and
none is starting for 2 s, with no prompt open. If more is at risk by then than the question
named, it asks nothing, as no question opens from a background event: the wait stops and the
echo area says why (`app/idle_quit.rs`, [ADR 0133](adr/0133-keeping-terminals-over-an-update.md),
step 5).

### Restarting the installed oso

`oso-restart`, the person's command, moves a release build's terminals, sessions and unsaved
text to the binary installed in its place
([ADR 0133](adr/0133-keeping-terminals-over-an-update.md)). The state, its texts, its terminals
and the requests live in `carry/`, shared with `oso dev`'s restart. The instance going checks
its own binary, by the path it had at start, owner and mode up to the root, and starts it with
one end of a socket pair as its descriptor 3. Its `oso-restart` thread plays the supervisor,
asking its own UI thread the requests the dev socket brings and the new instance over the pair;
the new instance's `oso-carried` thread answers. The masters go over the pair and are read only
once the instance going has gone. No socket listens, none of the dev methods ship, and the agent
channel is off while the restart is under way.

While a native session has a turn under way, asks the person, is starting or is being
interrupted, or while git or a file operation runs, `oso-restart` waits for it first, with no question
([ADR 0165](adr/0165-native-claude-sessions-the-route.md), part 4b): `Editor::restart_when_idle`
holds the wait, so `C-g` and `C-x C-c` cancel it, and the host begins the restart once
nothing has held it for 2 s (`app/restart/wait.rs`, with `IdleClock`). Terminals do
not hold it, as they are carried; nor, where the native sessions are carried running, does a
turn or a card (ADR 0281, section 3, `native/holds.rs`). Where they are not, the restart then
stops each native session's process,
waits for each end as an event, and names the sessions in the state (`carry::natives`); the
new instance resumes them once the instance going has gone, which `import-terminals` says
with no terminal too, and a restart that stays resumes them here (part 4c,
`app/sessions/hosting/native/restarting.rs`); how each went is said by its `resumed.rs`.
The state names the windows that showed a transcript too (`carry::native_windows`), which show it
again within the import, or once the record of sessions is read (part 4c-2, `windows.rs`).
A native session's stream can pause, and be adopted by the instance that takes it over
([ADR 0281](adr/0281-native-sessions-carried-over-oso-restart.md), step 3): its writer writes
what waits, then its readers stop between lines (`sessions/stream/pause.rs`), and the process it
adopts is known by its id and start time (`sessions/stream/process.rs`). The reader keeps the
CLI's own lines the new instance reads again (`sessions/stream/kept.rs`), and hands them on with
the pause. `oso-restart` pauses each native session that runs.

When the window gains focus, a thread of `carry::notice` looks at the binary's path off the UI
thread. Once the file there is not the one this instance started from (device, inode,
modification time or length), the echo area says once that it changed and that `oso-restart`
would start it, or why it would refuse it. oso never restarts by itself.

### Starting as a macOS app

LaunchServices starts `oso.app` with launchd's environment, in `/`
([ADR 0187](adr/0187-oso-starts-as-a-macos-app.md)). With the bundle's `OSO_LAUNCHED_AS_APP`,
`main` has `crates/oso/src/launch.rs` run the account's login shell once, before any thread,
through the process module: a fixed command, killed with its group at 2 s, whose environment is
merged into oso's (its `PATH` replaces launchd's, other names only fill what is missing), and
the directory becomes the home. A failure keeps launchd's environment and says why in
`*Messages*`. The marker leaves oso's environment; `oso-restart` gives it to the instance it
starts, which takes the environment again. Without the marker nothing runs.

## Security architecture (summary)

- Projects open in **restricted mode** until trusted with `M-x trust-project`.
  Trust is stored in user config, never in the repository
  ([ADR 0009](adr/0009-project-trust.md),
  [ADR 0114](adr/0114-projects-trust-finding-files-and-searching-a-project.md)).
- Child processes are spawned only through `oso-platform::process`, and a
  lint enforces this. oso contains no network code
  ([ADR 0010](adr/0010-process-and-network-policy.md)). In builds with the
  `browser` feature, CEF, and the daily `/usr/bin/curl` that fetches it and
  the extensions' packages, reach the network, and CEF starts its own helpers
  ([ADR 0206](adr/0206-a-browser-in-a-pane-through-cef.md)).
- Git status is read in-process with `gix`. Commands defined in git config are
  never run ([ADR 0011](adr/0011-git-integration.md)).

Full details are in [`security.md`](security.md).

## Development tooling (dev builds only)

- **Hot reload:** config and shader reload on file change. Code changes
  trigger an incremental build, then a restart with in-memory state handoff
  ([ADR 0002](adr/0002-dev-hot-reload.md)). The `oso dev` supervisor
  (`just dev`) drives the build and restart, and the old instance exits only
  after the new one has imported its state
  ([ADR 0023](adr/0023-control-socket-protocol-and-restart.md)).
  - It polls the sources, and spawns cargo and the new binary through
    `oso-platform::process`.
  - The state holds paths and positions, and the new instance reads every file
    without edits from disk ([ADR 0047](adr/0047-process-spawning-and-restart-handoff.md)).
    The text of modified buffers, the marks, the kill ring and the histories are
    carried as items the state names by length: `export-text` gives them in pieces
    from an O(1) snapshot, the supervisor relays one piece at a time, and
    `import-text` builds them off the UI thread. Undo history is not carried
    ([ADR 0051](adr/0051-m2-plan-decisions.md),
    [ADR 0090](adr/0090-oso-dev-carries-unsaved-text.md)).
  - A modified buffer that may hold secrets holds the restart, as a running save
    does, and the supervisor asks before it starts anything. Why a restart waits, and
    a failed build's errors, reach the echo area and `*Messages*` through
    `dev-message`. An instance goes only when it says so itself: the supervisor
    never kills, the `exit` it sends carries the generation of the export, and an
    instance whose text has changed since refuses. If the old one refuses, the new
    one goes unless it has been edited too, and then both stay. Instances run in
    process groups of their own, so Ctrl-C ends the supervisor and leaves their
    windows ([ADR 0055](adr/0055-oso-dev-never-loses-unsaved-text.md)).
  - Running terminals go too, on Unix
    ([ADR 0120](adr/0120-the-terminal.md), step 11): each terminal's thread stops reading
    its PTY and writes libghostty-vt's snapshot of it, which travels as an item in base64.
    Past 64 MiB in all, the largest go without their oldest lines (`carry/shares.rs`, ADR 0133).
    After the import, the old instance hands the supervisor each PTY's master with
    `SCM_RIGHTS` (`hand-over-terminals`), the `exit` that follows lets the terminals go,
    nothing hung up, and only once it has gone does the new instance get the masters
    (`import-terminals`) and read where it stopped. One instance reads each PTY at a time;
    a restart that stops short leaves the terminals with the old one, which reads again.
    Only the instance's parent gets terminals. A hosted session keeps its id, space and
    baseline, and its bridge finds the new instance through the `<pid>-follows` record
    beside its socket.
  - The pipes of native sessions whose `claude -p` runs go the same way
    ([ADR 0281](adr/0281-native-sessions-carried-over-oso-restart.md), steps 4 and 5b): after the
    masters, at most 21 sessions' a request (`hand-over-pipes`, then `import-pipes` before
    `import-terminals`), with `native_carried[]` in the state, and only to a new instance that
    says `native_pipes`. Over `oso-restart`'s pair they go as `take-pipes` lines. The new
    instance takes each session over (`app/sessions/hosting/native/adopt.rs`): its transcript
    read again, then its stream where the instance before stopped, its cards made again from
    the CLI's own lines; one that fails a check is resumed instead. On Unix, the new
    instance's hello and `version` say `native_pipes`. The instance going pauses each session
    within the terminals' export, writes its entry, hands over copies of its pipes and leaves
    its process out of the exit's kill (`app/sessions/hosting/native/going.rs`). While the
    sessions are carried, a turn or a card does not hold the restart, and a turn's open requests
    go as the CLI's own lines. A new instance that does not say `native_pipes` (an older build)
    gets the sessions ended and resumed: under `oso-restart`, the restart stays, waits for them
    to be idle as part 4b does, and ends them first. A process that ended in the gap is resumed
    in the new instance; one whose output ends once it was taken over stops, saying it came over
    `oso-restart`. A restart that stays after the pause has every paused stream read on here.
  - Over `oso-restart`, a new instance that says `host_looks` first looks at the host of each native
    session that runs through one (`look-hosts`, `sessions/hosts/restart_look.rs`; [ADR
    0312](adr/0312-a-host-per-native-session-that-outlives-oso.md), "The hosts looked at before a
    restart, as amended"). With one it could not attach, it is stopped before the export; that
    session alone is waited for and ended, and the restart starts once more
    (`app/restart/hosts.rs`).
  - The new instance's hello and `version` also list the drivers it knows (`native_drivers`,
    [ADR 0341](adr/0341-agent-drivers-per-session.md)). A state that carries a session running on
    another is refused, and the old one keeps everything; one to resume is left alone.
  - The same state and order carry the installed oso over `oso-restart`; see "Restarting the
    installed oso" above.
- **Control socket:** agents can send keys, run commands, read state and take
  screenshots ([ADR 0016](adr/0016-dev-control-socket.md)). The protocol is
  JSON Lines, and `oso ctl` is the client
  ([ADR 0023](adr/0023-control-socket-protocol-and-restart.md)).
  - The transport lives in `oso-platform::control`: a Unix domain socket in a
    private `0700` directory, with a peer user check. Windows is not
    supported yet ([ADR 0032](adr/0032-control-socket-transport.md)).
  - Background threads read and parse requests. They reach the UI thread as
    user events, through the app's `Waker`, and replies return over a channel. Keys from the
    socket take the same path as keys from the window.
  - `screenshot` renders the frame again offscreen (`App::capture_frame`, in every build
    for the channel's `picture`, ADR 0259), opaque and undimmed unless it asks
    `as_presented` (ADR 0260). Readback, PNG encoding (`channel/png.rs`) and the file write
    run on a background thread.
  - `run-command` runs a command through the same registry as keys.
    `get-state` copies only what the selected window shows, and `get-text`
    works from an O(1) snapshot on a background thread, checking its limit
    before copying, so the UI thread's work does not depend on the buffer's
    size.
  - Buffers that may hold secrets give no text and no pixels. The loading
    thread follows the path, and `Buffer::is_secret` holds the verdict, so
    the UI thread never touches the file system for this
    ([ADR 0044](adr/0044-control-socket-trust-and-secret-buffers.md)). While one is shown,
    `get-state` leaves out what an edit or a save there changes and the keys and prompts around
    it, and no restart is handed over
    ([ADR 0079](adr/0079-state-and-restarts-around-a-secret-buffer.md)).
  - `take-timings` reports key latency, startup and load times to benchmarks,
    and `open-file` visits a file with the window up, so that opening can be
    timed apart from startup
    ([ADR 0046](adr/0046-performance-regression-checks.md)). Keys and frames around a
    buffer that may hold secrets stay out of them
    ([ADR 0060](adr/0060-timings-while-a-secret-buffer-is-shown.md)), and so do its loads. While
    one is shown, the log keeps warnings and errors only
    ([ADR 0078](adr/0078-load-times-and-log-lines-around-a-secret-buffer.md)).
- **Agent channel:** the one control entry point in release builds, off until the person
  runs `agent-channel-start`, for agents such as Claude Code through `oso mcp`
  ([ADR 0085](adr/0085-agent-channel-and-oso-mcp.md)), beside the sessions' socket, which
  takes only native sessions' bridges' early claims (below).
  - `crates/oso/src/channel/` serves `<pid>-agent.sock` in the same private directory through
    `oso-platform::control`, which is built in every build. Its methods are `version`, `state`,
    `commands`, `run`, `cancel`, `open`, `text`, `diagnostics` (ADR 0138, step 11) and `outline`
    (below), and the session tools' methods
    (`channel/protocol/sessions.rs`, ADR 0121), over the JSON Lines framing in
    `channel::wire`, which the dev socket shares, and no dev method. A session tool that asks
    the person holds its reply until they answer (`channel/server/held.rs`).
  - A picture of the window for agents (`picture`, the tool `screenshot`;
    [ADR 0259](adr/0259-a-picture-of-osos-window-for-agents.md)): `channel/picture.rs` plans
    it on the UI thread, the areas of the windows `sight::window` lets agents read and the
    floats over them, from the frame's own pane list. `App::capture_frame_with` draws
    the frame offscreen as for the dev socket's `screenshot`. The `oso-agent-picture` thread
    paints over everything else, scales to 1,280 pixels and encodes an RGB PNG
    (`channel/png.rs`), then wakes the UI to log the outcome (`UserEvent::AgentPicture`).
    One at a time, at most two a second (`picture::Pace`).
  - The screen as text for agents (`screen`;
    [ADR 0294](adr/0294-the-screen-as-text-for-agents.md)): `channel/screen.rs` writes each
    window's rows as `Editor::drawn_screen_of` lays them out and `row_clusters` draws them, its
    point, region and modeline, on the UI thread, at most 256 KiB. `channel/sight.rs` is the one
    rule both it and the picture follow: which windows may be read (`sight::window`), when no
    window's rows may be given (`sight::hold`), the modeline's segments (`sight::modeline`), and
    what of a prompt and the echo area is told, which `state` follows too.
  - The definitions of a file for agents (`outline`;
    [ADR 0350](adr/0350-code-outlines-and-symbol-places-for-agents.md)): `app/agent/code.rs`
    takes from the open buffers, on the UI thread, which files they withhold and which have
    unsaved edits. The `oso-agent-code` thread, started at the first call, opens and judges the
    file (`loader/agent.rs`), reads it from disk, parses it and writes the rows
    (`channel/outline.rs`). One at a time, 8 waiting, within 8 s; a second thread starts only
    while the first hangs.
  - `<pid>-ran.sock` (`channel::start_ran`, `channel/ran.rs`) hears the hooks of the workers in Claude Code's own
    interface, while one runs or starts ([ADR 0352](adr/0352-a-workers-report-checked-by-oso.md), section 5).
    `sessions/settings.rs` passes the hooks, `sessions/ran/hook.rs` is `oso hook ran`, and
    `sessions::driver::claude::wire::hooks` reads what Claude Code gives it. `sessions/ran.rs` judges each caller on the
    thread that accepts and keeps each worker's record (`sessions::report::record`), which a thread a line feeds; the UI
    thread is not woken. `app/sessions/hosting/ran.rs` says which workers run.
  - A session's `tell_person` ([ADR 0393](adr/0393-a-session-tells-the-person.md)) is judged by `sessions::tells` and carried out by `app/sessions/tools/tell.rs`;
    `app/sessions/watch/telling.rs` keeps what nobody has seen, and `app/sessions/hosting/native/notice.rs` puts its block at the transcript's end.
  - The same server serves `<pid>-session.sock` (`channel::start_sessions`,
    `server::Policy::Sessions`) while a native session runs or starts
    ([ADR 0165](adr/0165-native-claude-sessions-the-route.md), step 2): only a native
    session's bridge, by its claim (`sessions/hosted/claims.rs`), for that claim alone:
    `oso mcp --claim` connects as `initialize` comes and lists no permission tool
    ([ADR 0195](adr/0195-a-native-sessions-requests-over-its-own-stream.md)). A native session's
    requests come on its own stream, as its line names `--permission-prompt-tool=stdio`:
    `sessions::driver::claude::wire::permission` reads a `can_use_tool` and a `control_cancel_request`
    and writes the answer, which never names `toolUseID`; `sessions/stream/read.rs`'s reader makes
    a call's block as it reads it, and `write.rs`'s writer keeps a place for answers beside the messages and
    makes their lines of the common `event::ask::Reply`. A stream holds the `sessions::driver::Driver` that
    makes and reads every line of its session, but for a side question's (ADR 0341, step 3); the answer's
    body is `channel::protocol::permission::result`'s. The queue
    of requests is `sessions::native::asks`, each with oso's `RequestId` and the CLI's id, which
    it answers once, never after a cancel; which a space's
    orchestrator may answer, and how much of one it is listed, is `sessions::native::stand_in`
    ([ADR 0186](adr/0186-a-spaces-orchestrator-answers-its-workers-tool-calls.md)), its
    `request` field `app/sessions/tools/reads.rs`'s, and its `session_answer` the rules of
    `sessions::tools::answer` and the app's `app/sessions/tools/answer.rs`, which answers as
    the person's card does (`Answer::Allow(By)`); and the app finds each request's call in the
    session's rows (`app/sessions/hosting/native/permissions.rs`). A call is asked in the
    conversation ([ADR 0182](adr/0182-a-native-sessions-requests-in-its-conversation.md)):
    `sessions::native::request` makes its block on the stream's reader thread, over `review::diff`, and
    `permissions/request.rs` puts it in the transcript's tail and docks its line, with what was read
    of it (`request/read.rs`, looked at after each event and as `app/draw.rs` presented a frame), its
    gate (`request/gate.rs`), why a key did not answer (`request/refused.rs`), its keys (`request/keys.rs`), the question before one not read
    (`request/ask.rs`), what point moved by oso is not the person's going there
    (`request/point.rs`; point goes to none by itself, ADR 0315) and the head of a tall block (`request/head.rs`). Questions are asked
    in the conversation too (ADR 0182, R2b): their input read whole by `sessions::driver::claude::wire::questions`
    and the block of all a call's questions made on the socket's thread (`request::questions::Asking`),
    and they are answered together in one float, `*questions: NAME*` (`Mode::Questions`), a
    request float `C-c C-j` opens over the session's window (ADR 0310): its picks in
    `request::picks`, its text in `request::float`, opened, written and read in
    `permissions/request/float.rs`, its keys in `request/picking.rs` and its send's gate in
    `request/gate.rs`. A plan is a form of its own (`sessions::native::plan::Approving`, ADR 0353), read of the call by
    `sessions::driver::claude::wire::plan`: its text drawn whole, and what of it was read in its own bytes
    (`sessions::native::plan`), drawn for its rows' width by `request/plan.rs`. What each form's keys do is decided in
    `request/keys.rs` alone, and an answer of another form's is dropped in `permissions/answer.rs`. What is left before
    an approval is shown by `answer/plan/read.rs`, and `answer/plan.rs` has its approvals and its edit. What answers runs only as the person's key is pressed (`dispatch/answers.rs`). The
    composer's chords answer a call and a plan (`composer_answers` in `permissions/request/keys.rs`),
    through the one gate with the composer as the place
    ([ADR 0308](adr/0308-the-composer-floats-over-the-transcript.md)). A plan's
    approval asks in `answer/plan/ask.rs`, and `answer/front.rs` tells the agent channel
    (`app/agent/requests.rs`) where a request waits. What stands after a transcript's rows, the
    messages being sent (`sessions::native::render::sending_rows`), the queue's and the block, is
    `sessions::native::tail`'s.
  - `oso mcp` (`channel/mcp.rs`) is a subcommand of the oso binary that opens no window: MCP's
    JSON-RPC on stdin and stdout, with the tools `state`, `text`, `diagnostics`, `outline`, `commands`, `look`,
    `change`, `open` and `cancel`, which takes back a question the agent's change opened
    (ADR 0093), `permission` for a native session's bridge only (ADR 0165), and the session tools (`channel/mcp/session_tools.rs`, ADR 0121). It connects on the first tool call, asks the channel's `version`
    first, and connects again after oso restarts: on the next call, or by itself for a hosted
    session's bridge (`channel/mcp/again.rs`, ADR 0121). A thread reads each connection
    (`channel/mcp/connecting.rs`), so that its end is heard between calls.
    A call caught in a restart's gap (`channel/mcp/gap.rs`, ADR 0281) that was sent and got no response is "outcome unknown" and
    never sent again; one that did not reach oso, or that oso refused as restarting
    (`channel/server/restarting.rs`), is held up to 20 s while its connection broke within the
    last minute and a restart is likely, then "not executed". It looks through every instance's socket
    only while it knows none to use, at most once each 5 s, since each look counts toward each
    instance's connections a minute. stdin is read on a thread of its own
    (`channel/mcp/stdin.rs`): the end of stdin, or a cancel naming the call in flight, closes
    that call's connection, a cancelled request that still waits never runs, and at most 8
    lines wait, so a cancel is never stuck behind them. To use it with Claude Code:
    `claude mcp add --scope user oso -- /absolute/path/to/oso mcp`, then `M-x
    agent-channel-start` in oso, and `y` to the question when Claude Code first calls a tool.
  - `open` visits a file that exists, unshown, through `app/agent/open.rs`, and shows it at
    its line once the loader has judged it ordinary and read it; one judged otherwise is
    dropped. A file a buffer already holds, by its path at once or by device, inode, time and
    size once loaded, is shown in that buffer instead, if the channel may show it
    (`dispatch::unshowable`, which `switch-to-buffer` asks too), and that buffer keeps its
    mark (ADR 0094). A hosted session's file, while its space is away, as every space is with
    spaces off, is not shown in the frame: it is shown beside the session in that space's tree,
    put in the frame for a visit (for a session in no space, the tree of spaces off, while a space
    is in front)
    within the event (`sessions/spaces/visit.rs`, `sessions/spaces/beside.rs`), and the echo
    area says so. Such a session's `run` runs there too, for the commands
    `app/agent/away.rs` lists; its `state` and `screen` read that tree, `screen` by the same
    rule (`channel::sight`), as do `text` of the region and `diagnostics` with no buffer named,
    and `screenshot` is refused (ADR 0292). Until its open is done, a buffer the channel is opening is left out of
    `state`, `text`, `switch-to-buffer` and the dev restart's handoff. `text` copies rows or the region off the UI thread (`channel::text`), and `diagnostics` makes its answer off it too, from the sets and the servers' reports the UI thread shared (`channel::diagnostics`, answered by `app/agent/reads.rs`); it never gives a buffer `text` refuses, nor the servers' reports of such a buffer's file. A buffer
    the channel opened is marked, and `save-buffer` run for the agent asks the person before
    saving it. A save a command run for the agent queued, or the person's `y` to its question,
    goes through `saver::spawn_for_agent`, which refuses it on the saving thread, right before
    it writes, when a name it writes through or where that leads is in oso's configuration
    directory or is what an entry of it leads to, by canonical path or by device and inode
    (ADR 0108). The `run` reply waits for that save's end, up to 8 s, then says it still
    saves. `ArgSpec::Text` and `insert` take text, and `switch-to-buffer` a buffer's name that
    `C-x b` lists: `Dispatcher::run_for_agent` resolves it once and shows that buffer, unless it
    may hold secrets, is still loading or has keys of its own, such as `*Emergency Copies*`
    (ADR 0094, ADR 0095); `dispatch::args` maps a given argument
    for the dev socket and the channel alike. A count, which repeats a command's work, is at
    most 10,000 either way, as ADR 0044 has it; a number such as a line is a value, and goes
    as given. A reload of a file the channel opened checks it as `open` does, and a reload
    that finds the file elsewhere makes the agent's save of it ask. An `oso dev` restart keeps
    the mark: the buffer's handoff entry says `"opened_by_agent": true`, only when it is.
  - What opening or saving starts runs for the channel only when it is oso's own work in its
    process, such as the final newline and the whitespace cleanup. From M4, each kind of thing
    opening or saving starts declares `Runs::InOso` or `Runs::Program` in `oso-core`; a
    `Program` kind for an agent's open or save marks the buffer instead, and the person's next
    command there, or next save of it, lets it run (ADR 0118). Nothing in M3 is `Program`. The
    kinds are `oso_core::buffer::Start`, with the buffer's two marks; `Editor::starts_on_open`
    and `starts_on_save` decide, `Dispatcher::execute` and a click into a window let an open's
    mark go (`Editor::note_persons_command`), and `app/starts.rs` settles each open once its
    file has loaded, its project is found and the trust record is read, and each save as it
    ends (ADR 0138, step 1). The language servers are the first `Program` kinds.
  - Each `Command` has a `reach` (`Look`, `Change`, `Person`), and the channel refuses `Person`
    commands. `Dispatcher::run_for_agent` checks the argument against the spec and runs the
    command inside `Editor::for_agent`, so the prompts it opens are the agent's.
  - Each connection waits for the person's yes, asked on its first request: one that sends
    nothing within 2 s is closed unasked, as probes do. Threads read and wait, and
    `app/agent.rs` asks and answers on the UI thread. The channel runs nothing while a buffer
    that may hold secrets is shown, while the person is in a prompt, a key sequence or a
    composition or typed in the last second, or while its own question is open. A question it
    causes is answered from the window. Its kills stay in oso's kill ring.
  - The connection question names the process as it reports itself, and its parent, from
    `ControlStream::peer`.
- **Dev profile:** dependencies are optimized and oso is not, to keep the
  tip-crate rebuild within 2 s ([ADR 0024](adr/0024-dev-build-profile.md)). oso keeps
  line tables only, so backtraces keep file:line
  ([ADR 0139](adr/0139-line-tables-and-pruning-build-outputs.md)).

Hot reload and the control socket are behind cargo features (`dev` in each
crate that has dev-only code, enabled through `oso/dev`) that release builds never enable. The agent channel is not:
it ships, off by default. CI checks
this with `just release-safety`
([ADR 0032](adr/0032-control-socket-transport.md)).
