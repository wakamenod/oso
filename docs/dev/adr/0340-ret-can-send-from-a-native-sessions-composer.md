# 0340. `RET` can send from a native session's composer

- Status: Accepted (the author, 2026-12-22)
- Date: 2026-12-22

## Context

A native session's composer is a buffer: `RET` breaks a line there and `C-c C-c` sends
([ADR 0165](0165-native-claude-sessions-the-route.md), step 2). The author asked for oso to be able
to send with `RET` too, with `S-RET` breaking the line (the author, 2026-12-22). The configuration
cannot say this: a mode's keys go before the person's `[keys.global]`
([ADR 0108](0108-the-user-configuration-file.md)), and `[keys.session]` takes only keys that start
with `C-c`.

The author then chose the setting's name, shape and default, and that a held `RET` sends once (the
author, 2026-12-22). The rest below follows from how the composer and its keys already work.

## Decision

### The setting

- **`[sessions] ret_sends = true`**, a boolean, off unless set (the author, 2026-12-22), so that
  nothing changes for a person who did not ask. Anything but `true` or `false` is reported as
  other settings' problems are, and is off.
- **It applies at once** when the file is saved, to every composer, as `spinner` and `text_width` do.
  A draft in one stays as it is.

### The keys while it is on

| Key in the composer | What it does |
|---|---|
| `RET` | `native-composer-send`, the command `C-c C-c` runs |
| `S-RET` | `newline`, what `RET` did |
| `C-j`, `C-o` | break the line, as before: the way without Shift |
| `C-c C-c` | sends, as before |

- **`RET` is a binding, not a second way to send.** All that `C-c C-c` does holds: an empty composer
  sends the next of a paused queue, a message waits while a turn runs, one being edited goes back to
  its place, a secret one is refused, a send waits for a dictation's fix, and `C-u RET` interrupts
  and sends first.
- **`S-RET` needs a binding of its own.** A shifted key nothing binds is read without Shift, so it
  would send.
- **`M-RET` stays unbound,** as it is without the setting.
- **Only the composer changes.** A review comment's draft, a brief, a request's answer, a plan's edit
  and a session's terminal keep their `RET`.

### Where `RET` means something else

- **A prompt over the composer, a completion popup and a search** have their own keys before the
  mode's: `RET` picks a slash command, a past prompt or an item, or ends the search, and sends
  nothing.
- **An input method's `RET`:** on macOS, a key pressed while text is marked goes to the input method,
  not to oso ([ADR 0070](0070-windowing-and-input-without-winit.md)). `RET` that commits a conversion
  reaches oso as the text committed, never as a key; the next `RET` is a key, and sends. An input
  method that commits and also hands the key back has it taken as a key, as before. On Linux and
  Windows, winit decides what reaches oso, and this was not tried there.
- **A held `RET` sends once** (the author, 2026-12-22). Its repeats do nothing in the
  composer, whether it was pressed there or in a prompt that has just closed. Otherwise a repeat
  would send the next queued message, or a slash command as it is picked. `S-RET` and `C-j` repeat.

### What oso says

The row under the composer's text, a queue's heading, the echo area's hints and `C-h m` take their
keys from the keymap, so they say `RET` while it sends
([ADR 0305](0305-the-composer-says-what-its-send-key-does.md)). `C-c ?` lists only a session's `C-c`
keys and does not change. A few messages with fixed text name `C-c C-c`, which stays true.

## Changes to accepted ADRs

- [ADR 0165](0165-native-claude-sessions-the-route.md), step 2, "Sending": `RET` sends too, with the
  setting.
- [ADR 0305](0305-the-composer-says-what-its-send-key-does.md), "Alternatives considered": it turned
  down rebinding `RET` to send. That stays the default, and the setting offers it.

## Consequences

- A `[keys.global]` binding of `RET` or `S-RET` does not reach the composer while the setting is on,
  as with every key a mode binds.
- A person who types `RET` for a new line out of habit sends a message half written. The row under
  the text names the key beforehand.
- `RET` pressed again after an answer moved the person to the composer sends the draft there.

## Alternatives considered

- **On by default:** it would send half-written messages of everyone used to today's keys.
- **`send_key = "RET"`, a key by name:** it reads as if any key could be given, and each would need
  rules for what it did before. `C-c C-c` keeps sending, so it would not name the only one either.
- **`ret = "send"` or `"newline"`:** the same two states as a boolean, with more to misspell.
- **Letting `[keys.session]` take keys without `C-c`:** it is for a session's own buffer, where in a
  terminal every other key is the program's ([ADR 0132](0132-a-session-mode-for-hosted-sessions.md)).
- **A table of the composer's keys, `[keys.composer]`:** it would do this and more, but each person
  would have to know to bind `S-RET` as well, and a held key would need its own rule for each.
- **Binding `M-RET` to break the line too:** `C-j` already does, with no Shift.
