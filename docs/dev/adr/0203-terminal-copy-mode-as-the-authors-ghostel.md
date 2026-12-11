# 0203. Terminal copy mode, as the author's ghostel

- Status: Accepted (the author, 2026-11-30, through the orchestrator); steps 1 to 4 built; amended by 0268
- Date: 2026-11-30

## Context

[ADR 0120](0120-the-terminal.md) designs a copy mode (Q14, step 6, not built): `C-c C-j` freezes
a terminal's screen and scrollback into a read-only internal buffer, built on the terminal's
thread and shown at the same place, where every text command works; `q` or `C-c C-k` returns to
the live terminal, which kept running. Beside it, ADR 0120 designs a live search, `C-s` on the
terminal's thread (step 5, not built either).

The author uses ghostel in Emacs, and asked that oso's copy mode have ghostel's keys and
commands. ghostel's copy mode, as its 2026-11-16 release has it, differs from ADR 0120's:

- **Its key is `C-c C-t`,** which toggles it. `C-c C-j` is ghostel's way back to semi-char mode,
  from copy mode among others; `C-c M-d` enters char mode and `M-RET` leaves it.
- **It leaves fast** (`ghostel-readonly-fast-exit`, on by default and in the author's setup):
  `q` and `C-g` go back; a key that types a character, and `RET`, go back and send it to the
  program; `M-w` and `C-w` copy the region and go back.
- **Leaving** drops the region, and shows the live screen at its bottom, in the mode it came from.
- **What it copies** has soft-wrapped rows joined and trailing whitespace dropped.
- **Output goes on meanwhile:** ghostel stops redrawing, not reading, and shows what came once
  it is left. Its buffer always holds the whole scrollback, so there is nothing to build.
- It is also entered on its own: by the mark becoming active in semi-char mode, a mouse
  selection, point leaving the cursor (isearch, consult-line, avy), and prompt and link motion.
  The author's semi-char `C-s` is `consult-line`, so their search in a terminal lands in copy mode.

The plan sent to the author on 2026-11-30 compared the two and put questions; the author
answered, through the orchestrator:

- Q1 (a): this ADR amends ADR 0120.
- Q2 (b): char mode takes ghostel's keys alone, `C-c M-d` and `M-RET`; `C-c C-k` goes. That
  changes what the author chose on 2026-11-13 (ADR 0120, step 4a), as this ADR says below.
- Q3 (a): a key that types a character, and `RET`, leave and are sent.
- Q4 (b): a mouse drag enters copy mode with its cells as the region, as ghostel's does (step 2).
- Q5 (a): text only first; colors in a later step.
- Q6 (a): no ghostel "Emacs mode" (read-only with output streaming).
- Q7 (a): `C-s` in a terminal will be copy mode and isearch, or `M-s l`; ADR 0120's live search
  on the terminal's thread is dropped.
- Q8 (a): at most 64 MiB of text; past it the oldest rows are left out and the echo area says so.
- Q-A (a): `TerminalRequest::CopyMode` and `TerminalRequest::LeaveCopyMode`.
- Q-B (b): the copy follows its terminal for the agent channel, as ADR 0120 has it, also when
  the person's leave changes later.
- Q-C (a): the copy's name is its terminal's with ` (copy)`; the modeline's mode says `Copy`.
- A session's terminal (b): `C-c C-t` is copy mode there too, and `session-switch-mode` keeps
  `C-c a t` only.
- The author also approved, as proposed: the notice in the echo area, not in the text; char
  mode sending `C-c` at once; the alternate screen copied alone.

They approved the public items below.

For step 2, the author answered on 2026-11-30, through the orchestrator, each as recommended:

- Q1 (a): step 2's public items below.
- Q2 (a): the shell integration scripts, which mark prompts with OSC 133, are a step of their own
  (2b): `oso shell-integration bash|zsh|fish` prints one, which the person sources; oso injects
  nothing. Until then a shell marks prompts only if its own prompt does.
- Q3 (a): a drag, released, enters copy mode with its cells as the region, and no longer copies
  them; a click enters nothing.
- Q4 (a): `C-c M-p` and `C-c M-n` work in every mode, as ghostel's.
- Q5 (a): from the floating terminal, the float hides and the copy shows in the window beneath;
  ADR 0193's float is unchanged.
- Q6 (a): a copy made while the program reads a password is an ordinary copy: what is typed at a
  prompt with echo off never shows on the screen, so it is not in the copy. Step 4b-2's secret
  copy of a drag goes with the drag's copy.

For step 2b, the author answered on 2026-11-30, through the orchestrator, each as recommended:

- Q1 (a): the docs load a script from oso each time, with `eval "$(oso shell-integration bash)"`
  at the end of the startup file, after starship's, behind `TERM_PROGRAM=oso`; after it they say
  how to write it to a file once where `oso` is not on `PATH`.
- Q2 (a): a script acts behind a test of `TERM_PROGRAM=oso`; ADR 0120's `OSO_TERMINAL_TOKEN`
  comes with step 10.
- Q3 (a): a bash older than 4.4, which has no `PS0`, marks no command's start (`C`).
- Q4 (a): end-to-end flows run bash, with starship where it is installed, and zsh; fish, which
  the author's machine lacks, has its script's text checked.

For steps 3 and 4, the author answered on 2026-11-30, through the orchestrator, each as
recommended:

- Q3-1 (a): the copy's text takes the terminal's foreground colors only, as the theme's 16; a
  color of the 256 or a true color is the nearest of the 16; no background, bold, underline or
  reverse.
- Q3-2 (a): step 3's public items below.
- Q4-1 (a): `C-s` in a terminal enters copy mode and opens `M-s l` there; `RET` goes to the line,
  in copy mode, and `C-g` goes back to the terminal, as consult-line given up in ghostel does.
- Q4-2 (a): in a session's terminal too. Asked again with what the first question left out, that
  ADR 0132's Q6 sends `C-s` to Claude Code there for its stash, the author chose (b), the search
  everywhere, with `C-q C-s` for the stash, over the recommended `C-c C-s` in a session.
- Q4-3 (a): step 4's `CopyAt::Search`. Steps 3 and 4 are pull requests of their own.

## Decision

### Entering and leaving

- **`C-c C-t` (`terminal-copy-mode`) freezes the selected terminal's screen and scrollback into
  its copy,** a read-only internal buffer, `NAME (copy)` in `Mode::TerminalCopy`, shown in the
  terminal's window in its place. In a session's terminal too. The point goes to the terminal's
  cursor while the cursor is among the rows the view showed, else to the view's first row; the
  window's first row is the line the terminal's view showed first.
- **`C-SPC` in semi-char mode** (`terminal-copy-mode-set-mark`) enters copy mode with the mark
  set and active at the cursor; in char mode it is sent, as every key. `C-@` still sends NUL.
- **`C-c M-p`** (`terminal-previous-prompt`) in a terminal enters copy mode at the input of the
  last prompt before the cursor; `C-c M-n` there says no prompt comes after the cursor.
- **A mouse drag, released,** enters copy mode with the cells dragged over as the region, point
  at its end, as ghostel's; the release copies nothing any more. A click enters nothing. With
  Shift, or with no mouse reports asked, as before (ADR 0120, step 4b-2).
- **From the floating terminal,** the float hides and the copy shows in the window beneath, where
  every command works, as ADR 0193's float takes no global key and hides for a search. Going back
  shows that window's buffer again and the float again.
- **In the copy, every text command works:** motion, isearch and migemo, `M-s l`, jumps (`M-j`),
  the mark and the region. Nothing edits it.
  - `C-a` (`terminal-copy-beginning-of-input-or-line`) goes to the input on a prompt's line, past
    the prompt, else to the line's start. `C-e` is the line's end, which has no trailing spaces.
  - `C-c M-p` and `C-c M-n` go to the input of the prompt before and after point.
  - `M->` is the text's end, as ghostel's, which goes to the cursor only past the last non-blank
    character, where a copy has none.
- **Its own keys, as ghostel's with its fast exit:**
  - `q`, `C-g`, `C-c C-t` and `C-c C-j` (`terminal-copy-mode-exit`) go back.
  - `M-w` and `C-w` (`terminal-copy-mode-copy`) copy the region to the kill ring and the
    clipboard, if one is active, and go back.
  - `RET` and every key that types a character (`terminal-copy-mode-exit-and-send`) go back and
    send it to the program, as typed there: a replay stops before a password prompt and a
    recording notes the terminal (ADR 0120, Q17).
- **Going back** shows the terminal again in the window the copy showed in, at the bottom of its
  view, and drops the copy, freed off the UI thread. Its region goes with it. Killing the copy
  with `C-x k` drops it the same way, and the terminal stays where it was.
- **`C-c C-j` (`terminal-semi-char-mode`)** goes back from a copy; in a terminal in semi-char
  mode it changes nothing.

### What the copy holds

- **The screen in use and its scrollback as logical lines:** soft-wrapped rows joined into the
  line they continue, a space at the wrap kept, trailing spaces dropped from each line, and no
  blank lines at the end. No colors yet (Q5).
- **At most 64 MiB** (`limits::COPY_BYTES_MAX`), each row counting its text and a line feed:
  past it the oldest rows are left out and the echo area says how many (Q8).
- **Prompts,** as OSC 133 marks them: each row the library marks as a prompt's (`A`), and on it
  the first cell that is not the prompt's, found in a binary search over the row's cells, which
  are the prompt's first. At most the newest 1000. A shell that marks none leaves a copy with
  none, and `C-a` and the moves between prompts say so.
- **On the alternate screen,** a full-screen program's, the copy holds that screen only: the
  library formats the screen in use. ADR 0120's "Copy mode reaches the rest" does not hold.
- **Long lines wrap** in the copy's window as any buffer's do (ADR 0100), at spaces: a line the
  terminal wrapped at a column may break at another there.

### How it is built

- **The terminal's thread reads it,** between reads, when the UI asks (`Terminal::read_copy`):
  one formatter, plain text, each row a line with its spaces kept, read a block of 64 rows at a
  time from the bottom, each row's soft wrap from its grid reference, and the cursor's cell
  formatted for the bytes before it. The answer rides the next snapshot (`Snapshot::copied`).
  The program keeps running, and its output keeps coming in snapshots.
- **`oso-terminal-copy` builds the buffer's text** from it, off the UI thread, which puts it in
  at O(1) (`Editor::set_internal_reloaded`).
- Keys typed in the few milliseconds before the copy shows still go to the program.
- Nothing of the copy reaches a log, the disk, an emergency copy or a restart: it is an internal
  buffer, and a restart does not carry it.

### The agent channel

- **The copy follows its terminal** (Q-B): withheld from the channel unless the person let
  agents read the terminal (`terminal-allow-agent-read`) and its program reads no password, and
  withheld once the terminal goes. The host sets it after each event
  (`Buffer::set_withheld_from_agents`), so a leave given or taken back later reaches the copy too.
- Every copy mode command is `Person`: it switches how a terminal is shown, or sends a key.

### Char mode, as ghostel's

- **`C-c M-d` (`terminal-char-mode`) enters char mode, and `M-RET` leaves it.** In char mode
  every key goes to the program as it is but `M-RET` and `` C-` `` (ADR 0202): `C-c` too, at
  once, with no `C-c` held for the next key. `C-c C-k` is no key of oso's in a terminal any more:
  in semi-char mode it sends `C-c C-k`, as any `C-c` key a terminal does not bind.
- `[keys.session]` refuses `C-c M-d` in place of `C-c C-k`, as how char mode starts.

### Search in a terminal (Q7, step 4)

- **`C-s` in a terminal enters copy mode and opens `M-s l` there** (`terminal-copy-mode-search`),
  as the author's ghostel does with consult-line, in a session's terminal too (Q4-2), where
  `C-q C-s` sends Claude Code its stash: its list
  starts at the cursor's line and goes round. `RET` goes to the line picked and stays in the copy;
  `C-g` gives the search up and goes back to the terminal at its bottom, as consult-line given up
  leaves ghostel's terminal as it was. In char mode `C-s` is sent; `C-r` stays the program's in
  either mode, bash's reverse search. ADR 0120's live search on the terminal's thread, and its
  budget, are dropped.
- **The host opens the search once the copy shows** (`CopyAt::Search`), running `consult-line` as
  the key that bound it would (`Dispatcher::run_as_key`), as its prompt opens only for a person;
  the dispatcher tells the host which commands' prompts closed with no answer
  (`Dispatcher::take_given_up`), and the search's going so leaves the copy.
- `M-s l` in a terminal says to search with `C-s`.

### Public items

- `oso-term`: `Terminal::read_copy(&self, ask: u64)`; `Copied { ask, text, view_top, cursor,
  cut }` and `Place { line, byte }`; `Snapshot::copied: Option<Box<Copied>>`;
  `limits::COPY_BYTES_MAX`.
- `oso-core`: `Mode::TerminalCopy`; `TerminalRequest::CopyMode` and
  `TerminalRequest::LeaveCopyMode { keys: Vec<KeyPress> }`;
  `Buffer::set_withheld_from_agents(&mut self, withheld: bool)`.
- Step 2: `Terminal::read_copy(&self, ask: u64, region: Option<[ScreenCell; 2]>)`,
  `ScreenCell { row, column }`, `Copied::region` and `Copied::prompts`; `TerminalRequest::CopyMode
  { at: CopyAt }` with `CopyAt { Cursor, Mark, PreviousPrompt }`, `CopyMarks { prompts }`,
  `Editor::set_copy_marks` and `Buffer::copy_marks`. The plan's `CopyMarks::cursor` went: `M->`
  needs none.
- Step 3: `Copied::colors: Vec<(Range<usize>, u8)>`; `Highlight::Terminal(u8)`; and a terminal's
  copy takes `Editor::set_internal_highlights`.
- Step 4: `CopyAt::Search`.

### Colors (step 3)

- **The copy's text has the terminal's foreground colors,** each run of a color other than the
  default drawn in the theme's `terminal-color-N`, as the terminal draws its 16. A color of the
  256, and a true color, is drawn as the one of xterm's 16 nearest it. The background, bold,
  underline and reverse video are not drawn. Text in the default color is the theme's text.
- **The thread reads them with the text:** the formatter writes the rows as VT text, the cells
  and their styles as SGR sequences and nothing else of the terminal's state, and the copy reads
  the SGR sequences' foreground color back as runs, dropping every escape. A run cut by a line's
  trailing spaces ends where the line now ends; runs go across a soft wrap.
- **The copy's highlights are those runs** (`Highlight::Terminal(n)`), built off the UI thread
  and put in with the text; search, the region and the cursor draw over them as in any buffer.

### The shell integration scripts (step 2b)

- **`oso shell-integration bash|zsh|fish`** prints that shell's script, built into the binary,
  in every build: it opens no window, reads no file and starts no process. Another argument, or
  none, says the usage and exits with 2.
- **A script acts only in an interactive shell in an oso terminal** (`TERM_PROGRAM=oso`), once,
  and loading it runs nothing but its definitions. It is loaded last, after a prompt theme.
- **What it marks:** before each prompt, the last command's end with its status (`D`), the
  directory (OSC 7, a `file://` URI with the host and each byte past a URI's plain ones
  escaped) and `A`; the prompt between `P;k=i` and `B`, marked again at each prompt, as a theme
  such as starship makes the prompt anew each time, its continuation lines and `PS2` with
  `P;k=s`; and `C` once a command line is read, before it runs. `P` starts a prompt with no fresh
  line, so a prompt the line editor draws again stays marked, which `A` inside the prompt would
  break.
