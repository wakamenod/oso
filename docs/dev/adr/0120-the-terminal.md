# 0120. The terminal

- Status: Accepted, amended by 0132, 0133, 0137, 0141, 0143, 0154, 0156, 0169, 0173, 0183, 0202, 0203, 0302,
  0261, 0394 (a terminal has `XDG_RUNTIME_DIR`) and 0324 (semi-char mode keeps `M-=`, `M-+`, `M--` and `M-0`);
  0121's "A scrolled-back terminal's state, as amended" (2026-11-29); "The archive's CPU, as
  amended" (2026-12-06); "OSC 52 writes and links, as amended" (2026-12-12);
  0133's "Scrollback that does not fit, as amended" (2026-12-20); "Output settles before a
  snapshot, as amended" (2026-12-23)
- Date: 2026-11-12

## Context

M4 is "develop oso in oso" ([roadmap](../roadmap.md)), and its first item is a terminal. The author
uses no separate terminal app: their Emacs terminal does shell work, `cargo` and `just`, `ssh`,
full-screen TUIs and images. oso's terminal has to replace it, not only host an agent. Claude Code
runs in it as its official TUI ([ADR 0031](0031-claude-code-integration.md)). The author's Emacs
setup stutters because everything runs on one thread, so speed comes first here too.

This ADR is the terminal alone. Sessions of agents, their state and the `claude` command are
ADR 0121's, and reviewing what an agent changed is ADR 0122's, both later. This ADR provides what
they need from a terminal and nothing of theirs.

What is decided already:

- **A terminal is a view of its own** that renders a cell grid directly, and opening one is allowed in
  a restricted project, as an explicit action ([ADR 0015](0015-terminal.md)). ADR 0015 chose
  `alacritty_terminal`; [`open-questions.md`](../open-questions.md) then asked, on 2026-11-07, to build
  with both it and libghostty-vt when M4 starts, and decide in an ADR. The escape-sequence policy so
  far: no OSC 52 reads, no sequence that echoes data back, and an OSC 8 link shows its real target
  before it opens.
- **The agent channel ships in release builds, off by default** ([ADR 0085](0085-agent-channel-and-oso-mcp.md)).
  Each command declares its reach (`Look`, `Change`, `Person`); anything that spawns a process or
  shows what a buffer that may hold secrets withholds is `Person`.
- **Only `oso-platform::process` spawns,** with an allowlisted environment, an executable from an
  absolute path or a filtered `PATH`, and a log line per spawn ([ADR 0010](0010-process-and-network-policy.md),
  [ADR 0047](0047-process-spawning-and-restart-handoff.md)). It is behind the `dev` feature, and
  `just release-safety` checks that its marker is in no release binary. Opening a file or a project
  never executes anything ([ADR 0009](0009-project-trust.md)).
- **oso has no network code** ([ADR 0010](0010-process-and-network-policy.md)). Image decoders are
  pure Rust or isolated ([`security.md`](../security.md), T10).

The forces, in the order of the project's priorities:

- **Speed.** A `cat` of a large log, or a TUI redrawing its whole screen, must not cost the UI thread
  a frame. No work on the UI thread may grow with the bytes a program prints. Key press to photon is
  p99 ≤ 8 ms ([roadmap](../roadmap.md)).
- **Security.** Terminal output is untrusted input: a file `cat`ed, a page an agent fetched, a remote
  host over `ssh`. An escape sequence is T7 in [`security.md`](../security.md), and an agent steered
  by text it read is ADR 0085's threat. A terminal is also the first thing a release build spawns.
- **Self-hosting.** The author will run agents in an oso started by `oso dev`, and each edit to oso's
  source restarts it. A restart that ends the terminals ends the agents mid-turn.

### The two engines

- **`alacritty_terminal` 0.26.0** (Apache-2.0), read from its source:
  - pure Rust; `Term` parses through `vte` 0.15 and keeps a grid with scrollback, damage tracking, the
    kitty keyboard protocol, OSC 8, synchronized updates (mode 2026), bracketed paste and mouse modes;
  - everything that would answer the program or reach outside goes to the embedder as an `Event`
    (`ClipboardStore`, `ClipboardLoad`, `ColorRequest`, `TextAreaSizeRequest`, `PtyWrite`, `Title`,
    `Bell`), so the policy can live in oso's listener;
  - no OSC 7, OSC 133, OSC 9 or 777, no images, and no hook for sequences it ignores;
  - its `tty` and `event_loop` modules spawn the shell with `std::process::Command` themselves, and
    are always compiled.
- **libghostty-vt**, the engine of the author's Emacs terminal (ghostel):
  - has OSC 7, OSC 133, the Kitty graphics protocol and the rest of Ghostty's terminal;
  - is Zig, so a Zig toolchain on three OSes, and has no official Rust binding;
  - parses untrusted output in code that is not memory safe;
  - herdr, a terminal host for coding agents, vendors it with local patches and generated bindings of
    about 465 KB, and runs Claude Code's TUI on it.

### What others do

- **vterm** (Emacs) wraps libvterm, a C library. Every key goes to the terminal except a list (`C-c`,
  `C-x`, `C-u`, `C-g`, `C-h`, `C-l`, `M-x`, `M-o`, `C-y`, `M-y`); `C-q` sends the next key as it is.
  `vterm-copy-mode` freezes the buffer for Emacs commands. The shell can call Elisp functions the
  user listed (`vterm-eval-cmds`) through an escape sequence.
- **ghostel** (Emacs), the author's terminal, wraps libghostty-vt. Beside its terminal buffers it
  has project terminals (`ghostel-project`, `ghostel-project-list-buffers`), shell commands that call
  listed Elisp functions (`ghostel-eval-cmds`), and terminals as the backend of `compile` and comint
  (`ghostel-compile`, `ghostel-comint`). The author adds **popterm**, a terminal in a child frame that
  one key shows and hides, at the top, center or bottom.
- **eat** (Emacs) is pure Elisp, with semi-char, char, Emacs and line modes, shell integration and
  Sixel images. **term.el** has char and line modes, escaped by `C-c`, and is slow with heavy output.
- **WezTerm** has its own parser, lets OSC 52 write the clipboard, and shows Kitty, iTerm2 and Sixel
  images. Its `portable-pty` crate does ConPTY on Windows.
- **Ghostty** asks before OSC 52 reads (`clipboard-read = ask`), lets it write
  (`clipboard-write = allow`), warns before a paste that could run a command, and does not report the
  title (`title-report = false`) unless set.
- **Zed** renders `alacritty_terminal`'s grid in its own GPU UI.
- **VS Code** uses xterm.js and node-pty. Its pty host is a separate process, so terminals survive a
  reload of the window. It warns before a multi-line paste, and does shell integration with OSC 633
  and OSC 133.
- **herdr** keeps a background server that owns every PTY, hands live PTYs to a new server on upgrade,
  and counts work per byte × panes × clients as the hot path to benchmark. It reads an agent's state
  from the screen, the title's spinner and OSC 9;4 progress, after its hook-reported state went stale
  (v0.6.7); ADR 0121 builds on that.

## Decision

The author accepted this ADR on 2026-11-12, through the coordinator. They chose the first option (a)
of every question under [Questions](#questions) but Q14, where they chose both, and asked for more on
Q5 (project terminals, a floating terminal, shell commands that run oso commands, and the terminal as
the backend of compile and comint), Q12 (`C-s`, `C-k`, `M-p` and `M-n`) and Q18 (the shell and
whether it is a login shell, in `config.toml`). The text below describes all of it. How the extras
are made safe (the shell's commands, the `cd` the floating terminal types, a search while output
arrives, the seam for compile) is this ADR's design of what they asked, sent back to them through
the coordinator with it. The steps are under [Steps](#steps).

### The engine and the crates (Q1, Q2, Q3)

- **The engine is chosen by a time-boxed comparison (Q1),** the first step: both engines behind one
  trait, fed the same recorded and generated output, measured on the criteria below, in at most three
  days of work. The result and the choice are written into this ADR's "As built" at step 1.
  `alacritty_terminal` is kept unless libghostty-vt is clearly better on what the author needs,
  enough to pay for Zig and memory-unsafe parsing.
  - **Correctness:** the Claude Code TUI (recorded from a scratch session, scrubbed), `vim`, `htop`,
    `less`, `lazygit`, wide and combining characters, and `vttest`'s basic screens.
  - **Speed:** parse throughput, the time to build a snapshot, and memory per 10,000 lines of
    scrollback.
  - **Cost:** clean build time and toolchain on macOS and Linux, binary size, and what `cargo-deny`
    and the fuzz target say after an hour each.
  - **Gaps:** what oso must add to each for this ADR: OSC 7, OSC 133, OSC 9, images, and a search
    over scrollback that can stop and go on.
- **A new crate, `oso-term`,** holds the terminal model: the engine, oso's escape-sequence policy,
  the key encoder, the terminal's thread, the snapshots it publishes and the search. It sits beside
  `oso-render` and `oso-syntax`:

  ```
  [workspace]
  oso
  oso-render oso-syntax oso-term
  oso-core oso-platform
  ```

  - It uses `oso-platform` (the PTY) and `oso-core` (the key type). It does not use `oso-render`; the
    tip crate turns a snapshot into rows `oso-render` draws, as it does for buffers.
  - Only the tip crate uses it. It parses untrusted bytes, so it gets a fuzz target and its own
    `AGENTS.md`.
  - **The engine is behind a trait, `oso_term::Engine`:** feed bytes, resize, publish a snapshot, read
    rows, and report effects (a reply, a clipboard write, a title, a bell, a notification). The policy
    acts on those effects, not inside the engine, so it is the same for either engine.
  - With `alacritty_terminal`, a second `vte` parser fed the same bytes reads the sequences it ignores
    (OSC 7, 133, 9, 777 and oso's own), with each OSC string capped at 4 KiB.
- **The PTY is oso's own, in `oso-platform::process::pty` (Q2),** Unix only for now:
  - `openpty` from `libc`; the master is close-on-exec and non-blocking;
  - the child starts through the module's `spawn`, so the executable rules, the environment allowlist
    and the log line hold. A `Spawn` gains `terminal: Option<&Pty>`, and a `pre_exec` hook calls
    `setsid` and `TIOCSCTTY`: the module's one `unsafe` block, with its `// SAFETY:` comment;
  - `TIOCSWINSZ` to resize, `tcgetattr` on the master to see whether the slave echoes, `tcgetpgrp` for
    the foreground process group, `waitpid` for the child's exit status, and `SIGHUP` to that group
    when the terminal closes;
  - the spawn runs on the terminal's thread, never the UI thread, since `fork` of a large process takes
    milliseconds;
  - the engine's own PTY code, where it has any, is never called, and a guard test fails if `oso-term`
    names it.
- **macOS and Linux first; Windows is deferred (Q3)** until Windows draws text
  ([ADR 0036](0036-text-system-and-glyph-atlas.md)). The module's interface is the one ConPTY will
  fill.
- **`oso-platform::process` ships in release builds.** It leaves the `dev` feature, the marker becomes
  `oso-process-spawn`, and `just release-safety` stops looking for it; its other checks stay. The
  architecture test still allows `#[expect(clippy::disallowed_methods)]` only in that module.

### Threads, snapshots and drawing (Q4)

- **Each terminal has one thread** that owns the PTY's master and the engine. It `poll`s the master and
  a wake-up pipe, reads at most 64 KiB at a time, parses, writes what the UI queued, and answers the
  UI's requests (resize, scroll, search, copy mode, close).
  - The UI thread never takes a lock the parser holds, never reads or writes the PTY, never parses and
    never searches.
  - Writes queue on the terminal's thread, at most 16 MiB, so a large paste never blocks the UI.
  - When oso falls behind it stops reading, and the child blocks on a full PTY. Nothing grows without
    bound.
- **A snapshot** holds the visible rows' cells (character, colors, flags, link id), the cursor and its
  shape, which rows changed, the title, whether echo is off, and the search's matches on those rows.
  It is built from the rows the engine marks damaged, and sent through the wake-up path the loader and
  workers use. **At most one snapshot is in flight:** a new one is built only after the UI took the
  last, so bulk output costs the UI one snapshot per frame however fast it comes. *Amended on
  2026-12-23: output settles first; see "Output settles before a snapshot, as amended".*
- **Keys are encoded on the terminal's thread,** against the modes current there, so a key never
  misses a mode the program just set.
- **Drawing** puts each cell at its column, as the grid placed it; oso does not measure widths again.
  Only rows marked changed are shaped, through the shaped-row cache text views use. Colors come from
  the theme: 16 new faces, `terminal-color-0` to `terminal-color-15`, in each built-in theme
  ([ADR 0089](0089-built-in-themes-switched-at-run-time.md)). 256-color and true color cells are drawn
  as given. Bold and italic cells are drawn regular: a native session's transcript has font styles since
  [ADR 0165](0165-native-claude-sessions-the-route.md), "The look: styles", but a terminal's would
  change how every program in one looks, a question of its own. Cells are drawn in grid order, with no reordering
  ([ADR 0066](0066-text-stays-in-logical-order.md)).

### A terminal as a buffer (Q5, Q11)

- **A terminal is a buffer of kind `Terminal`,** as [`architecture.md`](../architecture.md)'s table has
  it. `oso-core`'s `Buffer` gains the kind and nothing of the grid; the tip crate maps buffer ids to
  terminals.
- **Many terminals are buffers in oso's windows (Q5).** `terminal` switches to the last terminal or
  starts one; with a prefix argument it always starts a new one. Names are `*terminal*`,
  `*terminal*<2>` and so on. Splits ([ADR 0112](0112-window-splits.md)) and `C-x b` place them, so
  there is no tab bar or split manager inside a terminal; oso's own tabs come later
  ([roadmap](../roadmap.md)). The program's title shows in the modeline, never in the buffer's name.
- **In split windows,** the PTY takes the size of the window that last selected the terminal; others
  showing it draw the same grid, clipped or padded.
- **Scrollback (Q11):** 10,000 lines by default, set in `config.toml`'s `[terminal] scrollback`, at most
  100,000. A cell takes about 24 bytes, so 10,000 lines of 200 columns take up to 48 MB. Copy mode's
  buffer is dropped when the person leaves it.

### Project terminals (Q5)

As `ghostel-project` and `ghostel-project-list-buffers` are, fitted to
[ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)'s projects.

- **`C-x p m`, `project-terminal`,** switches to the last terminal started in the selected buffer's
  project, or starts one in the project's root. With a prefix argument it always starts a new one.
  Names are `*<project>-terminal*`, `*<project>-terminal*<2>` and so on, the project's name as ADR 0114
  shows it, controls boxed.
- **Which project:** the selected buffer's, as `C-x p f` finds it. From a terminal it is the project of
  the terminal's directory (OSC 7's, else the one it started in). Outside a project, ADR 0114's Q10
  holds: the buffer's directory stands in, and the home directory and `/` say `Not in a project`.
  Where detection has not answered yet, the command waits for it as `C-x p f` does.
- **A terminal keeps the root it started in,** in the tip crate's map of terminals. That is what
  `C-x p m` and `C-x p M` match on; a `cd` inside the terminal does not move it to another project.
  ADR 0114's project table is unchanged: a terminal has no file, so it points into none.
- **`C-x p M`, `project-list-terminals`,** opens the completion float with `C-x b`'s preview
  ([ADR 0088](0088-switching-and-killing-buffers.md)), listing only that project's terminals, most
  recently selected first, each annotated with its directory and whether a process runs. `RET`
  switches to the one chosen.
- Trust does not matter to either: a terminal opens in a restricted project as any terminal does.

### The floating terminal (Q5)

As popterm, with oso's floats ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md),
[ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md)).

- **One terminal, `*float-terminal*`, shows in a float** that `` C-` ``
  (`terminal-float-toggle`) shows and hides. The first `` C-` `` starts it, in the directory a new
  terminal gets (below). Hiding it leaves its program running. It is an ordinary terminal buffer
  otherwise: `C-x b` reaches it and a tiled window may show it.
- **While the float shows, it is the selected view,** and every terminal key works in it. `` C-` ``
  hides it and selects the window below again; so does `C-x o`. A prompt opened while it shows draws
  over it: the float terminal's layers are below the prompts' (ADR 0072's 16 and 17).
- **Three positions:** attached to the top edge as ADR 0075's float is, at the center, or attached to
  the bottom edge. At the top and bottom it takes the frame's width and 40% of its rows; at the center,
  80% of its columns and 60% of its rows. These sizes are first values, picked from screenshots at the
  step as ADR 0075's were. The PTY takes the float's size.
- **`C-M-p`, `terminal-float-cycle-position`,** moves it top → center → bottom → top. The choice holds
  for the rest of the instance and is carried over `oso dev`'s restart. It starts from
  `config.toml`'s `[terminal] float-position` (`"top"`, `"center"` or `"bottom"`, by default
  `"bottom"`); oso never writes the file. In a terminal, `C-M-p` is oso's only while the float shows,
  and goes to the program otherwise.
- **`C-~`, `terminal-float-toggle-cd`,** shows the float and has its shell change to the directory of
  the buffer in the window selected before (its file's directory, else the directory that buffer's
  project rules give). It types `cd <dir>` and `RET` into the PTY, as if the person had: it is the
  person's command, so it is the person's typing.
  - **The directory is quoted for POSIX shells and fish alike:** the whole path in single quotes, each
    `'` in it written `'\''`. The path is absolute, so it cannot start with `-`.
  - **Refused, with the reason in the echo area,** when the path holds a control character (C0, `DEL`
    or C1), is not UTF-8, or is not a local directory any more.
  - **Refused when the shell is not in the foreground:** the foreground process group is not the one
    oso started (`vim`, `ssh` or `claude` runs there), so the keys would reach that program instead.
  - **Refused when the prompt holds typed text,** where OSC 133 marks say where the prompt's input
    starts and it is not empty. oso never clears what the person typed. Without OSC 133, oso cannot
    tell, and types.
  - If the float shows already, `C-~` hides it, as `` C-` `` does.

### Copy mode and the live search (Q14)

*Amended by [ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md): copy mode is on
`C-c C-t` with ghostel's keys, the live search below is dropped (`C-s` will enter copy mode and
search there), and on the alternate screen the copy holds that screen only.*

