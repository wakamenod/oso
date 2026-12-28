# 0193. A float that shows a buffer, and a date prompt

- Status: Accepted, amended by 0202, 0206, 0268, 0269, 0299, 0315 (placed on the editing area) and 0325 (a kept picture in the float); "A float of text to read, as amended" (2026-12-28)
- Date: 2026-11-29

## Context

[ADR 0191](0191-local-tools-and-services.md) ports two of the author's Emacs packages. Both show
a float the author uses today, and one asks for dates:

- **jejeje's test results** show in a posframe at the center of the frame while `je test`
  writes them: at most 100 columns and 75% of the frame wide, at most 30 rows and 60% high.
  `q` closes it.
- **enghi's task list** shows the GTD lists in a posframe: a line with the last action's
  result, a tab line with each list's count, 15 task rows, and a table of the action keys under
  them. It keeps one size whichever list it shows. It hides while an action asks a question,
  and comes back once the question is answered.
- **enghi's `s`** (schedule a task) asks a date with `org-read-date`: a typed date, or one
  picked on a calendar.

oso's floats today:

- a prompt's panel on the top edge ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md),
  [ADR 0075](0075-a-float-as-a-panel-attached-to-the-top-edge.md));
- a completion's float at the center, 62% of the text area wide and as tall as the answer's
  row and 18 candidates, from the moment it opens ([ADR 0076](0076-completion-and-m-x.md));
- a menu's float at the center, fitted to its heads, whose keys replace the global keymap
  while it is open ([ADR 0117](0117-menus.md));
- a server's hover text, an internal buffer in a float at point, scrolled with `C-v` and
  `M-v`, gone once anything moves ([ADR 0138](0138-language-servers.md), step 10).

None shows a buffer that is written while it is open and that takes keys of its own, and no
prompt reads a date.

## Decision

### A buffer float

- **A buffer float is a window of its own over the tiled ones, showing one internal buffer**,
  as a prompt's float is a window ([ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md)).
  While it is open it is the selected window, so its buffer's mode keys and motion work as in
  any window; the tiled window it came from is the window beneath, which the modeline and
  `get-state` speak of. Closing it selects that window again.
- **One at a time.** Opening another replaces it. It never shows a file's buffer, nor one that
  may hold secrets.
- **Its owner gives its place and size, fixed from the moment it opens**: it neither grows nor
  shrinks with its text. Two places:
  - **centered on the frame's text area**, with columns and rows each given as a cap and a
    share of the text area (jejeje's results: 100 columns and 75%, 30 rows and 60%);
  - **the completion float's place**: its center and its width (62%, at least 40 columns), with
    rows of the owner's (enghi's task list: its own fixed height, 29 rows since ADR 0191's E5,
    for 15 task rows, its result, tab and scroll lines and the key table).
  Either is never closer than 2 columns or 1 row to an edge, and never taller than the text
  area; a small frame gives up rows first.
- **It looks like the completion float**: the text's background, the 5-point border, square
  corners, a column of padding at each side.
- **Its keys:** its buffer's mode keys first; then `q` and `C-g` close it; `C-v`, `M-v`, `SPC`
  and `DEL` scroll it, if its mode leaves them free. **Any other key closes it and does what it
  does in the window beneath**, as a key ends isearch.
- **While a prompt, a question, isearch or a menu is open, it is hidden**, and it comes back as
  it was, with its rows and its cursor, once they close. An owner may write the buffer again
  before it comes back: enghi's list reloads with the same row selected. So it shares the float's layers
  (`Layer::FLOAT` and `Layer::FLOAT_CONTENT`) with prompts, and never sits over one.
- **Its owner writes its buffer while it is open.** Text appended at the end is followed while
  the float's cursor is at the end, as a process buffer is.
- **The agent channel and the dev socket do not read its buffer**, as the hover's: its text is
  a tool's output or the person's data from a service. `state` says that a float is open and
  what its buffer is called.