- **bash** takes over `PROMPT_COMMAND`, a string or 5.1's array, and runs the commands that were
  there from its own, each with the last status restored, so that starship's still reads it; `C`
  comes from `PS0` (4.4 and later). **zsh** adds a `precmd` function first, for the status, one
  last, for the marks, and a `preexec` one. **fish** says the directory, and before 4.0, which
  marks its prompts itself, marks them around the theme's `fish_prompt`.
- **A prompt of several lines,** as the author's starship's three (a blank line, its facts and
  `❯`), has its input on its last line: the library marks the lines after a prompt's first as its
  continuation, and the copy places the input on the first of them with something past the
  prompt's own cells, else on the last, at most 16 lines down.

## Changes to accepted ADRs

- **[ADR 0120](0120-the-terminal.md):**
  - "Copy mode and the live search (Q14)": copy mode is this ADR's, on `C-c C-t`, left as
    above; the live search goes (Q7). The alternate screen's copy holds that screen only.
  - "Input": `C-c C-t` is copy mode, `C-c C-j` semi-char mode and `C-c M-d` char mode in the
    `C-c` prefix, in place of `C-c C-j` copy mode and `C-c C-k` char mode; `C-s` enters copy mode
    and searches (a later step). "Char mode sends every key except `C-c C-k`" becomes "except
    `M-RET`", and its `C-c C-c` sending one `C-c` goes: char mode sends `C-c` at once.
  - "Steps": step 5's live search goes; its `C-k` copy and `M-p` and `M-n` stay. Step 6's copy
    mode is this ADR's.
  - "Cost": the live search's row goes; copy mode's stays.