The author chose both.

- **`C-s` searches the live terminal in place,** as isearch does in a buffer
  ([ADR 0082](0082-isearch.md)): the same prompt and keys (`C-s` and `C-r` to the next and previous
  match, `RET` to stay, `C-g` to go back), literal by default, with isearch's regexp and migemo
  toggles ([ADR 0116](0116-migemo-and-jumps.md)). It searches the screen and the scrollback as text,
  soft-wrapped rows joined into their line. The view scrolls back to show the match; matches on the
  rows shown are drawn with isearch's faces.
  - **The search runs on the terminal's thread, never the UI thread.** Each key sends the query; the
    thread searches between reads, in slices of at most 2 ms, and sends the match with the next
    snapshot. A regexp is compiled there, with isearch's limits.
  - **Lines are counted from the start of the terminal's history,** so a line keeps its number when it
    moves into the scrollback. A match is that number and its columns.
  - **When output arrives during a search,** the thread keeps reading and parsing; the view stays
    where the match is, as any scrolled-back view does, and the modeline marks that output came. A
    match in the scrollback stays valid. A match on the live screen is checked against its row again
    with each snapshot: if the program overwrote it, its face goes, the prompt says `[changed]`, and
    the next `C-s` searches on from that line. A match whose line fell off the top of the scrollback
    is dropped the same way.
  - **On the alternate screen** (a full-screen program), the search covers that screen only, which
    has no scrollback. Copy mode reaches the rest.
  - `RET` leaves the view where it is; the next key sent to the program scrolls back to the bottom.
    `C-g` returns to where the search started.
  - A list of matching lines with a preview, as consult-line, comes when oso has one for buffers.
- **Copy mode:** `C-c C-j` freezes the screen and scrollback into a read-only internal buffer, built on
  the terminal's thread, shown at the same place. Every text command works there: isearch, migemo,
  avy, the region, `M-w`. `q` or `C-c C-k` returns to the live terminal, which kept running.

### Input (Q12, Q13, Q6)

- **Semi-char mode is the default (Q12),** with ghostel's keys and the author's own. Every key goes to
  the program, encoded, except:
  - `C-x` and `M-x`, which stay oso's;
  - `C-c` as a prefix: `C-c C-c` sends `C-c`, `C-c C-j` is copy mode, `C-c C-k` is char mode, any
    other key after `C-c` sends both;
  - `C-q`, which sends the next key as it is, oso's keys among them;
  - `C-g` while a prompt or a key sequence of oso's is open;
  - `C-s`, the live search above;
  - `C-k`, which first copies from the terminal's cursor to the end of its line into the kill ring,
    then sends `C-k`. Point in a live terminal is the terminal's cursor. The line is the logical one,
    soft-wrapped rows joined, with trailing blanks dropped; an empty copy adds nothing. Both happen on
    the terminal's thread, in that order, so no output comes between. While echo is off, `C-k` copies
    nothing;
  - `M-p` and `M-n`, which send `C-p` and `C-n`. `C-q M-p` sends `M-p`;
  - `` C-` `` and `C-~`, and `C-M-p` while the floating terminal shows.
- *Amended by [ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md): the `C-c` prefix
  has `C-c C-t` copy mode, `C-c C-j` semi-char mode, `C-c M-d` char mode and `C-c M-p` and
  `C-c M-n` between prompts, as ghostel's; `C-SPC` enters copy mode with the mark set; char mode
  leaves on `M-RET` and sends `C-c` at once; and a mouse drag, released, enters copy mode with
  its cells as the region, copying nothing itself.*
- **Char mode** sends every key except `C-c C-k`, which leaves it, and `` C-` ``, so the floating
  terminal can always hide. Line mode is not built.
- **The encoder** writes the xterm forms and, once a program pushes kitty keyboard flags, the kitty
  protocol's `CSI u` forms, so Shift+Enter reaches a program that reads it.
- **The input method:** the preedit is drawn at the terminal's cursor, the committed text goes to the
  program as UTF-8, and the candidate window is placed at the cursor cell even while the program hides
  the cursor, as Claude Code's input box does.
- **Paste (Q13):** `C-y` and the OS paste send text. With bracketed paste on, oso removes `ESC [ 201 ~`
  and other control characters except tab and new line first. With it off, a paste that holds a new
  line asks `Paste N lines into a program that may run them? (y or n)`.
- **The mouse (Q6):** while a program asks for mouse reports, in any mode and format libghostty-vt's
  encoder knows (9, 1000, 1002, 1003; 1005, 1006, 1015, 1016), clicks, drags, the wheel and motion go
  to it; with Shift held, or while the program reads a password, they are oso's. Otherwise a drag
  selects cells and the wheel scrolls the scrollback, or on the alternate screen of the selected
  window sends `↑` and `↓` (mode 1007), never while its program reads a password. A click selects
  the window first (step 4b-2).
- **`ssh` and other programs** need nothing of their own: `TERM=xterm-256color` is in every remote
  terminfo, and `SSH_AUTH_SOCK` passes through (see the environment).

### Escape sequences (Q7, Q8, Q9, Q10)

Each sequence is allowed, denied, or answered from oso's own state. A denied one is dropped without a
reply. Text a sequence carries for oso to show (a title, a notification, a link target) has control,
bidi and invisible characters dropped and is cut at 256 bytes.

| Sequence | What oso does |
|---|---|
| OSC 52 clipboard read | Denied (ADR 0015). |
| OSC 52 clipboard write | Into the kill ring. Into the OS clipboard too when the person pressed a key in that terminal in the last 2 s; the echo area names the terminal and the length (Q8). |
| OSC 5522 (kitty clipboard) writes, OSC 1337 `Copy` | As OSC 52 writes: into the kill ring, and into the OS clipboard under the same 2 s rule, on the host's side (Q8). Their replies are dropped. |
| OSC 0, 1, 2 title | Shown in the modeline, and kept for the host API. |
| Title report (`CSI 21 t`), OSC 50 font, `DECRQSS` | Denied (ADR 0015). |
| Title stack (`CSI 22 t`, `CSI 23 t`) | Allowed. |
| OSC 8 hyperlinks, and URLs and `path:line` found in the text | Underlined; the target shows in the echo area at point. `C-c RET` or a Command-click opens it (Q7). |
| OSC 4, 10, 11, 12 color queries | Answered from the theme. |
| OSC 4, 10, 11, 12 color changes | Applied to that terminal only, until it resets. |
| Device attributes, device status, cursor position, mode reports, kitty keyboard query, text area size, in-band size reports (mode 2048) | Answered: they report the terminal's own state. |
| Window moves, resizes and iconify (`CSI t` 1–9) | Denied. |
| Bracketed paste, focus reports (1004), synchronized updates (2026), alternate screen, cursor shape, undercurl and underline color | Allowed. |
| Mouse reports, kitty keyboard protocol | Allowed (see Input). |
| OSC 7 working directory, and the same from OSC 9;9 and OSC 1337 `CurrentDir` | Sets the terminal's directory for `C-x C-f`, `C-x p f` and `C-x p m`, if it names a local path. |
| OSC 133 prompt marks | Kept by row: moving between prompts, where output starts for the compile seam, the floating terminal's `cd`, and the host API. |
| OSC 9 and 777 notifications, OSC 9;4 progress | An echo-area message and a modeline mark on a terminal not shown; progress in the modeline; all kept for the host API (Q9). |
| Bell | The modeline flashes, as [ADR 0097](0097-visual-aids.md)'s flash does, and a terminal not shown is marked. |
| oso's shell command sequence | Runs a listed oso command, under the rules in [Shell commands that run oso commands](#shell-commands-that-run-oso-commands). |
| OSC 51 (vterm's and ghostel's "run this editor command") | Denied: it carries no token. |
| Kitty graphics | Shown, from the image step on (Q10). |
| Sixel, iTerm2 images (OSC 1337) | Denied in M4 (Q10). |

- **Links (Q7):** `http` and `https` targets open with the OS's opener, through `oso-platform::process`,
  after the echo area shows the whole target; `file:` targets on this host and `path:line` open in oso,
  as `C-x C-f` would; any other scheme asks first. This is the URL-opening policy for terminals.
- **Images (Q10):** the Kitty graphics protocol's direct transmission, raw RGB, RGBA and PNG. PNG is
  decoded by a pure-Rust decoder on a worker, never the terminal's or the UI thread; an image is at most
  16 MiB encoded and 4096 × 4096 pixels, and a terminal holds at most 64 MiB of images, dropping the
  oldest. Transmission from a file or shared memory is denied, so a remote program cannot make oso read
  a local file. `oso-render` draws them as textures placed on cells. Sixel and iTerm2 come later.
- The policy is one function in `oso-term` per effect, and each row of the table has a test that feeds
  the sequence and checks the reply, the kill ring, the modeline or what was dropped.

### Shell commands that run oso commands (Q5)

As `ghostel-eval-cmds` and `vterm-eval-cmds`: a shell function asks oso to run a command the person
listed, such as a future `magit-status` in the shell's directory. This reverses the draft, which
denied such sequences. The threat is that any program's output can carry the sequence: a file
`cat`ed, a page fetched, a remote host over `ssh`. So a sequence runs a command only when all of
these hold:

- **It carries the terminal's token.** Each terminal started with a shell gets 128 random bits from
  the OS, as 32 hex digits in `OSO_TERMINAL_TOKEN`. The shell integration script echoes it in each
  request. Output from a file, a page or a remote host cannot know it: it is new for each terminal,
  never shown, and not sent by `ssh` unless the person forwards it. A request with a wrong token is
  dropped silently.
- **The shell is in the foreground** when the thread parses it: the foreground process group is the
  one oso started. A program the shell runs inherits the token, an agent among them; while it runs it
  is in the foreground, so writing the sequence to `/dev/tty` gets it nothing. `ssh` is in the
  foreground for as long as it runs, so a remote host that learned the token gets nothing either.
- **The command is listed** in `config.toml`'s `[terminal] commands-from-shell`, by registered name. It
  is empty by default, which turns the feature off. Listing a `Person` command is the person's
  allowance for it; the docs say that a listed command that starts a process may then be started by
  the shell. Some commands can never be listed, and a config naming one is reported and that name
  dropped, as ADR 0108 reports a wrong name: those that trust or untrust a project, start or stop the
  agent channel, allow an agent to read a terminal, or send keys or text to a terminal. An unknown
  name is reported the same way. *Amended by [ADR 0261](0261-shell-command-and-async-shell-command.md):
  `shell-command`, `async-shell-command` and `shell-command-interrupt` can never be listed either.*
- **The argument is one checked string:** at most 1 KiB of UTF-8, with no control, bidi or invisible
  characters. It goes to the command's first argument only when that reads a string, a file or a
  directory; a path is absolute, or relative to the terminal's directory. A command that reads
  nothing refuses an argument. One that reads more, or another kind, opens its prompts for the person
  as `M-x` would. There is no prefix argument.
- **The terminal is selected,** and no prompt or key sequence of oso's is open. Otherwise the request
  is dropped, and the echo area says so.
- **At most one per terminal each 100 ms;** the rest are dropped and counted in the echo area.

Each command run says `<terminal> ran <command>` in the echo area and writes a log line. The
sequence is an OSC number of oso's own, picked at the step from those no terminal or multiplexer in
use claims, and carries `run`, the token, the name and the argument.

What is left: a program the shell started that writes the sequence and exits before the thread
parses it, or one that runs in the background while the shell waits at its prompt, can pass both
checks. Each is a local program already running as the person, which gains only a listed command.

### The shell integration scripts

*Built by [ADR 0203](0203-terminal-copy-mode-as-the-authors-ghostel.md), step 2b, for OSC 7 and
133: a script acts behind a test of `TERM_PROGRAM=oso` until step 10's token comes, and `oso_run`
comes with step 10.*

- **oso ships scripts for bash, zsh and fish** that emit OSC 7 at each prompt, OSC 133's marks around
  the prompt and each command (with its exit status), and define `oso_run <command> [argument]`, which
  writes the request with the token. `oso shell-integration <shell>` prints one.
- **The person sources it** from their startup file, behind a test of `OSO_TERMINAL_TOKEN`. oso never
  writes a startup file and injects nothing into the shell's start.
- Without the script, the terminal works, with no OSC 7, no prompt marks and no shell commands.

### Compile and comint on a terminal (Q5)

As `ghostel-compile` and `ghostel-comint`. This ADR provides the terminal side; M4's compile buffer
builds on it, and decides its own buffer, keys and error list in its own ADR.

The seam is `oso-term`'s, used by the tip crate:

- **Start a program in a new terminal,** with a shell (the configured shell, `-c` and a command line
  the caller built) or without one (an `Executable` and its arguments, as `process::spawn` takes
  them). Without a shell, no startup file runs, the terminal gets no token, and oso puts the output
  mark at the start itself. The caller gives the directory, the size, the scrollback, the buffer's
  name and extra environment names.
- **Read the output** as rows of the screen and the scrollback by range, or as a stream of lines:
  each logical line once a line feed ends it, as its final text, with its line number. The stream is
  a bounded queue of 64 KiB; a reader that falls behind gets a gap with the numbers it missed, and reads
  those rows instead.
- **Learn the exit:** an event with the child's status (a code or a signal), from `waitpid` on the
  terminal's thread. A child carried over `oso dev`'s restart is no longer oso's to reap, so its exit
  is known only from the PTY's end, with no status.