- **An `oso-restart` closes it**; nothing of it is carried.

### A date prompt

- **A new kind of prompt reads a date** and gives `YYYY-MM-DD`. It opens at the completion
  float's place: its answer's row, then a month's calendar under it. The owner gives the
  default (a task's date, or today) and today.
- **What may be typed**, as `org-read-date` takes it: nothing (the default), `2026-12-03`,
  `12-3` (that day this year), `3` (the 3rd, of this month or the next if passed), `+3d`,
  `+2w`, `+1m`, `-1d`, a weekday such as `fri` (the next one), `.` (today). Input that names no
  date says so after the answer and keeps the calendar where it was.
- **The calendar follows the input**: it shows the month of the date the input names, with
  that day selected, today marked, and the default marked. Weeks start on Sunday, as Emacs's
  calendar's do by default. It names no holidays.
- **Keys move the date and write it into the input**, as `org-read-date`'s: `S-<left>` and
  `S-<right>` a day, `S-<up>` and `S-<down>` a week, `M-S-<left>` and `M-S-<right>`, `<` and
  `>` a month. `RET` gives the date; `C-g` cancels.
- **Today is the host's**: the local date when the prompt opens, from the clock and the local
  time zone's offset (`oso-platform`). A prompt open past midnight keeps the date it opened
  with.
- **Date arithmetic is a pure module of `oso-core`**, `date`: days to and from civil dates,
  weekdays, months' lengths, the input's parsing and a month's grid. The two copies of the
  civil date conversion, in `dired::rows` and `sessions::registry`, move there. No dependency
  is added.
- **No history**: a date is not text a person retypes.

### Where it lives

- `oso-core`: the buffer float in `editor` (open, close, scroll, hide and show around
  prompts), its place in `frame::float`, the prompt's kind in `minibuffer`, and `date`.
- `oso-render`: no new kind of content; the calendar is rows of text with faces.
- `oso`: the keys and commands, and the faces of the calendar (today, the selected day, the
  default) in the theme.

## Steps

1. **The buffer float**, with jejeje's results as its first user (ADR 0191, step 3).
2. **The date prompt**, with enghi's `s` as its first user (ADR 0191, step 4).

## Step 1 as built

Approved on 2026-11-29, through the orchestrator, with the public items `FloatPlace`, `Bound`,
`Percent`, `FloatRefused`, `Editor::open_buffer_float`, `close_buffer_float`, `buffer_float`,
`scroll_buffer_float`, `buffer_float_layout` and `buffer_float_screen`:

- Its window goes after the tiled ones and before the prompts'. One opened while a prompt is
  open waits beneath it, the prompt closing onto it; one opened during isearch, a jump or
  query-replace waits unselected, and is selected once they end.
- isearch, a jump or query-replace hides it only beneath it: one its mode's keys start in it
  keeps it shown.
- It refuses, as `NotInternal`, the internal buffers the editor shows by rules of its own: a
  prompt's, `*Messages*`, the list of copies, a native session's, a docked window's, a review's
  and a listing.
- A menu opened from it hides it while it shows: it is not drawn, the wheel and a press go
  beneath, and the states say `"shown": false`. A menu that was open before a float opened
  closes, as the float took its keys ([ADR 0117](0117-menus.md)).
- Text, as an input method's commit, closes it and goes beneath as a key does, unless its mode
  takes text.
- The float's buffer is withheld from the agent channel, which waits while a float is open.
  Both states have `"float": {"buffer": name, "shown": bool}`, or null.
- The wheel over it scrolls it as a tiled window's, its last row no higher than the bottom; a
  press of the mouse while it shows closes it.
- While it shows, it holds the command's wrap budget first, as the selected tiled window does
  otherwise (ADR 0112).
- It wraps as its buffer does, which is off by default (ADR 0100), so an owner whose text is
  prose turns wrapping on for its buffer: `*btw*`, `*usage*`, jejeje's results and the dev
  stand-in do, and their long lines wrap at the float's width rather than run past its edge.
  `set_wraps` brings the float's window along as it does a tiled one's. The lists that cut
  their rows to one line (the open pages, bookmarks, enghi's tasks) leave it off.
- However the owner writes the buffer, new text takes a cursor that was at the end to the new
  end. The only write an owner has today, `set_internal_text`, replaces the whole text, so
  jejeje's results, which stream large output (ADR 0191, step 3), need an append that splices
  only at the end.
- A dev command, `dev-buffer-float`, opens it on a stand-in buffer for the end-to-end flows.
- jejeje's results (ADR 0191, J2) are its first owner. They write with
  `Editor::append_internal_text`, which splices only at the end of an internal buffer, with the
  new text's highlights, so a chunk of a stream costs what it adds.

## A float of text to read, as amended

Amended by choice (the author, 2026-12-28). Any key but the float's own closed it and acted in the
window beneath, so its text could not be read with the cursor, searched or copied but by the
mouse ([ADR 0269](0269-a-float-keeps-the-mouse-inside-it.md)). What holds now, in place of "Any other
key closes it and does what it does in the window beneath":

- **A float of text to read** is `*jejeje*`, `*btw: NAME*`, `*usage*` and the dev stand-in, by its
  buffer's mode. Every other float is as it was: the lists, a call's questions, pictures, pages and
  terminals.
- **The cursor moves in it, and its text is used:** motion, scrolling, the mark and the region,
  `M-w`, isearch, `consult-line` and the avy jumps act in it as in a tiled window, with the region,
  the matches and the labels drawn, as in the floating terminal's copy
  ([ADR 0268](0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md)).
- **Any other key does nothing**, in the float or beneath, and the echo area says so: `C-x C-s does
  nothing here: q closes the float`. That is every edit, `C-w` too, files, saving, quitting, help,
  registers, more cursors, a menu's key, and text an input method commits.
- **A move to another window closes it and goes** from the window beneath: `other-window`,
  `windmove-left`, `windmove-right`, `windmove-up` and `windmove-down`. Splitting, closing and
  swapping windows are no such moves, and do nothing.
- **It goes by the command, not the key** (`commands::buffer_float`'s `READS` and `WINDOW_MOVES`), so
  a key of the person's does there what its command does. Its mode's own keys and the float's come
  first, then the person's, then the global ones: `SPC` and `DEL` scroll, and `t` in `*jejeje*` runs
  the test again.
- **`M-x` opens over it**, and the float comes back. The command named runs by the same rule.
- **`C-g` ends one thing at a time:** a search or a jump, then the region, then the float
  (`buffer-float-quit`). `q` closes it at once.
- **The key list after a prefix** names only what does something there.
- **What its owner writes leaves a cursor and a region where they are**, but a cursor at the end with
  no region, which follows the end. `Editor::rewrite_internal_text` writes only what changed, for the
  owners that draw their whole text again, `*btw: NAME*` and `*usage*`.
- **It closes once the window beneath shows another buffer**, as a terminal's copy does.
- **A prompt that shows a place behind it** (`consult-line`, `consult-mark`, `consult-goto-line`)
  shows none when opened from it: its text is never drawn in the window beneath.
- **For agents** its text stays withheld. What the person copies from it is an ordinary kill, as ADR
  0269 has it. While a search, a jump or a query-replace goes on in a buffer withheld from agents,
  the agent channel's state leaves the echo line out, as `C-w` puts the buffer's words in the string.
- `Editor::buffer_float_reads` says that such a float shows.

## Step 2 as built

Approved on 2026-11-29, through the orchestrator, with the public items `date::Date` (`new`,
`year`, `month`, `day`, `from_days`, `days`, `weekday`, `add_months`, shown as `YYYY-MM-DD`),
`date::parse`, `date::month_grid`, `minibuffer::Kind::Date`, `Prompt::date`,
`Editor::open_date_prompt`, `move_date`, `utc_offset` and `set_utc_offset`, `ArgSpec::Date`, and
the faces `CalendarToday`, `CalendarDefault` and `CalendarSelected`:

- **A month and a day that have passed this year are next year's**, as `org-read-date` prefers
  the future: on 2026-11-29, `12-3` is 2026-12-03 and `1-15` is 2027-01-15. This replaces the
  "that day this year" of the decision above, by the author's choice. A day alone is this month's,
  or next month's once it has passed.
- **A weekday's name is the first such day on or after the default**, as Org's; a name is whole
  or its first three letters, of any case.
- **Counts:** `+3`, `+0`, `+1y` are taken as Org takes them, a count with no unit being days, all
  from today. `++3d`, from the default, is not.
- **An impossible date**, such as `2026-02-30`, names none, and the prompt says `Not a date`; Org
  would roll it over.
- **Only the years 0001 to 9999** are read and given, so that the answer always has four
  digits; the calendar's keys stop at their first and last days. Nothing typed on a default past
  them names none, as an owner's default may come from elsewhere (ADR 0191, E5). A month on from a longer
  month's last day is the shorter month's last, as Emacs's `calendar-forward-month` moves.
- **Days count from 1970-01-01** over any `i64`, in `i64` arithmetic within some 3e9 years and
  `i128` past it, so the listing's dates and the other copies of the conversion (`dired::rows`,
  `sessions::registry`, `sessions::images`, `vcs::graph`, `vcs::pr`) show what they showed.
  Only the two parsers change: a session's `procStart` and a pull request's time on a day no
  month has, such as 31 November, are read as no time, where the old copies rolled it over.
- **The answer is read once each command ends**, with a completion's match, and only once it
  changed; one longer than 32 bytes names no date and is not read.
- **The calendar** is eight rows centred under the answer, in the candidates' place: the month's
  name, the weekdays and six weeks, so it keeps one height. Today is in the info's blue, the
  default in the warning's amber, and the selected day's number on the panel's selected bar, as
  a list's selected row; where days coincide, the selected one wins. The three faces are in
  `oso-render`'s theme, where every face is.
- **The keys** run `calendar-forward-day`, `calendar-backward-day`, `calendar-forward-week`,
  `calendar-backward-week`, `calendar-forward-month` and `calendar-backward-month`, as Emacs's
  calendar names them, each with a count and each `Person`'s; the date keymap is the
  minibuffer's with them over it.
- **Today** is read as the prompt opens, from the clock and the local offset. `oso-utc-offset`
  reads the offset off the UI thread at start and once a minute, as reading it may read the time
  zone's file; until its first reading, today is UTC's, as a listing's dates are.
- `ArgSpec::Date` opens one on today for a command; the agent channel never runs such a
  command. enghi's `s` (ADR 0191, E5) opens one from the host instead, on the task's own day. A dev command, `dev-read-date` on `<f33>`, opens one for the end-to-end
  flows and echoes `Date: YYYY-MM-DD`. The dev state's prompt has `"date": {"selected", "today",
  "default"}`.

## The author's choices

On 2026-11-29, through the orchestrator: a separate ADR for these; any other key closes the
float and does what it does; a fixed size; the task list at the completion float's place, with
its own fixed height; the list hidden while an action asks, then back; `org-read-date`'s keys;
one month; weeks from Sunday.

## Consequences

- Two features share one float, and later ones (a process's output, a list) can use it.
- A float that takes keys and hides behind prompts is new to the `C-g` chain: `C-g` in a
  prompt opened from it closes the prompt, and the float comes back.
- The agent channel sees that a float is open but not its text.

## Alternatives considered

- **A menu with live content (ADR 0117):** a describe function gives notes and one line under
  the title, not rows that scroll or a cursor; stretching it would turn menus into buffers.
- **The hover float:** at point, gone once anything moves, and takes no keys.
- **A window in the tiled layout:** the author asked for floats, as in their Emacs.
- **A text prompt for dates only:** the author asked for a calendar.
