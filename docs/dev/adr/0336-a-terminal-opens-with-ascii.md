# 0336. A terminal opens with ASCII

- Status: Accepted (the author, 2026-12-21)
- Date: 2026-12-21

## Context

A shell reads commands, which are ASCII. When the person opens a terminal with a Japanese input
mode chosen, the first letters typed become a composition, and `英数` has to be pressed first.
The author asked on 2026-12-21 for oso to choose an ASCII-capable input source when a terminal
opens, and said that the person's source need not come back.

oso already chooses one on macOS, while a prompt that reads text or completes one is open and
while isearch is on ([ADR 0106](0106-the-input-source-turns-japanese-on-in-a-file-name-prompt.md),
[ADR 0158](0158-japanese-in-prompts-and-review-drafts.md)). It does this through the window
layer's `set_ascii_input`, which chooses a source when a prompt opens and gives the person's back
when it closes. A terminal stays open as long as its buffer does, and the person may choose `かな`
in it at any time, so no moment comes at which to give the source back.

The author chose on 2026-12-21: a Claude Code session's terminal does not switch the source
(Q1), nor does moving onto a terminal that is already open (Q2), and nothing happens while oso
is behind another app (Q3). The floating terminals count, whether or not a job runs in them
(Q4), and so does `terminal` going to a running shell, busy or not, to match them (Q5).

## Decision

- **When.** A command that shows a shell's terminal chooses an ASCII-capable input source:
  - `terminal`, when it starts a new shell, and when it goes to the last shell still running
    ([ADR 0156](0156-terminal-switches-only-to-shells.md)), busy or not (Q5);
  - the floating terminals' keys ([ADR 0202](0202-the-floating-terminal-as-the-authors-popterm.md),
    [ADR 0297](0297-several-floating-terminals.md)), whether a job runs in the shell or not (Q4),
    in the float or in the window below: a new one (`` C-` `` with none, `C-u` `` C-` ``), one
    shown again (`` C-` ``, ``C-M-` ``, `terminal-float-find`), `C-~`, which types its `cd`
    too, and `terminal-float-next` and `-previous`.

  Nothing else does: not a session's terminal (Q1), not `C-x b`, another window or a click onto
  an open terminal (Q2), not `C-M-p` moving the float, not a terminal's copy shown in the float
  ([ADR 0268](0268-terminal-copy-mode-in-the-float-and-with-the-terminals-look.md)), not a
  restart that brings terminals back, and not a terminal started over in its own buffer.
- **What.** If the selected source cannot type ASCII, oso chooses the current input method's
  ASCII-capable source, as `英数` does, which ADR 0106 already uses. It keeps nothing to give back.
  A prompt that closed in the same event, as `M-x terminal RET` closes `M-x`, gives back nothing
  either. Otherwise its close would bring the person's Japanese back, and the terminal would have
  to choose ASCII again. A source the person chooses afterwards stays.
- **Not while behind, and never with secrets.** Like ADR 0106's switch, it runs only while oso is
  in front, after the frame is drawn ([ADR 0158](0158-japanese-in-prompts-and-review-drafts.md)).
  If oso is behind by then, the request is dropped and is not carried out when oso comes to the
  front (Q3). It does nothing while the terminal shown may hold secrets: a running shell shown
  again may be reading a password ([ADR 0120](0120-the-terminal.md), Q17). It also does nothing
  while secure input is wanted ([ADR 0073](0073-secure-input-in-secret-buffers.md)). In those
  cases a prompt's source is given back as before.
- **Public API:** on macOS, `oso_platform::window::Window` gains `choose_ascii_input(&self)`. Like
  `set_ascii_input`, it is applied once the frame is drawn. winit's adapter has no such call, and
  the app's winit window does nothing for it, so Linux and Windows do not change.
- **Code:** `app/terminals/start.rs`, `app/terminals/float.rs` and `float/turns.rs` ask when they
  show one, and `app/ime.rs` checks the buffer. On the window layer, `Request::KeepAscii` and
  `input_source::Tracker::keep` forget the source a prompt held and choose ASCII at the next
  step. They use the Text Input Sources calls ADR 0106 bound. No `unsafe` is added, and no
  foreign function, crate or dependency.

## Changes to accepted ADRs

- **[ADR 0106](0106-the-input-source-turns-japanese-on-in-a-file-name-prompt.md), "ASCII while
  the prompt is open":** "When the prompt closes, oso gives the remembered source back" gets one
  exception: when a terminal opens in the same event, nothing is given back.
  [ADR 0158](0158-japanese-in-prompts-and-review-drafts.md) applies that rule to every prompt
  that reads text or completes one, so the exception holds there too.

## Consequences

- On macOS, a terminal opened with `terminal` or a floating terminal's key takes ASCII at once,
  and the menu bar says so. Opening one with an ASCII source already chosen costs one look at
  the current source; with a Japanese one, one select (`TISSelectInputSource`) after the frame.
- After a terminal opens, the person's Japanese input mode does not come back by itself. One
  `かな` brings it back.
- Linux and Windows do not change.

## Alternatives considered

- **`set_ascii_input(true)` while a terminal is selected, given back when another buffer is:**
  every move between buffers would switch the source, and the author asked for no give-back.
- **On every selection of a terminal:** this would undo `かな` chosen in a terminal each time the
  person comes back to it (Q2).
- **Choosing ASCII when oso next comes to the front:** the person opened nothing then (Q3).
