# 0297. Several floating terminals, each space's own

- Status: Accepted (the author, 2026-12-13, through the orchestrator): each answer as
  recommended, except Q3, where they chose each space's own, and Q11, where they chose to keep
  every shell. Amended by 0315 (placed on the editing area).
- Date: 2026-12-13

## Context

oso has one floating terminal, `*float-terminal*` ([ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md),
amended by [0268](0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md) and
[0269](0269-a-float-keeps-the-mouse-inside-it.md)): `` C-` `` shows and hides it, `C-~` with a
`cd`, ``C-M-` `` in a window split below the tiled area, and `C-M-p` moves it. The host knows it by
a flag on its hosted terminal (`Hosted::float`) and looks it up as the first one flagged.

The author's Emacs popterm keeps several, and the author used them so:

- **`` C-` ``:** if one shows, it hides. If none shows: with none yet, it starts one; with one, it
  shows it; with several, the minibuffer asks which one, with completion over their names and the
  count (`i/N`) in the prompt, and shows it.
- **`` C-u C-` ``:** always starts a new one, asking for its name, by default the next free number
  (`2`, `3`, …), and shows it.
- **`C-~`:** the same, then a `cd` to the buffer's directory.
- Commands to show the next and the previous one, and one to pick any of them.
- ``C-M-` `` for the window form.

What oso has to build on:

- Terminal buffers are named `base`, `base<2>`, `base<3>` (`Editor::add_terminal_buffer`).
- The prompt shows the count, `2/7`, before the answer ([ADR 0076](0076-completion-and-m-x.md)).
- Spaces own windows, not buffers ([ADR 0194](0194-spaces-on-and-off.md)). Each side (each open
  space, spaces off, and no space) has its own browser area and pages
  ([ADR 0253](0253-a-browser-area-for-each-space.md)), and a space's close deletes the pages only
  it had.
- Over `oso-restart` ([ADR 0133](0133-keeping-terminals-over-an-update.md), [ADR 0281](0281-native-sessions-carried-over-oso-restart.md))
  each carried terminal has its `name` and `"float": true`, and the state has one `float_at`. The
  import adopts the first terminal flagged as the floating terminal and reads any other as an
  ordinary terminal.

## The author's answers (2026-12-13)

- **Q1. Names.** The plain side's first is `*float-terminal*`. A new one is `*float-terminal*<N>`,
  where `N` is the name given, by default the next free number. Q10 says how a space's are named.
- **Q2. `` C-` `` with several.** It asks every time, as popterm does. The last one shown is first,
  so `` C-` RET `` shows it again.
- **Q3. Whose they are.** Each side's own, as the browser area is (ADR 0253), and not the one list
  that was recommended. See "Each side's own" below.
- **Q4. Over `oso-restart`.** Every one is carried, with its name and the order they were made in.
  For each side, the one shown last is carried too. All of them share one place (`float_at`).
- **Q5. The window form.** ``C-M-` `` chooses as `` C-` `` does, and `C-u` starts a new one
  there. At most one floating terminal shows at a time, in the float or in the split window. Any
  of the three keys hides whichever one shows.
- **Q6. The place.** One place for all of them, in every space.
- **Q7. Next, previous, find.** `terminal-float-next`, `terminal-float-previous` and
  `terminal-float-find`, each `Person`. `C-c C-n` and `C-c C-p` run the first two, in the
  floating terminal's keymap only (ADR 0202's `FLOAT`).
- **Q8. One shell ends.** As now: its buffer goes, and the float or the split window hides. The
  others stay. With none left on the side, the next `` C-` `` starts its first one again.
- **Q9. What agents read.** No change: each one is a terminal with its own leave to read it. No
  tool is added. The agent channel waits while the float is open.

