# 0311. The person's own extension, signed with their key

- Status: Accepted (the author, 2026-12-13, through the orchestrator): Q1 (a), Q2 (a), Q3 (a),
  Q4 (a), Q5 (b), Q6 (a) to Q11 (a); and the gates: the trust-model change to ADR 0206's Q12
  and B5a, the record `browser/own-extensions`, the `Justfile`'s `pack-extension`, and the
  matching `AGENTS.md` and `security.md` changes. Q5 (b) is built as a step of its own, O4,
  only if experiment E1 holds ("The agent's pages"); the author confirmed the order and the
  condition after hearing its trust costs (2026-12-13, through the orchestrator).
- Date: 2026-12-13

## Context

The author is building a Chrome extension and wants to run it in oso's browser. Today oso
loads only the extensions it pins in `oso_browser::extensions::EXTENSIONS`, uBlock Origin Lite
and 1Password, each fetched from the Chrome Web Store
([ADR 0206](0206-a-browser-in-a-pane-through-cef.md), Q12 (a), B5a):

- A package is trusted only by its CRX3 proofs: every proof verifies, one is by the developer
  key that gives the pinned ID, and one is by the store's publisher key
  (`ecdsa_2017_public`). No hash on disk is trusted.
- At each start of CEF, `extensions::prepare` verifies the newest kept package again and unpacks
  it afresh into `browser/extensions-run/<random>/`. Nothing unpacked is kept, as a process of
  the same user could change it.
- The unpacked copy reaches no file: `<all_urls>` becomes `*://*/*`, `file:` patterns go
  (`extensions::manifest`, B5b-1). The only native messaging manifest is 1Password's (B5b-2).
- CEF loads only these (`--load-extension` with `--disable-extensions-except`), a frame loads
  `chrome-extension:` only with their IDs, and an agent's pages hold no extension (B6a).
- `crates/oso-browser/AGENTS.md` says adding an extension to the list is a decision of ADR
  0206 (Q12), not a code change alone.

The person's own extension is neither in the store nor in that list. The author chose the way
in (2026-12-13, through the orchestrator): the person packs it as a `.crx` with their own key;
`config.toml` names its ID, which the public key gives, and the package's path; at every start,
oso verifies the CRX3 developer proof against that ID, with no store publisher proof, and
unpacks it afresh, as for the pinned ones.

A folder loaded unpacked as it is was rejected: anything that can write the folder would run
code in every page of the person's, 1Password's pages and its filled fields included.

### What the key buys, and what it does not

- **Writing is no longer enough.** A build step, a package manager's script, a sync tool or an
  editor that writes into the extension's sources or its built folder changes nothing oso
  loads. Only a package signed by the key that gives the ID loads.
- **The ID pins one key.** A package signed by another key is refused, even with the same name
  and path.
- **A pack is a deliberate act,** and oso verifies the result afresh at every start.
- **Not a boundary against a process that can read the key.** A key kept as a plain PEM file
  can be read and used by any process of the same user. A key with a passphrase needs it to
  sign. A process that can write `config.toml` and the package could name a key of its own;
  the person's `y` below (as [ADR 0293](0293-agents-read-the-persons-pages-on-listed-sites.md)
  asks for a wider `agent_read_sites`) keeps that from loading silently, and is no boundary
  against a process that can also write the state directory, as there.
- **Not a check of the extension's code.** What the person packs runs, including its own
  dependencies. oso narrows what it reaches and shows that it is loaded; that is all.

## Decision

The author's answers (2026-12-13, through the orchestrator) are the recommended ones but Q5,
where they chose (b): the own extension runs in the agents' pages too. What that needs, and
what it changes, is in "The agent's pages" below.

### The configuration (Q1)

```toml
[[browser.own_extensions]]
name = "my-tool"                          # shown to the person, and under browser/
id = "abcdefghijklmnopabcdefghijklmnop"   # the ID the developer key gives
package = "~/dev/my-tool/my-tool.crx"     # absolute, or from ~/
agent_pages = true                        # also in the agents' pages (Q5 (b), step O4)
```

- At most 4 entries. `name` is ASCII letters, digits and `-`, at most 32 bytes, and none of
  `EXTENSIONS`' names or `oso-probe`. `id` is 32 letters `a` to `p`, none of a pinned
  extension's, each once. `package` is absolute or starts with `~/`, at most 1,024 bytes, and
  holds no NUL. `agent_pages` is a boolean, `false` unless given. A broken entry is said in
  `*Messages*` and skipped; the others still load.