- **OSC 133 marks:** where each command's output starts and ends, and its exit status, so a compile
  buffer started with a shell finds its output.
- A comint-like buffer is a terminal started without a shell, running the interpreter; nothing more
  is needed of the terminal. Line mode is not built.

Commands built on the seam start a process, so they are `Person`.

### The host API for ADR 0121

`oso-term` gives the tip crate, in-process and off the UI thread where it reads the grid:

- rows of the screen and the scrollback as text, by range or the last N non-empty; and, while the
  view is scrolled back, the live screen's last N non-empty rows as text, read apart from the view
  and carried by the snapshots that follow output, a resize or the view leaving the bottom
  (`Terminal::read_live` and `Snapshot::live`, at most 40 rows of 1 KiB; ADR 0121's "A
  scrolled-back terminal's state, as amended");
- the title, OSC 9;4 progress, OSC 7's directory and OSC 133's marks, each with when it last changed;
- bell and notification events, and whether the terminal is shown and selected;
- the foreground process group and its program's name, so a host can tell when the program changes;
- names and values of extra environment variables for a terminal's child, given by the caller, logged
  by name only.

These are for oso's own code. What an agent may read through the channel is below.

### Agents and the terminal (Q15, Q16, Q17)

- **Only a person types into a terminal (Q15).** The channel never writes to a PTY: `insert` and every
  `Change` command are refused in a terminal buffer, and copy mode's buffer is read-only. An agent
  typing into a terminal would run anything, and would answer Claude Code's own permission prompts,
  bypassing them. oso features the person runs, such as the floating terminal's `cd` or sending review
  comments to a session as a bracketed paste (ADR 0122), are the person's typing.
- **The channel reads no terminal text unless the person allows it, per terminal (Q16).** By default
  `text` is refused for a terminal and `state` lists it by id, name and kind, with whether a process
  runs, but no rows and no title. The `Person` command `terminal-allow-agent-read` allows it for the
  selected terminal until it closes, and the modeline shows `agent reads`; `terminal-deny-agent-read`
  takes it back. Copy mode's buffer follows its terminal, and so do the live search and copy mode for
  the channel: refused where reading is not allowed, as a search is a probe of the text. An echo-area
  message that carries a terminal's text (a link target, a notification) is withheld from `state` the
  same way.
- **Echo off is a secret (Q17).** While the PTY has echo off with line editing on (a password prompt,
  `sudo`, `ssh`; the author's definition, see step 4a's As built), input typed there drops a
  keyboard macro's recording and a replay stops before it, `C-k` copies nothing, the modeline says
  `secret`, the channel waits as for a secret buffer shown, its rows are withheld even where reading
  was allowed, and on macOS secure input is on while that terminal is shown and selected
  ([ADR 0073](0073-secure-input-in-secret-buffers.md)).
- **Showing a terminal does not stop the channel.** A terminal is not a buffer that may hold secrets in
  ADR 0085's sense, or the channel could never act while an agent's own terminal is on screen.
- **Reach:** `Person` for `terminal`, `project-terminal`, `terminal-float-toggle` (which may start a
  shell), `terminal-float-toggle-cd`, every key and paste sent to a terminal, the mode switches,
  opening a link, allowing reading, and closing or killing a terminal (which asks while a process
  runs); switching to a terminal is `Look` for the person and refused to the channel (the
  author's choice, 2026-11-13, at step 4a), and `Look` for `project-list-terminals`,
  `terminal-float-cycle-position`, and moving in it, with the search and copy mode as above.
- **Terminal text never reaches the disk:** no auto-save, no emergency copy, no session file. The kill
  ring holds what the person copies.
- The author named the other powers no agent gets, which are not this ADR's: answering its own
  prompts, trusting a project, pushes that cannot be undone, and editing oso's configuration
  ([ADR 0085](0085-agent-channel-and-oso-mcp.md) has the first, second and fourth).

### Restricted projects, the shell and the environment (Q18)

- **A terminal opens in a restricted project,** only by the person's command. Opening a file or a
  project never opens one, and no start of oso brings one back.
- **Its directory** is the project's root, else the buffer's directory, else the home directory.
- **What runs in it is the person's:** their shell, its startup files, its prompt. oso's trust limits
  what oso starts, not what anyone runs in a terminal; the docs say so where they explain trust.
- **The shell (Q18)** is `config.toml`'s `[terminal] shell`, an absolute path to an executable; else
  `$SHELL` if it is absolute; else the account's shell from the user database; else `/bin/sh`. A
  relative or missing `shell` is reported and the next one used.
- **`[terminal] login`,** `true` by default, starts it as a login shell (`-l`), as macOS terminals do.
  With `false` it starts as an interactive shell that is not a login shell.
- **The environment (Q18)** is the module's allowlist plus `SHELL`, `COLORTERM=truecolor`,
  `TERM=xterm-256color`, `TERM_PROGRAM=oso`, `TERM_PROGRAM_VERSION`, `SSH_AUTH_SOCK`,
  `OSO_TERMINAL_TOKEN` (shells only), the names in `config.toml`'s `[terminal] env`, and what the caller
  of the host API adds. The shell's startup files build the rest.
- **Without a login shell,** nothing else is added. The allowlist's `PATH` is oso's own, filtered: from
  a shell (`oso dev`) it is that shell's, but from the Dock it is the GUI's short one
  (`/usr/bin:/bin:/usr/sbin:/sbin`) unless the shell's startup files set it. bash, interactive and not
  a login shell, reads `~/.bashrc` and not `~/.bash_profile` or `~/.profile`; zsh reads `~/.zshenv` and
  `~/.zshrc` but not `~/.zprofile`; fish reads its `config.fish` either way. The docs say so beside the
  setting.

### Restarts under `oso dev` (Q19)

- **A terminal survives a restart, on Unix:** the old instance stops reading and hands each PTY's
  master to the new one with `SCM_RIGHTS`, with the child's process id, the modes, the token, the root
  it started in, and the screen and scrollback re-encoded as escape sequences. The new instance feeds
  that to a new engine, then reads the PTY where the old one stopped; bytes written meanwhile wait in
  the kernel. A resize afterwards makes a full-screen program redraw. The floating terminal's position
  is carried too.
  - The child's parent becomes the system's, so the new instance learns of its exit from the PTY's end.
  - The carried text travels in memory as ADR 0090's unsaved text does, and counts toward its 64 MiB.
- **Until that step lands, a running terminal holds a restart,** as a modified secret buffer does
  ([ADR 0090](0090-oso-dev-carries-unsaved-text.md)), and the echo area says which.
- A release build has no handoff, and its terminals end with it.

### Cost

| What | Budget |
|---|---|
| Key press in a terminal to photon, with a child that echoes at once | p99 ≤ 8 ms |
| UI thread per frame while one terminal, and while 8 terminals, print without pause | p99 ≤ 8 ms, at most one snapshot per terminal per frame |
| Parse throughput on a terminal's thread | ≥ 100 MB/s of plain text |
| Snapshot of a 300 × 100 screen | ≤ 0.3 ms on the terminal's thread |
| Rows shaped per frame | only rows marked changed |
| Memory | scrollback × columns × 24 bytes per terminal, plus one snapshot and its images |
| Copy mode of 10,000 lines × 200 columns | first screen ≤ 50 ms, built off the UI thread |
| Live search of 10,000 lines × 200 columns | first match ≤ 50 ms, in slices of ≤ 2 ms on the terminal's thread; no UI work but drawing the match |
| Showing or hiding the floating terminal | one frame, its shell already running |

New `just perf` flows measure the first three and the search, with programs that write 100 MB and that
echo keys.

## Steps

One pull request each. Each step updates the docs it changes. Steps 7 to 10 need only step 4 (and 6
for OSC 133), and may go in any order.

1. **The comparison** (at most three days): both engines behind `Engine`, headless, the criteria
   above, and the result and the choice written into this ADR. The losing engine's code is not merged.
2. **The PTY:** `oso-platform::process` in release builds, `process::pty` on macOS and Linux, the
   marker and `just release-safety`, and unit tests with `/bin/sh`.
3. **`oso-term`:** the crate and its `layers.txt` rows, the chosen engine, the terminal's thread,
   snapshots, the policy and every table row's test, the key encoder, the host API, and a fuzz target.
4. **The terminal view:** `terminal`, drawing, the 16 faces, semi-char and char mode, the input method,
   resize, the mouse, paste, echo off, the channel's rules, `[terminal]`'s `shell`, `login`, `env` and
   `scrollback`, end-to-end flows and `just perf` flows. Split in two pull requests (the author's
   choice, 2026-11-13; see As built):
   - **4a, the minimum to run `claude` day to day:** `terminal` and the terminal buffer, drawing and
     the 16 faces, semi-char mode's keys of this step (`C-x`, `M-x`, the `C-c` prefix, `C-q`, `C-y`)
     and char mode, the key encoder, the input method, resize, paste, focus reports, synchronized
     updates (mode 2026), the wheel over the scrollback, `[terminal]`'s four settings, the modeline,
     the questions at a kill, an exit and a restart, the channel's safe minimum (it reads and
     types nothing in a terminal), and end-to-end flows.
   - **4b, the rest:** the mouse, echo off, the channel's full rules (listing,
     `terminal-allow-agent-read` and the rows it reads), and the `just perf` flows, in three pull
     requests (the author's choice, 2026-11-14): 4b-1 echo off, the channel's rules and macros;
     4b-2 the mouse; 4b-3 the `just perf` flows.
5. **The live search and the author's keys:** `C-s` on the terminal's thread, `C-k`'s copy, `M-p` and
   `M-n`, and the search's `just perf` flow.
6. **Copy mode,** links, OSC 7 and 133, OSC 52 writes, notifications, progress, the bell, and the shell
   integration scripts for OSC 7 and 133.
7. **The compile and comint seam:** starting without a shell, the line stream, the exit status, and
   tests. Its consumer is M4's compile buffer.
8. **Project terminals:** `C-x p m` and `C-x p M`.
9. **The floating terminal:** the float that shows a terminal, `` C-` ``, `C-~` and its `cd`,
   `C-M-p`, and `[terminal] float-position`. The float is the first to show a buffer's view; its
   public items are named in the pull request for the author.
10. **Shell commands that run oso commands:** the token, the sequence, `[terminal]
    commands-from-shell` and its checks, and `oso_run` in the scripts.
11. **The restart handoff** under `oso dev`.
12. **Kitty graphics.**

Steps 1, 3 and 12 add dependencies, and step 2 adds `log` to release builds of `oso-platform`, each
through the `add-dependency` skill first. The token's random bits come from the OS through `libc`
in `oso-platform`, with no new crate.

## Questions

Put to the author on 2026-11-12, the recommended option first. The author chose (a) on each but Q14,
where they chose both, and asked for more on Q5, Q12 and Q18; each question ends with the answer.

### Engine and crates

1. **The engine.**
   (a) A time-boxed comparison first (step 1, at most three days), keeping `alacritty_terminal` unless
   libghostty-vt is clearly better. The 2026-11-07 plan, with a cap on its cost.
   (b) `alacritty_terminal` now, no comparison. Saves the step; OSC 7, 133, 9 and images are then oso's
   to add, which the comparison would have priced.
   (c) libghostty-vt now. Parity with ghostel and images built in; Zig on three OSes, hand-kept
   bindings, and memory-unsafe parsing of untrusted output in oso's process.
   **Answer:** (a), at most three days, both engines behind `oso_term::Engine`.
2. **The PTY.**
   (a) oso's own `process::pty` over `libc`, one `unsafe` `pre_exec`. No crate; ADR 0010's spawn rules
   hold by construction.
   (b) `portable-pty`. ConPTY comes with it, but it spawns with its own builder, outside the module's
   allowlist and log.
   (c) The engine's own PTY code, where it has any. Already there, but it spawns outside the module.
   **Answer:** (a).
3. **Windows.**
   (a) Deferred until Windows draws text; the interface is shaped for ConPTY.
   (b) ConPTY now. Ready earlier, but nothing can be checked in the app on Windows yet.
   **Answer:** (a).
4. **Threads.**
   (a) One thread per terminal owning the PTY and the engine, at most one snapshot in flight.
   (b) The engine behind a mutex the UI locks to draw, as Alacritty and Zed do. Simpler; bulk output can
   hold the lock for a parse, which is the stutter the author wants gone.
   (c) One thread for all terminals. Fewer threads; one busy terminal slows the rest.
   **Answer:** (a).

### What replaces a terminal app

5. **Many terminals.**
   (a) Each is a buffer in oso's windows and splits; no tab bar until oso has tabs.
   (b) A tab bar and splits inside the terminal, as tmux or herdr. Familiar, but a second window system
   beside oso's.
   **Answer:** (a), "the same as ghostel today": also project terminals (`C-x p m`, `C-x p M`), a
   floating terminal as popterm (`` C-` ``, `C-~` with a `cd`, `C-M-p` for its position), shell
   commands that run listed oso commands, and the terminal as the backend of compile and comint.
6. **The mouse.**
   (a) Full reports to programs that ask (clicks, drags, wheel, motion), Shift to override, drag-select
   otherwise. `lazygit` and `htop` then work by mouse.
   (b) The wheel only in M4. Less work; mouse-driven TUIs need the keyboard.
   **Answer:** (a).
7. **Links.**
   (a) Open `http`/`https` with the OS's opener after showing the target, `file:` and `path:line` in oso,
   other schemes ask. Settles the URL policy for terminals.
   (b) Copy the target only, until a URL policy of its own. Nothing opens by accident, but links are
   half a feature.
   **Answer:** (a).
8. **OSC 52 writes.**
   (a) Kill ring always; OS clipboard only within 2 s of the person's key in that terminal. Copy from
   `ssh`'d `vim` or `tmux` works; text a program prints on its own reaches only the kill ring.
   (b) OS clipboard always, as Ghostty and WezTerm. Simplest; anything `cat`ed can replace the clipboard.
   (c) Kill ring only. Safest; copying from a remote host to other apps does not work.
   **Answer:** (a).
9. **Notifications, progress and the bell.**
   (a) In oso: echo area, modeline marks, progress in the modeline, all kept for ADR 0121; OS
   notifications come with ADR 0121, which decides when they are worth it.
   (b) OS notifications now. Needs a macOS notification binding, a new dependency, before sessions
   exist to use it.
   **Answer:** (a).
10. **Images.**
    (a) Kitty graphics in M4 (a step), direct transmission only, PNG through a pure-Rust decoder on a
    worker with size caps; Sixel and iTerm2 later. Parity where ghostel is used most; T10 allows
    pure-Rust decoders.
    (b) After M4, as the roadmap has it. No decoder now; the terminal app replacement waits for images.
    (c) All three formats in M4. Full parity; three parsers of untrusted data.
    **Answer:** (a), with caps of 16 MiB an image, 4096 × 4096 pixels and 64 MiB a terminal.
11. **Scrollback.**
    (a) 10,000 lines by default, at most 100,000, set in `config.toml`; up to about 48 MB a terminal at
    200 columns.
    (b) 2,000 lines. Less memory; a long session scrolls past it.
    **Answer:** (a).

### Input

12. **Keys.**
    (a) Semi-char by default: `C-x`, `M-x` and the `C-c` prefix stay oso's (`C-c C-c` sends `C-c`), `C-q`
    sends any key, `C-c C-k` char mode.
    (b) `C-c` straight to the program, only `C-x` kept. One key for `C-c`; oso's terminal commands need
    another prefix.
    (c) Char mode by default, with one key to leave. Feels like a plain terminal; oso's keys need a mode
    switch.
    **Answer:** (a), with ghostel's defaults and the author's own as defaults too: `C-s` searches the
    terminal's text, `C-k` copies to the end of the line before it is sent, and `M-p` and `M-n` send
    `C-p` and `C-n`.
