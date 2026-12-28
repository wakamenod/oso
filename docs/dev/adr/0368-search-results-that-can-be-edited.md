# 0368. Search results that can be edited

- Status: Accepted
- Date: 2026-12-27

## Context

A project search (`M-s r`, [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md)), a buffer's lines
(`M-s l`, [ADR 0154](0154-consult-line.md)), references and diagnostics
([ADR 0138](0138-language-servers.md)) each show their places in a float that goes when it closes. To make one change at
many of them, the person visits each. A rename changes many files, but only for a name a language server knows.

What is there already: name editing in dired gives a buffer fields, the only parts that take typing
([ADR 0134](0134-a-directory-editor.md)); a rename opens files unshown and changes each buffer in one undo step; a save
never goes over a file that changed on disk without a question ([ADR 0059](0059-safe-save-and-the-exit-guard.md)).

## Decision

### The list

- **`M-s o` in the search's prompt** closes the float and puts the results in a buffer, `*search: NAME*`, in the selected
  window. The search runs again for whole lines.
- **It opens read-only.** `n` `p` go by line, `M-n` `M-p` by file, `RET` visits, `C-o` shows the place in the other window,
  `g` searches again, `q` hides the list.
- **A file's lines stand under its heading,** each with its number, and the text of all lines starts in one column
  (the author, 2026-12-27, from pictures).
- **A file open with unsaved edits is searched as its buffer has it,** not as on disk. It is told by its real place, so also
  where the project or the file was opened through a link. A file the search leaves out, as an ignored one, is not listed
  though it is open, and neither is a buffer whose file is not on disk yet.
- **The list is made from pairs of a file and a line number,** whoever found them, so that other lists can use it.
- **A key of a prompt comes before the person's own global keys** (ADR 0108). So `M-s o` works there where `M-s` is bound to
  a menu; that menu does not open while this prompt is open.
- **A line shows whole up to 4 KiB,** and a list holds at most 16 MiB of text. Measured in a release build: a page that full
  is built in 180 ms, off the UI thread, and put in within 0.05 ms, also in place of another as full.

### Editing (the author, 2026-12-26)

| Key | Does |
|---|---|
| `C-c C-p`, `C-x C-q`, `e` | Begin editing |
| `C-c C-c`, `C-x C-s`, `C-c C-e` | Apply the changes, and go back to the list if no line was refused |
| `C-c C-k` | Give every line back, and go back to the list |
| `C-x C-q` | Go back to the list if nothing was changed; otherwise say which keys end the editing |
| `C-c C-u` | Give every line back, and go on editing |
| `C-c C-r` | Give back the lines the region touches, and go on editing |

- **Only the text of a found line takes typing** (the author, 2026-12-26): not a heading or a number. No line is added,
  deleted or joined.
- **Not there:** a key that deletes a found line from its file, as only text is edited; a command that saves all changed
  files, as applying saves them and `C-x s` is there for the rest; settings for saving, for the key that begins, and for
  changing read-only files. A read-only file's line is refused, with the reason.
- **Shown, but with no field:** a line over 4 KiB, a line with a `\r` inside it, and the lines of a file with invalid UTF-8
  or a NUL.
  A file that may hold secrets gives its path and numbers, and no text.
- **Query-replace and the keys that add cursors keep to a buffer's fields** (built, #1728). Dired's name editing gains by it.
- **While changes are not applied,** `C-x k` and quitting ask, a restart is refused, and no search takes the list's place.
- **`C-c C-k` puts the text from before back whole,** as no undo is kept of it, in under 0.1 ms. `C-c C-u` is one edit that
  undo takes back, which costs by the lines changed: 7 ms for 1,000 and 70 to 80 ms for 10,000, the most a list holds. That
  is over a frame, and is left so, as it takes a list with every line changed.
- **A changed line's row is coloured,** and the modeline says `Editable Search`. How many lines changed is not said
  (the author, 2026-12-27, from pictures).

### Finding the place again (the author, 2026-12-26)

- The list remembers each line's text and a hash of the lines before and after it, with a key drawn for each process. If nothing changed since, the number and the text
  must agree. If anything did, the three lines must stand in the file **exactly once**; that is the place, whatever its number.
- Twice, or not at all: the line is refused. A line that already reads as typed counts as done.
- **Left open:** if someone moved the same three lines to another place in the file, the change goes there.

### Applying (the author, 2026-12-26)