- `[browser] extensions` stays as it is: only the pinned names. The two lists are apart, so no
  value of `extensions` can name a package path.
- Read only from the person's `config.toml`, at oso's start, as `agent_read_sites` is: a file
  that other users in a group can change applies none, and a later look of the file applies at
  the next start of CEF, which loads extensions only when it starts (B5a, "Cost").
- **The first ID (Q2):** a package whose developer key gives another ID is refused, and the
  message names the ID its key gives: "my-tool: the package is signed by the key of ID
  `qrst…`, not `abcd…` as config.toml says". For a first setup the person copies that ID into
  `config.toml` after checking the package is the one they packed. No command derives it.

### Only after the person says `y` (Q3)

- An own extension loads only once the person said `y` to it at a start, as ADR 0293's list:
  the IDs and paths the person last allowed are kept in `browser/own-extensions` under the
  state directory (mode `0600`, one `ID PATH` a line, written whole through a `.part`, never
  opened, changed or saved through the agent channel, the buffer that visits it withheld from
  agents).
- At a start of CEF, an entry the record holds loads at once. A new ID, or a known ID at a new
  path, asks once the person is free (ADR 0293's wait: oso's window had the keyboard, no key
  typed there for 3 s, no prompt, key sequence, menu or composition under way; keys in the
  question's first 500 ms dropped): "config.toml loads your own extension my-tool (`abcd…`)
  from ~/dev/my-tool/my-tool.crx into every page of yours, 1Password's included. Allow it?
  (y or n)"; with `agent_pages`, "… 1Password's included, and into agents' pages. Allow it?
  (y or n)". It is asked before CEF starts, so a start waits for it; a start that an agent's
  `browser_open` asked for asks this too, after the agent's question (the amendment below).
- The record keeps whether `agent_pages` was allowed (`ID PATH agent` for that line). An
  entry that gains `agent_pages` asks again, as a new one does; one that drops it narrows the
  record at once.
- `y` loads it and records it. `n`, `C-g` or a question closed otherwise loads the others
  without it, and the next start asks again. An entry gone from `config.toml` goes from the
  record at the next start.
- A new package signed by the same key at the same path asks nothing: the key is what was
  allowed, not one version.

### What is verified

- **The package file:** read once, at most 96 MiB, through the same reading that writes out the
  archive (`extensions::crx`), so what is unpacked is what was verified, even if a packer
  rewrites the file meanwhile. A path that is no regular file, a link at its last part, or a
  file or a directory on the way that other users can write is refused.
- **The proofs:** as for the pinned ones, every one verified (Cr24, format 3, the header's
  bounds, its protocol buffer read strictly, at most 16 proofs, RSA or P-256 keys within
  B5a's bounds), the declared ID must be the configured one, and a proof's key must give it.
  **No publisher proof is required** for an own extension, and only for it: the publishers a
  package needs become an explicit `Publishers::Store` or `Publishers::None` (the dev probe
  keeps its stand-in), so an empty list can never mean "none needed" for a pinned extension.
- **The manifest:** a version Chromium reads (no store version to match, and no version
  ordering: the person may go back). A `key` in `manifest.json` is allowed only if it is the
  developer proof's key (as base64 `SubjectPublicKeyInfo`, which developers put there to keep
  an ID while loading unpacked elsewhere); another `key` is refused. oso then writes the
  developer key as `key`, as for the pinned ones.
- **Nothing kept:** the package stays at the person's path. oso keeps no copy of it in
  `browser/extensions/` and never fetches one; `extensions::check` does not look at own
  extensions.

### The same narrowing as the pinned ones (Q4)

- `extensions::manifest::confine_hosts` runs on the unpacked copy: `<all_urls>` becomes
  `*://*/*`, and a `file:` pattern goes, in its permissions and hosts, the optional ones and its
  content scripts' pages. No request of oso's pages fetches a file (`navigation::may_fetch`).
- **No native messaging:** `nativeMessaging` goes from its permissions and optional
  permissions, and oso writes no host manifest for it; `extensions::native_hosts` still writes
  only 1Password's and removes strangers.
- B5c's ruleset trimming is uBlock Origin Lite's and does not apply.
- What its pages open follows B5b-1 (`handlers::foreign`); `chrome-extension:` frames load its
  ID, as an ID this start loaded; `browser-extension` lists its popup and settings.
- What else it asks for is the person's choice and stays: `externally_connectable`, messages to
  other extensions (1Password decides whom it answers), `webRequest`, `debugger` and the rest.
  Its permissions and hosts are said in `*Messages*` at each start (below).

### The agent's pages (Q5 (b), step O4)

The author chose that the own extension runs in the agents' pages too. Told the costs below
(spanning mode's bridge, that O4 may not be buildable, the person's code running unattended in
pages agents are led to), they confirmed (2026-12-13, through the orchestrator): the person's
pages first (O1 to O3), then E1, then O4 only if E1 holds, behind a per-entry `agent_pages =
true`; if E1 does not hold, the author is asked again.

**What stands in the way today:**

- An agent's context is made by `cef_request_context_create_context` with no cache path
  (B6a, `runtime/agent.rs`). In CEF's Chrome-style runtime this is believed to be an
  off-the-record profile of the person's own, a new one for each context. E1 checks it.
- Chromium runs an extension in an off-the-record profile only once it is allowed in
  incognito. That setting is kept in `Secure Preferences`, which B5b-1 found guarded by a MAC:
  Chromium dropped what oso wrote there. No switch or CEF call is known to set it. That is
  likely why no extension, uBlock Origin Lite included, runs in an agent's page now.
- An extension allowed there runs in `spanning` mode unless its manifest says otherwise: one
  instance, in the person's profile, serves the person's pages and every agent's page.

**The rules:**

- **Its own opt-in:** `agent_pages = true` in the entry, named in the person's `y` (above).
  Without it, the extension stays out of the agents' pages, as the pinned ones do.
- **Split, never spanning:** for an entry with `agent_pages`, oso writes `"incognito":
  "split"` into the unpacked copy's manifest. Each agent's context then gets an instance of its
  own, whose requests carry that context's cookies and storage, none of the person's, and which
  shares nothing with another agent's instance or the person's. A manifest that says
  `"not_allowed"` keeps it out of the agents' pages, and the start says so.
- **Only by a supported means:** oso never forges `Secure Preferences`' MAC and never writes
  Chromium's extension settings. The means must let this one extension into the agents'
  contexts and no pinned one: uBlock Origin Lite and 1Password stay out.
- **If E1 does not hold** (no supported means, contexts that are not off-the-record, split
  instances shared between contexts, storage on disk or shared with the person's), O4 is not
  built, `agent_pages` is said in `*Messages*` and ignored, and the author is asked again.
- **What it opens from an agent's page:** B5b-1 opens an extension's page, or a web page it
  opens, as a page buffer of the person's. From an agent's context oso opens nothing: the
  foreign browser is closed as now, and the agent's reply and `*Browser log*` say what it
  tried to open. No page of the person's is ever made from an agent's context.
- **The agent's list still holds:** every frame of an agent's page loads only `about:blank`,
  `about:srcdoc` and listed hosts, so a frame of the extension's own pages
  (`chrome-extension:`) injected into an agent's page stays refused; its content scripts' work
  on the page itself runs. The extension's own requests are not frames and are not limited by
  the list, as a page's own requests are not (B6a, Q3); with split instances they carry only
  that agent's context.
- **What the agent reads (`browser_read`, the tree, `browser_screenshot`):** the page as the
  extension left it. oso cannot tell the site's text from the extension's, so it says which
  extension ran: the reply's header, written by oso outside the fence, gains "the person's
  own extension my-tool runs in this page; what it added reads as the page", and
  `*Browser log*` notes it once a page. The fence, the cut and the hidden characters shown are
  unchanged: the extension's text is as untrusted as the page's. An agent's click in an
  extension's frame stays refused (B6a, Q5).
- **What the agent types** into an agent's page, the extension's content scripts see and may
  keep in that agent's instance. Agents type no secret of the person's there (B6a), and the
  instance goes with the context.

**What it costs in trust, plainly:**

- B6a's "no extensions of the person's" no longer holds for an entry with `agent_pages`: the
  person's code runs in pages a remote attacker's text may lead an agent to, unattended. A
  flaw in it (a message handler that trusts any sender, page text run as code, a fetch a page
  steers) is reachable by hostile pages through the agent, as through the person's own browsing
  today, but with no one watching.
- `spanning` mode would make one instance, holding the person's cookies on its requests,
  serve every agent's context and the person's: a page an agent was led to could reach the
  person's sessions, and one agent another's pages, through the extension. Split mode is what
  keeps the contexts apart; without it O4 is not built.
- The extension's permissions act inside the agent's context: `tabs`, `cookies`, `webRequest`,
  `scripting` and the rest reach that agent's pages, and only them.
- Readings and pictures the agent gets may hold the extension's text, said in the header.

### How it shows (Q6)

- **At each start of CEF:** the echo area says "Loaded your own extension my-tool 0.4.1, not
  from the Chrome Web Store", and `*Messages*` adds its ID, its path, the package's SHA-256
  (to tell two packs apart), and its permissions and hosts after the narrowing.
- **`browser-extension`** marks it in completion: `my-tool (own)`.
- **`browser-extensions`** (`Look`, new, no key) opens `*Browser extensions*`, read-only: each
  loaded extension, pinned or own, with its version, ID, source (store or the path), and
  permissions and hosts. Before CEF starts it says what would load.

### Packing and reloading while developing (Q7, Q8)

- **Packing (Q7):** a script in the repository, `crates/oso-browser/tools/pack-extension.py`,
  holding the CRX3 writer that `src/extensions/testdata/make.py` has today (Python's `zipfile`
  and `openssl`; `make.py` then imports it), run by the person through
  `just pack-extension DIR KEY OUT`: it zips `DIR`, signs with `KEY` (a passphrase-protected
  PEM, as `openssl` asks for the passphrase itself), writes `OUT` through a `.part`, and prints
  the ID. It refuses a `KEY` inside `DIR`, so a key is never packed, and never prints, copies
  or keeps the key. oso itself gains no signing code and never reads a private key. Without the
  checkout, a Chromium browser's own packer makes the same CRX3 (its extensions page's "Pack
  extension", or `--pack-extension` with `--pack-extension-key`); the user docs say both, and
  how to make a key with a passphrase (`openssl genpkey -algorithm RSA -pkeyopt
  rsa_keygen_bits:2048 -aes-256-cbc`).
- **Reloading (Q8):** CEF loads extensions only when it starts, and CEF 158 cannot load one
  after (B5a), so a new pack loads at the next start of oso. **`browser-extensions-reload`**
  (`Person`, no key) verifies every own package now, on a thread of its own, and only if all
  that are listed verify, does `oso-restart`, whose pages carry over (B2c); otherwise it says
  which failed and restarts nothing. No file is watched.

### When the proof fails (Q9)

- The browser starts without that extension; the others load. The echo area says "my-tool was
  not loaded: <why>" in the error face (ADR 0301), and `*Messages*` keeps the why: no such
  file, another ID's key, no developer proof, a proof that does not verify, a broken or cut
  package, a `key` of another, a path others can write, or no `y` yet.
- No older copy is tried: oso keeps none, and a package that fails may have been tampered
  with. `browser-extensions` shows it as refused, with the why.

### Builds (Q10)

- In release builds, as `[browser] extensions` is: the author's installed oso is a release
  build signed with their Developer ID. Nothing here is behind a dev feature; the dev probe
  stays dev-only, and `just release-safety` still checks for it.

### What changes in code

- `oso_browser::extensions`: an own extension (`Own { name, id, package }`, owned strings),
  `Publishers`, `prepare` taking the own ones, `Loaded` saying its source, and a verify-only
  call for `browser-extensions-reload`. In the API snapshot (`just public-api`).
- `crates/oso/src/config/browser.rs`: `own_extensions`. `app::browser`: the question and its
  record, the commands, the echo.
- Tests: an own package verified with no publisher; refused with another ID (naming the key's
  ID), with no developer proof, with a proof changed; a pinned extension still refused with no
  publisher proof; the `key` rule; `nativeMessaging` removed; the path's mode checks; the
  record and the question's cases. `make.py` gains an own package.

### Steps

- **O1. Verify and unpack** (`oso-browser`): `Publishers`, `Own`, the own path through
  `extensions::crx` and `prepare`, the `key` rule, `nativeMessaging` removed, the path's checks,
  `make.py`'s own package and the tests; the API snapshot and `crates/oso-browser/AGENTS.md`.
- **O2. In the app:** `own_extensions` in `config.toml`, the `y` question and
  `browser/own-extensions`, the start's echo and `*Messages*`, `(own)` in completion,
  `browser-extensions`, the failures said; checked in the app with a package made for the test.
- **O3. Packing and reloading:** `pack-extension.py`, `make.py` importing its writer, the
  `Justfile`'s `pack-extension`, `browser-extensions-reload`, and the user docs. Built, with
  O1 and O2: the script hands the key's path to `openssl` alone, which asks for its
  passphrase once for the public key and once for the signature, and refuses a key that is
  not RSA; the reload verifies what the latest look of `config.toml` names.
- **E1. Agents' contexts** (a dev-only check with the probe, no person's extension): what
  profile an agent's context is; whether any extension runs there now; a supported means to let
  one extension alone in; with split mode, an instance for each context, its storage in memory,
  its requests with that context's cookies; and what `handlers::foreign` sees from an agent's
  context. Its findings go in this ADR before O4.
- **O4. The agents' pages,** only if E1 holds: `agent_pages`, the split rewrite, the foreign
  rule for agents' contexts, the header in what agents read, the log line.

### Amendment while building O2 (the author, 2026-12-13, through the orchestrator)

- **Two questions in a row:** a start that an agent's `browser_open` asked for asks the
  agent's question first, and this one after it, before CEF starts; not both in one question.
- **What the start says it may reach:** `Source::Own` carries `reach`, the extension's
  permissions and hosts after the narrowing, which the start's `*Messages*` line and
  `browser-extensions` show. It is one more line in the API snapshot.
- **The record's lines** are an ID and an absolute path apart by a tab, at most 64; a line that
  is not is dropped. A `~/` path is kept made absolute.
- **A later look of `config.toml`** applies at the coming start of CEF while CEF has not started
  and no question is open, and from the next start of oso after that. A file that other users
  in a group can change loads none and leaves the record as it is.

## Changes to accepted ADRs

- **ADR 0206, "Extensions (Q12)" and B5a, "The pinned list":** beside the pinned list, the
  person's own extensions load, each pinned by an ID `config.toml` names and the person allowed
  with `y`, verified by its developer proof alone. Adding to `EXTENSIONS` stays a decision of
  ADR 0206 (Q12).
- **ADR 0206, B5a, "Verifying":** "a proof must be by the store's publisher key" holds for
  every pinned extension; an own extension needs none.
- **ADR 0206, B6a, "The agents' contexts", once O4 is built:** an agent's context holds no
  extension of the person's but an own extension whose entry says `agent_pages`, as an instance
  of its own (split mode).
- **ADR 0206, "Security, in sum (T11)":** "extensions only those oso pins" gains "or the
  person's own, signed by a key their `config.toml` pins and allowed with `y`".

## The gates

- **The trust model:** it changes ADR 0206's Q12 rule (only pinned store extensions) and the
  rule in `crates/oso-browser/AGENTS.md` (a protected file), and adds a load that needs no
  store proof. `docs/dev/security.md` (T11, "Extensions" and the threat model's same-user
  paragraph) says what the key buys and what it does not.
- **File writing:** oso writes one new file, `browser/own-extensions` (the record, as
  `browser/read-sites`), and the unpacked copies it already writes. The packing script writes
  the person's `.crx`, outside oso. The `Justfile` (protected) gains `pack-extension`.
- **The public API:** the new items in `oso_browser::extensions` above.
- **Process spawning:** none new in oso (`tar` as now). The script runs `openssl` from the
  person's shell, as `make.py` does.
- No new dependency, crate, crate edge or layer rule.

## Consequences

- The author can run their extension in oso's browser, signed, verified at every start, and
  narrowed as the pinned ones are; a tampered or wrongly signed package does not load.
- A start with an own extension costs its verify and unpack, on its own thread beside the
  others (B5b-2), and `CefInitialize` grows with what it loads.
- Each pack loads only after a restart. A quick change-and-look loop stays in the browser the
  person develops in; oso runs the packed build.
- No DevTools: oso has no remote debugging port and its CDP takes only `devtools::Request`, so
  the extension's console and service worker cannot be inspected in oso (Q11).
- A process of the same user that can read an unprotected key, or write both `config.toml` and
  the state directory, can still load code into the person's pages. The user docs recommend a
  key with a passphrase, kept outside every project.
- With `agent_pages`, the person's code runs beside agents in pages they are led to; split
  instances keep it to each agent's context, and what agents read says it ran. O4 may not be
  buildable: E1 decides.
- `crates/oso-browser/AGENTS.md` changes with O1; ADR 0206's status line,
  `docs/dev/security.md` and `docs/dev/open-questions.md` change with this ADR; the user docs
  on `[browser]` with O3.

## Alternatives considered

- **A folder loaded unpacked as it is:** rejected by the author; anything that can write the
  folder runs code in every page, 1Password's included.
- **A folder with a hash recorded at a `y`:** a record of the same user's state directory, and
  every rebuild asks again; ADR 0206 already chose proofs over hashes on disk.
- **Packing inside oso (`oso extension pack`):** oso would read a private key, parse PEM and
  PKCS #8, sign with the Security framework and write ZIPs: new code that holds a secret, for
  what a script or a Chromium browser already does (Q7 (b)).
- **Watching the package and restarting on change:** a restart moves every window and session;
  it should be the person's key, not a file's write (Q8 (b)).
- **Keeping the last good package and falling back to it:** a failing package may be tampered
  with; loading an older one quietly hides that (Q9 (b)).
- **Keeping it out of the agents' pages (Q5 (a)):** recommended, as B6a's contexts hold no
  extension; the author chose (b), to try their extension with agents too.
- **`spanning` mode in the agents' pages:** one instance with the person's cookies would join
  every agent's context and the person's.
- **Allowing it in incognito by writing `Secure Preferences`:** its MAC is Chromium's guard
  against such writes; forging it is working around the browser's integrity check, and would
  break with Chromium's changes.

## Questions

As asked; the answers are in the status line.

- **Q1. The configuration.** (a) `[[browser.own_extensions]]` tables of `name`, `id` and
  `package`, at most 4, apart from `[browser] extensions`. **Recommended.** (b) One
  `[browser] own_extension` table only. (c) Inline tables inside `[browser] extensions`, beside
  the pinned names.
- **Q2. The first ID.** (a) The person writes it; a refused package names the ID its key gives,
  to copy after checking. **Recommended.** (b) A subcommand, `oso extension-id PACKAGE`, that
  prints it. (c) `config.toml` names the public key file instead of the ID, and oso derives it.
- **Q3. A `y` at a start.** (a) A new ID or path loads only after the person's `y` at a start,
  recorded in the state directory, as ADR 0293's list. **Recommended.** (b) `config.toml` alone
  loads it, with no question.
- **Q4. What it may reach.** (a) The pinned ones' narrowing (`*://*/*`, no `file:`) and no
  native messaging; the rest as the person packed it. **Recommended.** (b) Also an optional
  `sites` list in its entry that replaces its hosts and content scripts' matches, to keep it
  off 1Password's and other sites. (c) That list, required.
- **Q5. The agent's pages.** (a) None, as for the pinned ones. **Recommended.** (b) The own
  extension loads there too.
- **Q6. How it shows.** (a) The start's echo and `*Messages*` (ID, path, SHA-256, permissions),
  `(own)` in `browser-extension`'s completion, and a new `browser-extensions` listing.
  **Recommended.** (b) (a), and a mark in every page's header while one is loaded. (c)
  `*Messages*` only.
- **Q7. Packing.** (a) `pack-extension.py` and `just pack-extension DIR KEY OUT`, with
  `make.py`'s CRX3 writer, plus docs for a Chromium browser's packer. **Recommended.** (b) An
  `oso extension pack` subcommand in oso, which reads the key and signs. (c) Docs only, for a
  Chromium browser's packer.
- **Q8. Reloading.** (a) `browser-extensions-reload` (`Person`): verify all own packages, then
  `oso-restart` only if they verify. **Recommended.** (b) Watch the package and restart on each
  change. (c) No command; the person restarts.
- **Q9. A failed proof.** (a) Start without it, said in the error face and `*Messages*`; no
  older copy. **Recommended.** (b) Keep the last package that verified in the state directory
  and fall back to it. (c) The browser does not start until it verifies or the entry goes.
- **Q10. Builds.** (a) Release builds too, as `[browser] extensions`. **Recommended.** (b) Dev
  builds only, like the probe; the author would run a dev bundle to use it.
- **Q11. DevTools for the extension.** (a) None in this ADR; the console and service worker
  are inspected in the browser the person develops in. **Recommended.** (b) A later ADR for a
  read-only console of the own extension's pages through `devtools`.
