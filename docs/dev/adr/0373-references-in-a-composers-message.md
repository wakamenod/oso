# 0373. References in a composer's message

- Status: Proposed. The choices marked so are the author's, 2026-12-28 and 2026-12-29. Amended by 0374 (a command's output is folded)
- Date: 2026-12-28

## Context

- **What a message is about is often where the person just was:** the lines around the cursor, a region, a file's errors.
  `session-send` and `session-send-diagnostics` ([ADR 0121](0121-agent-sessions-and-spaces.md), Q17) put these in a native
  session's composer, but only from the file's window, before the person writes.
- **In the composer there was no way to say "here".** The person went back to the file, or typed a path and line numbers.
- **What goes to the model must be seen before it goes,** and what a buffer that may hold secrets holds must not go.
- Claude Code reads an `@PATH` in a message and attaches the file ([ADR 0142](0142-attaching-the-clipboard-s-image-to-a-session.md)). A name of oso's has to
  stand beside that.

## Decision

**`@cursor`, `@region` and `@diagnostics` in a native session's composer stand for something in the editor.** The draft keeps the
name as written. The code goes with the message as it is sent (the author).

### 1. The names

- **`@cursor`:** the cursor's line and three either side.
- **`@region`:** the active regions, an excerpt each. A hidden mark is no region.
- **`@diagnostics`:** the file's errors, then its warnings, a line each, at most 100, then how many more. Information and hints are
  left out.
- **Where:** the last source buffer used in the windows of the space in front, by the editor's order of buffers ([ADR
  0171](0171-one-buffer-order-for-the-editor.md)). Terminals, web pages, pictures, transcripts, oso's own buffers and docked windows are
  passed over. A file of another space is never meant.
- **The cursor's place at the send counts** (the author).
- **A buffer that may hold secrets** gives its place only, and none of its diagnostics.

**`@stack` and `@variables`** (the author, 2026-12-29, from pictures; [ADR 0371](0371-a-debugger.md)) give a program that stands under the
debugger in the project of that file:

- **`@stack`:** the calls of the thread looked at, the innermost first, by name and line. Those outside the project are counted. No value.
- **`@variables`:** the variables of the call looked at, **only what the debugger's window shows.** A closed one says `(not opened)`.
- **At most 100 values go, then how many more there are,** and at most 100 calls. A name or a value longer than 200 characters is cut and
  says so.
- **The row says the place and the names of the outer variables,** never a value: `shop.c:41: 3 values (cart, sum, first) go with it`. Where the
  names do not fit, the first press stops and the echo area says them.
- Both stop every press, with the reason, where no program is debugged, while it runs, and while its calls or values are asked for.
- Lines are those of the text that the program was built from, as in the window.
- What a stopped press says of them is not in `*Messages*`, as agents read that.

### 2. Where a name starts and ends

- It starts at the message's start, after whitespace, an opening bracket or quote, or a character beyond ASCII, as Japanese puts no
  space before it. It ends where a path would, so `@region.rs`, `@region/x` and `@cursorx` are no names.
- Code holds none, in a fence or in a line. The full-width `＠` counts as `@`.
- A file that is really called `region` is written `@./region`.

### 3. The message as sent

- Each name becomes its place, `src/walk.rs:13-19`. The code or the diagnostics follow the message, one block for a name given twice. The
  code's fence names its language.
- `(not saved)` follows a place whose buffer holds what its file does not.
- A slash command takes places only. `/btw` takes all.
- What oso puts in is escaped as all text it composes ([ADR 0121](0121-agent-sessions-and-spaces.md), "Composed text, as amended"). It
  holds no name, so nothing is expanded twice.
- The whole stays within the 64 KiB of any message.
- **The conversation shows what was sent, whole** (the author). A queued message shows as sent too, and goes so whatever the cursor
  does later.
- **What comes back to the composer is what was typed:** a queued message taken back or edited, one dropped unread, `M-p` and
  `C-c C-r`. The history's file so holds no code. After a restart, a dropped message comes back as sent.

### 4. Nothing goes unseen

- **A row says what goes** (the author), inside the composer's float between the text and its last row, while a name stands in the
  draft: `src/walk.rs:13-19 goes with it`. It is worked out before each frame from bounds alone, with no text copied. Narrow, it cuts
  directories first, and never a single place's line numbers.
- **The row tells what goes only where it names the file and every place.** Narrower, it may say `…:13-19` or `2 references go with
  it`, which could be of another file than the person thinks. Then the first press stops, also for a name chosen from the list, and the
  echo area says it whole. Another message, such as a language server's, may take its
  place there before it is read: the next press still sends, and `*Messages*` has the words.
- **Of diagnostics the file and the counts are told,** `walk.rs: 2 errors, 1 warning`, never the messages. If a server reports again on
  the same text with the same counts, the send goes with the messages of then: a stop could only say the same words again.
- **A name chosen from the list goes with one press** (the author), where the row tells what goes. Chosen means taken with `RET`, or typed whole in the list and
  ended there, once a frame drew its row as the selected one.
- **Any other name stops the first press** (the author): one pasted, dictated or typed with the list closed. Nothing is sent and the
  draft stays. The echo area says what would go, and the next press sends it.
- **So does a name that stands for something else than the row last said.** The person never reads one place and sends another.
- **A name with nothing behind it stops every press,** with its reason: no region, no diagnostics, no file in this space's windows.
  So does a code block left open, which would take in what follows, and a message that is too long. No press that stops is silent. Meanwhile the keys that send are faint in the
  composer's last row (the author, 2026-12-29).