- **Everything is opened, judged and placed before anything changes.** If some lines are refused, one question:
  `37 of 40 lines can be changed, 3 cannot: apply the 37?` `n` changes nothing and keeps the edits.
- **Each buffer changes in one undo step.** One key in the list takes all of them back, where nothing was edited since (step 8).
- **The files are saved, but not one that had unsaved edits before.** Those are named beside their paths. Only
  the saver there is writes. All buffers change first, then at most eight are saved at a time. One save that fails stops no
  other: its buffer keeps the change, and the list says why.
- **It is the usual save.** It adds a missing line break at the end of a file (ADR 0030) and cleans line ends if the settings
  say so (ADR 0113), so it can touch lines the list did not. It neither reindents nor formats.
- **It does not make a file again that is gone,** though every other save does. The person asked for a line in many files, not
  for that file. This is looked at before the write and right before the rename. The change stays in the buffer, where `C-x C-s`
  makes the file again.
- **A file opened only for this is not among the recent files** until a window shows it.
- Refused: a line outside the searched directory, in `.git`, in a file that may hold secrets, through a link to elsewhere, in a
  file open under two names, or in a file over 64 MiB that is not open. More than 200 files (both guesses, below) are refused before any is opened.
- **Measured in a release build:** 10,000 changed lines in 200 files take 36 ms on the UI thread in all, and one file at most
  4 ms, with a turn of the loop between two. Finding the places takes 18 ms and building the list again 20 ms, off it.
- The list then says of each line whether it was changed, and why not. A refused line keeps what was typed, and the list stays
  in editing, so that it can be mended and applied again.
- **A file opened only for this starts no language server until a window shows it.** A server that runs already is told of it.
- What was opened is closed again if it was not changed, unless the person showed it meanwhile.

### Taking an apply back

- **`C-c C-z` in a list takes back all that its last apply changed** (the key: the author, 2026-12-28), in every file, and saves
  again those the apply saved. It asks once only if some lines cannot be, as an apply does. While changes typed since are not
  applied it is refused.
- **A buffer is taken back only if it holds what the apply and its save left in it.** Each is judged at the start, for the
  question, and again right before its turn. One edited since, closed, being saved, read-only or past the undo's limit stays as
  it is, and the list says why beside its lines. An edit since that was undone is no edit.
- **It is an undo, to a state and not by a step,** as a save may add steps of its own. A redo in a file brings its change back.
  The list keeps only the states' numbers. Making the list anew forgets them, and the next apply that changes a buffer takes
  their place; one that changes none leaves them.
- **What was typed is gone from the list** (the author, 2026-12-28), which then reads as the files do.
- **It opens and closes no file.** A buffer that the apply opened stays open, as the apply leaves it.
- **The save is the usual one,** so a line break it added at a file's end, or a line end it cleaned, it adds or cleans again.
- While an apply asks, changes or saves, the key says so and does nothing.
- **Measured in a release build, on a busy machine:** 10,000 lines in 200 files take 43 to 45 ms on the UI thread in all, one
  file at most 0.5 ms, with a turn of the loop between two. One file with 2,000 changed lines takes 8 to 10 ms at once, as its
  undo is not cut into slices here, which `C-z` does ([ADR 0119](0119-undoing-large-steps-in-slices.md)).

### The lines of one file (`M-s l`)

- **`M-s o` in `M-s l`'s prompt** closes it and lists the file's lines in `*search: FILE*`, by their numbers from the top.
  Its keys, editing, applying and saving are those of a project's list. A file has one list; the next takes its place.
- **Its search reads the buffer's text,** saved or not, and no file.
- **A change goes to the buffer that was listed,** wherever its file is, also one opened through a link: the person had it open.
  If that buffer was killed, the file at its path is changed only if it leads to the same real place as before.
- `g` needs the file open.
- The author, 2026-12-27:
  - A buffer with no file has no list, as a list is made of a file and line numbers.
  - A file that may hold secrets has none either: for one file, numbers alone say nothing.
  - With unsaved edits from before, the change goes in and the file is not saved, as in every list. The echo area says so and why.
  - With nothing typed, every line that is not empty is listed, at most 10,000. The first line says so if some are left out.

### References

- **`M-s o` in the float of a language server's places** closes it and lists them in a buffer, one for each server's root and
  kind: `*references: NAME*`, `*definitions: NAME*`, `*implementations: NAME*` (the author, 2026-12-27). The next takes its
  place. Its keys, editing, applying and saving are those of a project's list.