13. **A multi-line paste without bracketed paste.**
    (a) Ask first, as Ghostty and VS Code. (b) Paste as typed; a copied line break runs a command.
    **Answer:** (a).
14. **Searchable text.**
    (a) Copy mode: a frozen read-only buffer where every text command works.
    (b) isearch and line search on the live grid. No copy; each command needs a grid version, and the
    text moves while one searches.
    **Answer:** both. `C-s` searches the live screen and scrollback in place, on the terminal's thread,
    as the author uses consult-line in ghostel today; copy mode stays for every other text command.

### Agents

15. **Typing.**
    (a) Only a person: the channel never writes to a PTY.
    (b) The channel may type into a terminal the person allows. An agent could then answer another
    agent's permission prompts and run any command.
    **Answer:** (a).
16. **Reading.**
    (a) No terminal text unless the person allows it per terminal, with a modeline mark.
    (b) Never. Simplest; an agent cannot read a build error in the person's shell even when asked to.
    (c) Always, as any buffer. Convenient; whatever was printed, tokens included, is the agent's.
    **Answer:** (a).
17. **Echo off.**
    (a) Treated as a secret buffer shown. (b) Not detected; a password typed at `sudo` can enter a macro.
    **Answer:** (a).
18. **The environment.**
    (a) The allowlist, `SSH_AUTH_SOCK`, the terminal's own names, `[terminal] env` and the host API's,
    with a login shell building the rest.
    (b) Everything oso was started with, as Emacs. Familiar; from `oso dev` that includes `CARGO_*` and
    whatever its shell held.
    **Answer:** (a), with the shell and whether it is a login shell set in `config.toml`, and the docs
    saying what a shell that is not a login shell starts with.

### Restarts

19. **A terminal under `oso dev`'s restart.**
    (a) Handed over with `SCM_RIGHTS`, screen and scrollback carried in memory (a step); until then a
    running terminal holds the restart.
    (b) Always holds the restart; agents run in a second oso that is not rebuilt. No fd passing; the
    agent and the oso it edits are two windows.
    (c) Restarts end terminals. Simple; every edit to oso's source ends every shell and agent in it.
    **Answer:** (a).

### Dependencies (for the `add-dependency` skill, not decided here)

- The engine: `alacritty_terminal` 0.26.0 with `default-features = false` (it brings `vte` 0.15,
  `base64`, `bitflags`, `home`, `parking_lot`, `polling`, `regex-automata`, `unicode-width` 0.2, and on
  Unix `rustix`, `rustix-openpty` and `signal-hook`), and `vte` 0.15 directly for the second parser;
  or libghostty-vt with a Zig toolchain and bindings oso keeps. `regex-automata` is the `regex` crate's
  own engine, used for `alacritty_terminal`'s search, which oso does not call; AGENTS.md's regex rule
  needs a note for it.
- A pure-Rust PNG decoder for the image step.
- `log` in release builds of `oso-platform`, already in the lock.
- No PTY crate under option 2 (a).

## Changes to accepted ADRs

Each passage stays in its ADR as written; what holds now follows it.

- [ADR 0015](0015-terminal.md), "The terminal engine is `alacritty_terminal`": chosen by step 1's
  comparison, which chose libghostty-vt 1.0.1 (see As built); the FFI, memory-safety and toolchain
  costs ADR 0015 rejected it for are taken, under step 1's conditions. "PTYs go through the process module: openpty on Unix, ConPTY on Windows": macOS and Linux
  first. "OSC 8 links show the real target before opening": and open under the rules above. "It exposes
  the content as searchable text, so isearch, line search, copy and selection work as in text
  buffers": the live search covers isearch's keys, and copy mode's buffer the rest. "The terminal may
  also serve as the compile backend": through the seam above.
- [ADR 0047](0047-process-spawning-and-restart-handoff.md), "behind the `dev` feature until a release
  feature needs it" and the marker `oso-dev-process-spawn`: the terminal is that feature, the module
  ships, and the marker is `oso-process-spawn`, no longer checked in release binaries. The state
  handoff carries terminals as above.

## Consequences

- A release build can spawn for the first time, still only through one module with its allowlist and
  log; `just release-safety` loses its spawn check.
- A new crate, `oso-term`, and a new row in `layers.txt`.
- The UI thread's cost of a terminal is one snapshot per frame and the rows that changed, however much a
  program prints, and however many terminals print. Searching costs it nothing but drawing the match.
- Agents cannot type into a terminal, and read or search one only where the person allowed it. What
  they run through their own tools is theirs; oso's trust does not reach inside a terminal.
- A shell can run oso commands the person listed, and only those. A program that runs as the person in
  that shell can do so too in the narrow cases above; it could do more on its own.
- The floating terminal is the first float that shows a buffer's view, below the prompts' layers.
- ADR 0121 gets screen rows, the title, progress, prompts, the directory, bells and the foreground
  program from the host API, and sets a terminal's extra environment through it. M4's compile buffer
  gets the seam.
- Until step 11, a running terminal holds `oso dev`'s restarts.
- A narrowing resize that reflows a cell into a page which cannot hold the cell's hyperlink,
  grapheme or style even at its largest keeps the cell's character but drops that data. This is
  rare (a hyperlink-, grapheme- or style-dense page narrowed) and happens the same whether the
  terminal is live or was restored.
- Follow-up: ADR 0121 (sessions, `claude`, the MCP config, OS notifications), ADR 0122 (review), the
  compile buffer's ADR, ConPTY, Sixel and iTerm2 images, moving between OSC 133 prompts, and a
  line search with a list, as consult-line, for buffers and terminals.
- `open-questions.md`'s M4 items on the engine, the PTY per OS and the escape-sequence list, and its
  URL-opening item as far as terminals go, are answered here.

## Alternatives considered

- **libghostty-vt without a comparison, and `portable-pty`:** see Q1 and Q2.
- **Mirroring the grid into a rope buffer all the time, as vterm and eat do:** every command works, but
  each line of output costs an edit, and ADR 0015 rejected it for heavy output.
- **A separate pty host process, as VS Code and herdr have:** terminals would survive any restart,
  release ones too, but it is a second process and protocol to keep in step, and `SCM_RIGHTS` covers
  the restart that matters now.
- **Denying shell commands that run oso commands, as the draft did:** safest, but the author uses them
  in ghostel.
- **Only refusing them when the shell is not in the foreground:** a `cat` of a crafted file exits
  before its bytes are parsed, and the shell is in the foreground again by then.
- **Only the token:** every program the shell runs inherits it, an agent among them, which could write
  the sequence to `/dev/tty` while it runs.
- **vterm's OSC 51 as it is, for the scripts people have:** it carries no token.
- **Searching the live terminal on the UI thread over a copy of the grid:** the copy grows with the
  scrollback, up to 100,000 lines, on the thread that must draw each frame.
- **Changing the floating terminal's directory without typing,** by starting a new shell there: its
  history and state would be lost, and a process's directory cannot be changed from outside.
- **Kitty graphics from a file or shared memory:** a remote program could name a local file for oso to
  read and show.

## As built

### Step 1: the engine comparison

**The engine is libghostty-vt 1.0.1,** in oso's process, built `ReleaseFast` from the signed
release. The author chose it on 2026-11-13, through the coordinator, after the comparison below,
with the five conditions at the end of this step.

- **How it ran:** in one day of the three, in a workspace of its own on the branch
  `m4-terminal-engines` (`spikes/term-engines`), which is pushed for the record and never merged.
  - Both engines sat behind one `Engine` trait: feed bytes, resize, publish a snapshot of the rows
    that changed, read rows as text, modes, effects.
  - `alacritty_terminal` 0.26.0 ran with the second `vte` 0.15 parser this ADR planned.
  - libghostty-vt started on a pre-release commit (`83fb956`, 1.4.0-main) and moved to the 1.0.1
    release (2026-11-11) once it was out: Zig 0.17.1, offline from the release's source and
    dependency tarballs, both checked against the published signature and sha256.
  - It is called through hand-written FFI: 23 functions and 49 `unsafe` blocks, each with its
    `// SAFETY:` comment, and a test that checks every struct and constant against the library's own
    type manifest. The third-party `ghostty-vt-sys` crate was not usable: its build script downloads
    the source with `ureq`, which `deny.toml` bans.
  - `vim`, `less`, `htop`, `lazygit`, `vttest` and Claude Code (its start screen, `/help` and typed
    wide text, no prompt sent) were recorded in a PTY at 120 × 40 and replayed in 4 KiB reads. The
    recordings were not committed.
  - The benchmarks ran on an Apple Silicon Mac that other work shared, twice; the ratios held.

| | `alacritty_terminal` 0.26.0 | libghostty-vt 1.0.1 |
|---|---|---|
| Recorded programs | The same final screens | The same, and DECCOLM (80 and 132 columns), a flag emoji as one 2-cell grapheme, XTVERSION, in-band resize (mode 2048) |
| Parse, MB/s: plain, SGR-heavy, CJK and emoji, a TUI's redraws | 225, 148, 147, 143, both parsers | 1,789, 326, 453, 163 |
| A snapshot of 300 × 100, p50: every row, one row | 58 µs, 1.2 µs | 135 µs, 3.4 µs |
| Memory, 10,000 lines of 120 and of 200 columns | 36 and 55 MB | 13 and 20 MB |
| Memory, 100,000 lines of 200 columns | 533 MB | 175 MB |
| Binary size added, stripped | 116 KB | 1.27 MB |
| Clean build | 4 s, crates.io only | 35 to 75 s a target; Zig, with bundled C++ (simdutf, highway) and C (Wuffs) |
| Windows (MSVC) | Builds | Needs the MSVC SDK: a Windows runner, or `xwin` and a local patch |
| `cargo deny`, `cargo audit`, licences | Nothing new; Apache-2.0 and MIT; 10 new crates | Not a crate, so neither sees it; MIT, with bundled code under MIT, Apache-2.0 and BSD |
| Unbounded string buffering | Yes: `oso-term` would need a 4 KiB pre-filter | No |
| Fuzzing with generated escape sequences, two hours or more each | No stop at the sizes oso allows (2 columns or more) in 7.7 million inputs | 1.0.1: no stop in 8.4 million inputs, `ReleaseSafe` included |
| Memory safety | Safe Rust; its `unsafe` is in PTY code oso never calls | Zig built `ReleaseFast`, and C++, in oso's process |
| OSC 7, 133, 9, 777 and 9;4; OSCs it does not know | Through the second parser | Callbacks, and unknown OSCs up to a size oso sets |
| Kitty graphics | oso's to build; `vte` drops APC strings | Built in |

- **Why:** libghostty-vt takes about a third of the memory for the same scrollback and parses
  faster, and it brings what steps 6, 10 and 12 would otherwise build on top of
  `alacritty_terminal`. A 100 MB `cat` is bound by the PTY either way, about 0.75 s on this Mac, and
  a TUI at 60 frames a second uses under a tenth of either engine. The author took the build and
  toolchain cost as solvable. libghostty-vt's 1.0 release gives a stable C ABI, signed source and
  dependency tarballs and an independent release cycle. herdr and ghostel embed it in-process;
  JetBrains' IDEs and KDE's Kwi are built on it, and Neovim's `:terminal` is moving to it.
- **Rejected:** running the engine in a helper process per terminal. Moving a full 300 × 100
  snapshot through a pipe costs about 0.15 ms on the terminal's thread, but the protocol, restarts
  and a sandbox per system were judged two to three weeks more. It stays possible behind `Engine`.
