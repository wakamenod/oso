# 0283. Clearing a secret copy from the clipboard

- Status: Accepted (the author, 2026-12-12, through the orchestrator: the plan with each
  recommended option, and the public API of `oso_platform::clipboard` with its snapshot)
- Date: 2026-12-12

## Context

A kill from a buffer that may hold secrets goes to the OS clipboard marked concealed, so that
clipboard managers which follow nspasteboard.org leave it out of their history
([ADR 0074](0074-the-kill-ring-and-the-clipboard.md)). The text stays on the clipboard until
something else is copied, where any process of the session can read it, and a manager that
ignores the markers can keep it. ADR 0074 put clearing off: "it can be added later on top of the
markers". Password managers clear their copies after a while: `pass` after 45 s, KeePassXC after
10 s, 1Password after 90 s. romacs clears its password copies after 45 s if the clipboard still
holds them (`lisp/romacs-pass.el:278-315`, read only).

What oso already has:

- **Every write to the OS clipboard goes through one place:** the host takes
  `Editor::take_clipboard_write` and hands it to `oso_platform::clipboard`, with `secret` set for an
  entry that counts as secret. The editor sets it for:
  - a kill or `M-w` in a buffer whose verdict is not `Ordinary`: a secret name, a file not yet
    judged or whose path could not be resolved, text yanked from a secret, and a terminal reading
    a password (`EchoOff`). A passphrase prompt's kill reaches neither the ring nor the clipboard;
  - the agent channel's kill from a buffer withheld from it (ADR 0121);
  - `Editor::kill_new(text, true)`, which copies from a secret buffer without a kill: dired's
    names, a native session's reply or link, an image's path, dictation;
  - a terminal program's write to the clipboard (OSC 52) while it reads a password
    ([ADR 0120](0120-the-terminal.md)), through `Editor::kill_new_from_program` and the same
    `take_clipboard_write`.
- **Text another app copied is never written back** by oso, so clearing only oso's own writes can
  never take a password manager's copy.
- **The clipboard worker knows the change count after its own last write** (macOS
  `changeCount`), and asks it before each read to tell its own text from another app's.

## Decision

The author chose each recommended option on 2026-12-12, through the orchestrator.

### What the person sees

- **A secret copy is cleared from the clipboard 45 s after it was made** (chosen), if nothing was
  copied since, by oso or another app. A fixed time, as `pass` uses, with no setting: long enough
  for a slow form, short enough that it does not stay for the day.
- **The echo area says "Cleared the secret copy from the clipboard"** when it is cleared (chosen),
  and nothing more when it is copied, so a run of `C-k` in a `.env` file says nothing new. The
  message is logged to `*Messages*`; it holds no text of the copy.
- **The kill ring keeps the entry** (chosen). `C-y` in oso still yanks it: the clipboard holds
  nothing, which reads as oso's own, so the yank takes the ring's newest entry. The ring lives
  only in memory, never shows a secret entry over the socket or to `oso dev` (ADR 0074), and its
  pieces are rope slices shared with the buffer and its undo, so there is nothing of its own to
  wipe.
- **An exit clears it at once** (chosen): a quit, `C-x C-c`, an idle quit, a restart's handover
  and `oso dev`'s all leave through `App::go`, which asks the clipboard to clear a secret copy
  whose time has not come, and waits for the answer at most 200 ms, through the event loop as it
  waits for tangles (ADR 0228): the window is hidden and the UI thread never blocks. An end the
  OS forces, with no exit oso agreed to, asks for the clear with no wait; the process may go
  before the clipboard's thread gets to it.

### How the clipboard tells that it still holds the copy

- **`Clipboard::write` takes `clear_after: Option<Duration>`.** The host passes 45 s for a secret
  write and `None` otherwise.
- **The worker reports the change count after the write** to the front, its other thread, inside
  `oso_platform::clipboard`. The front keeps one clear: the write's id, that count and when it is
  due. A newer write that reaches the clipboard drops it with no report, as the clipboard no
  longer holds that copy.
- **When it is due, the front hands the worker the count** (`ClearIf`), held behind a read that is
  out as a write is. The worker empties the clipboard only if its change count is still that one,
  and reports `Event::Cleared { id, cleared }`. As the job carries the count, a worker that takes
  over from one left behind on a stuck read can do it too.