- **An edit that goes into a chosen name makes it one not chosen;** text typed at its ends does not. Undo, a message brought back and a
  restart leave none chosen.
- **A send that waits for a dictation's fix** ([ADR 0175](0175-dictation-through-typewhisper.md)) is checked as it is asked, and keeps what
  its names stood for then. A name the fix brings in stops it.

### 5. The list

- **It opens by itself as `@` is typed where a name may start** (the author), as the slash commands' does, with what the selected name
  stands for at its right, in its file's colours. `C-c .` opens it too. Not for a paste or an agent's text.
- **What is typed in it goes to the draft whenever it closes with nothing chosen,** `C-g` included.
- It closes by itself once a name is typed whole and ended, or once nothing matches and a character comes that goes on no path.
- **No `RET` takes a row that was not drawn as the selected one.** The list then stays, and shows the row.
- **A `RET` with no match while the project's files are still being found leaves the list open,** and it says "Still finding files".
- A name with nothing behind it is listed faint, with its reason, and is not taken.

### 6. The project's files

- **The same list offers the files of the session's project,** after the names, as `project-find-file` walks them ([ADR
  0114](0114-projects-trust-finding-files-and-searching-a-project.md)): ignored files are left out, and the walk stops when the list closes.
- **A file goes in as `@PATH` and a space,** written from where the session runs, or whole if it is outside. Claude Code reads the file as
  it reads the message; oso sends the path. Of a file too large for it, it reads the first part only: the first 2,000 lines of one with 40,000
  tokens (measured with version 2.1.358; from how many tokens on is not known). The list shows the file at its right first, read as the other lists' previews are.
- **Only the path goes in, with no `@`,** and the echo area says so:
  - for a file that may hold secrets by its name, as the `@` would send its text; the list shows nothing of it either
  - for a file open in a buffer that withholds its text, as one a secret was yanked into: once saved, the disk holds the secret too. This is
    judged as the file is chosen and at the send. In a buffer closed before, it does not hold the `@` back
  - for a file named as one of oso's own names, such as `cursor`: the send would put the cursor's lines in its place
  - for a name with a sign other than letters, digits, a space and `_-./+[]`, as nobody measured how Claude Code reads one, such as
    `a#b.md`, or a Windows path with `\`. A name with a space goes in as `@"a b.md"`
  - in a session on opencode, which reads no `@PATH` ([ADR 0341](0341-agent-drivers-per-session.md))
- **A path alone attaches nothing and runs nothing.** One that starts with `@`, `!` or `#` is written `./PATH`, and one that starts with `/`,
  `file /PATH`.
- **Links are not listed,** as a link's name does not say whether it leads to a file that may hold secrets.
- **A name with a control or an invisible character, an `@` after a space, or a name of oso's own inside it,** is listed faint and never goes in.
- **The row says what is read** (the author, 2026-12-29): `Claude Code reads src/walk.rs, 14 KB`, for each file the list put in, after
  what the names stand for. It says no more, as oso cannot know how much of a long file is read. In a slash command and in `/btw` it
  says `may read`, as that is not measured. The rule of section 4 holds: where the row names each file, the message goes with one
  press; narrower, the first press stops and says it whole.
- **In a shell command,** a draft that begins with `!` ([ADR 0374](0374-a-shell-command-from-the-composer.md)), the list does not open.
  A file put in before the `!` was typed has no row there and stops nothing, as the command's `@` is its own.
- **The size is as last looked at,** at most about a second ago, by the thread that watches open files. Before the first look there is none.
  A size that changes stops no send.
- **A file that is gone, or is no file now, stops every press,** with its reason, and so does one whose open buffer has come to withhold its
  text. Its `@` taken away, the path goes as text.
- What the person types by hand after an `@` goes as typed, as before, with no row. So does a file's `@PATH` after an undo, or in a message
  brought back.

## Changes to accepted ADRs

- **[ADR 0165](0165-native-claude-sessions-the-route.md),** step 2: a composer's text went to the session as written. Names in it now go as
  section 3 says. "The composer's history, as amended" keeps what was typed.
- **[ADR 0308](0308-the-composer-floats-over-the-transcript.md),** "One row under its text, as amended": a second row stands above that one
  while something goes with the draft. A window with room for one keeps the first, which then says it in place of the send key.
- **[ADR 0121](0121-agent-sessions-and-spaces.md),** Q17: a native session has a second way to be given a place, from its composer.

- **[ADR 0114](0114-projects-trust-finding-files-and-searching-a-project.md):** a second list takes the walk's files, without its links.

## Consequences

- A question about what is on screen needs no trip back to its window.
- A decorator pasted outside a code block, if it is exactly one of the names, is taken for a name. The first press stops and shows it.
- The composer is read through once each time it changes. Finding the names in 64 KiB takes at most 0.25 ms, measured on an Apple
  silicon Mac under load.
- The names are not known in a terminal session, whose input box is Claude Code's.

## Alternatives considered

- **Put the code into the draft as the name is chosen.** Rejected by the author: the message is then hard to read and edit, and the cursor's
  place is that of the choice.
- **Send every name with one press.** Rejected by the author: a name pasted or dictated would send code that nobody saw.
- **Say what goes only in the echo area.** Rejected: it empties at the next key, while the cursor goes on moving.
- **Follow the windows rather than the order of buffers.** Rejected: an old file hidden behind another would come before the one used last in
  the window beside it.
