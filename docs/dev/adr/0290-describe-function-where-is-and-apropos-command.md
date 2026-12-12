# 0290. describe-function, where-is and apropos-command over the registry

- Status: Accepted
- Date: 2026-12-13

## Context

[ADR 0001](0001-no-user-scripting.md) says the registry provides `describe-function`; oso had
none. [ADR 0247](0247-help-in-another-window.md) and
[ADR 0284](0284-describe-bindings-and-describe-mode-from-the-live-keymaps.md) listed
`describe-function`, `where-is` and `apropos-command` as follow-ups. The dispatcher already
finds the keys that reach a command in the keymaps active now, through the menus they open,
for `M-x`'s annotations and the keys a message names
([ADR 0076](0076-completion-and-m-x.md), [ADR 0143](0143-agent-keys-on-c-c-a-and-an-agents-menu.md)).

`ArgSpec::Command` reads a command's name and runs that command in its place, as `M-x` does,
so no spec read a name for a command to use.

### What Emacs does

Probed with `emacs -Q --batch`, Emacs 32.0.50, in a scratch home:

- `describe-function` on `kill-line` says "kill-line is an interactive native-comp-function in
  ‘simple.el’.", then "It is bound to C-k and <deleteline>.", then the documentation. The
  author's `C-h f` is helpful's `helpful-callable`, which selects its window (ADR 0247).
- `where-is` on `find-file` says in the echo area "find-file is on <open>, C-x C-f, <menu-bar>
  <file> <new-file>", and on an unbound command "… is not on any key".
- `apropos-command` with `find-file$` shows `*Apropos*`, and the selection stays where it was.
  Each match is a row: the name, padded to column 30, its keys or `M-x ... RET`, then its
  summary on the next line, indented. Its pattern is a word, a list of words (a name must hold
  at least two of them) or, with a regexp's special characters, a regexp. With no match it
  says "No apropos matches for …" and shows nothing.

romacs (read only) records where a primitive is defined, so its help can link to the source
(`lisp/romacs-help.el:343-421`); oso's `Command` has no source location.

## Decision

1. **`describe-function`** (`C-h f`) reads a command's name and shows in `*Help*`, selected, as
   `describe-key` does (ADR 0247): `NAME is a command.`, then `It is bound to A, B and C.` or
   `It is not bound to any key here; M-x NAME runs it.`, then its documentation, wrapped.
2. **`where-is`** (`C-h w`) reads a command's name and says in the echo area `NAME is on A, B`
   or `NAME is not on any key`. It shows no buffer.
3. **`apropos-command`** (`C-h a`) reads a pattern as text and lists, in `*Apropos*`, each
   command whose name it matches, sorted by name, in Emacs's rows: the name padded to column
   30, the keys here or `M-x ... RET`, and the summary indented on the next line. The pattern
   is Emacs's: a word, which a name contains; a list of words, at least two of which it
   contains; or, if it has one of `^$*+?.[]\(){}|`, a regexp, compiled by the `regex` crate
   with a size limit of 1 MiB. No match says `No apropos matches`, and a bad regexp `Invalid
   regexp`, in the echo area; neither repeats the pattern. `*Apropos*` is a `Help` buffer
   (`q` quits it), shown through `display_buffer` as help-mode's commands show theirs, not
   selected.
4. **The keys** are every sequence that runs the command from the current buffer, as
   `where_is` finds the shortest (ADR 0143): bindings in the layers active now that reach it,
   so the person's `[keys.global]` keys show and the keys they leave undefined or that a mode
   takes do not, and the keys of the menus' heads that run it. The fewest keys first, then the
   shortest spelled out. Emacs's menu-bar and `<open>` keys have no counterpart.
5. **`ArgSpec::CommandName { prompt, history }`** (oso-core) reads a command's name without
   running it: the prompt completes over every command the host does not hide, each with its
   shortest key here and its summary, unlike `M-x`, which leaves out commands that read their
   key or are bound only in a keymap not active now. Only a listed name is taken. The command
   reads it with `Ctx::answer`. `describe-function` and `where-is` share the history
   `describe-function`.
6. **The agent channel** gives a `CommandName` as text; its command list says the argument is
   a `command name`. The dispatcher refuses a name that is no registered command, or one the
   host hides, with `NAME: no command by that name`, naming only the command it runs.
7. **Reach:** all three are `Look` ([ADR 0085](0085-agent-channel-and-oso-mcp.md)). They say
   only command names, keys and documentation, read no buffer text and no key, so they run
   where secrets may be, as `describe-bindings` does. Neither `*Help*` nor `*Apropos*` is
   withheld. While a native session's request is in sight, an agent's `describe-function` and
   `apropos-command` wait, as other commands that change another window do (ADR 0182).
8. **Hidden commands** (ADR 0191) are not there: the prompt leaves them out, `apropos-command`
   lists none, and a name of one says `No such command`.
9. **Where it lives:** the commands in `commands/help.rs`, which only check where they run;
   the dispatcher answers them after they succeed (`dispatch/describe/registry.rs`), with the
   keys from `Dispatcher::keys_here` in `dispatch/extended.rs`.

## Changes to accepted ADRs

- **ADR 0247**, decision 2 ("`*Help*` and `*Lossage*`. The later `describe-*`, `apropos` and
  `where-is` follow when they come"): `describe-function` shows in `*Help*`, and
  `apropos-command` in `*Apropos*`, a third help buffer; `where-is` shows none. Decision 3
  (selected or not, per command): `describe-function` selects `*Help*`, as helpful does;
  `apropos-command` does not select `*Apropos*`, as Emacs's does not.

## Consequences

- ADR 0001's `describe-function` exists, and an agent can read a command's documentation and
  keys by its name, or find commands by a word, without opening a prompt.
- oso-core's public API gains `ArgSpec::CommandName` and its two fields.
- A key rebound in `config.toml` shows in all three, as in `C-h b`.
- Follow-ups: `RET` on an `*Apropos*` row to describe it, as Emacs's button does; the source
  location of a command, which needs a field on `Command`; `describe-variable` for the
  configuration's settings.

## Alternatives considered

- **`ArgSpec::Listed` over a command list the dispatcher fills before the prompt:** no public
  API change, but the agent channel takes no `Listed` answer, so an agent could not describe a
  command by name.
- **`where-is` in `*Help*`:** Emacs says it in the echo area, and one line is enough.
- **Only the shortest key, as messages name it:** `describe-function` and `where-is` are asked
  which keys run a command, and Emacs lists them all.
- **Emacs's synonyms for word lists (`apropos-synonyms`):** more matches for little gain, and
  a list of oso's own to keep.