- **Q10. Names across spaces.** In a space, the first is `*float-terminal: SPACE*`, where `SPACE`
  is the space's display name ([ADR 0159](0159-space-new-starts-the-orchestrator-and-display-names.md))
  when the terminal starts. The next are `*float-terminal: SPACE*<2>` and `<build>`. With spaces
  off and with no space, the names are as Q1. In the prompt, each list's names start from `1`.
  `C-x b` shows which space each one belongs to. A space renamed later leaves the names as they
  were. (Not chosen: one numbering for all sides.)
- **Q11. Closing or finishing a space.** This covers `space-close`, `A` in `*Spaces*`, an agent's
  `space_close` ([ADR 0219](0219-agents-close-spaces.md)) and `space-finish`
  ([ADR 0275](0275-finishing-a-space-landed-work-leftovers-and-one-question.md)). No shell ends:
  each of the space's floating terminals becomes an ordinary terminal, running as it was, and
  `C-x b` reaches it. A finish's plan lists them as kept buffers. (Not chosen: ending the idle
  ones, or ending all of them. Either would let an agent's close end the person's shells.)
- **Q12. Another side's floating terminals.** A floating terminal never changes side. `` C-` ``,
  next, previous and find list only the side in front. `C-x b` reaches every one, and a tiled
  window may show one in any space, as now, without changing whose it is. (Not chosen: `C-u` on
  find listing every side's and moving the one picked.)

## Decision

As the answers above.

### Several

- **`` C-` ``, `C-~` and ``C-M-` ``:** if a floating terminal shows, they hide it. Otherwise:
  with none on the side, they start its first; with one, they show it; with several, they ask
  `Floating terminal: ` with completion over the side's names, the side's last one shown first,
  and show the one picked. `C-g` shows nothing.
- **With `C-u`:** they ask `New floating terminal: `, with the next free number on the side as
  the default. Then they start a shell where `terminal` would start one (ADR 0141), and show it.
  `C-~` starts the new one in the directory it would `cd` to and types nothing, as its first
  start does now. A name that is taken is refused: the prompt stays open, and the echo area says
  so. A name with a control character or a `>` is refused too.
- **Next and previous** go through the side's list in the order its terminals were made, and wrap
  around. While one shows in the float or the split window, the next one takes its place there.
  While none shows, they show the one after or before the side's last one shown.
  `terminal-float-find` always asks, as `` C-` `` does with several.
- **Copy mode (ADR 0268):** a copy shown in the float belongs to its own terminal. Next, previous
  or a pick leaves copy mode first, as `C-x b` from the float does.

### Each side's own

- **A floating terminal belongs to the side in front when it starts:** an open space, spaces off,
  or no space (spaces on, before the first space). It stays that side's (Q12). With no space,
  the first space adopted takes it, as that space takes the frame's tree and browser area
  (`Spaces::adopt`, ADR 0253).
- **A space switch, and turning spaces on or off,** hide the float first, as any key of oso's
  does while it shows. The side entered has its own list, its own last one shown, and its own
  split window.
- **The split window** belongs to the side's tree. The host remembers one for each side, so after
  a switch away and back, ``C-M-` `` still deletes it. A side's tree that is not carried over a
  restart (ADR 0194) leaves no split window to remember.
- **Closing or finishing a space** ends no shell (Q11): its floating terminals become ordinary
  terminals. `space-reopen` gives back a space with no floating terminals, as it gives back an
  empty browser area.
- **The buffers stay global** (ADR 0194): `C-x b`, `C-x k` and the buffer list show every side's.
  A floating terminal shown in a tiled window of another space is still its own side's.

### The host and the restart

- **The host** keeps each side's floating terminals in the order they were made, and each side's
  last one shown. `Hosted::float` becomes the side the terminal belongs to. "The" floating
  terminal becomes "the one that shows" and "the side's last one shown".
- **Over a restart:** `terminals[]` keeps the order. Each carried floating terminal's `"float"`
  can now be a side, keyed as ADR 0253's `areas` are: a space's id, `"plain"` or `"none"`.
  `"float": true` is still read, as the side in front. The state gains `"float_last"`, a list of
  `{ "side", "name" }`. A terminal whose side the new instance does not know becomes an ordinary
  terminal, and the log says so. An older build reads the side as true or ignores it: it adopts
  one floating terminal, and the others become ordinary terminals. None of these fields guards
  what agents see, so `carry::STATE_VERSION` stays.

## Changes to accepted ADRs

- **ADR 0202, "One terminal in the buffer float":** "The floating terminal is one terminal,
  `*float-terminal*`" now reads: each side has one or more floating terminals, named as Q1 and
  Q10 say, and one shows at a time. `` C-` `` shows the side's only one or asks which one, and
  with `C-u` it starts a new one.
- **ADR 0202, "Its end":** "The next `` C-` `` starts another shell" holds only when none is left
  on the side.
- **ADR 0202, "Over a restart":** each one is carried, with its side, its order, and each side's
  last one shown.
- **ADR 0202, step 2, "The window":** the host remembers a split window for each side.
- **ADR 0202, "Public items":** `FloatAsk` gains what `C-u`, next, previous and find ask. Step 1
  lists them for approval. The three commands are added.
- **ADR 0253, "Closing and reopening a space":** a close also makes the space's floating
  terminals ordinary terminals (Q11). No shell ends, and the notice is as before.
- **ADR 0275, section 4:** the finish's plan lists the space's floating terminals under
  `Buffers` as kept, with "kept: a shell".
- **ADR 0219** is not changed: an agent's `space_close` ends no shell (Q11).
- **ADR 0268, step 1:** next, previous and a pick leave copy mode, as a command that shows another
  buffer does.

## REVIEW.md gates

- **Process spawning:** `C-u` starts more shells, through the path `terminal` uses
  (`oso-platform::process`). Nothing ends a shell that does not end one now.
- **The agent channel:** not touched. No tool is added, and an agent's `space_close` ends no shell.
- **The restart's state:** the side in `float` and the new `float_last` key go in
  `carry/tests/keys.txt`. Neither guards anything, so there is no version bump.
- **Command reach:** three new commands, each `Person`.
- **Public API:** `oso-core::editor`'s `FloatAsk` changes, so `just public-api` must be run.

## Steps

1. Several floating terminals, each side's own: `C-u`, the question, the names, the end, the
   space switch, the restart, and the e2e flows that `` C-` `` already has.
2. A space's close and finish (Q11).
3. Next, previous and find, and `C-c C-n` and `C-c C-p`.

## Step 1, as built

- **One list for now.** Step 1 has no sides yet: every floating terminal is in one list, as with
  spaces off. Step 2 gives each side its own.
- **The commands.** The three keys read `C-u`'s name with `ArgSpec::TextOnPrefix`. The prompt,
  `New floating terminal: `, shows the number an empty answer takes dim at the field's right
  (ADR 0315).
  `terminal-float-find` reads `ArgSpec::Listed` over the list the host keeps (`float-terminals`),
  in the order given. With several hidden, the host opens that command's prompt itself, as a
  key would (`Dispatcher::run_from_host`). It also remembers where the key that asked shows the
  one picked, until that prompt is gone.
- **A name refused** (taken, or with a control character, `<` or `>`) closes the prompt, and the
  echo area says why. Nothing starts. The prompt does not stay open, as the Decision says: no
  host-opened prompt checks its answer before it closes.
- **`C-u` inside a terminal** goes to the program in semi-char mode, as any `C-u` does there
  (ADR 0120). From the float, the person uses `C-u` from another buffer, or `M-x`.
- **The order** is the order of the buffers' ids, which grow with each buffer made. A restart
  makes the carried terminals again in the order they ran, so it keeps the order. The state's
  `float_last` is the buffer's name of the one shown last.
- **Each prompt row** shows the directory the terminal stands in (ADR 0141), as an annotation.
  As amended (the author, 2026-12-20, from pictures): after its name a row says, in columns,
  `running` while a job runs or when the person last used it (`used 3 min ago`, nothing if not
  since oso started), its directory, and, while a job runs, the title its program set. The title
  is the program's word, so it is last, in quotes it cannot close, and cut at 28 cells. The name of
  the program itself is left out: it needs new work on each system, and a script's is only `node`
  or `python`. The rows are made as the prompt opens.
- **Public items:** `FloatAsk::Toggle`, `ToggleCd` and `WindowToggle` take an
  `Option<String>`, the name `C-u` gave. `FloatAsk::Show(String)` is added. `FloatAsk` is no
  longer `Copy`.

## Step 1's sides and step 2, as built (one pull request)

- **The side:** the host keeps each floating terminal's side (`AreaSide`, as ADR 0253's areas
  are keyed), each side's last one shown and each side's split window. It checks the side in
  front after each event with `Spaces::is_area_side`, which copies nothing. When another side
  is in front, the float hides if it shows another side's terminal or a copy, and the prompt's
  list is made again. From no space to a space, that space takes no space's floating
  terminals, as it takes the frame's tree.
- **Names:** the command layer offers the next free number, and refuses a name, from the side
  in front's list as the host gave it. The host refuses a name any buffer has, such as another
  side's, with "A buffer is named … already".
- **Closing:** `archive_space`, which every close and finish goes through, makes the space's
  floating terminals ordinary terminals. The finish's plan lists them under `Buffers` as
  "kept: … (a shell)".
- **Over a restart:** `"float"` stays a boolean, because a build from before refuses a state
  whose `float` is not one. Each floating terminal gains `"float_side"`, the side's key. A key
  that is no string or is longer than 64 bytes reads as none and refuses nothing. `"float_last"`
  becomes a list of `{ "side", "name" }`. A build from before reads that list as none. A single
  name, from a build from before, is the side in front's. The worker reads the spaces after
  the state is taken, so a carried floating terminal's side waits until they are read. A
  terminal whose space is then closed, deleted or unknown comes back as an ordinary terminal,
  and the log says so. There is still no version bump.

## Step 3, as built

- **The keys:** `C-c C-n` and `C-c C-p` are in `FLOAT` only. In a terminal, `C-c` and a key its
  own keymap does not bind go to the program (ADR 0120). While the float shows the terminal,
  that check also reads `FLOAT`. So the two keys are oso's in the float, and the program's in a
  tiled window, as before. In the floating terminal's copy they are oso's too, since its keys
  include `FLOAT` (ADR 0268).
- **`FloatAsk`** gains `Next` and `Previous`. `terminal-float-find` came in step 1.
- **The turn:** the side's live floating terminals in the order they were made, and around. The
  one in the float, its copy there, or the one in the split window gives way to the next in the
  same place. With none showing, the one after or before the side's last one shown shows in the
  float. With one and it showing, the echo area says "No other floating terminal". With none,
  it says "No floating terminal".

## Consequences

- `` C-` `` costs one `RET` more once a side has several. The side's last one shown is first in
  the prompt.
- A shell started in one space is not in another space's `` C-` ``. `C-x b` still finds it.
- A closed space's shells keep running until they end or oso quits, as ordinary terminals.
  `sessions-tidy` does not list them (ADR 0275): the person ends them with `C-x k`.
- A restart from a build with this to an older one leaves at most one floating terminal. The
  others become ordinary terminals.

## Alternatives considered

- **One list for every space (Q3's recommendation):** the author chose each space's own, as the
  browser area is.
- **One floating terminal, and ordinary terminals for the rest:** the author used several in
  Emacs and asked for them here.
- **A float that shows several terminals as tabs:** popterm has none, and the buffer float shows
  one buffer.
- **The rest are in the answers:** each "not chosen".
