# 0202. The floating terminal, as the author's popterm

- Status: Accepted (the author, 2026-11-30, through the orchestrator); built; amended by 0268, 0269, 0297, 0299, 0300 and 0315 (placed on the editing area)
- Date: 2026-11-30

## Context

[ADR 0120](0120-the-terminal.md) designs a floating terminal from the author's Emacs package
popterm (Q5, step 9, not built): one terminal, `*float-terminal*`, in a float that `` C-` ``
shows and hides, `C-~` with a `cd`, and `C-M-p` for its place. [ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md)
since built a float that shows a buffer, for jejeje's results and enghi's task list. It refuses
a terminal.

The author's popterm, as their `init.el` sets it, differs from ADR 0120's design:

- **Its size:** 62% of the frame wide, at least 100 columns, and 62% high, at every place. ADR
  0120 has 80% by 60% at the center, and the frame's width by 40% at the top and the bottom.
- **Its place:** the center to start with. `C-M-p`, a command of the author's own, moves it top,
  center, bottom, and the place is remembered for the next time it shows. ADR 0120 starts at
  `[terminal] float-position`, `"bottom"` by default.
- **A split window:** ``C-M-` `` shows the same terminal in a window split below the whole frame,
  30% of its height. ADR 0120 has none.
- **Its end:** ghostel kills a terminal's buffer when its program exits, and popterm then hides
  its frame. The next `` C-` `` starts another.

The author asked for popterm as they use it, and on 2026-11-30, through the orchestrator, answered
the questions the plan put:

- Q1 (a): a key of oso's that the terminal does not take hides the float and acts beneath, as in
  any buffer float.
- Q2 (a): it looks like oso's other floats, chosen from mocks of both.
- Q3 (a): 62% by 62%, at least 100 columns.
- Q4 (a): the center first; the place holds for the instance and over `oso-restart`, and is not
  written anywhere. The author added: while it shows, `C-M-p` moves it at once, as their Emacs
  does not, to see what it covers.
- Q5 (a): its buffer goes once its shell exits, and the echo area says how it ended.
- Q6 (a): `C-~` types its `cd` as ADR 0120 says, also where oso cannot tell whether the prompt
  holds typed text.

They approved the public items below.

## Decision

### One terminal in the buffer float

- **The floating terminal is one terminal, `*float-terminal*`, in ADR 0193's buffer float.**
  `` C-` `` (`terminal-float-toggle`) shows it, starting its shell the first time where `terminal`
  would start one (ADR 0141), and hides it. Hidden, its program keeps running, read as any terminal
  no window shows. `C-x b` reaches its buffer and a tiled window may show it, as ADR 0120 says;
  `terminal` never switches to it.
- **While it shows, the float is the selected window**, as ADR 0193's is, and the window it came
  from is the window beneath, which the modeline and the states speak of. Hiding it selects that
  window again.
- **Its keys are a terminal's**: in semi-char mode every key goes to the program but oso's few
  (ADR 0120, Q12), and in char mode every key but `C-c C-k`. Below its terminal's keymap, the float
  has its own: `` C-` ``, and `C-M-p`, oso's there in either mode. **Any other key of oso's hides it
  and does what it does in the window beneath** (Q1), as ADR 0193's float does: `C-x b` switches
  the window beneath, `M-x` asks there.
- **`` C-` `` is oso's in every terminal**, in char mode too, so that the float always hides.
  `C-q` sends it to the program.
- **The PTY takes the float's size**, its text's cells, and again when the frame resizes. Hidden,
  it keeps the size it had. The program is told it has the focus while the float shows, if it asked
  (mode 1004).
- **Nothing is sent to the program to show or hide it.** popterm sent ghostel a `down` key on
  each show, which rang the bell and printed an escape; the author's `init.el` turns it off. oso's
  float sends no key; the size is the same at every place, so neither a show nor a move resizes
  the PTY.
- **A press over it is its own** and acts on nothing beneath; it takes no click or drag yet. A
  press elsewhere hides it, as ADR 0193's. The wheel over it goes to the terminal, as over a tiled
  one: to its program if it asks for the wheel, else over its scrollback.
