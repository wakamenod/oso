# 0383. A person's own snippets

- Status: Accepted (the author, 2026-12-31). All three steps are built.
- Date: 2026-12-31

## Context

The completion list has what a language server offers, and puts in its snippets with their places to fill in
([ADR 0379](0379-snippets-in-completion.md)). A person cannot add one of their own, and where no server answers the list
never opens. ADR 0379 left this out and said that it would need only another source.

## Decision

The author chose, on 2026-12-31:

- **One plain file for each snippet,** in a folder that names the language, with an optional head.
- **The person's own rows first,** before the server's.
- **With no server** the list opens by itself in program code, as with one, and in Markdown, Org and plain text only by
  `C-M-i`.
- `M-x new-snippet` makes one from oso, and nothing is written before the person saves.
- Of a place with choices, `TAB` on another value takes it and goes on at once.

The rest is this design's.

### The files

In `snippets/` beside `config.toml`:

```
snippets/rust/tfn       for Rust, typed as `tfn`
snippets/todo           for every language
```

- **A folder** has the name that `config.toml` gives the language. The file's name is the word: 1 to 64 letters, digits, `_`
  and `-`.
- **The file is the text,** in the syntax of ADR 0379: `${1:name}`, the same number again, `$0` for the end. Its last line
  break is no part of it. Nothing in it is evaluated.
- **Left out:** with no word, a name that starts with `.` or `#` or ends with `~`, which is an editor's or the system's own;
  with a line in `*Messages*`, any other name that is no word, and a folder that names no language.

### The head

```
description = "A test"
modes = ["go"]
---
the text
```

- **It is a head only if** there is a `name = value` line above the first `---`, and nothing there but such lines and empty
  ones. So a text that has `---` of its own, as a note's front matter, needs nothing.
- `word` is what is typed, for one that is no file name, such as `->`, or that differs from another's only in case where
  the file system takes them as one. `description` stands in the row. `modes` adds languages to the folder's, and in
  `snippets/` itself names them.
- Another name, or a value of the wrong kind, leaves the file out, as it is most likely a slip.

### Reading them

- **On the configuration's thread,** with the checks of `config.toml` ([ADR 0108](0108-the-user-configuration-file.md)): what others
  may change is not read, be it the file, its folder or the way there. Links are followed, so the folder may be a synced one
  elsewhere, and what counts is who may change what they lead to.
- **At most** 2,000 files of 16 KiB each, and 4 MiB in all.
- **Once a second the folders' times are looked at.** A file added, removed, renamed or saved by putting another in its place
  changes its folder's. One written in place does not, so each file's time is looked at when oso gains the focus or saves
  a file, and every tenth second. Only changed files are read.
- **What changed less than 3 s before a look is looked at again at the next one,** as the clock that gives the times moves in steps, 16 ms on Windows
  and up to 2 s on some disks: a second change within one step leaves the same time. Should Windows write a
  folder's time late, a new file there is seen within 10 s at worst.
- **Measured** with 2,000 files in 20 folders, in a development build: the first read 0.25 s, a look at each file 10 to 16 ms, and at the folders
  alone 0.03 ms.
- **A file with a mistake** gives what it gave before, until it is mended or gone. The mistake is said once in `*Messages*`,
  with the file and line, and none of its text.

### In the list

- **A row** says `tfn  snippet A test`, or `tfn  snippet mine` without a description.
- **Own rows that start with the word come first,** in the order the history gives them. An exact match still leads.
- **`C-M-i` is bound in every buffer,** where it was bound in those a server follows.
- **The list opens over the whole word** of one, also as the only row.
- **It goes in whole,** by `M-RET` too and before a `(`, as its word is no part of its text. For the same reason the preview off the
  first row shows none that has places to fill in.
- **Not after a `.`, `::` or `->`,** where a member is named.
- **While a server is slow** its answer is waited for. Where it fails, is not told of snippets, or none runs, they are there all
  the same. In a Dockerfile's `FROM` too, as they send nothing out.

### A new one

- **`M-x new-snippet` reads the word** and opens its file, in the folder of the language of the buffer at hand. A word that is no file name is
  refused, and the message names `word` in the head.
- **The selected text goes in,** without the indentation all its lines have, with a `\` where the syntax would read a `$` or a `\` as its own: it
  gives the same text when it is put in. With several cursors it is the primary one's.
- **Text from a buffer that may hold secrets** makes the new buffer one too, as a yank does ([ADR 0074](0074-the-kill-ring-and-the-clipboard.md)), and a word that a secret
  was yanked into is refused, as it would name a file.
- **A file there already** opens as it is, and the message says so. This is known only once it is read, so also one that differs in case alone where the
  file system takes the two as one.
- **The person's save makes the missing folder without a question** (the author, 2026-12-31): `snippets/` beside `config.toml` and one language's
  folder directly in it, for this user alone (0700), and no other. Any save of the person's to such a file does, never one of the agent channel's.
- **`config.toml`'s own folder** is made so too if it is missing, that one folder alone and never one above it (the author, 2027-01-01).
- **Links** are followed. Where `config.toml`'s folder is reached by one, or `snippets` leads to a folder elsewhere, the new folder is made there. If
  `snippets` or `config.toml`'s folder is a link that leads nowhere, nothing is made, and the message says so.
- **In a folder that is not there yet** oso cannot tell where the file leads, so its buffer counts as one that may hold secrets
  ([ADR 0044](0044-control-socket-trust-and-secret-buffers.md)), as any new file's there: agents see nothing of it until it is opened again.

### Projects and agents

- **A project has no say.** No file of one is read for snippets, trusted or not.
- **An agent's ask has none of them,** as `C-M-i` puts in a sole match. The agent channel never saves into oso's configuration
  directory. A program that an agent runs may write there, as it may write any file of the person's: then the text of that file is
  offered to the person, under its word, and goes in only when they take it. Nothing in it runs.

### Steps

1. The reader and the rows.
2. `M-x new-snippet`.
3. Choices, for servers' snippets too: step 6 of ADR 0379.

## Changes to accepted ADRs

- ADR 0379, "The word typed whole opens no popup by itself": it does over a person's own.
- [ADR 0236](0236-the-completion-popup-s-first-row-takes-ret.md), the same for one match that is the word as typed.
- [ADR 0138](0138-language-servers.md), keys in buffers a server follows: `C-M-i` is in every buffer.
- [ADR 0295](0295-completion-history.md), what was chosen before leads: after the person's own rows.
- [ADR 0349](0349-makefile-dockerfile-and-justfile.md), no completion in a `FROM`: no server is asked there, and the person's own are offered.

## Consequences

- The list opens in languages with no server, once the person has a snippet for one.
- A long list of a server's now starts with the person's rows that match, whatever the server thinks best.

## Alternatives considered

- **Tables in `config.toml`.** One file with its checks there already, but a large collection would fill it, and it may have
  256 KiB.
- **One JSON file for each language,** in a shape many editors read. Collections could be copied in, but each line needs quotes and escapes.
- **Snippets in a project,** for a team. It would let a repository put text under the person's fingers. A decision of its own, if it is ever wanted.
