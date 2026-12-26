# 0316. Go to implementation through the language server

- Status: Accepted, amended by 0365 (`M-.` goes on to the implementation) (the author, 2026-12-14, through the orchestrator): no key, `M-x` only; a
  new ADR amending ADR 0138; no end-to-end flow
- Date: 2026-12-14

## Context

[ADR 0138](0138-language-servers.md) gives a buffer a language server follows `M-.`
(`lsp-find-definition`) and `M-?` (`lsp-find-references`), with one list of places for
several answers, a history of jumps in each window, and the agent's rules for both (step 8).
The protocol also has `textDocument/implementation`: rust-analyzer answers it with a trait's
`impl` blocks, or the bodies of a trait's method; gopls with the types that implement an
interface; clangd with the overrides of a virtual method. Its answer has the shapes of a
definition's: a `Location`, a list of them, or a list of `LocationLink`s.

The author asked for go to implementation on 2026-12-14, through the orchestrator.

## Decision

### The command

- **`lsp-find-implementation`** asks the server for the implementations of what is at the
  primary cursor, and goes there as `lsp-find-definition` goes to a definition: one answer is
  gone to, with one cursor left at it, the place left pushed on the window's history of jumps
  (so `M-,` goes back) and on the mark ring; several open the list of places with its preview,
  as several definitions do, under the label `Implementations:`; none says
  `No implementation found`.
- **No key (Q1):** `M-x` only, as `lsp-rename` (ADR 0138, step 14, Q2) and
  `lsp-format-buffer` (ADR 0192, Q13), since `C-c` and a letter are the person's. The person
  can bind it in `config.toml`.
- **`Look`**, as `M-.`: it asks a running server about a buffer it knows, and moves. The
  agent's goes to the first of several and says `1 of 3`, its target opened as the channel's
  `open` opens one (ADR 0138, "What agents may do"). The person's open list reads in the agent's
  `state` with `of` set to `"implementations"`; `state`'s version stays 4, as this is a new
  value of a field, not a new field.
- **Secrets:** a buffer that may hold secrets is never asked about: `No server for a buffer
  that may hold secrets`, as for a definition.

### The protocol

- oso tells the server it reads links: `textDocument.implementation` is
  `{"linkSupport": true}`, as for a definition. No dynamic registration, as for every other
  capability oso claims.
- **Asked only of a server that offers it:** `initialize`'s `implementationProvider` is `true`,
  or its options, with or without registration's. Of any other server, the ask fails at once,
  with no request: `<server>: implementation failed: it does not find implementations`. A
  server asked anyway would answer `MethodNotFound` after a round trip, with a less clear
  message.
- **The answer** is read and placed as a definition's: at most `LOCATIONS_MAX` places, in the
  server's order, a link by its `targetSelectionRange`, a URI read only if it names a local
  file, and a place in an open document placed in the text the server had. It waits
  `DEFINITION_WAIT`; one ask of the kind for each document is in flight, a newer one cancelling
  the older, and a newer ask for places stops a list that waits for its rows. No new bound.

### Tests

- `oso-lsp`'s unit tests read `implementationProvider` and claim the capability; a test
  against the fake server (`crates/oso/tests/lsp_server.rs`) asks at a position, places a
  `Location` and a `LocationLink` in the open text, and shows that a server that does not
  offer it is not asked; a dispatch scenario test shows the person's and the agent's asks, and
  none for a buffer that may hold secrets.
- **No end-to-end flow:** the host's path from an answer to a jump or a list is the one
  definitions take, which `crates/oso/tests/e2e/lsp.rs` covers. The change is checked in the
  running app against rust-analyzer.

## Changes to accepted ADRs

The passage stays in its ADR as written; what holds now follows it. ADR 0138's status gains
`amended by 0316`.

- [ADR 0138](0138-language-servers.md), "What agents may do (Q24)": the table gains
  `lsp-find-implementation` as `Look`, as `M-.`, which moves and opens and asks a running
  server about a buffer it knows.

## Consequences

- A third kind of place: `oso_lsp::server::AskKind::Implementation`,
  `oso_core::editor::ServerRequest::Implementation`, `XrefKind::Implementations` and
  `ListedOf::Implementations` join the public API.
- A server that offers no implementations costs nothing: no request goes.
- An agent that matches on `state`'s `list.of` meets a third value of a server's places.

## Alternatives considered

- **`C-M-.` in the `lsp` layer,** beside `C-M-,`: nothing in oso binds it. The author chose
  no key (Q1).
- **Asking every server,** as definitions and references are asked: one round trip and a
  `MethodNotFound` from a server that never answers it, and a message that says less.
- **Implementations under `M-.` with a prefix argument:** hides a second kind of answer behind
  a key that means a count elsewhere.