- **`Clipboard::clear_now(id)`,** for an exit, goes to the worker in order behind the writes
  before it, so it finds the last of them on the clipboard, and always answers with
  `Event::Cleared`.
- **Only the change count is looked at,** never the list of types or the text, so the timer
  reads nothing another app copied. After a clear, what the clipboard holds (nothing) counts as
  oso's own, so the next yank reads no text either.
- **Per system:**
  - **macOS:** `changeCount`, and `clearContents`, which empties the general pasteboard and
    returns the new count. Both are safe methods of `objc2-app-kit`, already used. The pasteboard
    has no way to clear only if nothing changed, so a copy another app makes in the moment
    between the look and the clear goes too.
  - **Linux and Windows, until their window layers** (ADR 0074, stage 4): the backend that holds
    nothing has no change count, so a write that asks to be cleared is answered at once with
    `cleared: false`, and no exit waits.
  - **Windows, at stage 4:** `OpenClipboard`, then `GetClipboardSequenceNumber` compared with the
    write's, then `EmptyClipboard`. Opening the clipboard locks it, so this check is atomic.
  - **Wayland, at stage 4:** oso still holds the selection while its `wl_data_source` has had no
    `cancelled` event. It is cleared by destroying the source, as `set_selection(NULL)` needs the
    serial of a recent input event, which a timer does not have. To be checked against the
    compositors then.
- **The memory clipboard** (`--clipboard memory`, dev builds) clears in the same way, so the tests
  never touch the person's clipboard.

### What it is made of

- `oso_platform::clipboard`: `Clipboard::write` gains `clear_after`, `Clipboard::clear_now`, and
  `Event::Cleared`. The private `Backend` trait gains `clear`. The public API snapshot changes.
- `oso`: `app/clipboard.rs` passes the 45 s with a secret write, says when a copy was cleared, and
  holds an exit for the clear (`SecretCopy`); `app/saves.rs`'s `go`, `ending` and
  `check_leaving`, and `app/events.rs`'s `set_wake` call it.
- No new dependency, no `unsafe`, no new module.

## Changes to accepted ADRs

- [ADR 0074](0074-the-kill-ring-and-the-clipboard.md), alternatives: "Clearing a secret entry
  from the clipboard after a while … can be added later on top of the markers": it is added, 45 s
  after the copy, if the clipboard still holds it.
- ADR 0074, "Reading only on a yank (chosen): never on focus, never in the background, never on a
  timer": still holds for reading. A secret copy's clear looks at the change count, and at
  nothing else, on a timer and at an exit.
- ADR 0074, "The clipboard": the worker's API, "plain text in, plain text out, a concealed flag,
  and a change token", gains a time after which a write is cleared, and `clear_now`.

## Consequences

- A secret copied in oso is on the clipboard for at most 45 s, and not past oso's exit.
- A person who pastes a key into a slow form more than 45 s after copying it pastes nothing, and
  copies it again; oso's own `C-y` still has it.
- A copy another app makes within microseconds of the check is cleared with oso's. On macOS
  there is no lock to prevent this.
- An exit with a secret copy on the clipboard takes up to 200 ms longer, with the window already
  hidden. That includes a restart's handover.
- A clipboard manager that ignores the concealed marker may already have kept the copy. Clearing
  does not reach that history.

## Alternatives considered

- **A setting for the time** (`[clipboard]` in `config.toml`): easy to add later if 45 s turns
  out wrong; not chosen for now.
- **Removing the entry from the kill ring too,** as romacs does: `C-y` in oso would lose it, and
  the ring's pieces share chunks with the buffer, so the text would not be wiped anyway.
- **A message at the copy as well** ("clears in 45 s"): every kill in a secret buffer would say
  it.
- **Leaving the copy at exit** until its time: no process would be left to clear it.
- **Carrying the clear to the new instance over a restart:** the restart's carry format would grow
  for a case an early clear covers.
- **Writing empty text instead of clearing:** a write that clipboard managers would record as one
  more entry, and an app that pastes would paste nothing rather than find no text.
- **Comparing the text instead of the change count:** it would read the clipboard on a timer,
  which ADR 0074 rules out.