- **The places are those the float's input leaves** (the author, 2026-12-27), moved by the edits of their buffers since. Several
  on one line are one line.
- **Each line is read again, whole,** as a row of the float is cut at 256 bytes and has no leading blanks: an open file's from its
  buffer, any other from disk, reached and limited as the float's rows are. The server is not asked. A change is checked
  against the line as the list read it, so a file changed since the server's answer may list a wrong line, and no line gets a
  change meant for another.
- **A place outside the server's root is listed, by its whole path, after the others** (the author, 2026-12-27). A change to it is
  refused when it is applied, by its path before a file is opened, and by where its links lead: the rule of every list of a
  directory.
- **`g` is refused,** and says how to ask the server again (the author, 2026-12-27): the old places may be wrong after an edit.
- A file that may hold secrets, also under another name of one an open buffer withholds, gives no line. The first line says how
  many places were left out.

### Diagnostics and a run's errors

- **`M-s o` in the float of `M-g d` or `C-c c l`** closes it and lists its places, as a language server's: `*diagnostics: NAME*`
  and `*errors: NAME*`, for the diagnostics' directory and the run's. All the rules of "References" hold, apart from `g`'s.
- **What is said of a line stands on rows of its own under it** (the author, 2026-12-28, from pictures), from the column the
  texts start at, in the colour a diagnostic of its severity has, before the reason of a line refused. `RET` on it goes to its
  line. It is in no field: it takes no typing, and no kill or yank goes over it.
- **A line has one row for each message,** the first line of it, at most 512 bytes, a control character shown as U+FFFD, and the
  same one once. After five it says how many more there are.
- **A message is as safe as its file:** it may quote the file's text, so a file left out as it may hold secrets takes its
  messages with it.
- **A line that is empty, or past the file's end by now, is listed for its message,** with no text to edit: an error often
  points past the last line.
- **`g` lists the diagnostics the servers report now,** narrowed by what was typed in the float, with no float open. It asks no
  server, and the old lines stay until they are there. For a run's errors it says `Run again for its errors`.
- **After an apply the messages stay** as they were when the list was made: the servers and the next run say what is left.

### Other lists (the author, 2026-12-26)

- After `M-s r`: `M-s l`, references, diagnostics, and a run's errors.
- For the last two what is said of a line is listed with it, as "Diagnostics and a run's errors" says.
  [ADR 0361](0361-running-builds-and-tests.md) does not change: its output is not lines of files.

### Agents

Every command is `Person`, and the buffer is withheld. While it is edited, an agent's commands in it are refused, as in dired's
name editing.

## Open

Guesses. Putting the changes in is measured, above; what so many open buffers, and such large ones, cost is not:

- the largest file that is opened for a change, 64 MiB (step 4);
- the most files in one change, 200 (step 4).

## Steps

1. Query-replace and cursors keep to fields. Built (#1728).
2. The list, read-only.
3. Editing and giving back.
4. Applying to buffers.
5. Saving after it; then `M-s l`'s lines, apart.
6. References.
7. Diagnostics and a run's errors, after the pictures of their messages.
8. One key takes all back.

## Changes to accepted ADRs

- [ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md): the prompt of a project's search has a key of
  its own, `M-s o`, over completion's. Its search, limits and rules for files that may hold secrets stay, and the list uses
  them.
- [ADR 0154](0154-consult-line.md): the prompt of a buffer's lines has `M-s o` too.
- [ADR 0138](0138-language-servers.md): so has the float of a server's places, over completion's keys. Its rows, `RET` and
  previews stay.

## Consequences

- One change in many files needs no language server, and works in a restricted project: it starts no process.
- The search's text now lives in a buffer, so a new kind of buffer needs its place in the exit check, the restart and the
  agent channel's rules.
- An edit over many files leaves many buffers open. Each costs a little at every key (ADR 0062).

## Alternatives considered

- **Editable at once, or always:** one key less, but a letter typed by mistake edits a line.
- **Refusing every line of a file that changed:** nothing can go wrong, but with agents at work the search and the edits would
  often be done again.
- **Changing what can be changed without a question:** a change may be half done before the person sees it.
- **All or nothing, as a rename:** one bad line stops the rest.
- **Not saving:** agents, git and tests would not see the change.
- **The text on disk for an open file:** lines edited since would be refused.