- **ADR 0120, "Input" and step 4b-2:** a drag no longer copies its cells on release; it enters
  copy mode with them as the region. A copy while the program reads a password is no longer a
  secret entry: the copy holds the screen, where echo off shows nothing typed. `C-SPC` is oso's
  in semi-char mode, and `C-c M-p` and `C-c M-n` are the `C-c` prefix's.
- **ADR 0120, "Input", and ADR 0132:** `C-s` is oso's in semi-char mode, a session's terminal's
  too, and enters copy mode to search. ADR 0132's Q6, which sent `C-s` to Claude Code for its
  stash, is amended: `C-q C-s` sends it. ADR 0132's `C-c C-s`, kept for the live search, stays
  unbound.
- **ADR 0120, "The shell integration scripts":** a script tests `TERM_PROGRAM=oso` until step
  10's token comes, and defines `oso_run` from step 10 on.
- **[ADR 0132](0132-a-session-mode-for-hosted-sessions.md) and
  [ADR 0143](0143-agent-keys-on-c-c-a-and-an-agents-menu.md):** in a session's terminal, the
  terminal keeps `C-c C-t` for copy mode, `C-c C-j` and `C-c M-d`; `C-c C-k` is not the
  terminal's any more, and `[keys.session]` refuses `C-c M-d` in its place.