- **The conditions** the choice came with:
  1. `oso-term`'s fuzz target runs against the pinned release, and every bump of libghostty-vt is
     fuzzed again before it lands.
  2. `oso_term::Engine` stays, so that the engine can move to a helper process, or back to
     `alacritty_terminal`, if the library ever aborts on crafted output.
  3. Zig is pinned to 0.17; the build is offline from the release's tarballs, checked against
     their signature; `just clippy-windows` builds with a stub in place of the library; Windows
     (MSVC) builds on a Windows runner when Windows terminals come.
  4. The Kitty graphics buffer is capped at 16 MiB (the library's default is larger), and the
     scrollback byte limit is set to `SIZE_MAX`, so that `[terminal] scrollback`'s lines decide: in
     1.0, a NULL byte limit restores a small default instead of removing it. Since step 3 the
     byte limit is 256 MiB per terminal (see step 3).
  5. A remaining cost the author accepted is recorded privately.

What this changes in the steps after it, which were written for `alacritty_terminal`:

- **The engine and the crates, and step 3:** the second `vte` parser and its 4 KiB cap are not
  built. The library reports OSC 7, 133, 9, 777 and 9;4 through callbacks, and an OSC it does not
  know, oso's shell command sequence among them, through its unknown-sequence callback, capped at
  4 KiB. No pre-filter is needed.
  - `oso-term` holds the FFI (hand-written, checked against the library's manifest), a `build.rs`
    that runs Zig, and the safe `Engine` over them; all its `unsafe` is there.
  - Each terminal's thread owns one terminal handle and one render state: the library makes no
    threads and its handles are not thread-safe, which fits one thread per terminal. A snapshot is
    built from the render state's dirty rows.
  - The policy acts on the library's callbacks. Two are never installed: the clipboard read, since
    with it even a denied read answers an empty OSC 52, and the window resize. The title report is
    turned off. The theme's colors are set in the library, so that it answers OSC 4, 10, 11 and 12
    from them, and device attributes are answered through their callback; step 3's tests check
    each against the table.
  - The key encoder: oso's own, as Input says, or the library's (`key.h`), which knows the modes
    already. Step 3 decides.
  - The fuzz target feeds `oso-term` through the FFI. libFuzzer's coverage does not reach inside
    Zig, so a generator of escape sequences runs as well; the library is fuzzed upstream with AFL++.
- **Cost and scrollback (Q11):** a cell takes about 9 bytes, not 24, so 10,000 lines of 200 columns
  take about 20 MB. The library frees scrollback a page at a time, so a terminal keeps up to a few
  hundred lines fewer than `[terminal] scrollback` says (9,410 of 10,000 at 80 columns).
- **Step 5:** the live search stays oso's, with isearch's regexp and migemo, on the terminal's
  thread; it reads rows through the FFI. Whether the library's own search (`search.h`) can serve it
  is step 5's to check.
- **Step 6:** OSC 7, 133, the notifications and progress come from callbacks. OSC 133's parameters
  arrive parsed, and the ones it does not know, `aid=` among them, are not passed on; moving between
  prompts needs none of them.
- **Step 11:** the screen and the scrollback re-encoded as escape sequences come from the library's
  formatter.
- **Step 12:** Kitty graphics are the library's: the image store (10 MB by default, set to this
  ADR's 64 MiB a terminal), the 16 MiB cap on what it buffers, and transmission from a file, a
  temporary file or shared memory left off. It decodes PNG with Wuffs, generated C, in oso's process
  while it parses, so on the terminal's thread, not with a pure-Rust decoder on a worker, as Q10's answer and
  [`security.md`](../security.md)'s T10 have it. Step 12 decides between that and building the
  library without Kitty graphics and decoding in oso. `oso-render` draws the images the render
  state lists.

What step 3 needs besides its own crate, each through the `add-dependency` skill or the author first:

- **No new crate:** the FFI is hand-written, with no `bindgen`, `cc` or sys crate. `cargo deny` and
  `cargo audit` do not see libghostty-vt or what it bundles (simdutf, highway, Wuffs, uucode), so
  each version and licence is listed by hand, and read again at each bump, as the grammars' C is
  ([ADR 0111](0111-tree-sitter-highlighting.md)). The MIT licence's notice ships with oso.
- **The source:** the release's two tarballs, about 10 MB, are either committed or fetched and
  checked by a `just` recipe; `build.rs` never downloads. Step 3 asks.
- **The toolchain:** Zig 0.17 on every machine and CI runner that builds `oso-term`, which needs a
  `.github/` change, and a Windows runner later.
- **The guard files:** `build.rs` runs Zig with `std::process::Command` and prints to cargo, which
  `clippy.toml`'s rules forbid elsewhere. The architecture test's list of where they may be
  silenced, `just clippy-windows`'s stub tools and `just release-safety` change with it.
- **`deny.toml`:** nothing to add for the library. As tree-sitter is, `oso-term` alone may use it,
  which the architecture test checks for an FFI module rather than `deny.toml`'s wrappers.
- **`security.md`:** T10 names libghostty-vt as the second exception after the grammars: a
  memory-unsafe parser of untrusted bytes in oso's process, pinned to a signed release and fuzzed at
  each bump. A crash in it ends oso with no emergency save, as one in a grammar does.

### Step 2: the PTY

The author approved the plan on 2026-11-13, through the coordinator, with the first option on each
question, and after the reviews, the restored guards below.

- **`oso-platform::process` is in every build.** `log` is no longer optional in `oso-platform`, whose
  `dev` feature now gates only the window layer's dev code and the memory clipboard, and the spawn
  log line starts with `oso-process-spawn`. Tests that start a process no longer need the `dev`
  feature.
- **The guards that moved with it.** `just release-safety` no longer looks for a spawn marker; it
  looks for `oso-dev-supervisor`, which only `oso dev`'s supervisor holds, so that the code that
  runs cargo cannot reach a release build alone. Clippy's `disallowed-methods` adds
  `CommandExt::pre_exec` and `before_exec`, and libc's `fork`, `vfork`, `forkpty`, `clone`, `exec*`,
  `posix_spawn*`, `system` and `popen`,
  and the architecture test allows silencing them in `process.rs` and in `process/pty/unix.rs`, which
  holds the terminal's child-side hook, only.
- **`Spawn` gains two fields:** `set`, variables set by value over the allowlist; and
  `terminal: Option<&pty::Slave>`. ADR 0122's step 2 then adds only a piped standard input. Names
  in `set` and in `inherit` are refused when empty, holding `=` or NUL, `PATH` (the module's own),
  `LD_*` or `DYLD_*`; names and values come from oso or the person's own configuration, never from a
  project's files, a terminal's output or the agent channel. `set`'s values are neither logged nor
  shown by `Spawn`'s `Debug`. A child in a terminal must leave `stdout` and `stderr` as
  `Sink::Inherit` and `own_process_group` false.
- **`process::pty`:** `open(Size) -> (Master, Slave)`; `Master` reads and writes without blocking,
  `resize`s (`TIOCSWINSZ`, pixels too), says whether the terminal `echoes`, gives its
  `foreground_group` and can `hang_up`; `wake_pair()` gives a `Waker` and a `Wakeup`, and
  `Master::wait` polls the master and the wake-up pipe with a timeout, so step 3's thread needs no OS
  calls of its own. Wakes not yet seen are one byte in the pipe, and a `Wakeup` keeps the pipe open,
  so a dropped `Waker` cannot make the wait spin. A `Slave` is dropped once the child has started,
  so that the master sees the terminal's end; a read then returns 0 on both systems (Linux's `EIO`
  is read as the end). The child's exit status is the standard library's `Child::wait`.
- **For step 3:** one read returns a few KiB, so the thread reads until `WouldBlock` before waiting;
  it asks `wait` for `writable` only while input is queued; and it opens, spawns and drops the slave
  itself, as a spawn with a terminal forks the whole process.
- **`hang_up`** on macOS asks the kernel to signal the foreground group (`TIOCSIG` on the master),
  so no group number is read and then signalled. Linux's `TIOCSIG` sends only `SIGINT`, `SIGQUIT`
  and `SIGTSTP`, so there, and wherever `TIOCSIG` fails, it signals the number `tcgetpgrp` gives,
  never 0, 1 or oso's own group.
- **`posix_openpt` with `O_CLOEXEC`, not `openpty`.** `openpty` opens both ends without
  close-on-exec on macOS and Linux, so a spawn on another thread before they were marked would
  give a child that does not own the terminal its master: it could read what is typed there, and
  the master would never see the end. `posix_openpt` sets it atomically (checked on macOS; glibc
  and musl pass the flag to `open`), the slave's name comes from `TIOCPTYGNAME` on macOS and
  `ptsname_r` on Linux, and the standard library opens the slave with `O_CLOEXEC` and `O_NOCTTY`.
- **The child-side hook** (`pre_exec`, which makes the standard library fork) calls `setsid` and
  `TIOCSCTTY`, sets the job-control and termination signals back to their default actions (an oso
  started with `nohup` would otherwise give its shells an ignored `SIGHUP`), empties the signal
  mask the child has from the spawning thread, and marks every descriptor from 3 up close-on-exec
  (`close_range` on Linux, else one by one up to the soft descriptor limit, which on macOS is
  capped at `kern.maxfilesperproc`), so the long-lived shell keeps no descriptor another thread
  had not marked yet. It allocates nothing and calls only async-signal-safe functions.
- **The unsafe blocks.** "One `unsafe` `pre_exec`" is the one block that runs in the child. Every
  other libc call in the parent has a block of its own, each with its `// SAFETY:` comment:
  `posix_openpt` and taking its descriptor, `grantpt` with `unlockpt`, the slave's name, `fcntl` for
  `O_NONBLOCK`, `TIOCSWINSZ`, `tcgetattr` and reading its result, `tcgetpgrp`, `TIOCSIG`, `getpgrp`,
  `kill`, `poll`, `getrlimit`, `sysctlbyname` and `notify_is_valid_token` on macOS, and
  `getpwuid_r`.
- **libnotify is set up before a terminal's fork, on macOS.** A fork while another thread sets
  libnotify up for the first time aborts the child in libSystem's after-fork handler, before
  `exec`: the terminal ends with no output, as a PTY test found under load. The parent first calls
  `notify_is_valid_token(0)`, which waits for that set-up and leaves it done. Other libraries'
  after-fork handlers could in principle stop a child the same way. `posix_spawn` for terminals,
  which runs no such handlers, stays the alternative that removes the cause; it would need an ADR.
- **An open of `/dev/ptmx` that races others** on macOS can fail with XNU's own `EREDRIVEOPEN`
  (-6) as its error number. `open` tries again up to 8 times, and then says that no terminal could
  be opened; any other error is returned as it is.
- **`process::account_shell()`**, in a module of its own, reads the account's shell from the user
  database for step 4's order of shells; it may wait on a directory service, so it never runs on the
  UI thread. The order and `-l` are step 4's.
- **Windows:** `pty` is compiled everywhere, so `Spawn` is the same on every system; `open` and
  `wake_pair` return `Unsupported` there, and no value of its types exists. ConPTY will fill `open`,
  reading, writing, `resize` and `wait`, but has no echo flag, process groups or hang-up: a caller
  treats an error from `echoes` as echo off, and one from `foreground_group` as a shell not in the
  foreground.
- **Tests** run `/bin/sh` in a terminal on macOS and Linux: its size and streams, the controlling
  terminal, the session, a resize reaching a `WINCH` trap, input, echo off, the end, a hang-up
  (also from a thread that blocks `SIGHUP`),
  that no other child inherits either end, that a descriptor left open on `exec` reaches no
  terminal child, the names refused by value and by name, the group a hang-up never signals, and the
  wake-up.

### Step 3: `oso-term`

The author approved the plan on 2026-11-13, through the coordinator, with the first option on
each of its sixteen questions.

- **What step 3 builds, and what moves (Q1):** the crate, the engine behind `Engine`, the
  terminal's thread, the snapshot, the policy and its table's tests, the limits and the fuzz
  target. The thread takes input already encoded. The key encoder is the library's (`key.h`),
  which reads the modes and the kitty keyboard flags itself; step 4 builds it with the view.
  The host API's row reads come with their first user, step 4 too.
- **The source (Q2, Q3):** the release's two tarballs are fetched, not committed. `just
  ghostty-vt` downloads them into a cache outside the repository and checks each against the
  minisign key and the sha256 in `crates/oso-term/ghostty-vt.lock`. `build.rs` never downloads:
  it checks the sha256 again, unpacks both into `OUT_DIR`, fails unless the dependency tarball
  holds exactly the packages the lock lists, refuses a Zig other than 0.17, and links only the
  static archive. CI installs Zig 0.17.1 with a checksum pinned per OS
  (`.github/actions/install-zig`) and the tarballs through the recipe, cached
  (`.github/actions/fetch-ghostty-vt`). A clean build of the library takes about 90 s, once per
  profile and target directory.
- **Windows (Q5):** nothing of the library is built there, and `Terminal::start` returns
  `Unsupported`, as `pty::open` does; `just clippy-windows` needs no stub. `just public-api`
  sets `OSO_TERM_ENGINE=skip`, which `build.rs` refuses in a release build.
- **The guards (Q6):** `build.rs` may silence the bans on `Command` and printing, and is the
  fourth file the architecture test lets silence the spawn ban. A new check confines foreign
  code: `extern` blocks only in `oso-platform` and `oso-term`'s `ffi`; `unsafe` in `oso-term`
  only in `engine/ghostty`'s `ffi.rs`, `raw.rs` and `raw/callbacks.rs`; a `links` key only in
  `oso-term`'s manifest. `layers.txt` has `oso-term` beside `oso-render` and `oso-syntax`, and
  its modules as `terminal`, `policy`, `engine`, `snapshot`, then `event` and `limits`. The
  author approved the rest at review: the `Justfile`'s recipes `ghostty-vt` and `fuzz-term`,
  and `public-api`'s `oso-term` with `OSO_TERM_ENGINE=skip`; the composite actions
  `.github/actions/install-zig` and `.github/actions/fetch-ghostty-vt`, used in seven
  workflows (ci, coverage, design-health, e2e, e2e-weston-repeat, mutants, perf); and
  `actions.lock`'s `actions/cache` entry for e2e-weston-repeat.
- **The licences (Q7):** `crates/oso-term/third-party.md` lists libghostty-vt 1.0.1 and the six
  packages it uses (simdutf 9.0.0, highway 1.2.0, Wuffs 0.4.0-alpha.10, uucode 0.2.0 and
  translate_c 2.0.0 linked, aro for the build), copied from the release's own report, with
  their licence texts in `licenses/`; a test checks the list against the lock.
- **The public items (Q8):** `Terminal` (`start`, `take_snapshot`, `recycle`, `send`, `resize`,
  `set_palette`, `hang_up`), `Start`, `QueueFull`; `Snapshot`, `Row`, `Cell`, `Color`, `Rgb`,
  `Palette`, `Underline`, `Attrs`, `Cursor`, `CursorShape`, `Modes`, `Mouse`; `Event`,
  `Progress`, `Prompt`, `End`; and three limits. `Rgb` and `Palette` sit in `snapshot`, below
  the engine that uses them, and are re-exported at the crate root. `Engine` is crate-private.
  The modules `event`, `snapshot` and `terminal` are private too: the items are reached through
  the root's re-exports, and `limits` is the one public module. A `Row` holds the text of all
  its cells of more than one code point in one `text` string, and `graphemes` gives each such
  cell's column and byte range in it, so a snapshot allocates nothing per cluster and a
  recycled row keeps its buffer (an approved change of the planned `Vec<(u16, String)>`).
- **The `unsafe` (Q9):** 23 foreign functions, and 67 blocks of one operation each (six only
  in tests), each with its `// SAFETY:` comment: one per foreign call in `raw`, and in each
  callback one for its sink, one per pointer it reads and one per library string it copies
  (reading a string is an `unsafe fn`, as how long its bytes live is the caller's to know).
  The row reads check their order (`frame`, `next_row`, `row`, then a cell) and read nothing
  out of it. Every callback catches panics.
  Packed cells are decoded with bit positions a test checks against the library's manifest,
  which also checks every struct, enumerator and callback signature.
- **The fuzz target (Q10, Q16):** the step 1 spike's generator, in `terminal/fuzz.rs`, feeds the
  engine and the policy as the thread does, sizes clamped as the thread clamps them. A seeded
  run of 500 inputs is part of `just test`. `just fuzz-term <minutes> <ReleaseFast|ReleaseSafe>`
  runs the long one on the Mac mini, restarting after a stop and naming the input that caused
  it, with a watchdog for hangs and memory: an hour each, ReleaseFast, ReleaseSafe and 80 × 24
  without resizes, for this step and at every bump. The test binaries are built on the Mac
  that has Zig and the tarballs and copied to the Mac mini, as `perf-remote` does, so the
  Mac mini needs nothing installed. Step 3's runs, on 2026-11-13: ReleaseFast 1,380,942
  inputs, ReleaseSafe 1,096,148, and 80 × 24 without resizes 4,104,012, with 0 stops in all
  6,581,102. 991 and 1,134 inputs were slow (over 500 ms), all after resizes to large
  terminals, as in step 1, and none without resizes. After those runs the review widened the
  generator; the patched build's runs cover it ("Step 3, after merge" below).
- **The policy (Q11 to Q14):** besides the table, enquiry gets no answer and XTVERSION answers
  `oso <version>`; the checksum report (DECRQCRA) is off; DECRQSS's replies are dropped, as the
  library answers it through the same callback as the reports it may make: replies go back
  only in the shapes the table's answered rows name, and the rest the library would answer is
  dropped. OSC 5522 writes and OSC 1337 `Copy` reach the kill ring as OSC 52 writes do, under
  the same 1 MiB limit, and the library's acknowledgements of them are dropped. Kitty graphics are
  off until step 12 (an image store of 0 bytes, which turns the protocol off; its buffer at
  16 MiB, the file, temporary-file and shared-memory mediums off). OSC 52 writes over 1 MiB are
  dropped. The thread reads 64 KiB at a time and parses at most 1 MiB before it looks at
  requests; replies are dropped past 64 KiB waiting; a snapshot carries at most 256 events,
  bells joined; a grid is between 4 × 1 and 1000 × 500 cells. A terminal's scrollback holds at
  most 256 MiB (condition 4's byte limit, `SIZE_MAX` until the review, the author's choice):
  plain lines at usual widths all fit, and very wide or dense lines are dropped sooner than
  `[terminal] scrollback` says. Empty input is skipped, and a cell's cluster is read whole (the
  library keeps at most 65 code points of one).
- **Cost:** a full snapshot of a 300 × 100 screen, every row dirty, on the author's MacBook
  (p50 / p99 of 200, the `measure` test): plain text 0.10–0.12 / 0.13–0.17 ms; a new color on
  every cell 0.31 / 0.36 ms; two styles alternating 0.19 / 0.21–0.23 ms; a cluster of two code
  points in every cell 0.76–0.78 / 0.84–0.85 ms, down from 1.05 / 1.16–1.19 ms with one string
  per cell. The last two cases are crafted and over the 0.3 ms budget; what is left of the
  clusters' cost is the library's lookup of each cell's cluster, across the foreign call. Step 4
  measures snapshots in context, with the view. Parsing: about 980 MB/s of plain text and
  290 MB/s of SGR-heavy text.
- **Backpressure:** while the UI leaves snapshots untaken, the thread keeps parsing into the
  next one; whether that costs the UI anything is measured in step 4's flow of 8 terminals.
- **The end (Q15):** after the PTY's end the thread looks for the child's exit every 50 ms for
  2 s and reports its status; a child that outlives that is reaped on a thread of its own and
  the end is reported as `Closed`.
- **Found while building:**
  - Device attributes are the library's own answer (a VT220's), so no callback is installed for
    them; the tests check each report the table lists.
  - libghostty-vt 1.0.1 keeps no title stack: `CSI 22 t` and `CSI 23 t` change nothing. The
    table's "allowed" holds, with nothing to allow.
  - Synchronized updates (mode 2026) are reported set, but nothing holds the drawing yet: the
    library's render-hold callback is not installed. The author chose to build the hold in
    step 4a, with a timeout ([`open-questions.md`](../open-questions.md)).
  - Grapheme clustering (mode 2027) starts off in the library, so a flag takes two cells unless
    the program turns it on; whether oso turns it on is step 4's
    ([`open-questions.md`](../open-questions.md)).

### Step 3, after merge: oso's patch to libghostty-vt

- **The author chose to patch the library** rather than move the engine to a helper process or
  back to `alacritty_terminal`; condition 2 still stands.
- **Row copies never abort.** oso applies one patch to the release,
  `crates/oso-term/patches/0001-row-copies.patch` (MIT, like the library). A row copy whose
  styles, hyperlinks or cluster data do not fit keeps the row's text without them, and the
  library counts it (terminal data 4096, both screens). The terminal keeps running. The engine
  reads the count after each feed and resize and logs one warning per terminal, a count and no
  text (the author's choice; ending or resetting the terminal were the others).
- **How it is applied.** `build.rs` checks the tarball as before, then checks the patch against
  its sha256 in `ghostty-vt.lock`. `build/patch_check.rs` reads it and refuses anything but a
  plain unified diff of existing files inside the source, each named the same on its `--- a/`
  and `+++ b/` lines: no other diff format, no creating, deleting or renaming, no git headers
  for modes or binary data. `build.rs` applies it with `patch -p1 --batch --forward --fuzz=0`
  (with the environment settings that change `patch`'s behaviour removed) and fails unless
  `patch` changed exactly the files the check read, the lock's `patched` lines hash exactly
  those files, and `patches/` holds exactly the lock's patches. A bump drops a patch the new
  release makes needless, or rebases it and updates its hashes. Any change to the lock, a bump
  or a patch, is fuzzed again before it lands, on Linux (a container) as well as macOS.
  Building needs `patch`, which macOS and the CI runners have.
- **The smallest grid is 4 × 1.**
- **Tests.** The 500 inputs in `just test` use the long run's grammar (before the patch they
  kept to step 1's) and check each terminal's count is known; a test checks it stays 0 for
  ordinary output; the manifest test checks the new data key, and that each patch is in
  `third-party.md`; `patch_check` has a test for the checked-in patch and one for each kind
  of patch it refuses. No test in the repository raises the count; the inputs that do are
  kept outside it.
  The patched build was fuzzed with the long run's grammar before it landed: Linux, one hour,
  ReleaseFast, 485,868 inputs, no stop; after the review round, macOS, ten minutes,
  ReleaseFast, 89,624 inputs, no stop. One more `unsafe` block reads the count.

### Step 4a: the terminal view, the minimum to run `claude`

The author approved the plan on 2026-11-13, through the coordinator, with the first option on
each of its eleven questions, and added synchronized updates (mode 2026) while reviewing step 3.
Step 4 is split in two pull requests (see Steps); this is the first.

- **Echo off (Q17), as the author defined it on 2026-11-13, for step 4b:** a terminal is echo
  off while its PTY has `ECHO` off and `ICANON` on, as password prompts have it (`sudo`, `ssh`,
  `read -s`, `getpass`). Programs that read keys raw (a shell's line editor, `vim`, `claude`)
  turn `ECHO` off too and do not count. Step 4b reads both flags through `oso-platform`.
- **The public items,** as approved:
  - `oso-core`: `Mode::Terminal`, `ReadOnly::Terminal`, `KillRefused::Running`,
    `Buffer::{is_terminal, is_running, mode_note}`, `Editor::{add_terminal_buffer,
    set_running, running_terminals, set_mode_note, request_terminal, take_terminal_requests}`
    and `TerminalRequest`.
  - `oso-term`: `Terminal::{send_key, paste, scroll, set_focused}`, `Scroll`,
    `Snapshot::scrolled` and `Event::PasteRefused`; `Terminal::send` also scrolls to the bottom.
  - `oso-render`: `PaneContent::Grid` with `GridView`, `GridRow`, `GridCell`, `GridColor`,
    `GridStyle`, `GridCursor`, `GridCursorShape`, the faces `TerminalColor0` to
    `TerminalColor15`, and `Theme::terminal_palette`, whose `TerminalPalette` sits in
    `oso_render::theme` beside `Theme`. `GridView::preedit_at` was added in review, as a fix
    to an approved item: the cell a composition starts at, the program's cursor cell also
    while it hides the cursor, as `claude` does.
  - `oso-platform`: `window::Event::Unfocused`, sent when the window loses the keyboard's
    focus (ADR 0121's step 3 uses it too).
  - Layer rows: `terminal` in `oso`, `cells` in `oso-render`, `input` in `oso-term`. The tip
    crate depends on `oso-term`.
- **The `unsafe`:** 14 more foreign functions (37 in all), the library's key encoder and key
  event, and viewport scrolling; 15 more blocks of one operation each, 14 in `raw.rs` and one
  in `raw/callbacks.rs` (the render hold's sink), each with its `// SAFETY:` comment. Every new
  struct, enumerator, option and callback signature is checked against the library's manifest;
  the modifier bits, which the manifest leaves out, through the encoder's output.
- **Keys** are routed by the dispatcher before any keymap, as key-reading state it holds per
  terminal: semi-char mode keeps `C-x`, `M-x`, the `C-c` prefix, `C-q` and `C-y`, and every key
  while a prompt, isearch, a menu, a jump or a key sequence of oso's is open; char mode keeps
  only `C-c C-k`, and its `C-c C-c` sends one `C-c`, as semi-char mode's and Emacs's term do
  (the author's choice, 2026-11-13). After `C-c`, only the terminal's own keymap is read (`C-c C-c`, `C-c C-k`), so
  any other `C-c` key, the global and the user's among them, goes to the program with it: in a
  terminal, `C-c` is the terminal's (the author's choice, 2026-11-13).
  Text the input method commits, and a key that types several characters, go as a key does,
  held as keys are while `!`, an undo or a macro's replay runs, and with control characters
  but tab dropped.
  - What goes to a program waits in the dispatcher bound to the terminal it was typed in, and
    the host sends it after the event, so a batch of keys that selects another window sends
    nothing to the wrong terminal.
  - Keys sent to a program are never recorded into a keyboard macro, which is stricter than
    Q17's "while echo is off" (the author's choice, Q7); oso's own keys there are.
  - The encoder is the library's: `M-` is Alt with an `ESC` before the key; Super is the
    library's super. A key holds 128 bytes of the 16 MiB input queue until it is encoded.
- **Paste:** control characters but tab and new line are removed and line breaks normalized on
  the terminal's thread, against the mode current there. Bracketed, the text goes between its
  brackets; otherwise each new line is a carriage return, and text of several lines asks first.
  The thread checks the mode again, and a paste that meets bracketed paste turned off since the
  question is dropped with `Event::PasteRefused`. A paste waits only for its own question.
- **The view:** synchronized updates (mode 2026) hold snapshots back while one is open, at most
  1 s, Ghostty's own value for its app; an end lets a snapshot go before another hold begins.
  Grapheme clustering (mode 2027) is on before any output, through the library's mode default,
  and stays on after a reset (the open question is answered). The wheel scrolls the scrollback
  on the main screen; on the alternate screen it does nothing until the mouse in 4b. The PTY
  takes the size of the window that last selected the terminal. Focus reports (1004) go to the
  terminal of the selected window while oso has the focus and no prompt is open.
- **Colours:** the default and the 16 named colours are drawn through the theme's faces, the
  rest of the 256 as xterm's table gives them, and true colour as set. A program's OSC 4, 10 and
  11 changes are answered to it but not drawn yet; that is a follow-up.
- **The modeline** says `Terminal`, then `char` in char mode and `exited N` once the program
  ended, then the program's title last, in quotes; the title's own curly quotes become
  straight ones. A terminal no window shows is looked at four times a second, so its end and
  title show without a frame of its own.
- **The shell** is found on a thread of its own (`oso-terminal-start`), never the UI thread;
  shells passed over and `Started <shell> in <dir>` go to `*Messages*` (Q9), the path only.
  `[terminal] env` takes at most 64 names of at most 256 bytes and refuses the names the process
  module refuses and those a terminal sets itself.
- **Starting:** what is typed or pasted while the shell is found waits, at most 256 sends,
  and goes once the terminal starts; the theme in force then is the one it answers colour
  queries from. A keyboard macro that starts a terminal and types on in the same replay still
  types into the buffer it started from, as the terminal's buffer comes after the command.
- **Lifecycle:** a terminal counts as running from its start until its program ends. While one
  runs, `C-x k` asks, `C-x C-c` asks once with any unsaved text (Q3), and an `oso dev` restart
  is held (Q8). An ended terminal keeps its screen and is killed without asking; `terminal`
  switches to the last terminal still running (Q2).
- **The agent channel's minimum:** a terminal's buffer is read-only and withheld from agents,
  its text is never read, every terminal command is `Person`, and keys reach a program only
  from the person's input or the dev socket. What the channel runs never selects a terminal,
  as Reach now says (the author's choice, 2026-11-13): a buffer walk it runs skips terminals,
  `switch-to-buffer` refuses one, and a window command that would select a window showing one
  is refused and the window selected before is selected again (`delete-window` is refused
  while another window shows a terminal). So the person's next keys never go to a program the
  person did not choose. The dev socket, in dev builds only, reads each
  terminal's rows and sends keys to it, as it does for any buffer, for end-to-end flows.
- **Cost, measured in the app** (release build with the dev feature, a 99 × 35 terminal):
  shaping and painting a frame took p99 0.24 ms while a program printed a line at a time,
  every row shaped again; 0.16 ms for `seq 1 300000`; 0.22 ms for coloured lines. A crafted
  300 × 100 screen with every row changed and a colour a cell takes 6–9 ms (`grid_pane`'s
  `cost` test). Rows are kept by their place and a count of their changes, so a scroll shapes
  every row; reusing rows by what they hold, and placing simple cells without shaping, are
  follow-ups (`open-questions.md`). The `just perf` flows, with the 8-terminal backpressure step
  3 handed over, are step 4b's.
- **Fuzzing:** the fuzz target feeds keys, pastes, scrolls, focus changes and synchronized
  updates between the output. One hour of `just fuzz-term` with `ReleaseSafe` on the Mac mini,
  with the new calls into the library: 1,179,736 inputs, no stop, 1,074 slow (over 500 ms), as
  in step 3.

### Step 4b-1: echo off, the channel's rules and macros

The author approved the plan for step 4b on 2026-11-14, through the coordinator, with the first
option on each of its nine questions. Step 4b is three pull requests; this is the first.

- **The public items,** as approved: `oso-platform`'s `Master::reads_secret`, which replaces
  `Master::echoes`; `oso-core`'s `Verdict::EchoOff`, `Editor::set_echo_off`,
  `Buffer::agent_reads` and `Editor::set_agent_reads`, and `Editor::macro_forget_last`, which
  the author added in review (2026-11-14).

- **Echo off** is read through `oso_platform::process::pty::Master::reads_secret`, which replaces
  `echoes`: echo off with line editing (canonical mode) on. A failed read counts as a password
  prompt.
  - **When the thread looks:** before it writes each piece of input, after it reads output, 20 ms
    and 250 ms after either, and every 250 ms while echo is off. An idle terminal with echo on is
    never looked at. A look is one `tcgetattr`. A wake that only looked builds no snapshot unless
    the flags changed.
  - **`Snapshot::echo_off`** says off now, or off at a look since the last snapshot said it was
    on. So a password typed and entered between two frames is still seen once. A change of it is
    sent even while a synchronized update holds snapshots back.
  - Before this step the flag was echo alone, so it was set for every program that reads keys
    raw, `claude` among them. ADR 0121's screen feed now sends a session's worker only that its
    program reads a password, by the buffer's verdict, and no rows: its engine holds there, the
    narrower signal that ADR asked for.
  - **What it does not see:**
    - A program that turns echo off long after its last output, with nothing typed since, is
      seen at the next key, before that key is written. That key reaches the system before
      secure input is asked for.
    - A prompt that reads a password raw does not count, by the author's definition. That
      takes in a local prompt that prints a mark per key, as it must read each key as it comes,
      and prompt libraries that mask what is typed. Nothing run behind another terminal counts
      either (`ssh` to a host, `tmux`, `screen`, `docker exec -it`): the local PTY reads raw
      there. At those prompts the keys are recorded into a macro, typed without secure input,
      and the modeline does not say `secret`.
- **The secret:** a new `Verdict::EchoOff`, set and taken back by the host through
  `Editor::set_echo_off`. Every rule for a buffer that may hold secrets then applies with no
  code of its own:
  - the channel waits while one is shown, and secure input is on while one is selected;
  - the log is gated, no excerpt goes to the input method, and a composition in it ends;
  - its kills count as secret (ADR 0074), and it is never copied in an emergency.

  The buffer's verdict is the one record: the host sets it from each snapshot and follows a
  change as soon as it takes the snapshot, between events. A program that ended reads no
  password, and a session started over in its buffer starts with none. ADR 0121's sending asks
  the verdict.
- **Macros (Q2, the author's refinement on 2026-11-14):** keys and text sent to a program are
  recorded again, as Emacs's `term` records them.
  - Input that reaches a terminal reading a password drops the whole recording, as input that
    reaches any buffer that may hold secrets does (ADR 0113).
  - So does a terminal the recording typed into whose snapshot later says it read a password: the
    keys may have gone before the host heard of it. If the recording has ended by then, the first
    snapshot each of its terminals sends since decides, and the macro it became is dropped
    (`Editor::macro_forget_last`).
  - A replay stops before it would send a key, text or a command's paste or keys to a terminal
    reading a password, with "Keyboard macro stopped: the terminal's program reads a password".
    Every send to a program goes through one place that checks this. It sees what the last
    snapshot said, so a prompt that opens within the frame of the replay is not caught.
  - Replaying is `Person`, so the channel never types into a terminal through a macro.
- **The channel's rules (Q16):**
  - `state` lists a terminal's buffer with `kind`, `running` and `agent_reads`, and nothing of its
    title or rows. It leaves out the `secret` and `wrapped` other buffers have, so that no agent
    learns when a password prompt opens in a terminal not shown, or how long it stays. A shown
    one makes the channel wait, which the agent sees.
  - `terminal-allow-agent-read` and `terminal-deny-agent-read`, both `Person`, give and take back
    the leave to read the selected terminal. It is kept on its buffer until the buffer is killed
    or a session starts over in it, and the modeline says `agent reads`.
  - Where leave is given, `text` gives the rows the terminal's windows show, from the screen the
    UI keeps, each with its trailing blanks dropped. `wraps` says which rows go on in the next,
    and `history` and `scrolled` say where the view is.
  - While the program reads a password, `text` is refused with `echo off`, and only the rows
    asked are copied, within the 512 KiB budget.
  - Its region is never read. Nothing the channel runs selects a terminal (step 4a's R1).
  - Scrollback for agents comes with copy mode (step 6), whose buffer follows its terminal's
    leave (Q3). The echo area's terminal text comes with step 6 too, where the first of it
    appears (Q4).
- **The modeline** says, after `Terminal`: `char`, `secret`, `agent reads`, how the program ended,
  and the title last, in quotes.
- **The dev socket** withholds a terminal's rows while its program reads a password, as it
  withholds the text of any buffer that may hold secrets (ADR 0044).

### Step 4b-2: the mouse

The second of step 4b's three pull requests, built to the plan the author approved on
2026-11-14 (all the first option). Its questions are labelled "plan Q1" and so on below, to
keep them apart from this ADR's.

- **The public items,** as approved: `oso-platform`'s `Event::Mouse`, `Mouse`, `MouseAction` and
  `MouseButton`, and on macOS `Window::set_pointer_motion`; `oso-term`'s `Terminal::send_pointer`,
  `Pointer`, `PointerAction`, `Button` and `Modes::alternate_scroll`; `oso-render`'s
  `GridStyle::SELECTED`. The author added `oso-core`'s `Editor::kill_new` during the build
  (2026-11-14): text from outside any buffer goes to the kill ring and the OS clipboard as `M-w`'s
  does, and never appends.
- **The platform** reports a button's press and release and the pointer's moves in the
  drawable's pixels, with the modifiers held. On macOS, the view takes `mouseDown:`, `mouseUp:`,
  `mouseDragged:`, the right button's three and the middle button's (`otherMouse*`, button 2
  only), and `mouseMoved:`. Moves with no button held come only while `set_pointer_motion` asks
  for them: while the selected window's program asked for every motion (1003). Otherwise the
  pointer costs nothing. The winit adapter does the same from `MouseInput` and `CursorMoved`.
- **Where a press goes**, in this order:
  - while oso holds input, it is dropped: as it holds keys from a terminal, while a prompt, a
    key sequence or a prefix argument, a menu, isearch, a jump or a query-replace is open, while
    `!` replaces or an undo crosses, and during a composition;
  - on a window that is not selected, it selects it (plan Q5), and nothing more: the first click
    on a terminal never reaches its program;
  - point never moves in a text buffer, and a press outside a terminal's text does nothing;
    since [ADR 0183](0183-a-click-moves-point.md), a left press without Shift on a text
    buffer's text moves point there, on a window selected or not, and the two rules above
    hold for terminals only;
  - with reports asked for, Shift not held and no password being read, the program gets it;
  - otherwise the left button begins a selection.

  The window under a press is the one `Editor::wheel_window` gives, as for the wheel: over a
  float it is the tiled window beneath. The drag that follows goes where its press went, until
  the release. One button at a time: a press during a drag ends that drag first.
- **A drag ends early,** with no copy, when the window loses the focus, another press comes, a
  key selects another window, oso begins to hold input, or a program getting reports begins to
  read a password. A program that got the press gets its release where its last report went,
  so neither it nor the terminal's thread still holds the button, but not while it reads a
  password. On macOS a press or release that comes while the app handles an event waits for
  it, as a resize does; a move then is dropped. In the winit adapter a release outside the
  window takes the pointer's last place in it, so a drag always gets its end. While a button is held, the agent channel runs
  nothing, as during a key sequence, and a press or release counts as the person typing
  (ADR 0085).
- **Reports** are encoded on the terminal's thread by libghostty-vt's mouse encoder, against the
  modes as they are by then (`set_from_terminal` each time), so one the program no longer wants
  is dropped. The thread keeps which button is held, for drags (1002). The place is the cell
  the UI found, with the pixel kept inside it, so the library's cell and the UI's agree whatever
  their rounding. A motion goes once per cell. Each pointer holds 128 bytes of the input queue
  until encoded, as a key does. Mode 9 shows as `Mouse::Click` in `Modes`. The library's
  result for each setting is checked: when one fails, nothing is sent, so a report never goes
  with a stale setting. The UI keeps its own drag, so the two can disagree when a full queue
  drops a release; the thread's then holds the button until the next press or release that
  reaches it.
- **While a password is read** (Q17), no report reaches the program: presses, drags, motion
  and the wheel are oso's, a drag selects and copies a secret entry, and the wheel scrolls the
  scrollback. Asking for every motion stops too (the author, 2026-11-14).
- **The wheel** over a terminal: with Shift held, while oso holds input, or while its program
  reads a password, it scrolls the scrollback as before. Otherwise, if the program asked for reports, it sends a wheel report
  per notch, at most 32 an event, and stops at the first a full queue drops, said once. Reports
  go to the window under the pointer, selected or not, as the program asked for them. On the
  alternate screen with none asked for and 1007 on, it sends `↑` or `↓` per notch (plan Q7),
  but only in the selected window and never while its program reads a password: elsewhere the
  wheel scrolls the scrollback (the author, 2026-11-14). They are keys the person did not
  type, so the UI sends them as keys, from its last snapshot's modes, and the terminal's
  thread never turns a pointer into one: output that turns reports off just then cannot make
  a report into a key for another window. Like any key sent, they clear the selection. Mode
  1007 is on by default in libghostty-vt.
- **The selection (plan Q1)** is cells in reading order, from the cell pressed to the one under the
  pointer, kept to the window's text and the PTY's screen as a drag goes past them.
  - It is anchored to lines from the scrollback's top, so it stays on its text as output scrolls
    it. A hash of each line's text is kept when it is first selected, and output that changes a selected
    line clears it, as do a new size, a press, and a key, text or paste sent to the program.
    Once the scrollback is full, output scrolls lines away without its count growing, and the
    anchor no longer follows its text; the next change to a selected line's text then clears
    the selection.
  - Its cells are drawn `GridStyle::SELECTED`, in the region face's colours.
  - On release, its text goes to the kill ring and the OS clipboard through `Editor::kill_new`:
    soft-wrapped rows joined, each other row's trailing blanks dropped, a wide character whole.
    Lines scrolled out of sight are left out. A press with no drag copies nothing. A concealed
    cell (SGR 8) is copied as a blank, as it is drawn, so the copy holds only what the person
    saw; the agent channel's `text` still reads it, a separate decision.
  - While the program reads a password the copy is a secret entry (ADR 0074).
- **The dev socket** gains `mouse`, a button's press or release or a move at a pixel or a cell,
  with Shift or not, and a terminal's `mouse` mode in `get-state`.
- **Tests:** the encoder per mode and format (1000, 9, 1002, 1003, 1005, 1006, 1015, 1016, X10's
  limit past column 222, the wheel's buttons, Control), nothing with reports off, the thread's
  held button, the press and wheel routing tables (1007's arrows among them), the selection's text and its anchoring through
  output, and the fuzz target's `pointer` requests anywhere on and past the screen. e2e: a click
  selects a window and leaves point, a drag copies, a program gets SGR reports while Shift
  selects, and a copy at a password prompt is secret.
- **The split:** `app/terminals.rs` moved into `terminals/input.rs` and
  `terminals/snapshots.rs`, beside the new `terminals/mouse.rs` and `terminals/wheel.rs`, unchanged but for
  `wheel_terminal`'s arguments; the wheel's code moved from the macOS view into
  `appkit/pointer.rs`; the terminal thread's input serving moved into `thread/inputs.rs`.
- **Focus clicks:** on macOS the click that brings oso's window to the front is AppKit's and
  never reaches the app. The winit adapter, used on Linux and Windows, passes it through as a
  press, and sends 1003's moves while the window is not in front; both follow the routing
  above.

### Step 11: the restart handoff under `oso dev`

Built on 2026-11-14. The author answered its six questions through the coordinator, (a) for
each, and approved the plan, the guarded edits (oso-term's `dev` feature, which `oso/dev`
enables; the files the architecture test lets hold `unsafe` and `extern` blocks) and the new
public items.

- **The order** (`dev/restart.rs`): the check, the new window, the export, the texts, the import,
  then `hand-over-terminals {generation}`, whose reply carries a descriptor for each PTY's master
  with `SCM_RIGHTS`, then the `exit` that lets the terminals go, and only once the old instance has
  gone `import-terminals {count}` with the masters. So one instance reads each PTY at a time.
  The supervisor asks with `terminals` only when the new instance's `version` names its terminal
  library; an instance or a supervisor from before this step hands over as before, and a running
  terminal holds the restart. Its first check asks with `terminals` before it knows the new
  build, so a new build from before this step opens a window that then closes.
  - An exit answered but not done within the supervisor's 5 s has let the terminals go, so
    their masters go to the new instance anyway; one unanswered is waited for 10 s more, and
    if it has not gone then, the new instance is told the terminals stay.
- **The old instance** (`app/terminals/carry.rs`): `export-state {terminals: {library}}` asks each
  running terminal's thread to stop reading at a chunk's end and write its state, within what
  the buffers' texts and the histories leave of ADR 0090's 64 MiB, which the terminals share: the
  one that passes it stops writing at once. A thread puts the states in base64, as items after
  the texts, in the order of the terminals whatever order they answered in, and the state is
  then made again, the kills filling what the texts and the terminals leave. The reply waits
  for them, at most 8 s. A state that cannot be made frees what it held off the UI thread. While exported, a terminal reads nothing and
  applies no resize, but writes the person's input and serves the UI; what the program writes
  waits in the kernel. It reads again on a refused hand-over or exit, at the next export, 10 s
  after the last request about the restart, 5 s after a hand-over with no exit, and, on its
  thread, after 60 s whatever happens. Reading again refuses that export's hand-over and exit.
  An exit with a generation refuses while terminals were exported but not handed over, and
  while any terminal runs that it would not let go. The thread reads the PTY's flags every
  250 ms meanwhile, so a password prompt opened after the export refuses the hand-over and the
  exit too. A
  released terminal's thread ends with nothing hung up and its child not waited for; the system
  takes the child over when the instance exits.
- **The state** is version 5 (a reader takes 2 to 5), of at most 64 items more than before. `terminals` lists each carried terminal:
  its item, `snapshot` or `escapes`, its buffer's name, its size, the child's pid and start time,
  whether agents may read it and whether it is in char mode, and its hosted session's id, name,
  directory, root, parent, baseline, pin and last change. A window on one names it by its place
  (`"terminal": k` in the buffer's entry). `pid` and `follows` name the instance and those it
  took over from.
- **How a terminal is written (Q1, the author's choice):** libghostty-vt's snapshot, not the
  formatter that "As built" first named. The formatter writes only the screen in use, so a
  full-screen program's shell screen and scrollback would be lost; the snapshot keeps both
  screens, every mode and a sequence the program had not finished, about as fast and as large
  (10,000 lines of 200 columns: 2 to 3.5 MB in about 1 ms; 100,000: 20 MB in 9 ms, read back in
  18 ms). Its format is not the library's promise, so across a change of the lock (the version
  and a hash of `ghostty-vt.lock`) the formatter's escape sequences go instead, with every
  extra. To carry an unfinished sequence, dev builds keep up to 2 MiB of one
  (`GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES`), which cost nothing measurable; a longer one is
  ended with CAN at the export.
- **The new instance** (`app/terminals/adopt.rs`): the import makes each terminal's buffer, or
  takes the one its session came back in stopped, once nothing else can fail; a thread decodes
  the base64 and restores the engine (`Terminal::adopt`), which sends its first snapshot at once
  and keeps what is asked until its master comes (`Terminal::attach`). Input typed meanwhile
  waits. The PTY is resized only when the window's size differs from the carried one; the
  snapshot is exact, so no redraw is forced. Masters that never come (30 s, or
  `import-terminals {abandon: true}`) leave the terminals ended, their last screen kept. The child
  is not this instance's: its end comes from the PTY's end, with no status, and a session then
  counts as stopped.
- **What holds the restart now:** a terminal whose program reads a password (Q2, ADR 0079's
  rule), one still starting, more than 64 terminals, states past 64 MiB with the texts (naming the
  largest), and terminals carried in that still wait for their masters.
  Since 2026-12-20, states that do not fit go without their oldest lines instead (ADR 0133,
  "Scrollback that does not fit, as amended").
- **The agent channel's reads (Q3)** carry: `terminal-allow-agent-read` holds in the new
  instance. **The channel (Q4)** is turned on in the new instance when a carried hosted session
  runs, as `claude` turns it on.
- **The bridge (Q5):** a hosted session's `oso mcp` is pinned with `--pid`. A dev instance that
  took terminals over writes `<pid>-follows` beside its socket, the instances it took over from,
  at most 16, newest last; a bridge whose pid has gone connects to the instance whose record
  names it, with the same checks of the program and the socket's owner. Bridges started before
  this step follow nothing, so their sessions need one `session-resume`. On Linux the program is
  compared by its file, and a rebuilt binary is another, so a bridge does not follow across a
  rebuild there.
- **The bridge's proof:** a carried session's `claude` is no longer oso's child, so its id could
  be another process's once it ends. A claim is then believed only if the parent also started
  when that `claude` did, as `oso_platform::process::start_time` read it before the restart; the
  channel's server reads the parent's start off the UI thread. A carried session whose start
  the system did not say lets no bridge in unasked.
- **Only the parent (Q6):** the dev socket gives terminals, their states and their masters only
  to the process that started the instance, `oso dev`'s supervisor or the end-to-end harness,
  by the connection's peer; a terminal's state stays the parent's to read for as long as its
  export can be read. Only the parent's import says which instances a bridge follows. The
  record is read only as a plain file, not through a link, each instance in it once.
- **Descriptors** pass only on the dev socket, read through `recvmsg` (`dev/fds.rs`): at most 64
  a message, close-on-exec, those that come with any request but `import-terminals` closed as it
  is answered. `oso-platform` gains `ControlStream::{send_with_fds, recv_with_fds, MAX_FDS}` and
  `pty::Master::{try_clone_fd, from_fd}` (`from_fd` refuses a descriptor that is not a terminal's
  master); `oso-term` gains `Terminal::{library, export, resume, resumes, release, adopt, attach,
  abandon}` with `Adopt`, `Encoding`, `Exported` and `NotExported`. All of it is behind the `dev`
  features.
- **The snapshot is on.** oso's third and fourth patches to libghostty-vt
  ([ADR 0133](0133-keeping-terminals-over-an-update.md)'s prerequisite) let a restored terminal
  reflow as a live one does — the third gives a restored page a live page's capacity and caps a
  snapshot's size, the fourth degrades a reflow that cannot fit a cell's managed memory instead
  of crashing — so a terminal carried between instances of the same library build travels as the
  library's snapshot (`SNAPSHOTS` in `engine/ghostty/carry.rs`), which keeps a screen not in use
  and a sequence its program had not finished. One carried to a different library build travels
  as the formatter's escape sequences, from which the screen in use and its scrollback come
  across and a full-screen program's screen is redrawn; its other screen and an unfinished
  sequence do not. The snapshot ran clean under the fuzz target below, ReleaseFast and
  ReleaseSafe, an hour each on the Mac mini and on Linux.
- **The decoder's fuzz target** is `terminal::fuzz::restore` in oso-term: a terminal fed by
  the grammar is written as the snapshot, restored at its size or another, then fed, drawn on
  and sometimes written again. `OSO_TERM_FUZZ_DAMAGE` damages the records first, with their
  CRC32C written again. On macOS, 30 minutes of ReleaseFast restored 129,200 snapshots
  unchanged, with no stop.
- **The library's archive is built once per key.** The `dev` feature gives oso-term a second
  set of features, and cargo runs a build script once per set, so `build.rs` keeps the archive
  in the target's profile directory, keyed by the sha256 of the lock, `build.rs`, the optimize
  mode, the target, the host and Zig's version. It is reused only through plain directories and
  files, and only when its sha256 matches the one recorded beside it; the tarballs, the patches
  and the packages are checked each time.
- **Not done:** the floating terminal's position and the token carry once steps 9 and 10 exist.

Changes to accepted ADRs, each staying as written:

- This ADR's "As built", "Step 11: … come from the library's formatter": from its snapshot, the
  formatter only across a change of the library. "Restarts under `oso dev`": a resize happens
  only on a change of size.
- [ADR 0121](0121-agent-sessions-and-spaces.md), the bridge's proof, "whose process id oso holds as
  its child": or, for a session carried over `oso dev`'s restart, whose start time the parent's
  matches.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), "so does the bridge's after an oso restart": a
  hosted session's bridge is let in without asking after `oso dev`'s restart too, by ADR 0121's
  proof.

## The archive's CPU, as amended

Amended on 2026-12-06, with the author's choice through the orchestrator.

`build.rs` gave Zig no CPU on a build for the host, so Zig built libghostty-vt for the building
machine's own CPU. CI keeps the archive in its cache and restores it on whichever GitHub runner
comes next. From 2026-12-05, 12 of 21 failed `just e2e (ubuntu-latest)` jobs on `main` had
every instance exit about 60 ms after its start with an empty log; once the e2e harness gave
the status, each was "signal: 4 (SIGILL)": the runner's CPU lacked an instruction the archive,
built on another runner, used. A dist built on a newer machine than one it runs on would die the
same way.

- **Every build of the archive is for the oldest CPU its system runs on:** host, CI and dist.
  `build.rs` passes `-Dcpu=baseline`, x86-64's baseline on Linux. On macOS ghostty's build reads
  no `-Dcpu`: it sets Zig's floor for the Mac itself (`genericMacOSTarget`), `apple_m1` on
  Apple silicon, so the Mac's archives were never built for the building Mac's own CPU.
- **The CPU level is in the archive's key**, in `build.rs` and, through `build.rs`'s hash, in
  CI's cache key, so no archive built for a runner's own CPU is restored again.
- **The cost was not measured.** On macOS nothing changes, and a Linux build serves only CI and
  whoever builds oso on Linux, so its throughput decides nothing here; oso has no terminal
  throughput benchmark, and a Mac cannot measure an x86-64 build. It should be small:
  ghostty's SIMD kernels (UTF-8 decoding, searches, widths, base64) use Highway's run-time
  dispatch, which picks the CPU's best instructions whatever Zig was told, and only the code
  outside them loses what the compiler would have vectorised for one CPU.

Changes to accepted ADRs, each staying as written:

- This ADR's "As built", "The library's archive is built once per key … keyed by the sha256 of
  the lock, `build.rs`, the optimize mode, the target, the host and Zig's version": and the CPU
  level.

## OSC 52 writes and links, as amended

Amended on 2026-12-12, with the author's answers through the orchestrator, before building step
6's OSC 52 writes and OSC 8 links in three pull requests: A, OSC 52 writes; B, links in
`oso-term`; C, links in the app. All three are built (see below).

### OSC 52 writes (Q8, as amended)

- **The person's input** is what the dispatcher sends a terminal's program as keys or an input
  method's text (the dev socket's and a macro's replay are sent the same way), and a mouse
  button pressed or let go that the program gets, as a copy by mouse in `tmux` or `vim` ends with
  one. A paste, the wheel, motion and what oso sends itself (the floating terminal's `cd`, a
  session's sends) are not.
- **The 2 s** run from when the app sent that input to when the terminal's thread parsed the
  write, which `Event::ClipboardWrite` carries as `at`: a synchronized update may hold a snapshot
  back for up to 1 s, and a terminal no window shows is looked at a few times a second. A write
  parsed before the input is not the input's.
- **A write without the person's input takes the place of the program's last such write** while
  that is still the newest kill, so a program that writes again and again holds one entry and
  pushes out none of the person's kills. A write after the input is the person's copy: it
  replaces nothing, and nothing replaces it.
- **The echo area** says `Copied N bytes from NAME to the kill ring and the clipboard`, or
  `Copied N bytes from NAME to the kill ring only: no key there in 2 s`, short enough for the
  echo area of a window 100 columns wide. A write that took the place of the last is said in
  the echo area only, not in `*Messages*`.
- **Secret (Q8c, the author's revised answer, 2026-12-12):** no write is secret because of
  where it came from, whether the agent channel may read that terminal or not, as the person's
  own `M-w` from a terminal's copy is not. A write that comes while the program reads a password
  (echo off) is secret, as `Editor::kill_new` rules for any terminal text then. The first
  answer, a write without the person's input secret where the channel may not read the
  terminal, was dropped: nearly every write would have been secret, and yanking a secret entry
  makes the buffer it goes to secret ([ADR 0051](0051-m2-plan-decisions.md)).
- **Which clipboard** a write names (OSC 52's `c`, `p`, `s` or none) is not looked at: each goes
  to the one clipboard.
- Where oso has no clipboard backend yet (Linux and Windows), only the kill ring gets a write.

### Links (Q7, as amended)

- **What a snapshot carries (B):** an OSC 8 target is read from the library for each cell that
  has one (`ghostty_grid_ref_hyperlink_uri`), only on rows the library marks as holding links. A
  row carries runs of columns and their target, each target shared within its terminal, and copy
  mode's copy carries them as it carries looks. No patch to the library.
- **`http` (Q7a):** as a native transcript's address ([ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md),
  as amended 2026-12-02): a plain `https` address opens. An `http` one, and one whose host a
  browser reads as another than it shows (a `%` escape, or a host of numbers), is copied to the
  kill ring and the clipboard, and the echo area says why.
- **Any other scheme (Q7b)** is shown and may be copied, never opened: no opener takes it, and
  none is added.
- **Showing the target (Q7c):** the echo area shows it cleaned as any shown text is, its scheme
  and host whole and of the rest what fits. A target over 2048 bytes, the opener's limit, is
  copied, not opened.
- **Keys and the mouse (Q7d):** Command and the pointer over a link shows its target, and
  Command-click opens a link whose target was shown; a click on one not shown yet shows it, and
  the next click opens it. `C-c RET` in a live terminal enters copy mode with point on the
  newest link on the screen, its target shown; in copy mode, point on a link shows its target and
  `C-c RET` opens it. The link is underlined.
- **Where `https` opens (Q7e):** in a build with oso's browser
  ([ADR 0206](0206-a-browser-in-a-pane-through-cef.md)), as a native transcript's address does: a
  new page buffer in a split, or Brave for a site on `[browser] brave_sites`. Otherwise with the
  system's opener.
- **The log (Q7f):** through `open_link_unlogged`, as a terminal is withheld from agents unless
  the person lets the channel read it. The openers' guard lists its one caller (see As built:
  C).
- `file:` targets on this host and `path:line` open in oso as `C-x C-f` would, as decided; where
  they show is proposed with C.
- **Reach:** opening and copying a link are `Person`. The echo area's target goes through
  `echo_withheld_text` unless the person let the channel read that terminal.
- URLs and `path:line` found in the text, not marked by OSC 8, come in a later step.

### As built: A, OSC 52 writes

- `oso-term`'s policy gives a write's text to the terminal's thread, which stamps it with the
  time it parsed it (`Event::ClipboardWrite { text, at }`); a snapshot still carries only the
  newest.
- `terminal::program_copy` holds each terminal's rule: when the person's input last came, and
  the kill entry its program's last write without it made. The app records the input in
  `terminal_send` (keys and text) and in the mouse's `report` (buttons, not the wheel).
- `Editor::kill_new_from_program` puts the write in the ring, marks it for the clipboard only
  when asked, and takes the place of the entry it is given while that is the newest.
- Tests: the policy's rows (each of `c`, `p`, `s` and none), the rule's 2 s and its
  replacement, the ring's, and the end-to-end flow `terminal/clipboard.rs`.

### As built: B, links in `oso-term`

- A row's `links` are runs of columns and their target (`Link { columns, target: Arc<str> }`).
  A target is read only for a cell whose packed cell has the library's link bit, which the row's
  cells read already hold, so a row without links costs no call and no row mark is read. A read
  goes through a grid reference of the viewport's cell, made just then: the render state's rows
  are the viewport's.
- A run goes on while the next cell, or the one after a wide character's spacer, has the same
  target; two links side by side with the same target are one run.
- **A target is UTF-8 of at most 8 KiB** (`limits::LINK_MAX`), with no control character and
  none `is_invisible` boxes (bidi controls, zero-width ones): anything else is no link, never cut
  to fit, so what the person is shown is what may open. Each terminal shares its 16 newest
  targets.
- Copy mode's copy (`Copied::links`) reads them from the OSC 8 sequences the library's formatter
  writes, judged the same way, as byte ranges of its text; a run goes on over a soft wrap, as a
  URL broken over rows is one.
- **Cost**, on the terminal's thread (`measure_link_snapshots`, release, this Mac): a whole
  snapshot of 400 × 100 cells each in a link took 0.82 ms at p50, against 0.13 ms plain, about
  17 ns a linked cell; 200 × 50, 0.15 ms against 0.03 ms. The view deep in a full scrollback
  costs the same. The library keeps only so many distinct links a page: of a screen with a new
  link on every cell, most cells keep none.
- The app leaves them unused until C.
- Tests: the raw read, the engine's runs (side by side, wide characters, a bidi target, a row
  rewritten, the view scrolled back), copy mode's runs over a soft wrap, the target's rules,
  and the manifest's check of the link bit and the viewport point.

### As built: C, links in the app

The author's answers before C was built (2026-12-12), each the one proposed:

- **One rule for an address (Q1):** the reply's rule moved from the native transcript's
  `visit.rs` into `app/opener/address.rs`, which both a reply and a terminal's link call, so
  `open_link_unlogged` is still named once outside the task list, there. This replaces "may also
  be called once from the terminal's link opener" above: a second copy of the rule could drift
  from the first, and the guard would list three callers for one decision.
- **Another scheme (Q2):** opening one says it and copies it, as an `http` link is copied,
  "Not opened, not a plain https address; copied …".
- **`file:` (Q3):** opens in the next window that is neither docked nor the side window, else in
  a new one below, as a transcript's path does; a directory as its listing. Its host must be
  empty, `localhost` or this machine's, its path absolute with no `.` or `..`, and its `%`
  escapes UTF-8, as OSC 7's directory is read (ADR 0141). Whether it is there is looked at on a
  thread of its own, at most 4 at once; a missing one is said, never made; any other `file:`
  target is copied.
- **Hover (Q4):** while the selected window's terminal shows a link, the window reports the
  pointer's moves with no button held, as for a program's mode 1003. A move onto a link with
  Command held shows its target. Pressing Command without moving shows nothing until the next
  move.
- **Command-click (Q5):** the link's, before a report to the program or a selection.

What was built:

- The grid keeps each row's links. Their cells are underlined where the program drew no double
  line, and a copy's looks underline its links the same way.
- `C-c RET` (`terminal-open-link`) in a terminal enters copy mode with point on the newest link
  the view shows (`CopyAt::NewestLink`), and in the copy opens the one at point.
  `terminal-copy-link` copies a link's target. Both are `Person`, and `C-c RET` no longer goes
  to the program.
- Point coming onto a link in the copy shows its target once, until it leaves it. A Command-click
  opens the target the echo area showed last for that terminal, by a hover, a click or the copy,
  and a key to the program forgets it.
- What is said of a link goes through `echo_withheld_text` unless the person let the channel
  read that terminal and its program reads no password; a copy of a target is secret then too.
- The dev socket's `mouse` takes an optional `"command": true`, as it takes `"shift"`, in dev
  builds only (the author's approval of this change to the control socket, 2026-12-12). The
  end-to-end flow `terminal/links.rs` covers the keys, a `file:` link opened and one missing,
  the `ftp` and `http` links copied, the hover, and a Command-click that shows a link and the
  next that opens it.
- Tests: the shared rule's (moved from the transcript's), the grid's underline and lookup, the
  copy's newest link and underline, the commands' requests, and the flow above.

Changes to accepted ADRs, each staying as written:

- This ADR's table, "OSC 52 clipboard write" and "OSC 8 hyperlinks": as above. Its "Links (Q7)":
  `http` and other schemes as above. Q8's answer (a): with the person's input, the replacement and
  the secret rule above.
- [ADR 0191](0191-local-tools-and-services.md) and [ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md),
  the openers' callers: `open_link_unlogged` is named once in `app/opener/address.rs`, the one
  rule for an address a person asks to open, which a native session's reply and a terminal's
  link share, in place of the reply's `visit.rs` (C).

## Output settles before a snapshot, as amended

Amended on 2026-12-23, with the author's answers (the author, 2026-12-23) through the
orchestrator.

A program's spinner line flickered. Such programs clear the line and draw it again in two
writes, which arrive about 0.02 ms apart, and the terminal's thread sent a snapshot as soon as
a read found nothing more, so often between the two. The next snapshot then waited until the UI
took that one, and the cleared line stayed for one or two frames. A program that uses
synchronized updates (mode 2026) had no such flicker, but many use none.

- **After output, a snapshot waits until none came for 1 ms, and at most 4 ms** from the first
  output that no snapshot shows yet. The PTY's `poll` counts whole milliseconds, so the wait is
  1 to 2 ms.
- **The first output within 50 ms of input waits for nothing,** so what is typed echoes as fast
  as before.
- **What never waits so:** a password prompt coming or going (Q17), the terminal's end, a
  snapshot with no new output (a scroll, a resize), and output read before a restart stopped the
  reading. Synchronized updates hold snapshots as they did.
- **What it does not cover:** a program that pauses longer than 1 ms between the two writes, and
  one that clears and draws again in answer to a key, may still be shown between them. An echo
  that takes longer than 50 ms, as over a slow connection, comes 1 to 2 ms later.

Measured on the terminal's thread, in a debug build on a Mac under other load, without drawing:

| What | Before | After |
|---|---|---|
| Blank snapshots in 1,600 frames of a spinner | 779 | 0 |
| Input to the snapshot with its echo, p50 / p99 of 400 | 0.17 / 0.36 ms | 0.12 / 0.22 ms |
| Partial screens in 300 full redraws at 60 a second | 42 | 1 |
| Output every 0.3 ms without pause: time between snapshots, p50 | 0.3 ms | 4.5 ms |

The two echo figures come from separate runs; the difference between them is noise.

## The last words on macOS, as amended

Amended on 2027-01-02, with the author's word to mend it.

A program that printed a line and ended at once could lose that line on a Mac. macOS drops what
was not read yet when the last process that holds the child's end of a terminal closes it, and
oso closed its own copy as soon as the program had started. Only the program the terminal was
started for is concerned, as a shell still holds the terminal of what runs in it.

- **On macOS the master keeps the child's end** (`pty::Master::keep`) until it is closed itself.
  The terminal's end is still seen: the program leads the terminal's session, and as it exits the
  system waits until its words are read and then takes the end from all who hold it, oso too. It
  costs one descriptor for each running terminal.
- **On Linux nothing changes:** the words are kept there, and a held copy would hide the end.
- **A program that closes its streams and runs on** now ends its terminal when it ends. Before,
  the terminal said at once that it had ended, while the program ran on unseen. A program that
  goes to the background by a fork ends the terminal at once, as before.
- **A terminal carried over a restart** ([ADR 0133](0133-keeping-terminals-over-an-update.md))
  holds the end again. What is carried stays the same: the new instance opens the end by the name
  the system gives for the master it was sent, which no other terminal has while that master is
  open. Opened after the program ended, the copy would hide the terminal's end for good. So it is
  held only if the leader of the terminal's session is found running, and not in its exit, after
  the open (`proc_pidinfo`'s flag); if that cannot be told, as of a program that runs as another
  user (`sudo`, `login`), nothing is held and the last words can be lost as before. Asking only
  whether the terminal still has a session or a foreground group is not enough: both can still be
  there in the middle of the exit.
- **What it does not cover:** a program that ends during the restart itself, between the two
  instances, can still lose its last words.

Measured on a busy Mac, programs that print one line and end; in `oso-term`, both builds ran side
by side:

| What | Lost before | Lost with the end kept |
|---|---|---|
| `echo` and `ps` in `oso-term` | 108 of 30,000 | 0 of 30,000 |
| `echo` as the terminal's program in the app | 4 of 1,180 | 0 of 2,440 |

Changes to accepted ADRs, each staying as written:

- This ADR's "As built", "A `Slave` is dropped once the child has started, so that the master sees
  the terminal's end" and "it opens, spawns and drops the slave itself": the master takes it, and
  closes it on Linux only.