- **A prompt, isearch or a menu hides it**, and it comes back once they close, as ADR 0193 says.
  A terminal's paste question is one.
- **What agents read of it is its terminal's**: the float does not withhold the buffer, as it
  does an internal one, and the person's leave to read the terminal stays. The agent channel waits
  while a float is open, as for any (ADR 0193).
- **A password prompt keeps it open**: the terminal's rules then withhold its rows, as in a tiled
  window. ADR 0193's float closes on a buffer that may hold secrets; the floating terminal does not.

### Its size and its place

- **62% of the tiled area's columns, at least 100, and 62% of its rows** (Q3), at every place.
  The frame's room caps it all the same: never closer than 2 columns or a row to an edge, as ADR
  0193 keeps every buffer float.
- **Three places, centered across:** at the top, a row below the edge; at the center; at the
  bottom, a row above the edge (Q2's mock).
- **`C-M-p` (`terminal-float-cycle-position`) moves it top, center, bottom, top**, at once while it
  shows (Q4). It reaches the float only while the float shows; in a terminal elsewhere it goes to
  the program, and elsewhere it is `backward-list` (ADR 0190). Run with `M-x` while it is hidden,
  it changes where it shows next, and says so.
- **The place holds for the instance, and over `oso-restart` and `oso dev`'s restart**, carried in
  the state. It is not written anywhere: the first is the center. `[terminal] float-position`
  (ADR 0120) is not made.

### Its looks (Q2)

- As oso's other floats: the text's background, the 5-point border in the border's colour,
  square corners, the shadow, a column of padding at each side. No modeline.
- Erratum (2026-12-13, as built): a bordered panel drew no shadow, so the floating terminal
  had none. Since ADR 0299's one style (2026-12-14) it has the shadow, and the shared rounded
  frame in place of the 5-point border. ADR 0300 gives it a name pill on its top edge.

### Its end (Q5)

- **Once its program ends, its buffer goes**: the float hides if it shows the terminal, a window
  that showed it shows another buffer, and the echo area says `*float-terminal* exited 3`, or how
  it ended. The next `` C-` `` starts another shell.

### Over a restart

- **The float closes**, as ADR 0193's does. Its terminal is carried as any running terminal
  (ADR 0120, step 11), marked as the floating terminal's, and its place with it. `` C-` `` shows the
  same shell again.

### `C-~` and the split window (step 2)

- **`C-~` (`terminal-float-toggle-cd`)** hides the float as `` C-` `` does, or shows it and types
  `cd` to the directory of the buffer beneath (`Editor::default_directory`, ADR 0141), and `RET`,
  as the person would. From a terminal beneath, the directory is where that terminal started: what
  a program says of its directory (OSC 7) never chooses where anything runs, as ADR 0141 keeps it.
  A floating terminal `C-~` starts begins in that directory, and types nothing.
  - The path is in single quotes, each `'` in it written `'\''`; it is absolute, so it starts with
    no `-`, and no `~`, `$`, backquote, space or `;` in it is read by the shell. A path with a
    backslash is refused: fish reads `\\` and `\'` inside single quotes, and POSIX shells do not,
    so no quoting reads the same in both.
  - Nothing is typed, and the echo area says why, while its shell is still starting, while a job
    runs in the foreground, while the program reads a password, where OSC 133 marks say a command
    runs or the line may hold typed text, for a shell other than `sh`, `bash`, `zsh`, `fish`,
    `dash`, `ksh` or `mksh`, which may read the quotes otherwise, and for a path that is not
    UTF-8, not absolute, or that holds a control character (C0, `DEL` or C1) or a backslash.
  - Nothing is typed, and nothing said, on its first `C-~` where it started in that directory. A
    `cd` to where the shell is already is typed: harmless, and no program's word can stop it.
  - Where the shell sends no OSC 133, oso cannot tell typed text, and types (Q6), as popterm does.
    The author's shell sends none today.
  - oso does not look at the directory first, as ADR 0120 said: that would read the file system on
    the UI thread. A `cd` that fails says so in the shell.
- **``C-M-` `` (`terminal-float-window-toggle`)** shows the same terminal in a window split below
  the whole tiled area, 30% of its rows and its whole width, with its modeline, and selects it; again,
  it deletes that window and selects the window before. A window that no longer shows the terminal
  is an ordinary window. While the float shows, ``C-M-` `` hides it, and `` C-` `` hides the split
  window, as popterm's keys hide whichever shows. The PTY takes the split window's size there.

### Public items

Approved on 2026-11-30, through the orchestrator:

- `oso-core::frame`: `FloatPlace::Top { columns: Bound, rows: Bound }` and
  `FloatPlace::Bottom { columns: Bound, rows: Bound }`, and `Bound::least`, the fewest columns or
  rows, under the room's cap. ADR 0193's owners give 0.
- `oso-core::editor`: `Editor::open_terminal_float(buffer, place) -> Result<(), FloatRefused>`,
  and `FloatRefused::NotTerminal`. `TerminalRequest::Float(FloatAsk)`, and `FloatAsk` with
  `Toggle` and `CyclePosition` (step 1), `ToggleCd` and `WindowToggle` (step 2).
- `Editor::split_frame_below(share: Percent) -> Result<WindowId, TooSmall>` (step 2).
- The commands `terminal-float-toggle`, `terminal-float-cycle-position`,
  `terminal-float-toggle-cd` and `terminal-float-window-toggle`, each `Person`: the first starts a
  shell, the others move what types into one or type into it.

## Changes to accepted ADRs

- **ADR 0120, "The floating terminal (Q5)":**
  - "Three positions: attached to the top edge … at the top and bottom it takes the frame's width
    and 40% of its rows; at the center, 80% of its columns and 60% of its rows" now reads: three
    places, centered across, a row from the top or the bottom edge or at the center, each 62% of
    the tiled area's columns, at least 100, and 62% of its rows.
  - "It starts from `config.toml`'s `[terminal] float-position` … by default `"bottom"`" now
    reads: it starts at the center; no setting is made. "The choice holds for the rest of the
    instance and is carried over `oso dev`'s restart" holds, over `oso-restart` too.
  - "Refused … when the path … is not a local directory any more" is dropped: oso does not look.
  - "`C-x o` hides it" now reads: any key of oso's the terminal does not take hides it and acts
    beneath, `C-x o` among them.
  - "A prompt opened while it shows draws over it: the float terminal's layers are below the
    prompts'" now reads: a prompt hides it, and it comes back once the prompt closes, as ADR 0193's
    float does; it shares that float's layers.
  - Added: ``C-M-` `` and its split window; the end of its program takes its buffer.
- **ADR 0120, "Reach":** `terminal-float-cycle-position` is `Person`, not `Look`, as the public
  items above were approved: an agent never moves the person's floating terminal.
- **ADR 0120, step 9:** `[terminal] float-position` is not made. **ADR 0120, Consequences:** the
  floating terminal is not the first float that shows a buffer's view; ADR 0193's is.
- **ADR 0120, "Input (Q12)":** char mode keeps `C-M-p` in the floating terminal while it shows,
  as well as `` C-` ``. `C-~` and ``C-M-` `` are oso's in semi-char mode from step 2.
- **ADR 0193, "A buffer float":** "It never shows a file's buffer, nor one that may hold
  secrets" holds for `Editor::open_buffer_float`. A terminal shows in it only through
  `Editor::open_terminal_float`, under the rules above: its keys are a terminal's, it is not
  withheld from agents, and a password prompt keeps it open.

## Steps

1. **The float:** `Bound::least`, `FloatPlace::Top` and `Bottom`, `open_terminal_float`,
   `` C-` ``, `C-M-p` moving it at once, its end, the restart, and the flows.
2. **`C-~` and the split window:** OSC 133's marks kept by the terminal, the `cd` and its checks,
   `split_frame_below` and ``C-M-` ``.

## Step 1, as built

- `FloatAt` (`top`, `center`, `bottom`) is the app's, in the terminals' host; the dev state's
  terminal says it as `"float"` for the floating terminal's, and null for another's. The carried
  state has `"float_at"`, and each carried terminal `"float": true` for the floating terminal's; a
  state from before has neither, and reads as the center and none.
- `C-M-p` opens the float again at the new place, in the same command: no frame shows it hidden.
  Its window is a new one, which the PTY's size follows; the size is the same, so nothing is sent.
- A press over the float returns before anything beneath it sees the press, the point a
  request's line moved to among them.
- A keyboard macro's replay stops its turn after `` C-` ``, as after `terminal` or a restart, and
  the host shows or hides the float before the next key, so that the key goes where it went as it
  was recorded.

## Step 2, as built

- `C-~` and ``C-M-` `` are oso's in semi-char mode, in every terminal; char mode sends them to the
  program, as ADR 0120 keeps only `` C-` `` there. In the float, both are in its own keymap.
- **Any of the three keys hides the floating terminal wherever it shows**, the float or its window,
  as popterm's do; the next shows it where that key shows it.
- **The prompt's marks:** anything oso sends the program, a key, text or a paste, counts as typed
  until OSC 133's `C` says a command started, which took the line; a prompt drawn again (`A`) or a
  job's end (`D`) keeps it counted, so text typed ahead while a command ran counts too. `C` until
  `D` is a command running. With no mark ever seen, nothing is known, and it types (Q6). The host
  keeps them per terminal (`hosted::PromptMarks`), for this check alone. A key typed and then
  deleted still counts: the check errs toward typing nothing.
- **The shell** is the one the terminal started, or, carried over a restart, `[terminal] shell`,
  else `$SHELL`; none known types nothing.
- **The line and its `RET` go in one send**, `cd '…'` and a carriage return, so that a full input
  queue drops both or neither.
- **The password prompt and the job are looked at again at the write**, on the terminal's thread
  (`Terminal::send_unless_busy`): the checks above read the last snapshot, which may be 250 ms
  old or more while the float was hidden, and a job that prints nothing sends none. The thread
  looks at the PTY's flags just before it would write the line, after what was queued ahead of
  it, and writes nothing if a password prompt or a job is there; the snapshot that follows
  carries `Event::NotSent`, and the echo area says why, as above, a moment later. The OSC 133
  checks need no second look: a stale mark errs toward typing nothing. (Added 2026-12-05, the
  author approving through the orchestrator.)
- **Where it started** counts for the first `C-~` only, whenever that comes: its program may have
  moved since without saying so.
- The refusals read `A job runs in the floating terminal: no cd`, and so on, in the echo area.
- **The window** is split below the tiled tree's root with `Editor::split_frame_below`: one more
  child of a run down the frame, whose children keep their proportions, or a new run around the
  root. Deleted, by ``C-M-` `` or `C-x 0`, its rows go back to the windows above in proportion,
  as they were; once another window is split from it, it goes as any. The host remembers it and
  the window selected before; one that shows another buffer since, or a restart, leaves it an
  ordinary window.
- The author chose, through the orchestrator, to press `C-~` and `` C-` `` once on their own
  keyboard after the install, rather than a dev-only path that posts synthetic key events.

## Consequences

- The buffer float shows a terminal's grid as well as text, from one place in the draw code.
- `` C-` `` no longer reaches a terminal's program; `C-q` sends it.
- The agent channel waits while the floating terminal shows, as for any float. The author uses it
  briefly; if that holds agents too long, the float could stop holding the channel.

## Alternatives considered

- **ADR 0120's sizes and setting:** the author asked for popterm as their Emacs has it.
- **Hide, then show again, on `C-M-p`:** what the author's Emacs does; they asked for a move at
  once.
- **A float of its own, apart from ADR 0193's:** it would repeat the hiding behind prompts, the
  keys and the drawing that the buffer float already has.
- **Keeping the ended terminal's buffer:** ghostel's default, which the author uses, kills it.
- **Clearing the prompt before `cd`** (`C-e C-u`): it would destroy what the person typed (Q6).
- **A shell integration that sends OSC 133 and OSC 7** (ADR 0120, step 6): it would let `C-~` tell
  typed text. It is its own work.
- **The directory a terminal beneath reports (OSC 7)** as `C-~`'s target, as popterm takes
  ghostel's: a program's output could then choose where the shell goes and what its prompt runs
  there.