- **[ADR 0165](0165-native-claude-sessions-the-route.md), part 4d-2:** a TUI session's terminal
  no longer has `C-c C-t` for `session-switch-mode`; it is `C-c a t`, as in a native session's
  buffer. A native session's `C-c C-t` stays its to-do strip's.

## Steps

1. **Copy mode in a window:** the read on the terminal's thread, the bound, the copy's buffer,
   its keys, going back, the agent channel's following, ghostel's char mode keys and session
   mode's `C-c C-t`; unit tests, the fuzz target's copy requests, end-to-end flows. In the
   floating terminal it says it is not there yet.
2. **ghostel's finish:** `C-a` to a prompt's input in a copy; `C-SPC` in semi-char mode and a
   mouse drag entering copy mode; OSC 133's prompts in the copy and moving between them
   (`C-c M-n`, `C-c M-p`); copy mode from the floating terminal.
   - 2b. **The shell integration scripts** for OSC 7 and 133 (ADR 0120, step 6's), which the
     person loads; and a prompt of several lines' input on its last line.
3. **Colors** in the copy (Q5, Q3-1).
4. **`C-s` in a terminal** (Q7, Q4-1 to Q4-3): copy mode and `M-s l`, in a session's terminal too.
   ADR 0132's `C-c C-s`, kept for a terminal's search, is not needed for it, as `C-s` itself is
   the search there: it stays unbound in a session's terminal.

## Consequences

- The author's ghostel keys work in oso's terminals, sessions' among them.
- `C-c C-k` in a terminal reaches the program, which it did not before; a person used to it for
  char mode gets `C-c C-k` sent instead.
- A copy costs its text twice while it shows, the thread's string and the buffer's rope, at most
  64 MiB each, and nothing once it is left.
- `session-switch-mode` loses its key in a TUI session's terminal.

## Alternatives considered

- **ADR 0120's keys (`C-c C-j`, `q` and `C-c C-k`):** not the author's ghostel.
- **Holding the terminal's rows in a buffer at all times, as ghostel does:** every snapshot would
  edit a buffer of up to 100,000 lines on the UI thread, against ADR 0120's Q4.
- **Copying the screen's rows as they are, one a line:** a search or a copy would break at each
  soft wrap, and `M-w` would need a filter to join them.
- **The copy withheld from agents always:** simpler, but not what ADR 0120 says (Q-B).
- **Keeping `C-c C-t` for `session-switch-mode` in a session's terminal:** the author chose copy
  mode everywhere.

## As built

### Step 1

- The read's cost on the terminal's thread, a release build on an M-series Mac
  (`measure_copy` in `engine/ghostty/copy.rs`): 10,000 lines of 200 columns in 5.1 ms (worst
  6.3 ms); 100,000 lines of 200 columns in 64 ms; 10,000 lines of 1000 columns in 17 ms.

### Step 2

- The read with prompts, a release build on an M-series Mac (`measure_copy`, a prompt of 40
  cells every tenth line): 10,000 lines of 200 columns in 4.4 ms (worst 5.0 ms); 100,000 lines
  of 200 columns, the newest 1000 prompts read, in 79 ms; 10,000 lines of 1000 columns in 20 ms.
- The library marks OSC 133's prompt on its rows (`ROW_DATA_SEMANTIC_PROMPT`) and its cells
  (`CELL_DATA_SEMANTIC_CONTENT`), read with `ghostty_grid_ref_row` and `ghostty_grid_ref_cell`,
  checked against the manifest.
- A drag's cells are given to the thread as rows of the whole screen, the grid's lines from the
  scrollback's top. Output that drops the scrollback's oldest rows between the release and the
  thread's read, a few milliseconds, shifts the region by as many rows; a full scrollback and
  output at that moment are both needed.

### Step 2b

- With starship 1.26 in bash 5.3 and zsh 5.9 on the author's Mac, each prompt shows `D` with the
  last status, OSC 7, `A`, `P;k=i`, `P;k=s` at each of starship's lines and `B` before `❯`'s
  input, and `C` before a command's output; macOS's bash 3.2 marks the same but `C`.

### Step 3

- The read with colors, a release build on an M-series Mac (`measure_copy`, every line in two
  colors and a prompt every tenth line): 10,000 lines of 200 columns in 10.9 ms (worst 16.0 ms);
  100,000 lines of 200 columns in 114 ms; 10,000 lines of 1000 columns in 30 ms. Plain lines
  read as VT text cost 7.6 ms at 10,000 × 200.
- A copy's buffer has highlights from the start, empty, as the other buffers the host makes
  have; the state's `highlighted` says so for a plain copy too, so the end-to-end flow compares
  a red copy's pixels with a plain one's.

### Step 4

- `consult-line`'s prompt opens only from keys, not from the dev socket's `run-command`, so the host
  runs it through `Dispatcher::run_as_key`, which opens the prompt as a key bound to it does.

