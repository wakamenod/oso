# 0206. A browser in a pane, through CEF

- Status: Accepted (the author, 2026-11-30, through the orchestrator), amended by 0234, 0253, 0259, 0266, 0271, 0276, 0293 (agents read the person's pages on listed sites, Q4), 0294, 0296, 0311 (the person's own
  extension, signed with their key, Q12), 0315 (a page's question shows its host as a source chip;
  the lists of pages and downloads name their keys on their float's edge, not on a last line),
  0313 (a page that cannot show is hidden; `onbeforeunload` asks; refusals name the host;
  pages zoom; a second window alone keeps a snapshot once floats draw over the live page;
  a site in the modeline is never cut),
  0314 (a page's window has no header row, its segments in 0313's overlay),
  0324 (oso keeps `M-=`, `M-+`, `M--` and `M-0`, which zoom the frame),
  0328 (a page's window has a header row; its picture in a second window starts below its line) and
  0329 (a page is asked for dark or light colours as oso's theme is); Q4's
  list amended (2026-12-02, "An agent asks for a site off its list"); Q11's keys amended (2026-12-02,
  "Vimium's keys"); "Browsing"'s usage texts amended (2026-12-03, "Bluetooth"); a find in a
  page added (2026-12-03, "Find in a page"); a fixed script in a page's main world for jejeje's
  submit (the author, 2026-12-04, ADR 0227); the other window leaves docked windows out
  (2026-12-05, a fix: "Pop-ups"); a local network text, and more device APIs off (the author,
  2026-12-05, "Devices and the local network"); a listed file in a page added, with network
  prediction off for the whole profile (the author, 2026-12-06, "A listed file in a page: `W`");
  Chromium's shared database deleted with its records (the author, 2026-12-06, "Chromium's own
  records"); a page's address in its modeline, which narrows V5 to the buffer's name (the
  author, 2026-12-07, "A page's address in its modeline"); FedCM blocked for the whole profile
  (the author, 2026-12-07, "FedCM"); Chromium's copy of the app at each start turned off (the
  author, 2026-12-13, "Chromium's copy of `oso.app`"); a stand-in for the system's malloc zones
  before `dlopen` (the author, 2026-12-17, "Loading"); a script of oso's before 1Password's
  service worker, and the kept service workers deleted when it changes (the author, 2026-12-22,
  "1Password's tabs"); a typed name is a host only under a top-level domain, from an embedded list
  (the author, 2026-12-22, "Top-level domains" in B4a); whom a page can be lent to (the author,
  2026-12-29, "B6c"); `g g` and `G` through the page's host, with no bounce (the author,
  2026-12-30, "Vimium's keys")
- Date: 2026-11-30

## Context

The author decided that oso gets a web browser. They want:

- no second app in the Dock, and no strip of tabs: a page is an oso buffer;
- ads blocked, and 1Password;
- link hints, as Vimium's;
- agents that drive the browser;
- a page's text taken into an oso buffer.

They chose the means: **CEF's official embedding**, a browser made with a `parent_view`, which
on macOS is the Alloy style, shown in a pane of oso's window. CEF's Chrome style (a CEF Views
window, or moving its view into another window) is not used: a probe showed it can neither be
embedded nor shown there.

They also chose to keep CEF outside oso: behind a Cargo feature, off by default; loaded with
`dlopen` when the browser is first used; fetched apart from oso and signed again with the
author's Developer ID ([ADR 0205](0205-developer-id-signing-and-notarization.md)); updated by
fetching a new CEF in the background, side by side, used from the next `oso-restart`. CEF
can be initialized once per process, hence the restart. CEF follows Chromium's stable fixes by
a few days; updates every one to two weeks, and a major one every four weeks, are to run
automatically. Sites the author does not trust stay in Brave, so that CEF's lag behind
Chromium matters less.

### What the probe found

The probe (`cef-probe`, CEF 158.0.6, the official prebuilt build, macOS arm64):

- **Embedding:** a page shows in a given `NSView` of a window of the probe's own. It follows
  resizes, a hide and a show swap two pages, and the Dock shows one icon (the five helpers are
  `LSUIElement`).
- **Keys:** the app gets a key first, in `NSApp sendEvent:` (`C-x`) or in
  `CefKeyboardHandler::OnPreKeyEvent` (`M-j`); the rest go to the page, where `C-a` and `C-e`
  work in a text field. The input method was not checked by eye.
- **CDP without a port:** `ExecuteDevToolsMethod` and `SendDevToolsMessage` give
  `innerText`, the DOM, clicks, screenshots and `Target.getTargets`. No port is opened.
- **Extensions:** `--load-extension` (unpacked) runs uBlock Origin Lite's blocking, content
  scripts and native messaging. `tabs.query` finds nothing, as Alloy's browsers are not
  Chrome's tabs, and `chrome://extensions` does not open.
- **1Password,** with the probe signed by the author's Developer ID and not notarized: "Add
  Browser" took it, and it reached the desktop app. A field showed 1Password's icon and menu
  without signing in to the extension. Filling and saving were not checked. A page opened
  before the extension was unlocked has no extension.
  - Erratum (2026-11-30, B0): it did not reach the desktop app. 1Password's own log shows each
    of the probe's six connections refused: its browser helper, which is sandboxed, could not
    read the probe's app under `~/Library/Caches` to check its signature ("Failed to grab code
    signature … status 100001", the kernel logging a sandbox `deny file-read-data`), and
    called the browser unsupported. The icon and menu came from the extension signed in on
    its own. See E1: from `~/Applications`, it pairs.
- **Size:** about 350 MB as an app, about 110 MB as xz. Seven things are signed: the framework,
  five helpers and the app. A production build uses `libcef_sandbox`.
- **Floats:** oso's floats ([ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md))
  cannot be drawn over a native view.

### What CEF is

- A browser process (oso) and helpers it starts itself: renderers (sandboxed), the GPU process,
  a network service, utilities. On macOS they are five helper apps, `oso Helper`,
  `oso Helper (Renderer)`, `(GPU)`, `(Plugin)` and `(Alerts)`.
- On macOS, CEF's message loop runs on the main thread: `multi_threaded_message_loop` is not
  supported, so the embedder pumps it (`external_message_pump` with `CefDoMessageLoopWork`, as
  cefclient's `MainMessageLoopExternalPumpMac`). `NSApp` must conform to `CefAppProtocol`
  (`isHandlingSendEvent`, `setHandlingSendEvent:`).
- `CefInitialize` runs once per process, on the main thread; a profile directory is locked to
  one process at a time.
- CEF's builds have no Safe Browsing key, no component updater, no proprietary codecs (H.264,
  AAC) and no Widevine. Safe Browsing's list updates still ask Google, with a placeholder key,
  until oso turns them off (see "What CEF reaches on its own").
- CEF's C API has explicit API versions, each with a hash; a framework serves a range of them,
  so a client built for one runs on later frameworks (E3, under
  [Unknowns](#unknowns-and-the-experiments)).

### What it meets in oso

- [ADR 0010](0010-process-and-network-policy.md): no network code in oso, network only in
  children the person starts, and only `oso-platform::process` spawns. CEF does network for
  pages, and spawns its helpers and native messaging hosts itself.
- [ADR 0009](0009-project-trust.md): opening a file or a project executes nothing.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md): its threat model says "not a remote
  attacker, since oso has no network code". A page is a remote attacker's text, and an agent
  that reads one can be steered by it.
- [ADR 0120](0120-the-terminal.md): a terminal is a view of its own, with keys oso keeps and
  the rest sent on; a page is the second such view.
- [ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md) and the other floats:
  drawn by oso in its one Metal layer, under a native view.
- [ADR 0187](0187-oso-starts-as-a-macos-app.md) and [ADR 0205](0205-developer-id-signing-and-notarization.md):
  one Mach-O in the bundle, the hardened runtime, and no entitlements.
- [ADR 0133](0133-keeping-terminals-over-an-update.md): what an `oso-restart` carries.
- [ADR 0070](0070-windowing-and-input-without-winit.md) and [ADR 0196](0196-a-macos-window-without-a-title-bar.md):
  oso's own AppKit window layer, which calls `NSApplication::sharedApplication`.
- [ADR 0038](0038-architecture-guardrails.md): a new crate needs an ADR; this is it.

## Decision

This is the whole plan. Each step below is built and reported as one or a few pull requests,
in order, one at a time, and each says in an "As built" section what it turned out to be.
Questions marked **Q** wait for the author; the text gives the recommended answer.

### Scope (Q8)

- macOS on Apple silicon only. Linux and Windows get no browser until an ADR of their own.
- A Cargo feature, `browser`, off by default. CI and `just e2e` never load CEF. The feature
  compiles without CEF (the bindings are Rust source, below), so `just ci` checks it compiles
  (`cargo check --features browser`); that needs a change to the `Justfile`, asked first.
- Without the feature, nothing of this is in the binary; with it, nothing of CEF is touched
  until the first browser command.

### The crates

- **`oso-browser`,** a new library crate beside `oso-term` and `oso-lsp`, used only by the tip
  crate:
  - CEF's C API as Rust declarations, generated once from the pinned version's headers and
    committed, with a test that the API hash they were made from is the pinned one. No
    `build.rs` downloads or links anything.
  - Loading: `dlopen` of the framework, the checks before it (below), and the function table.
  - Ref-counted handler objects for the few interfaces oso implements (app, client, life span,
    load, display, keyboard, focus, request, download, permission, dialog, DevTools observer).
  - The pump, the browsers' life, and CDP over `ExecuteDevToolsMethod` and
    `SendDevToolsMessage`, with a message id per call and a cap on each answer's size.
  - `unsafe` with a `// SAFETY:` comment each, a fuzz target for the CDP answers it parses,
    and an `AGENTS.md`.
- **`oso-browser-helper`,** a new binary crate: the helpers' executable. It loads the framework
  through `libcef_sandbox`'s loader, starts the sandbox, and calls `cef_execute_process` with no
  app of its own. No native oso code runs in a renderer: everything oso does in a page goes
  through CDP from the browser process, and its only script there is `oso-browser`'s fixed one
  for link hints, in an isolated world (B4b). It depends on no CEF version but through the API version (Q7), so
  it is built with oso. Two helper apps hold it (E1): `oso Helper.app` for the GPU process and
  the utilities, and `oso Helper (Renderer).app` for renderers, which oso picks by setting the
  program in `OnBeforeChildProcessLaunch` when `--type=renderer`. CEF's Plugin and Alerts
  helpers are never started.
- **`oso-platform::window`** gets, behind the feature: an `NSApplication` subclass that
  conforms to `CefAppProtocol` and is the bundle's `NSPrincipalClass`; a child view placed at a
  rectangle of oso's view, shown and hidden; and a hook in `sendEvent:` that gives oso the keys
  it keeps before the page's view sees them. The pump's timer joins the run loop's hooks
  (`runloop.rs`).
- **The tip crate** gets a `browser` module: page buffers, commands, keys, link hints, the text
  of a page, the agent's commands.
- `guardrails/layers.txt` gets both crates in `[workspace]`, and `oso-browser`'s modules; asked
  first, as the file is protected.

### Where CEF lives

- **The framework is inside `oso.app`,** in `Contents/Frameworks/Chromium Embedded
  Framework.framework`, beside the two helpers, all signed with oso. It cannot be elsewhere:
  Chromium's sandbox lets a helper read only inside the main app's bundle
  (`(allow file-read* (subpath (param bundle-path)))`), and every placement outside it was
  refused (E2).
- `browser/` under oso's state directory (`oso_platform::privacy::state_dir()`, which
  `OSO_STATE_DIR` moves, [ADR 0146](0146-a-state-directory-of-its-own-for-checks.md)), mode 0700:
  - `cef/<version>/`: a verified download, the framework as Spotify built it, waiting to be
    installed into `oso.app`, or kept as the source `just install` takes it from; `bad` names
    versions never to install again.
  - `extensions/<name>/<version>.crx`: the extensions' packages as fetched (B5a; as first
    planned, unpacked with a record of each file's SHA-256).
  - `profile/`: the person's profile (Q2).
  - `log/`: CEF's log, at warning level.
- So a verify or dev instance with a scratch state directory never touches the author's profile.
- **`just install`** puts the newest verified framework from `cef/` into the bundle it builds,
  and signs it with the rest. Without one, the bundle has no framework, and the browser says it
  needs one, which the updater fetches.
- **Checks before `dlopen`,** off the UI thread: the framework's signature is valid and made by
  the certificate that signed oso (for an ad-hoc install, valid only), through the Security
  framework in `oso-platform`; then, right after `dlopen`, `cef_api_hash(oso's API version)`
  must give the hash oso was built for, before anything else is called (E3). A failure says why
  in `*Messages*` and the browser stays off.
- **Loading:** the checks and `dlopen` run on a worker thread, which works (E9); `CefInitialize`
  then runs on the main thread, 40 to 70 ms once, at the first page (E9), while a page buffer
  shows "Starting the browser…". B1 measures whether that one long frame needs more. *Amended
  ("Starting ahead"):* for a person who uses the browser, both run ahead of the first page,
  once oso has had no input for 5 s. *Amended (the author, 2026-12-17, "A stand-in zone"):*
  `dlopen` runs a Chromium initializer that makes Chromium's allocator the default malloc zone:
  it unregisters the system's default and purgeable zones and registers them again. In between,
  a block those two gave out belongs to no registered zone, and its `free` on any other thread
  ends oso inside Chromium's allocator: an extension being unpacked beside the load, or the main
  thread. So before its first `dlopen`, `oso_platform::library` registers, once a process, a
  stand-in for each of the two. Never the default, it answers for a block by asking its system
  zone and frees it there, so such a block always has a registered owner. It mirrors
  `malloc_zone_t` up to version 6, and a zone of an older version gets none. The helpers load
  the framework through the same call.
- **Settings oso fixes:** `external_message_pump`, the sandbox on, `root_cache_path` and
  `cache_path` in `profile/`, `browser_subprocess_path` to the base helper, no remote
  debugging port, and a fixed list of command-line switches. `OnBeforeCommandLineProcessing`
  drops any switch not on oso's list (`--remote-debugging-port`, `--no-sandbox`,
  `--load-extension` of anything but oso's).
- **The pump:** `OnScheduleMessagePumpWork(delay)` may come from any thread; it signals the
  window layer's wake source, and a run-loop timer on the main thread calls
  `CefDoMessageLoopWork` at the asked time, and at least every 1/30 s while work is pending, as
  cefclient does (since "The pump's fallback while the browser is quiet", from 1/30 s up to 1 s
  while a page is open, and none with no page). Its time per call is counted against the frame
  budget.
- **Ending:** on exit, every browser is closed and oso waits for their `OnBeforeClose`, at most
  1 s, then `CefShutdown` (35 to 90 ms, E9). An `oso-restart` waits for that before the new
  instance may load CEF, as the profile is locked to one process; the new instance loads it
  only for its first page anyway.
- **A renderer that dies** is reported (`OnRenderProcessTerminated`) and its page shows so;
  oso itself must not fall with it, as the stand-in did in E1.
- CEF's own spawns are logged: `OnBeforeChildProcessLaunch` writes the helper's type and path
  to the spawn log, as `oso-platform::process` does for its own.

### Pages

- **A page is a buffer of a new kind,** as a terminal's is: one `CefBrowser` per page buffer.
  `C-x b`, `C-x k` and the buffer list treat it as any buffer; there is no strip of tabs.
- **Its view** is a child of oso's view at the window's text area, under oso's modeline, and
  follows the window's size. A page in no window is hidden (`WasHidden`), so it stops drawing.
- **One window at a time.** A second window showing the same page shows its last snapshot,
  dimmed, with a line saying it shows elsewhere.
- **Hidden pages are discarded** past a count (8 by default, in `config.toml`): the browser
  closes, the buffer keeps its address and title, and the page loads again when shown.
- **The modeline** shows the title, the host (an internationalized name shown in its ASCII
  form when it mixes scripts, T3), loading, and whether the connection is secure; since
  2026-12-07 its address's path too ("A page's address in its modeline").
- **An `oso-restart` carries a page as its address and title** (ADR 0133); it loads when first
  shown. Nothing else of a page is carried.
- **Floats over a page (Q10):** while a prompt, a menu, a completion or a buffer float overlaps
  a page, the page's view is hidden and its snapshot (CDP `Page.captureScreenshot`) drawn in its
  place by oso, under the float. Until the snapshot arrives, the pane shows the last one, or the
  page's background colour. E6 measures how long a snapshot takes.

### Keys, the mouse and focus

- **oso keeps a list of keys,** as a terminal does (ADR 0120): `C-x`, `M-x`, `C-c`, `C-g`,
  `C-u`, `C-h` and the window keys, in `config.toml`. The window layer takes them in
  `sendEvent:` before the page; `OnPreKeyEvent` takes those that come through CEF's own
  routing. `C-q` sends the next key to the page as it is.
- **When the page's focus is not in a text field,** oso's page keys work: link hints and
  moving between pages (Q11). In a text field every key but oso's list goes to the page.
- **The input method** is the page view's own: it is the first responder while the page has
  focus. E5 checks Japanese input with the author's keys.
- **The mouse** goes to the page's view as AppKit sends it. A click in a page selects its oso
  window (`OnGotFocus`), as a click moves point elsewhere ([ADR 0183](0183-a-click-moves-point.md)).
- Secure input in a password field is Chromium's own.

### Browsing

- **Addresses:** a command reads an address or words to search for, with history as its
  completion; words go to a search engine named in `config.toml`. Back, forward, reload and
  stop are commands.
- **History** is a file in `browser/`, mode 0600: address, title and time. The agent's pages
  (below) are not recorded. Chromium keeps none of its own (since "Chromium's own records").
- **Link hints:** a script in an isolated world (CDP `Page.createIsolatedWorld`) finds the
  clickable elements in view and draws labels in a closed shadow root; oso reads the typed
  letters through `OnPreKeyEvent` and clicks the element with CDP's `Input.dispatchMouseEvent`
  at its centre, or focuses a field. Page scripts cannot reach the isolated world, only see the
  labels.
- **A page as text:** a command takes the main frame's `innerText` (an isolated world) into a
  read-only internal buffer `*Page: <title>*`, with links as numbered notes. It is untrusted
  text: bidi and invisible characters show as elsewhere (T3), and it is cut at 4 MiB with a
  note. Nothing is saved unless the person saves it.
- **Downloads (Q5):** to `~/Downloads`, with the quarantine attribute (E10 checks CEF sets
  it), never opened by oso. A name that is taken gets a number.
- **Pop-ups:** a new window from a page (`OnBeforePopup`) becomes a page buffer, shown in the
  other window; never a native window. Pop-ups without a gesture stay blocked, as Chromium
  blocks them. The other window, for these and for a link's page, is never a docked window (ADR
  0170), as ADR 0198 has it for a transcript's paths, and a docked window selected stands for
  its host (2026-12-05: a page went to a composer, which shows it in its host, over the
  transcript).
- **Questions from pages:** JavaScript dialogs and HTTP authentication become oso prompts,
  marked as the page's. Camera, microphone, location, notifications, screen capture, USB, MIDI
  and clipboard reads are refused without asking, so no entitlement or usage text is needed for
  them. Bluetooth is the exception: WebAuthn's hybrid transport asks macOS for it with no
  switch to stop it, so `Info.plist` has a Bluetooth text asking the person to refuse, and the
  other APIs that reach Bluetooth are off ("Bluetooth", 2026-12-03). The local network has a
  text naming its one use, and WebUSB, WebHID and Web Share are off ("Devices and the local
  network", 2026-12-05).
  A file chooser is an oso prompt the person answers; an agent's page never gets one.
- **Certificate errors** are refused, with no way past them in oso.
- **Other schemes** (`mailto:`, an app's scheme) are refused, and the echo area says which.
- **Brave:** a command opens the page's address in Brave through `oso-platform::process`
  (`Person`). Which sites oso's browser opens at all is Q6: every site but those
  `[browser] brave_sites` lists, which open in Brave (the author's choice (b), B4f).

### Credentials (Q3)

- CEF's password manager and form autofill are off. 1Password is the only store.
- Cookies and site data stay in `profile/` (Q2).

### Extensions (Q12)

B5a replaced the source, the check and the storage below: see its As built.

- Only extensions oso's updater installed in `extensions/`, from the same list as CEF and with
  their files' SHA-256 recorded, are loaded, unpacked, with `--load-extension`. oso checks the
  hashes before loading, off the UI thread.
- **Chromium writes into a loaded extension's directory** (B0 saw
  `_metadata/generated_indexed_rulesets/` appear and `_metadata/verified_contents.json` go), so
  a directory once loaded no longer matches its package. oso loads a fresh copy unpacked from
  the verified package at each start, or checks every file but Chromium's `_metadata/` (B5
  chooses, measuring the cost).
- **uBlock Origin Lite,** from its GitHub releases. **1Password,** from its Chrome Web Store
  package; the list job checks its CRX3 signature before it lists it.
- **1Password's native messaging host** is the one process CEF starts that is not a helper. oso
  writes its manifest into the profile, pointing at the host in `/Applications/1Password.app`,
  only when `config.toml` turns 1Password on, and writes no other manifest.
- An extension's own pages (`chrome-extension://`) may open in a page buffer; there is no
  extensions page.

### The agent (Q4)

- **The agent's pages are its own:** a separate request context in memory, with no cookies, no
  history and no extensions of the person's. They are page buffers marked as the agent's in the
  modeline.
- **The agent opens only addresses whose site is on its list** in `config.toml`; a redirect or
  a link off the list stops the load and tells the agent. *Amended (2026-12-02, the author's
  choice):* an agent's `browser_open` of an `https:` site off the list, or `http:` on the
  person's own machine, asks the person, as the channel's other questions do: `y` lets agents
  open that host, only itself, from now on, kept in the state directory beside the list in
  `config.toml`, which oso never writes; `n` refuses it, and the same connection is refused
  it unasked until it goes. A link, a redirect or a frame off the list is still stopped and
  told; the agent may `browser_open` the address to ask.
- **New commands on the agent channel**, with their reach (ADR 0085):
  - `browser_open` (`Change`): an address on the list, in a new or the agent's page.
  - `browser_show` (`Change`): asks the person to open an address as a page of their own; see
    "An agent shows the person a page".
  - `browser_text`, `browser_tree` (`Look`): the text of an agent's page, or its accessibility
    tree, fenced as untrusted text, capped.
  - `browser_click`, `browser_type`, `browser_scroll`, `browser_screenshot` (`Change`, on the
    agent's pages): by a node the tree named, never by a script.
  - No command runs a script, uploads a file, downloads, or answers a page's question.
- **The person's pages are not the agent's.** A `Person` command lends one page to the agent;
  the loan ends when the page navigates to another site, or with a command. *Amended by
  [ADR 0293](0293-agents-read-the-persons-pages-on-listed-sites.md):* every agent may also read,
  and take the picture of, the person's pages on the sites `[browser] agent_read_sites` lists,
  unlent, once the person said `y` to the list at a start; never act on them.
- Every agent act is a line in `*Browser log*`, with the page and the address.

### Updates and signing (Q7, Q9)

Updates are the person's own responsibility for now, by the author's choice (Q9): oso finds,
fetches and verifies them in the background, and asks the person to install them and restart.

**The list.** A scheduled workflow in oso's repository, once a day:

1. reads Spotify's build index for the stable macOS arm64 builds, in a new empty directory;
2. downloads each new minimal distribution, and checks it against the index's SHA-1;
3. reads from its headers its CEF and Chromium versions and the API versions it serves
   (`CEF_API_VERSION_MIN` and `CEF_API_VERSION_LAST`);
4. (as first planned; B5a fetches the extensions from the Chrome Web Store in oso instead)
   fetches uBlock Origin Lite's newest release and 1Password's Chrome Web Store package, and
   checks the package's CRX3 signature;
5. appends to a list on a branch of its own, one line per build or extension, as plain text:
   the kind, the version, the API versions served, the address, the size, the SHA-256, and the
   dates the build appeared in the index and was listed.

The list's format, its bounds and its workflow are in
[packaging/cef/README.md](../../../packaging/cef/README.md).

The dates are kept so that CEF's lag behind Chrome's stable releases can be measured. Building
CEF ourselves is revisited only if that lag proves too large, or if H.264 or DRM is wanted (Q13).
The workflow and its token are protected items, asked at their pull request.

**The API version (Q7, widened by E3).** oso is built for one explicit CEF API version, pinned
in the repository with its hash (at B1, the newest: 15800). A framework serves every API version
from its `MIN` to its `LAST` (158 serves 13300 to 15800), so a later major runs oso unchanged
(E3). The updater takes the newest stable build whose range holds oso's version. When the newest
stable build no longer does, `*Messages*` says that oso itself needs updating, and louder once
the build oso has is no longer the newest of its range for 7 days, as Chromium's fixes for an
older major stop. Raising the pin is an ordinary pull request.

**On every new CEF major,** whether it comes through the updater or with a raised pin, someone
checks in a dev bundle what oso takes from Chromium's behaviour and not from CEF's API (added at
B3a, 2026-12-01):

- that a page's view gives the input method a context only in a field one types in, and that a
  password field still counts as a field, by an input context or by secure input, with
  `post-native-keys` on pages with no field, an `input`, a `textarea`, a `contenteditable` and
  a password field (B3a). If it changes, letters outside a field may reach the page, or `f`,
  `g` and `w` inside one may be taken by oso.

**oso's updater,** in builds with the feature, on a worker thread:

- About once a day, and when the person asks, it fetches the list with `/usr/bin/curl`, started
  through `oso-platform::process` with fixed arguments: `--proto =https`, `--fail`, a size
  limit and a time limit, its output in a new empty directory. It reaches two hosts only: the
  list's on GitHub and Spotify's for the builds; extensions come from the Chrome Web Store's
  update service (B5a). `config.toml` can turn it off.
- **Fetching and verifying:** the download, by `curl`, into a new empty directory under
  `browser/`; its size and SHA-256 against the list; `/usr/bin/tar` extracts only the framework,
  and a walk refuses links that leave it; the directory is renamed to `cef/<version>/`. A
  failure removes the directory and says why. A version marked `bad` is skipped.
- **Asking** (amended at B7b, the author's choice, 2026-12-01): once a version is verified,
  `*Messages*` says so, and oso asks in the minibuffer: "Install CEF <version> (SHA-256 <64
  hex>) and restart? (yes or no)". It opens on its own, from that result only, once oso's
  window has the keyboard and the person has typed nothing for 3 s; while a prompt or question
  is open, a key sequence or a composition is under way, or a restart is under way, it waits for
  the next such moment. Keys in its first 500 ms and key repeats are discarded. Only `yes` RET
  and `no` RET answer; there is no default, and RET alone or other text answers nothing and
  asks again. `C-g` and `no` leave the build waiting, not asked again by itself until oso starts
  again or a newer build is verified. `browser-update-install` (`Person`, `M-x`) opens it at
  any time. The agent channel never opens or answers it, and nothing is installed or restarted
  on its own.

**Installing,** when the person says yes, with no build:

1. `oso.app.new` is made beside `oso.app` as an APFS clone (`clonefile`), so it costs nothing
   until written.
2. Its `Contents/Frameworks/Chromium Embedded Framework.framework` is replaced by the verified
   one.
3. It is signed again from the inside out, with `/usr/bin/codesign` through
   `oso-platform::process`: the framework's libraries, the framework, the two helpers, then the
   bundle. The identity is the one that signed the running install, named by its certificate's
   SHA-1, read from oso's own signature; an ad-hoc install is signed ad hoc. The entitlements are
   those below for that kind of signature. If the identity's key asks for the keychain, the
   question comes now, with the person there.
4. `codesign --verify --strict` and the checks before `dlopen` run on the new bundle.
5. `oso-restart` ([ADR 0133](0133-keeping-terminals-over-an-update.md)) swaps `oso.app.new`
   and `oso.app` in one step (`renamex_np` with `RENAME_SWAP`) and starts the new one; the old
   bundle stays as `oso.app.new` for one rollback.

If any step fails, `oso.app.new` is removed, `oso.app` is untouched, and `*Messages*` says
which step. The new instance writes `trying` before its first `CefInitialize` and clears it
after; an instance that finds `trying` set swaps the old bundle back, marks the version `bad`
and says so. A command rolls back by hand.

The designated requirement stays the same when the identity is a Developer ID (identifier and
Team ID) or the local certificate (identifier and certificate), so Files & Folders grants and
the cookie key's keychain access stay. An ad-hoc install's requirement is its code hash, so they
are asked again after each update; ad hoc is for checks, not for daily use. The Dock keeps the
app by its path and bundle id.

**Entitlements,** chosen by E1, the hardened runtime on everywhere:

| | Developer ID install | local certificate or ad hoc |
|---|---|---|
| `oso` | none | `disable-library-validation` |
| `oso Helper` (GPU, utilities) | none | `disable-library-validation` |
| `oso Helper (Renderer)` | `allow-jit` | `allow-jit`, `disable-library-validation` |

- With a Developer ID, the framework is signed with oso's Team ID, so library validation stays
  on and no `disable-library-validation` is needed. Without a Team ID, library validation
  refuses any framework, even one signed ad hoc like oso (E1), so those installs need it.
- V8 needs `allow-jit` in renderers; without it they die ("Failed to reserve virtual memory for
  CodeRange", E1). oso itself and the other helpers need none.
- `just install`'s check of the entitlements becomes a check against this table per Mach-O.
  Builds without the feature keep none ([ADR 0205](0205-developer-id-signing-and-notarization.md)).
- 1Password's browser helper is sandboxed and checks the browser's signature by reading its
  app: it may read `/Applications` and `~/Applications` (where `oso.app` is,
  [ADR 0187](0187-oso-starts-as-a-macos-app.md)), not other places. A browser it accepts needs
  a signature it trusts. A Developer ID one does, without notarization and without
  `disable-library-validation` (E1). A local certificate or ad hoc is expected to be refused,
  which loses the desktop app's pairing, not the extension.
- Notarization is not needed for 1Password (E1). A distribution with CEF to others is left for
  later. (Amended 2026-12-02 by [ADR 0205](0205-developer-id-signing-and-notarization.md),
  "`just dist` with the browser": every `just dist` now has CEF, signed with a secure timestamp
  and notarized, and in such a dist this updater only reads the list and says when a newer oso
  build is needed.)
- **Size:** the framework is about 350 MB; the bundle with it, the bundle kept for rollback (its
  signed framework is rewritten, so it shares little), and a verified download come to about
  1 GB.

### Security, in sum (a new threat, T11)

- Pages run in CEF's sandboxed renderers, days behind Chromium's fixes and without Safe
  Browsing. What limits the harm: the site rule of Q6, updates within days and the age warning,
  the sandbox always on, no debugging port, certificate errors refused, other schemes refused,
  permissions refused, downloads never opened, extensions only those oso pins, verified from
  the store's signed packages (B5a), the agent in a context of its own.
- `docs/dev/security.md` gets T11, "Web content", and its third principle and its "out of
  scope: any network features" change as below.

## Changes to accepted ADRs

- [ADR 0010](0010-process-and-network-policy.md), "No network code in oso. … Network access
  happens only in child processes the user starts, such as `git push`." Now: oso's own code
  still has none, and `cargo-deny` still bans networking crates. In builds with the `browser`
  feature, two more things reach the network: CEF, loaded at run time and not a crate, for the
  pages the person opens and the agent's pages on its list; and `/usr/bin/curl`, which oso
  starts on its own about once a day, with fixed arguments, to the list's host and Spotify's,
  and, for the extensions (B5a), to `clients2.google.com` and `clients2.googleusercontent.com`.
- [ADR 0010](0010-process-and-network-policy.md) and [ADR 0047](0047-process-spawning-and-restart-handoff.md),
  "only `oso-platform::process` may spawn": CEF starts its helpers and 1Password's native
  messaging host itself. oso fixes their paths, writes the only host manifest, and logs each
  launch. `curl`, `tar` and `codesign` go through `oso-platform::process` as any child does.
- [ADR 0072](0072-floating-windows-the-minibuffer-and-questions.md), "A question opens only
  from a command, … never from a background result". One exception: the question whether to
  install a verified CEF build opens from the updater's result, as "Updates and signing" says.
  It is guarded instead by the person's idleness with the window focused, by discarding the
  first 500 ms of keys and repeats, and by an answer typed out as `yes` or `no` and RET, with no
  default. A second exception, at B4e (the author's choice, 2026-12-01): what a page asks the
  person, a dialog, an authentication or a file to upload, opens from the page's event, but only
  while that page is selected and has the keyboard, marked as the page's, the first 500 ms of
  keys and repeats discarded. Every other question still opens only from a command.
  [ADR 0087](0087-finding-files-writing-under-a-new-name-and-large-files.md), which restates the
  rule for its own prompts, is unchanged.
- [ADR 0085](0085-agent-channel-and-oso-mcp.md), the threat model: a remote attacker's text
  now reaches oso through pages. The new commands' reaches are above; installing CEF is
  `Person`.
- [ADR 0193](0193-a-float-that-shows-a-buffer-and-a-date-prompt.md) and the other floats: over
  a page, a float is drawn over the page's snapshot.
- [ADR 0205](0205-developer-id-signing-and-notarization.md), "No entitlements. … Adding one
  needs an amendment of this ADR." Now: builds without the feature keep none. Builds with it
  have the table under "Updates and signing": with a Developer ID, only `allow-jit` on the
  renderer helper; with the local certificate or ad hoc, also `disable-library-validation` on
  oso and both helpers. The install checks that exact set per Mach-O.
- [ADR 0205](0205-developer-id-signing-and-notarization.md), "The bundle is signed once, as a
  whole, without `--deep`, as it holds one Mach-O." Now: with the feature, the bundle holds
  oso, CEF's framework with its libraries, and two helper apps, signed from the inside out as
  that ADR foresaw.
- [ADR 0205](0205-developer-id-signing-and-notarization.md), "A session never runs [`just dist`],
  nor a Developer ID `just install`, since both use the author's keychain." Also now: oso
  itself signs with the install's identity when the person accepts a CEF update, and so may use
  the keychain then, with the person there. A session never accepts one.
- [ADR 0205](0205-developer-id-signing-and-notarization.md), its consequence "No library can be
  injected into an installed oso": still true of a Developer ID install. A local-certificate or
  ad-hoc install with the feature may `dlopen` a library of another signer; it loads only the
  framework in its own bundle, after checking its signature.
- [ADR 0187](0187-oso-starts-as-a-macos-app.md), the bundle: `Info.plist` names oso's
  `NSApplication` subclass as `NSPrincipalClass`, and `Contents/Frameworks/` holds CEF. Still no
  usage-description keys.
- [ADR 0133](0133-keeping-terminals-over-an-update.md): a restart carries page buffers as
  addresses, and waits for CEF to end before the new instance loads it. An `oso-restart` that
  follows an accepted CEF update swaps `oso.app.new` in first, and an instance whose first
  `CefInitialize` did not finish swaps the old bundle back.
- [ADR 0191](0191-local-tools-and-services.md), the openers' callers: a third opener,
  `open_in_brave`, which starts Brave on a page's address, logged without it, may be called only
  from `app/browser/brave.rs` (B4f).
- [ADR 0198](0198-opening-links-and-paths-in-a-native-transcript.md) (2026-12-02): `RET` on a
  plain `http` or `https` address in a native session's reply opens it here, in a window split
  off the transcript's (`App::open_page_in_split`), its echo withheld from the channel.
- [ADR 0009](0009-project-trust.md): unchanged. Opening a file or a project never loads CEF or
  a page; an `.html` file opens as text, and showing it in the browser is a command.

## Steps

One session builds them in order, one pull request at a time, each merged before the next
starts, all behind the feature. The counts are estimates.

- **B0. Experiments** (no pull request, done on 2026-11-30): E1, E2, E3 and E9 below. Their results are in this ADR.
- **B1. The ground** (4): `oso-browser` with the bindings, `dlopen` and the checks, and the
  feature with its `cargo check`; `oso-browser-helper`, the two helper apps and the framework in
  `oso.app` with the entitlements of the table, from a build fetched by hand into `cef/`, for
  `just install` and for a dev bundle that `oso dev` and the checks can run (a bare binary has
  no bundle for the sandbox to read); the `NSApplication` subclass and the pump in the window
  layer; initialize and shut down, the ordering over a restart, a dev command that opens one
  page.
- **B2. Showing pages** (3): the page buffer and its view at the pane; resize, hide, show and
  discard, and the second window's text (the author's choice V3, B2a); the modeline, carrying
  over a restart.
- **B3. Input** (3): the kept keys and `C-q`; the mouse, focus and the selected window, and the
  input method (E5); floats over a page (E6), and the snapshot of a page that shows in another
  window, which needs the same snapshot.
- **B4. Browsing** (5): addresses, search, back, forward, reload and history; link hints; a
  page as text; downloads, pop-ups, dialogs, permissions, certificate errors and other schemes;
  Brave and the site rule.
- **B5. Extensions** (2): the extension manifest and uBlock Origin Lite; 1Password and its
  host (E11).
- **B6. The agent** (3): the agent's context and the `Look` commands; the `Change` commands,
  the list and the log; lending a page.
- **B7. Updates** (3): the list's workflow; oso's updater (the daily check, `curl`, the
  verified download and the question); installing (the clone, signing again, the swap at
  `oso-restart`), `trying` and `bad`, the rollback and the age warnings.

About 23 pull requests. B1 takes a framework fetched by hand into `cef/`, with the same checks
the updater uses; B7 adds the fetching and the install without `just install`.

## Questions

Before B1:

- **Q1. The network rule.** (a) Amend ADR 0010 as above: oso's code has no network code, CEF
  does under the feature. **Recommended.** (b) Keep ADR 0010 whole: the browser could then not
  be in oso.
- **Q2. The profile and cookies.** Where: `browser/profile/` under the state directory, 0700.
  Encryption: (a) CEF's own, with its key in a Keychain item that oso's signed build creates on
  first use. **Recommended.** (b) A mock keychain: cookies unencrypted, protected only by the
  file's mode. (c) No cookies kept past quitting.
- **Q7. Pinning CEF.** (a) The repository pins a CEF version and its API hash; oso refuses a
  framework of another hash; an update that changes the hash rebuilds oso as well.
  **Recommended**, until E3 shows whether a later framework runs a client built for an earlier
  one. (b) Any stable version, unchecked.
- **Q8. Platforms.** (a) macOS on Apple silicon only. **Recommended.** (b) Linux and Windows
  in this plan too.
- **Q9. Who runs updates.** (a) A weekly launchd job on the author's Mac runs the tool and
  signs, after the author allows `codesign` to use the key once. **Recommended**, as the author
  wants it automatic. (b) A scheduled CI job only notices a new CEF and opens an issue; the
  author runs one command. (c) By hand.

### The author's answers before B1

On 2026-11-30, through the orchestrator:

- **Q1:** (a), amend ADR 0010.
- **Q2:** (a), CEF's cookie encryption, its key in the Keychain.
- **Q7:** (a), pin the version and the API hash.
- **Q8:** (a), macOS on Apple silicon only.
- **Q9:** none of the three. In the author's words: "当面は使う側の責任とするので、osoが1日1回とかチェックして新しいのが出てたら裏でダウンロード、インストールし、終わったら再起動かけるように促すようにして"
  — oso itself checks about once a day; when there is a new build it downloads and installs
  it in the background, and once that is done it asks the person to restart. Updates are the
  user's responsibility for now.

This answer to Q9 changes "Updates and signing" above: oso itself reaches the network for the
check and the download, and an install in the background cannot sign with the author's
Developer ID. Four points follow from it and go to the author before B0: how wide ADR 0010's
amendment is and what does the network; how a framework oso did not sign passes library
validation; whether an automatic install crosses an API hash; and how a download is verified
and rolled back. Their answers will replace that section.

The author's answers on those points, on 2026-11-30, through the orchestrator:

- **What reaches the network:** `/usr/bin/curl`, started through `oso-platform::process` with
  fixed arguments, about once a day, to fixed hosts only. oso keeps no network code of its own;
  ADR 0010's amendment names these runs besides CEF's own network for pages.
- **Pinning against updating:** only a build with the API hash oso was built for is installed
  on its own. A build with another hash makes oso say that oso itself needs updating. If E3
  shows a later framework serves an earlier client's API version, this widens to installing
  any build that serves oso's API version.
- **Verifying a download:** against a list in oso's repository. A scheduled CI job reads
  Spotify's build index, downloads the build, checks the index's SHA-1, and writes the version,
  address, SHA-256, size and API hash as lines of text to a branch of their own. oso fetches the
  list and the build, and installs only what matches. The workflow under `.github/` and its
  token are protected and are asked at their pull request. A version that fails on its first
  load is rolled back to the one before, and never installed again.
- **Signing and library validation:** Spotify's builds as they are, with
  `disable-library-validation` only on oso and the helpers of builds with the feature, and the
  SHA-256 check against the list before loading. The author asked whether building CEF
  themselves would help; most of the lag is CEF's own branch catching up with Chrome, so it
  would gain hours, or a day or more only by moving Chromium ahead of CEF at hours of building
  each week. Not now: the list records when each build appears, and building is revisited if
  the lag proves too large, or if H.264 or DRM is wanted.

E2 then showed that the framework cannot stay outside `oso.app` (Chromium's sandbox reads only
inside the main bundle), so the last answer could not hold as given. The author's answer, on
2026-11-30, through the orchestrator, replaces it:

- **Installing:** oso downloads and verifies in the background, then asks "Install CEF
  <version> and restart?". When the person accepts, an APFS clone `oso.app.new` gets the
  framework and is signed again from the inside out with the identity that signed the
  install; no build. `oso-restart` swaps the clone in; if anything fails, the old `oso.app`
  stays.
- **Entitlements:** a Developer ID install has no `disable-library-validation`; a
  local-certificate or ad-hoc install has it. The renderer helper has `allow-jit` in every case.
- **Q7 widens** as E3 showed: oso pins one API version, and the list gives each build's
  `CEF_API_VERSION_MIN` and `CEF_API_VERSION_LAST`.

"Updates and signing" above is written from these answers.

Before the step that needs them:

- **Q3. Credentials (B4).** (a) Only 1Password; CEF's password manager and autofill off.
  **Recommended.** (b) Also CEF's own password store.
- **Q4. The agent (B6).** (a) Its own pages only, in a context of its own, on a list of sites,
  reading, clicking and typing, no scripts, uploads or downloads, every act logged; a person's
  page only when lent. **Recommended.** (b) Also the person's pages on listed sites. (c) No
  limit.
- **Q5. Downloads (B4).** (a) `~/Downloads`, a number for a taken name, quarantined, never
  opened. **Recommended.** (b) Ask where, each time.
- **Q6. Which sites (B4).** (a) The first time a site (its registrable domain) is opened, a
  question: oso, Brave, or always oso; remembered in `config.toml`. **Recommended.** (b) Every
  site in oso, with a list that goes to Brave. (c) Every site, no list.
- **Q10. Floats over a page (B3).** (a) The page's snapshot under the float. **Recommended**
  to start; E6 measures it. (b) A second, transparent layer over the page for floats only,
  which is more work in `oso-render`.
- **Q11. Page keys (B3).** Outside a text field: `f` link hints, `F` hints into a new page,
  `l` and `r` back and forward, `g` reload, `&` open in Brave, `w` copy the address, as eww and
  Vimium name them. **Recommended**; the author may change them before B3.
- **Q12. Extensions (B5).** (a) uBlock Origin Lite and 1Password only. **Recommended.** (b)
  Others the person lists.
- **Q13. Codecs (B4).** (a) Accept no H.264 and no DRM; such sites go to Brave.
  **Recommended.** (b) Build CEF with them, which means building Chromium.

## Unknowns and the experiments

Each is small and timed, in a new empty scratch directory, with what was downloaded treated as
untrusted. A window is shown only after the orchestrator gives a window slot; no real key
events are sent. The author's keychain and signing identity are not touched by a session:
where a signature by the Developer ID is needed, the session prepares the step and the author
runs it.

B0's experiments ran on 2026-11-30 with a stand-in: a small app in Objective-C over CEF's C
API, which loads the framework with `dlopen`, renders one page without a window (windowless
rendering, `LSUIElement` and a policy that never lets it become active), runs a JavaScript loop
and a WebAssembly module, and reports through the page's title. Builds 158.0.6, 158.0.3 and
156.0.32 from Spotify's index, each matching its SHA-1. All signatures ad hoc, with the hardened
runtime; a mock keychain; no key events.

- **E1. Entitlements: done, without a window and with one.**
  - No entitlements: `dlopen` is refused, "mapping process and mapped file (non-platform) have
    different Team IDs", though both are ad hoc.
  - The smallest set with which the page ran, the sandbox on: `disable-library-validation` on
    the main and every helper, and `allow-jit` on the renderer's helper only. Without
    `allow-jit`, renderers die: "V8 process OOM (Failed to reserve virtual memory for
    CodeRange)". The main needs no `allow-jit`.
  - With `browser_subprocess_path` set, CEF starts every child from that one helper; setting the
    program in `OnBeforeChildProcessLaunch` for `--type=renderer` moves renderers to their own.
    The GPU process and the utilities ran in the base helper; the Plugin and Alerts helpers were
    never started.
  - When the renderer failed to start, the stand-in's main fell too; oso must not (B1).
  - With a window (`parent_view`, Alloy, a window that was never key in an app never active),
    the same set ran the page and the GPU process: 107 ms from creating the page to its
    script's result. On quitting, Chromium starts a `--type=code-sign-clone-cleanup` helper,
    which outlives the main by a few seconds and then ends. Chromium's check of its own
    signature fails in the log (-67030, "invalid Info.plist"), ad hoc and with a Developer ID
    alike, without other effect seen; the same process checked from outside is valid, strict
    included. B1 finds out why.
  - The author's script signs with their Developer ID, no `disable-library-validation` and
    `allow-jit` on the renderer only, then asks for "Add Browser" in 1Password before the
    window opens. It loads the 1Password extension only after checking the downloaded CRX3:
    every proof verifies, the developer key gives the store's ID, the Chrome Web Store
    publisher key (an ECDSA key) is among them, and a copy unpacked afresh for the run is the
    payload but for the key added to `manifest.json`.
  - Its first runs, with the app under `~/Library/Caches`: the signature was a Developer ID
    one, the page loaded, and the native host started at each load, but 1Password refused the
    browser, as it had refused the probe (above): its sandbox could not read the app.
  - Its fifth run, with the app in `~/Applications/`, signed with the Developer ID and not
    notarized, without `disable-library-validation`: 1Password paired. The extension used the
    desktop app's unlock with no sign-in of its own, the items showed in the field, and the
    login worked. The page showed, and the run closed cleanly (`CefShutdown` 48 ms). So the
    table's Developer ID column is enough for 1Password, and notarization is not needed for it.
  - The windowed stand-in first pumped CEF from a loop of its own (`CefDoMessageLoopWork`
    without `external_message_pump`); the author saw pages painted late, or only on an
    event. With `cef_run_message_loop` it closed in 2 s. Closing needs care: `DoClose` returns
    0 and sets a flag, the window's `windowShouldClose:` then says yes, and taking CEF's view
    out of the window in `windowWillClose:` makes `OnBeforeClose` come; asking the browser
    again from `windowShouldClose:` loops. B1 builds the pump with `external_message_pump` and
    this order, and E4 measures painting.
  - Open: a PAC proxy script runs V8 in a utility process, which may need `allow-jit` (B1).
- **E2. The framework outside the bundle: refused.** With the framework in a directory beside
  the app, every helper's `dlopen` of it was blocked ("file system sandbox blocked open()").
  Chromium's sandbox profile allows `(subpath (param bundle-path))`, the main app's own bundle.
  Setting `main_bundle_path` to another bundle, putting the helpers there too, and loading the
  framework before starting the sandbox (renderers then crashed) did not help. So the framework
  goes inside `oso.app`, and the author chose the clone and the swap.
- **E3. Versions: a later framework runs an earlier client.** A client built from 156's headers
  for API version 15600 ran on 158.0.6's framework; one built from 158's headers for 15600 ran
  on 156.0.32's; 158.0.3's client ran on 158.0.6. A client for 15800 on 156's framework got a
  null `cef_api_hash` and was refused before any other call. CEF's headers say explicit API
  versions are "back/forward compatible with a specific range of CEF versions"; 158 serves 13300
  to 15800. Q7 widened.
- **E4. The pump in oso's run loop.** With a busy page (an animation, a long page scrolling),
  the time per `CefDoMessageLoopWork` and oso's key-to-photon p99 (8 ms budget).
- **E5. The input method.** Japanese input in a page's field with the author's 英数 and かな;
  the author checks by eye, as the probe could not.
- **E6. Snapshots.** How long `Page.captureScreenshot` takes for a full pane, and how a float
  looks over it; if too slow, a prototype of Q10 (b).
- **E7. Restarts and leftovers.** A `kill -9` of the main: do the helpers end, and how soon? A
  second process on the same profile: what error? Mach ports and WindowServer connections over
  20 starts and quits, with the method the `windowserver-ports` session finds.
- **E8. Memory.** All processes' memory for 1, 5 and 10 pages, and after discarding.
- **E9. Starting: done**, on an Apple M5 Pro.
  - SHA-256 of the framework's 233 files, 355 MB, with CommonCrypto: 126 to 164 ms.
  - `dlopen` from a worker thread works, and `CefInitialize` then succeeds on the main thread.
    The first `dlopen` of a newly written framework took 4.3 s, and 1.3 s for a fresh copy,
    as the system looks at new code once; later ones took 11 to 20 ms.
  - `CefInitialize`: 40 to 70 ms, on the main thread, once.
  - From creating a page to its script's result: about 100 ms. `CefShutdown`: 35 to 90 ms.
- **E12. Signing in place** (B7): that `codesign` on a clone keeps the designated requirement,
  so that Files & Folders grants and the cookie key stay, with the local certificate; the
  author runs it, as it uses their keychain.
- **E10. On disk.** Does a download get the quarantine attribute? How does the cookie key
  behave with a Developer ID signature: one Keychain question, or none?
- **E11. 1Password.** Filling works (E1); saving, and a page opened before unlocking, after a
  reload, are left. Its
  log, under 1Password's group container, says why a browser is refused; a session reads it
  only with the orchestrator's leave, and nothing else there.

Other risks:

- **CEF's lag and lack of Safe Browsing** remain; Q6 and the updates make them smaller, not
  gone.
- **Size:** about 1 GB on disk with the feature (the bundle, the one kept for rollback and a
  verified download).
- **The `NSApplication` subclass** changes the class of every oso's `NSApp` built with the
  feature; the window layer's tests run with it in B1.
- **Debugging:** an installed oso with the hardened runtime cannot be attached to, nor its
  helpers; debugging the browser uses a dev build.
- **`disable-library-validation`** is given up on local-certificate and ad-hoc installs only;
  the signature check before loading stands in for it against a broken or swapped framework,
  not against a process of the same user.
- **The first page after an install** may wait a second or more while the system looks at the
  new framework (E9).

## Consequences

- oso can show web pages in its own panes, with its keys, its buffers and its agent channel,
  and without a second app.
- Builds without the feature are unchanged in size and in what they do.
- oso's "no network" becomes "no network code of oso's own"; its security now depends on
  keeping CEF current, which the daily updater and the age warnings make a routine, and which is
  the person's own responsibility for now.
- A browser build costs about 1 GB on disk, and installing a CEF update signs oso again with
  the install's identity, with the person there. With a Developer ID, library validation stays
  on; with the local certificate or ad hoc, it is off for oso and its helpers. 1Password needs
  the author's Developer ID; the browser alone does not.

## Alternatives considered

- **CEF's Chrome style** (a CEF Views window, or moving its view into oso's window): the probe
  could neither embed nor show it.
- **CEF's windowless rendering** into oso's Metal layer: floats would draw over pages, but the
  input method, scrolling and speed are known weak points of windowless mode, and the author
  chose `parent_view`. It stays the fallback for Q10.
- **`WKWebView`:** small, updated with the system, but no Chrome extensions (no uBlock Origin
  Lite, no 1Password) and no CDP.
- **Driving an external Chrome through CDP:** a port, a second app in the Dock, and windows
  oso does not own.
- **Building Chromium or CEF ourselves:** hours per build, and every security update would be
  oso's to build.
- **Servo:** not yet able to run the sites the author uses.

## As built

### B1a. The bindings and loading

- `oso-browser` holds CEF's C API as 99 generated files under `src/capi/`, one module per
  header, the largest split in parts to keep each file under the 600-line limit (`types` in
  four; `browser`, `v8` and `values` in two), from 158.0.6's headers
  with `CEF_API_VERSION=15800` and bindgen 0.73.2, by `capi/generate.py`; since regenerated
  from 158.0.7's, whose headers differ from 158.0.6's only in `cef_version.h`'s numbers and
  two dated comments in `cef_api_versions.h`, so only `capi.rs`'s line naming the version
  changed. A build under the same API version needs no regeneration. Functions are left
  out: an `extern` block would break the rule that keeps them in `oso-platform`, so CEF's
  functions are found with `dlsym` and called through pointers. bindgen's own checks of each
  struct's size, alignment and field offsets are kept. A test checks that the bindings were
  generated for `API_VERSION`.
- `Framework::load` checks the bundle's signature (`oso_platform::signature`), loads the
  library (`oso_platform::library`), then calls `cef_api_hash(15800, 0)` first and compares
  it with the hash from the headers. Off macOS it says the browser is unsupported.
- The signature check and `dlopen` read the bundle at two moments. Whoever could swap the
  framework in between can already write `oso.app`; with a Developer ID, library validation
  also refuses another signer at `dlopen` itself.
- Both `oso-platform` modules sit behind its own `browser` feature. As first built,
  `oso-browser` asked for it unconditionally, so a build of the whole workspace (`just install`,
  and the release build `just release-safety` checks) turned it on for oso too, as Cargo unifies
  the features of crates built together, and linked the Security framework into an oso built
  without the browser. Now `oso-browser` has a `browser` feature of its own that alone turns on
  oso-platform's, and only `oso`'s `browser` feature turns that on; without it, `oso-browser`
  builds only its types and `Framework::load` says it is unsupported. `just release-safety`
  checks that the release build enables neither feature and links no Security framework, after
  checking that a build with `oso`'s feature does both.
- Checked by hand, outside `just`: 158.0.6's framework, signed ad hoc, loads in 0.14 s with
  its files in the page cache (the signature check, `dlopen` and the hash); 156.0.32's is
  refused, as it does not serve 15800.

### B1c. The window layer

Built in `oso-platform::window`, behind `oso-platform`'s `browser` feature, with no CEF type:

- **The app's class:** `OsoApplication`, a private `NSApplication` subclass with
  `isHandlingSendEvent` and `setHandlingSendEvent:`, its `sendEvent:` marking itself handling
  around `[super sendEvent:]` and putting back what was there. It conforms to `CrAppProtocol`,
  `CrAppControlProtocol` and `CefAppProtocol`, which oso registers by name before CEF is
  loaded; the runtime then gives CEF's references to them these. oso never calls
  `NSApplicationMain`, so `NSPrincipalClass` does not make the class: `window::run` asks the
  subclass for the shared application before anything else does, in a bundle and in a bare
  binary alike. The `Info.plist` key waits for B1b's bundle, in builds with the feature only.
- **Keys:** while a view inside a child view has the keyboard, the app's `sendEvent:` asks the
  handler first (`Handler::claims_key`, false by default). A key it claims takes oso's own
  path, the input method included, and the page never sees it. A change of the modifiers is
  noted for oso and still goes to the page.
- **The pump:** `Control::start_pump(fallback, work)` gives a `Pump`, which any thread asks
  with `schedule(delay)`. A run-loop timer in the common modes runs `work` at the earliest
  time asked, and at the latest `fallback` after it last ran. `work` never runs inside the
  handler or inside itself: a run due then comes once it returns. None runs after
  `Handler::exiting`; `Control::stop_pump` stops it before then.
- **Child views:** `Window::add_child_view` gives a `ChildView`, a subview of oso's view
  whose `view_ptr` is the `parent_view`. `set_frame` takes pixels from the top left and sizes
  the views inside to fill it; `set_hidden`, `focus` (to the first view inside), and `remove`,
  as dropping it does, act at once, so that `Handler::exiting` can take a page's view out
  before pumping for `OnBeforeClose`. `Window::focus_oso` gives the keyboard back, and
  `Window::child_has_focus` says where it is. A key that comes while no view has the keyboard,
  the window itself having it after AppKit hid the view that had it, goes to oso's view (B3a).

### B7a. Fetching and verifying a build

The first half of B7, in `oso-browser`'s `update` module, behind the feature and on Apple silicon
only (the builds it fetches are `macosarm64`), with the host's thread in the tip crate's
`app/browser_update.rs`. The question "Install CEF <version> and restart?" and its notice are
B7b's, with installing; the age warnings below are here, as the check already knows what they
need.

- **When:** a thread of its own, `oso-browser-update`, wakes 5 minutes after start and then every
  hour. It checks when the last check that read the list is a day old, by the time of
  `browser/last-check`, and not within 3 hours of one that failed; and at once when
  `browser-update-check` (`Person`, as it starts `curl` and `tar`) asks. `[browser] update =
  "off"` in `config.toml` stops the daily look, from the thread's next wake; the command still
  checks. A test's app starts no thread.
- **One at a time:** a check holds a lock on `browser/lock`; while another instance holds it,
  the check says so and does nothing.
- **Bounded runs:** curl and tar run in a session of their own, with no input and their output
  thrown away (their exit code says why they failed; tar's messages would quote the archive's
  names), and are killed with their group once they pass their time, or once what they wrote
  passes its size, which the worker looks at five times a second: a program's own limit does not
  always hold (curl's `--max-filesize` on a body of no length, before curl 8.4).
- **curl:** `/usr/bin/curl -q --proto =https --proto-redir =https --tlsv1.2 --fail --silent
  --connect-timeout 20 --max-time T --max-filesize N --output <file> --url <address>`, with no
  redirect followed and no `.curlrc` read. The list comes from
  `https://raw.githubusercontent.com/wakamenod/oso/cef-builds/cef-builds.txt`, at most 1 MiB in
  60 s; a build from the address its line gives, which must be the one made from its version on
  `cef-builds.spotifycdn.com`, at most the list's size in 15 minutes.
- **The list:** each `cef` line is checked against the format (9 fields, the version's shape,
  the address, a size up to 400 MiB, a lowercase SHA-256, both dates); a broken line is
  skipped and counted, other kinds are skipped. The builds tried are those newer than the
  newest kept whose API range holds 15800 and that `cef/bad` does not name, newest first by
  version, CEF's three numbers then Chromium's four: if one fails to verify, the next is tried,
  two at most a check, so that a newer build that never verifies does not hold back the one
  before it.
- **Verifying:** in `browser/fetch-<random>/`, a new private directory: the size and the
  SHA-256 (CommonCrypto, through `oso_platform::signature::file_sha256`) against the list; then
  `/usr/bin/tar -x -j --no-same-owner --no-same-permissions --no-xattrs --no-acls --no-fflags
  --no-mac-metadata` takes out `cef_binary_<version>_macosarm64_minimal/Release/Chromium
  Embedded Framework.framework` alone, bsdtar refusing absolute names, `..` and writing through
  a link, within 10 minutes and 2 GiB; then a walk refuses anything but directories their owner
  may change, files with one name, and relative links whose `..` steps all come first and never
  leave the framework, past 20,000 entries, 2 GiB or a depth of 32. A name it reports is
  escaped. `libcef_sandbox.dylib` is in the framework's `Libraries/`, so nothing else is
  taken. What was taken out is only checked, then removed.
- **On disk,** as agreed with B1b: what is signed must be shown to come from a tarball whose
  SHA-256 and size the list gives, and a record of each file's hash would not show it, as the
  same user could rewrite it. So `browser/cef/<version>/` holds the tarball as fetched
  (`cef_binary_<version>_macosarm64_minimal.tar.bz2`), `source.sha256` (`<sha256>  <tarball's
  name>`), `entry` (the list's line, to show, not to trust) and `pending`, empty, which says the
  build waits to be installed; `just cef-unpack` keeps the same, without `pending`. Installing
  fetches the list again, checks a copy of the tarball against it, and takes the framework out
  of that copy afresh. A build is made in the work directory and renamed into `cef/`; a failure
  removes what it left and says why.
- **Pruning:** of the directories in `cef/` named as a version and holding its tarball, the
  two newest not in `bad` stay; the others are renamed to `browser/gone-<random>/` and then
  deleted, so that a copy from `cef/` never meets one half deleted. Anything else in `cef/` is
  left alone. A work directory left by an instance that ended is removed once 2 hours old.
  Removing makes each directory inside its owner's to change first, and follows no link.
- **What the person is told,** from what the check reports: a verified build (echo area and
  `*Messages*`); a failure with the chosen build (both); a failure before the list was read
  (`*Messages*`, both when asked); when the newest stable build no longer serves 15800, that oso
  itself needs updating (`*Messages*`); when the newest build kept is no longer the newest of
  those serving 15800, which build is newer (`*Messages*`), and louder from the 7th day after the
  first newer one was listed (by its `listed` date), as Chromium's fixes for an older build stop;
  and, when asked, that nothing is new. Until installing (B7b) says which build `oso.app`
  holds, the newest kept stands for it. The earlier "21 days" of a summary was never this
  ADR's.
- **Checked by hand,** into a new state directory under `~/Library/Caches`, removed
  afterwards: from the real list of three builds, 158.0.6 was chosen, fetched (141 MB),
  verified and unpacked in 26 s, its framework the same, file for file, as B0's by hand; a
  second check read only the list, in 0.06 s, and fetched nothing.

### B1b. The helper and CEF inside `oso.app`

- **The helper's life** is `oso_browser::run_helper`, in `oso-browser`'s `helper` module. It
  finds the framework as the fourth parent of its own executable, its links resolved
  (`…/oso.app/Contents/Frameworks`), refusing a path that is not absolute or holds `.` or
  `..`, or whose parents are not `MacOS`, `Contents`, an `.app` and `Frameworks`. It
  loads the framework's `Libraries/libcef_sandbox.dylib` and starts the sandbox with
  `cef_sandbox_initialize` before anything of CEF's is loaded (E2); then loads the
  framework's library, checks `cef_api_hash` as `Framework::load` does (the same function),
  and runs `cef_execute_process` with no app.
  `cef_sandbox_destroy` follows when CEF's process returns. It does not check the framework's
  signature, which would hash 355 MB in every helper: the framework is in oso's sealed bundle,
  the main process checks it before it starts CEF, and a Developer ID install has library
  validation too. A helper has no logger, so a failure is told by its exit code: 90 no browser
  in this build, 91 not inside a helper app in `Contents/Frameworks`, 92 an argument with a
  NUL byte, 93 no `libcef_sandbox`, 94 the sandbox did not start, 95 the framework not
  loaded, 96 another API version or hash, 97 no process type in the arguments. A helper run by
  hand with no arguments ends with 97, past the sandbox, the framework and the hash check.
- **`oso-browser-helper`** is a bin crate whose `main` exits with `run_helper()`. Its
  `oso-browser` dependency is optional behind its own `browser` feature, and the binary has
  `required-features = ["browser"]`, so a build of the workspace neither makes it nor turns
  oso-browser's feature on for oso. Building `oso-platform` in, it links the system frameworks
  oso does (AppKit, Security and others) though it calls none of them; CEF's framework links
  AppKit anyway.
- **The bundle:** `packaging/macos/browser-bundle.sh` holds the steps; `OSO_BROWSER=1 just
  install`, `just dev-bundle` and `just cef-unpack` call it. In `Contents/Frameworks`: `oso
  Helper.app` and `oso Helper (Renderer).app` (ids `io.github.wakamenod.oso.helper` and
  `….helper.renderer`, `LSUIElement`, from `packaging/macos/Helper-Info.plist`), each with the
  helper binary under its own name, and the framework, copied with `ditto`. They are signed
  from the inside out, the hardened runtime on and no timestamp: the framework's
  `Libraries/*.dylib`, the framework, both helpers, then the app, without `--deep`. The kind of
  signature is ad hoc for `-`, else read from the framework once signed (`Authority=Developer ID
  Application:` or not), and picks the entitlements of the table from
  `packaging/macos/entitlements-{dlv,jit,jit-dlv}.plist`. The install's check of the
  entitlements becomes, with the browser, a check of every Mach-O, the framework's libraries
  included, against the table, and of the hardened runtime on each; a Mach-O in the bundle
  that was not signed there fails it, and so does a signature whose entitlements cannot be
  read.
- **What is kept in `cef/`,** replacing the layout first agreed with the updater (the
  framework extracted, with `source.sha256`): `cef/<version>/`, mode 0700, holds the tarball as
  it was fetched, `<dist>.tar.bz2` with `<dist>` = `cef_binary_<version>_macosarm64_minimal`, and
  `source.sha256` (`<sha256>  <dist>.tar.bz2`); the updater adds `entry`, its line of the list,
  and `pending`. Nothing extracted is kept. The author decided that whatever an install signs
  must be shown to come from a tarball whose size and SHA-256 are in the builds list, since a
  process of the same user can write anything in the state directory, `entry` and
  `source.sha256` included.
- **The trust anchor is the builds list,** fetched afresh by each install from the
  `cef-builds` branch on GitHub, over HTTPS, with the updater's rules: `/usr/bin/curl` with
  `--proto =https`, `--proto-redir =https`, `--fail`, at most 1 MiB in 60 s, into a new empty
  directory. It is the `just` recipe that runs `curl`, not oso, so oso still has no network
  code of its own. The list must be printable ASCII, and every entry must match its format.
  Without the list, as with no network, the install refuses before it signs anything, and
  says why.
- **`OSO_BROWSER=1 just install`** builds only `oso` and `oso-browser-helper`, with both
  `browser` features, so no other crate's features unify with them. It takes the newest
  version directory (`sort -V`) under the state directory's `browser/cef/` (`$OSO_STATE_DIR`
  when absolute, as oso reads it) that holds its tarball and is not in `cef/bad`, ignoring
  `pending`. With none, it installs the helpers without a framework and says so. With one, it
  needs exactly one line of the list for that version, whose address names that tarball and
  whose API versions hold oso's; it copies the tarball into the install's stage, checks the
  copy's size and SHA-256 against that line, and extracts from the copy only, so nothing it did
  not check is signed. Anything that does not match is refused, with the reason, and there is
  no falling back to an older version. When the list has a newer build that serves oso's API
  version, the install says so: a note at install time only, apart from the warnings oso itself
  gives about an old build (7 days, under "The API version"). `Contents/Frameworks` is swapped
  in through an aside name, as `Resources` is; an install without the browser removes one a
  browser install left, and is otherwise as before.
- **Extracting,** at an install and at `just cef-unpack`, takes from the tarball only
  `*/Release/Chromium Embedded Framework.framework`, without owners, extended attributes, ACLs
  or flags. bsdtar strips a leading `/`, refuses `..` and does not extract through a link; then
  any link, special file or file with other names is refused, and the top directory must be
  `<dist>` alone, holding the framework's library and `Libraries/libcef_sandbox.dylib`.
- **`just cef-unpack TARBALL SHA256`** stays, for a build fetched by hand: it takes a tarball
  named `<dist>.tar.bz2`, copies it into a new directory under `cef/`, checks the copy's SHA-256
  against the one given, extracts it once to check it as above and discards what it extracted,
  writes `source.sha256`, and renames the directory to `cef/<version>/`, refusing one that is
  there. `browser/` and `cef/` are made mode 0700. 158.0.6's tarball takes about 6 s; an install
  checks it against the list as any other.
- **`just dev-bundle`** builds `oso` with `dev` and `browser`, and the helper, into
  `target/dev-bundle/oso.app`, signed ad hoc. Only when the newest version kept is another than
  the one it last put there (`target/dev-bundle/cef-version`) does it check it against the list
  as an install does, extract it and sign the framework again: 9 s then, 0.8 s otherwise.
- **No `NSPrincipalClass`,** where "The crates" (`oso-platform::window`) and the change to
  ADR 0187 name one: B1c's `window::run` makes `OsoApplication` the shared application before
  anything else asks for it, so the key is not needed, and a build without the browser has no
  such class to name. `oso.app`'s `Info.plist` stays as ADR 0187 has it, and
  `Contents/Frameworks/` holds CEF and the two helpers.

### B1d. The first page inside oso

- **`oso-browser`** gains `runtime` (`Framework::initialize`, `Cef`), over `handlers` (the
  objects CEF calls back), `strings` (CEF's UTF-16 strings) and `table` (the framework's
  functions, found with `dlsym`). `Settings` holds only paths: `oso.app`, the profile
  (`browser/profile/`, both CEF's root cache path and cache path) and the log
  (`browser/log/cef.log`, at warning level). The rest is fixed inside: the sandbox on, an
  external message pump, no remote debugging port, the helpers of `oso.app`, and
  `command_line_args_disabled`, so CEF reads none of oso's own arguments; the browser process
  is given its program alone. `Cef` is neither `Send` nor `Sync`, and `Framework::initialize`
  is an `unsafe fn`: it must run on the main thread, with oso's `NSApp`, once per process.
  `Cef::shutdown` gives the `Cef` back while a page is still open.
- **Handler objects** are made once and live for good, as CEF starts once per process, so they
  count no references; a structure CEF hands oso in a callback comes with a reference, which oso
  gives back. CEF starting once is kept by the host, which never goes back from failed or ended
  to loading: a `static` guard would be global state, which the architecture test refuses.
- **The switches:** `OnBeforeCommandLineProcessing` drops from the browser process every switch
  not on oso's list, which holds those CEF writes from oso's settings and oso's own:
  `--use-mock-keychain`, `--disable-component-update`, and `MediaRouter` and
  `DialMediaRouteProvider` added to `--disable-features`, as the media router looks for devices
  on the local network, which macOS asks the person about (since "What CEF reaches on its own",
  three more features, for connections to Google no page asked for). Each dropped name is
  logged. With 158.0.6 the only one dropped was
  `--disable-signin-promo-on-avatar-pill-for-testing`.
- **The mock keychain** keeps CEF from writing a key into the person's keychain while a check
  runs, so until the cookie key's step (E10) the profile's cookies are encrypted with CEF's
  fixed key. Only the dev commands open pages so far; which key the profile uses is to be
  decided before B2.
- **Starting:** the first `browser-dev-open` starts a thread, `oso-browser-load`, which finds
  `oso.app` from its own executable (a bare binary has no browser and says so), opens
  `browser/`, `profile/` and `log/` as `PrivateDir`s, as the updater opens `browser/`, and runs
  `Framework::load`, which keeps the bundle it checked: `initialize` refuses a framework other
  than `oso.app`'s. The UI thread then starts the pump and calls `CefInitialize` from
  `before_waiting`, when no event waits, and opens the page that waited; the echo area says
  "Starting the browser…" meanwhile. While a restart holds, going or still taking over, CEF
  does not start, also when it was loaded before. B7b's look at a bundle on trial goes in that
  thread, before the load (agreed with B7b).
- **The pump:** B1c's `Pump`, its fallback 1/30 s while CEF runs (later only while a page is
  open, B2, and up to 1 s while the browser is quiet); once CEF has ended it is
  stopped at the next `before_waiting`. `OnScheduleMessagePumpWork` asks it from any thread. Its
  work calls `CefDoMessageLoopWork`, then takes out the views of pages whose `DoClose` came; a
  dev build counts each call's time, and logs the counts, with the calls per second, when the
  pages close and when CEF ends. `create_browser_sync`'s time is logged too.
- **A page** is a child view over the selected window's text, in pixels, and CEF's view inside
  it at the same size in points; it follows the window's size after each event, and closes
  when its window goes. It never has the keyboard: while a page would, the host claims every
  key (`Handler::claims_key`), as keys for pages are B3's. Popups are refused; until B4's
  prompts, a page's JavaScript dialogs are suppressed, a question before it is left is
  answered "leave", and a file chooser is cancelled, so that CEF opens none of its native
  dialogs, which would run in a nested run loop over oso's window. A null browser from CEF is
  ignored.
- **Closing a page:** `CloseBrowser` without asking the page's scripts; `DoClose` returns true,
  unlike E1, where the browser was a window of its own: here it is a child view, and false would
  have CEF ask oso's window to close. oso takes the view out, and `OnBeforeClose` follows once
  CEF's view is freed. B1c's `ChildView::drop` now frees the view inside an autorelease pool
  of its own: during `Handler::exiting` no run loop drains the pool around it, and the view,
  and with it CEF's, stayed alive, so the pages did not close within the limit.
- **Ending, on exit:** every page is closed, then `CefDoMessageLoopWork` is called directly,
  with a 2 ms sleep between calls, until every `OnBeforeClose` has come, at most 1 s, then
  `CefShutdown`. Past 1 s, `CefShutdown` is not called, as CEF stops when shut down with a
  browser open, and the process ends; its helpers follow it. A `CefShutdown` that never
  returned would hold the exit: oso has no watchdog on its own exit (only `oso dev`'s
  supervisor has one), so the person would force it to quit. Not seen.
- **Ending, before an `oso-restart`:** in `start_the_restart`, before the restart's thread
  starts and after the native sessions have ended, every page is asked to close, and the
  restart waits, as it waits for the native sessions, with no wait on the UI thread: the pump
  goes on, and once the last `OnBeforeClose` has come, the restart's checks run again,
  `CefShutdown` is called and the thread starts. The new instance then finds the profile free,
  and a bundle B7b swaps in starts no helper of this one. If a page has not closed in 1 s
  (5 s since "The pages before a swap, as amended"),
  `CefShutdown` is not called, the restart stays ("the browser's pages did not close"), and
  the browser runs on. After `CefShutdown`, a restart that stays leaves the browser off in
  this instance, which says so, until oso restarts: a restart can still stay after it, when its
  thread does not start, the new instance stays, or the exit is refused. With the dev commands
  only, that costs little; for B2's page buffers, open: call `CefShutdown` later, at the last
  point before the new instance or B7b's swap touches the profile or the bundle, or say what a
  page buffer shows while the browser is off. A new instance refuses to load CEF while it
  still takes over. `CefShutdown` itself cannot be bounded on the main thread; its time is
  logged before and after.
- **Another process on the same profile** (E7): CEF refuses to start in it with exit code 24
  and tells the first, whose default answer opened two windows of Chromium's own in that
  first oso, and shutting that oso down with them open stopped it. `OnAlreadyRunningAppRelaunch`
  now does nothing, and the second oso says "another oso runs the browser on this state
  directory's profile".
- **A renderer that dies** is said in the echo area and the log; the page stays, blank, and oso
  goes on.
- **What CEF spawns** goes to the log as a spawn line, `oso-process-spawn: CEF starts its
  "<type>" helper "<path>"`. Renderers ran from `oso Helper (Renderer)`, the GPU process and the
  utilities from `oso Helper`.
- **The dev commands,** in builds with `dev` and `browser` only, both `Person`:
  `browser-dev-open` reads an address, `http:` or `https:` with `://`, `data:` or
  `about:blank` (this is the dev command's rule, not B4's), and `browser-dev-close`; the host
  checks the address again before it opens one. `just release-safety` checks on Apple silicon
  that a dev browser build has `browser-dev-open` and a release build with the browser does
  not: it failed with the commands' `dev` gate taken out, and passed with it. oso-core has `BrowserRequest` and `Editor::request_browser` and
  `take_browser_requests`, which B7b extends.
- **The helper's signature:** not checked before it loads `libcef_sandbox`: checking that small
  library alone would not cover the framework loaded after it, and checking the framework is the
  per-helper hash B1b refused. oso's own process loads only the framework `Framework::load`
  checked; it gives the helpers' paths to CEF and loads nothing from where they are.

Checked in the app on 2026-12-01, with `just dev-bundle` (ad hoc, 158.0.6) and a scratch state
directory, through the dev socket, without key events; about ten starts, and one page from the
network:

- The author looked at the window: a page showed over the window's text, the modeline and the
  echo line stayed oso's, and an animated page drew without stalls.
- E9: `Framework::load` took 124 to 144 ms with the framework cached, and 1.24 to 1.34 s for a
  framework just copied by `just dev-bundle`, on the loading thread; `CefInitialize` took 36
  to 58 ms (8 starts), once, on the UI thread with no event waiting.
- Ending: pages closed in 0.8 to 5.4 ms; `CefShutdown` took 22 to 52 ms, on exit and before an
  `oso-restart`, after which the new instance started CEF on the same profile and opened a
  page. No helper was left after any exit.
- E7: after `kill -9` of oso with a page open, its five helpers had all ended within 0.03 s.
- A renderer killed: oso went on and said why. No framework in `oso.app`, and 156.0.32's
  framework (validly signed, without API version 15800): the browser said why and stayed off,
  and oso went on.
- E4: key latency as the dev socket measures it, from the key's arrival to its frame, was
  p50 1.2 to 1.35 ms and p99 1.41 to 1.47 ms with a still page and with an animated one, as
  without one. One `CefDoMessageLoopWork` took p50 7 to 24 µs and p90 20 to 46 µs, but about 1
  in 100 calls took 10.0 ms, exactly (max 14.6 ms), whatever the page: that is, as read in
  CEF's source and not profiled, the time slice of its external pump (`MessagePumpExternal`),
  which runs CEF's tasks for up to 10 ms a call. It processes no event of AppKit's, so a key
  that comes meanwhile waits in AppKit's queue rather than being lost; one that comes inside a
  nested run loop of CEF's, such as a native dialog's (B4), would reach the window layer while
  the pump's work runs, which drops keys then. A key that waits for such a call is left out of
  the dev socket's numbers, so key-to-photon's p99 may pass 8 ms while CEF runs. Open, to be
  measured with real key events and decided before B2, whose page buffers open pages outside
  dev builds: when the pump runs relative to input (for example, not between a key and its
  frame), and how often it runs with no page.
- Unverified still: why Chromium's check of its own signature logs -67030 once at start (from
  outside, the process and the bundle are valid, strict included), and whether a PAC script
  needs `allow-jit` in a utility process (no PAC was at hand).

### B7b. Installing a build, trying it and rolling back

- **Asking,** as "Updates and signing" now says. The updater's thread, at start and after a
  check that kept a build, finds the newest build marked `pending`, not `bad` and newer than the
  one `oso.app` holds (`update::waiting`). The question opens through
  `Dispatcher::read_for_host` and reads text, which `browser-update-install-answer` takes:
  `yes` or `no`, anything else asking again. `C-g` counts as `no`. `browser-update-install`
  asks at once; `*Messages*` keeps the question's version and SHA-256 too, as the float may cut
  a long line. The SHA-256 shown is the list's, fetched for the question on a thread of its own
  (`update::confirm`, kept 10 minutes), never one kept in the state directory; without the
  list the question is not asked, on its own until the next check. Staging then needs the list,
  fetched again, to give that same SHA-256.
- **Which build a bundle holds:** `Contents/Resources/cef-version`, one line, the list's
  version, sealed with the bundle. `browser-bundle.sh assemble` writes it when it puts a
  framework in, and staging writes it in the copy. The daily check's report and its warnings
  now go by it, and by the newest build kept only in a bundle that does not say.
- **Staging** (`update::stage`, on `oso-browser-install`), holding `browser/lock` and the note's
  lock: the list fetched again and read as `browser-bundle.sh verified` reads it (printable ASCII,
  every line but a comment in the format, exactly one line for the version, its address made
  from the version, its API range holding 15800); the kept tarball copied into a new work
  directory, the copy's size and SHA-256 checked against that line; the framework taken out of
  the copy by B7a's `tar` and walk, then refused if `<dist>` is not alone, if anything in it is
  a link, or if its library or `Libraries/libcef_sandbox.dylib` is missing. `oso.app` is cloned
  to `oso.app.new` (`clonefile`, links not followed, owned by the person), which must have both
  helpers; its framework is replaced and `cef-version` written. A copy already there is removed
  only if the note names it as oso's; any other stops the install.
- **Signing,** with `/usr/bin/codesign` through B7a's bounded runs, ten minutes each as the
  keychain may ask, with `browser/lock` and the note's lock let go, so that a daily check is
  not held up while the person answers the keychain: in `browser-bundle.sh sign`'s order and options, `-s` the leaf certificate's
  SHA-1 or `-` (`signature::own_signer`; a Developer ID by the leaf's common name, as the shell
  reads `Authority=`), and the entitlements of the table from the same plists, embedded in the
  binary. The view helper beside oso (ADR 0231) is signed after the helpers, as
  `app-bundle.sh sign-view-helper` signs it: its own identifier, no entitlements (added
  2026-12-11; before, a copy that held it was refused). Then, as `browser-bundle.sh check`:
  every Mach-O in the copy, by its magic, one of those signed; each with the hardened runtime and exactly its entitlements, read through the
  Security framework, entitlements in another form refused rather than read as none
  (`signature::check_entitlements`); the copy and its framework valid, strictly and with their
  nested code, as this app is signed; and `codesign --verify --strict --deep`. Any failure
  removes the copy, and the message names the step.
- **The note,** `browser/install`, one field a line: the state, the version, the app's path, and
  the device and inode of `oso.app`'s and `oso.app.new`'s main executables. A note whose path or
  identities no longer match, as after `just install`, swaps nothing. It is dropped, unless
  `oso.app.new` is still the copy it names: then it goes on saying only that, so that the next
  install may clear the copy (the author, 2026-12-31; ADR 0212, "As built (what a note proves,
  2026-12-31)"). It is
  written whole and renamed, under `browser/install.lock`. It never decides what is signed; a
  forged one can at most ask for a swap of a copy that must first be signed as this app is.
- **The swap:** staging ends with `oso-restart`. Its thread runs a `Before` step the UI gives it
  (`carry::going::Start::before`) before the binary check and the start: `update::swap_in`
  checks the copy again, swaps it in with `renamex_np(RENAME_SWAP)`, and notes `swapped`. If this
  instance stays (the new one did not start, or did not take over), the swap is undone and the
  note is `staged` again; a later `oso-restart` swaps it then. B1d ends CEF before the
  restart's thread starts, so no helper starts from the swapped path under the old main.
- **A lock just let go** may look held for a moment, as a child that another thread forked
  shares the open file until it execs: `browser/lock` is tried again for 250 ms before a check
  or an install says another oso holds it.
- **Trying:** the loader (B1d, `app/browser/start.rs`) calls `update::startup` before anything of CEF's, with the
  identity of its own executable read at start (`update::own_identity`, kept by the host, as a
  swap moves another file to its path), then `Trial::begin` just before loading, on its worker.
  It writes `trying` only after a swap. `done` notes `ok` and takes `pending` off; `failed`
  (loading refused, or `CefInitialize` returned 0) rolls back at once; dropping it unsettled,
  as when the instance ends before its first page, puts `swapped` back. The process dying
  between a successful `CefInitialize` and `ok`, under a millisecond, would roll back a good
  build; the author accepted it.
- **Rolling back:** `update::startup` finds `trying` left by an instance that never returned:
  the version goes to `cef/bad`, and `oso.app.new`, if signed as this app is, is swapped back.
  The note says `discard`: the next start removes the copy, if it is still the one the note
  names, unless the running process came
  from it, when the browser stays off and `oso-restart` runs the build before. `browser-rollback`
  asks `y`/`n` (a command's question), then marks the version `bad` and notes `back`; the next
  `oso-restart` swaps the build before in.
- **`just install`** with `oso.app.new` beside the bundle stops, and deletes it only with
  `OSO_DROP_ROLLBACK=1` and only if its `Info.plist` names oso's bundle id.
- **New public items:** `oso_platform::signature::{Signer, own_signer, check_entitlements}` and
  two `SignatureError` variants, `oso_platform::file_meta::{clone_tree, swap}`, all behind
  `oso-platform`'s `browser` feature; `oso_browser::update::{stage, Step, Waiting, waiting,
  installed_version, own_bundle, swap_in, Swapped, startup, Startup, Trial, roll_back,
  own_identity, Identity, confirm}`; and in oso-core, B1d's `BrowserRequest` gains `UpdateCheck`
  (B7a's own flag and its two methods fold into it), `InstallQuestion`, `InstallAnswer` and
  `RollBack`. Commands: `browser-update-install`, `browser-update-install-answer`,
  `browser-rollback`, `browser-rollback-confirmed`, all `Person`, with no key.
- **Checked** by unit tests on a stand-in `oso.app` in a scratch directory, its Mach-Os copies of
  `/usr/bin/true`, signed ad hoc with the real `codesign`: staging, the refusals, the swap and its
  undo, trying, the rollback at start and by hand, and a stale note.


### B2, before the pages: the pump's 10 ms calls

B1d measured about one `CefDoMessageLoopWork` in a hundred taking 10.0 ms. Before page buffers
open pages outside dev builds, the author asked for them to be fixed, or, failing that, written
down as a limit that holds only while a page shows.

- **Why:** each call runs `base::RunLoop::RunUntilIdle` over CEF's `MessagePumpExternal`
  (`libcef/browser/browser_message_loop.cc`), whose `Run` works until the next task is more
  than its time slice, 10 ms, past the call's start. Its `Quit` does nothing, so running out of
  work does not end the call. With no task at all, it counts the next as due now, so a call
  with nothing to do works on, doing nothing, for the whole 10 ms; with a task due within 10 ms,
  it works until that task has run, and on to the next, again up to 10 ms. `sample` of oso's
  main thread with an animated page showed those calls on the CPU, mostly reading the clock,
  never waiting.
- **The far task:** once CEF has started, oso posts a task of its own to the main thread an hour
  ahead, which posts itself again when it runs (`handlers::far`). With it, CEF always has a next
  task more than 10 ms away, and a call with nothing to do ends at once.
- **The fallback only while a page is open:** the pump no longer runs on a fallback of its own.
  While a page is open, the engine asks for a call within 1/30 s after each one (up to 1 s
  while the browser is quiet, see "The pump's fallback while the browser is quiet"); with none, CEF
  is called only when it asks. CEF's asked delays, whole milliseconds cut down from its next
  task's time, are made a millisecond longer, so that a call does not come before that task
  is due and wait for it.
- **Measured** with `just dev-bundle` (CEF 158.0.6) and a scratch state directory, an animated
  `data:` page, calls counted apart by why they came (dev builds log both):

  | | asked by CEF | the fallback |
  |---|---|---|
  | Before, page shown, 46 s | 7899 calls, p99 124 µs, 33 over 8 ms | 122 calls, 1 over 8 ms |
  | After, page shown, 46 s | 10931 calls, p99 102 µs, 24 over 8 ms | 121 calls, 4 over 8 ms |
  | Before, no page, 30 s | 11 calls, 2 of 10 ms | 880 calls, 7 of 10 ms |
  | After, no page, 38 s | 9 calls, max 1.1 ms | none |

  With no page, oso's main thread waited in the run loop for 99.9% of `sample`'s 30 s.
- **The limit:** while a page shows, CEF still holds the main thread for up to 10 ms about once
  a second (28 calls in 35 s of an animated page; 0.2% of calls), as it works towards a task
  due within its slice. oso cannot shorten CEF's slice or end its loop from outside. A key that
  comes meanwhile waits in AppKit's queue and is not lost, so key-to-photon may pass the 8 ms
  budget then, while a page shows. With no page open, CEF holds the main thread for no more
  than about a millisecond.

### B2, before the pages: the cookie key

The author's answer to Q2 holds from here: an installed oso encrypts its profile's cookies with
CEF's own encryption, its key in the person's keychain. Development, tests and every session's
checks keep the mock keychain, so that no session makes a keychain item or asks a question on
the author's Mac (the author's decision, 2026-12-01).

- **Which key:** the loading thread picks it before CEF loads. The keychain's only when oso is
  no dev build, `OSO_STATE_DIR` is not set, and oso is signed with a certificate (a Developer
  ID or the local certificate, as `just install` signs it); the mock in every other case: `just
  dev-bundle`, a scratch state directory, an ad-hoc signature (whose designated requirement is
  its hash, so the keychain would ask again after every build), or a signature that cannot be
  read. Tests never start CEF.
- **The item:** CEF's settings `keychain_service_name` and `keychain_account_name` (since API
  version 15600) name it `oso Browser Safe Storage`, account `oso`. Without them CEF uses
  Chromium's `Chromium Safe Storage` (the name is in 158.0.6's framework), which a Chromium
  installed beside would share, and its first use would ask the person whether oso may read
  Chromium's key.
- **The switch:** `--use-mock-keychain` is added only with the mock; without it, the browser
  process's command line drops it like any switch not on oso's list.
- **A profile for each key:** `browser/profile/` with the keychain's key, `browser/profile-mock/`
  with the mock's. Cookies kept with one key cannot be read with the other, and Chromium may
  drop those it cannot read, so a dev build run on the person's own state directory never opens
  the person's profile. The profile B1d's dev commands used, `browser/profile/` with the mock's
  key, is no longer opened by a dev build; the author had no profile with the keychain's key, so
  nothing of theirs was lost (approved 2026-12-01, through the orchestrator).
- **Not checked by a session:** the keychain item itself, and whether a Developer ID install
  is asked once or not at all (E10), as only the author's installed oso makes it. Unit tests
  cover the choice, the item's names in CEF's settings, and the switch.

### B2, before the pages: CEF ends later at `oso-restart`

B1d ended CEF before the restart's thread started, so that a restart which then stayed left
the browser off until oso restarted. With page buffers that would cost the person their pages
for nothing, so the author decided that CEF ends only once the restart is past its point of no
return, and that a swap of a CEF build (B7b) still happens with CEF ended and before the new
instance starts (2026-12-01).

- **A restart that swaps nothing** leaves CEF running. This instance ends it as it exits, once
  it has agreed to the restart's exit, the last step of the handover, in the same way as any
  exit: the pages close, at most 1 s, then `CefShutdown`. Until then the pages stay usable, and
  if the restart stays, they go on.
- **A restart that swaps a build in:** the restart's thread runs the swap (`update::swap_in`)
  before it starts the new instance, as B7b built it. Once the note says a swap is due and the
  copy is signed as this app is, and only then, `swap_in` calls back for CEF to end: the
  restart's thread asks the UI thread and waits, at most 10 s. The UI thread ends CEF at once if
  no page is open, or asks every page to close and ends it when the last has, as B1d did. Pages
  that have not closed in 1 s (5 s since "The pages before a swap, as amended", below) refuse
  the swap: nothing is swapped, the restart stays, and the browser runs on. A restart that stays
  after CEF ended for a swap leaves the browser off until oso restarts, as before; the swap is
  then undone too.
- **The new instance** could load CEF once the instance before had closed the pair. But that
  instance's restart thread closes the pair as soon as it has agreed to exit, before its UI
  thread has ended CEF, and a second process on the profile is refused (E7). So the loading
  thread of a new instance first waits until the instance before has gone, which makes this
  process launchd's child, at most 5 s; past that, the browser says that the oso before has
  not ended its browser yet. This holds for `oso-restart` only, whose new instance is the old
  one's child.
- **New public item:** `update::swap_in` takes `end_cef`, called just before the swap.

**The pages before a swap, as amended** (the author, 2026-12-25). A restart that swapped a build
in was often refused, as its pages "did not close in 1 s", and the time was not the cause. A page
shown in a window whose browser had closed got a new one at once, as any shown page without one
does, while another page was still closing. Nothing asked the new one to close. In a hidden
window, with a plain page and a heavy one shown side by side, 4 of 7 restarts were refused so,
each of the two pages opened again; with the change, none of 6, the pages closed in 0.3 s or less.

- From when the pages are asked to close until the restart stays, no page gets a browser: not
  one shown, not one opened away, not an agent's, and no spare view is set aside. If the restart
  stays with CEF running, the pages shown open again, and new windows are taken again.
- The pages have 5 s before a swap, not 1 s, as the UI thread goes on meanwhile; the echo area
  says "Restarting: the web pages close…". The exit keeps its 1 s, which holds the UI thread. The
  restart's thread still waits 10 s in all.
- Pages still open then refuse the swap as before. The echo area says how many, and to try again:
  the build stays staged, so the next `oso-restart` swaps it in. The swap is never forced, as a
  helper of this instance could then start from the swapped bundle.

### B2a. Page buffers

The author's choices for B2, through the orchestrator (2026-12-01): a page buffer is named
`*web: <host>*`, with `<2>` and on for a clash (V1); a host is always shown in its ASCII form,
punycode included (V5; narrowed to the buffer's name since "A page's address in its modeline",
whose site Chromium's spoof checks may show in Unicode); the dev commands go (V6); the modeline and what a restart carries are as
"Pages" says (V2, V4); a second window showing the same page shows oso's text, dimmed, and the
snapshot waits for B3, with the snapshot under floats (V3, B2b).

- **`browser-open`** (`Person`, no key; `C-c w` since "`C-c w` for `browser-open`" below)
  reads an address, `http://` or `https://`, `data:` or `about:blank`, the dev command's rule
  until B4's addresses, and makes a new page buffer shown in the selected window. The first
  loads CEF. `browser-dev-open` and `browser-dev-close` are gone; `just release-safety` now
  checks that a release build with the browser holds none of the dev markers it checks a
  release build without it for, after checking that a dev build with the browser holds them all.
- **The buffer** (oso-core's `Buffer::is_page`, `Mode::Page`, `ReadOnly::Page`): read-only,
  with no undo record, never saved, not in the recent files, withheld from agents, its keys
  oso's own until B3's, no line numbers, and a modeline with no position, as a terminal's. Its
  text is what oso says of the page, its title, its address and how it goes ("Starting the
  browser…", "The browser is off: …", "The page's renderer ended: …"), which shows wherever the
  page's view does not. A killed buffer closes its page, and no kill brings a page buffer into a
  window that never showed it. A restart carries none yet (B2c): the window that showed one
  shows `*scratch*`.
- **Its name** follows the host of the address the main frame shows (`OnAddressChange`, as CEF
  canonicalizes it, so in ASCII): `*web: <host>*`, `*web: data*` for `data:` and `*web:
  about:blank*`. Only a host of ASCII letters, digits, `.`, `-` and `_`, or an IPv6 literal,
  names a buffer, lowercased, without a user, a password or a port; a typed address with another
  is `*web*` until CEF says. A page that moves to another host renames its buffer.
- **The page's view** is made only once CEF runs and the buffer shows in a window, the selected
  window first; it covers that window's text and follows its size after each event. A buffer
  shown in no window hides its view and tells CEF (`WasHidden`), so that the page stops drawing;
  shown again, it comes back. Two different pages in two windows are two live views.
- **A site's text:** CEF's address and title are cut to 4096 and 512 UTF-16 units before oso
  takes them (`handlers::display`), and their control characters become spaces before they
  reach the buffer.
- **New public items:** in oso-core, `Buffer::is_page`, `Mode::Page`, `ReadOnly::Page`,
  `Editor::add_page_buffer`, `rename_page_buffer` and `set_page_text`, and
  `BrowserRequest::Open`, which replaces `DevOpen` and `DevClose`; in oso-browser,
  `Cef::set_hidden`, `Event::Address` and `Event::Title`.

### B2b. Hiding, discarding, and a page in two windows

- **One live view per page, and where it stays** (the author's choice, 2026-12-01): the window
  whose text a page's view covers keeps it while that window shows the page's buffer, whichever
  window is selected; only when it shows another buffer or closes does the view go to another
  window that shows the page, the selected one first, else the first in the frame's order.
- **The other windows** show the buffer's text: the page's title and address, how it goes, and
  "Shown in another window." while more than one window shows it. The text is drawn dim (the
  comment face), as it shows only where the page does not; `Editor::set_internal_highlights`
  now takes a page buffer's highlights too, with the same signature. The snapshot "Pages" names
  for a second window waits for B3, beside the snapshot under floats (V3).
- **Discarding:** a page whose browser is open and whose buffer shows in no window is hidden
  (`WasHidden`) and counted from when it was hidden. Past `[browser] hidden_pages` such pages
  (`config.toml`, a whole number from 0 to 64, 8 by default, read after each event), the one
  hidden longest closes. Its buffer keeps the address and the title, says "Closed while
  hidden: it loads again when shown.", and once shown, its page opens again at that address:
  its scroll position, its history and what was typed in it are gone. A page opened in no
  window yet has no browser and is not counted, nor is a page a window shows: the check in the
  window first found a page that opened again when shown and, still counted from when it was
  hidden, closed again at once, over and over.

### B2c. The modeline, and carrying pages over a restart

- **The modeline** (V2): `*web: <host>*  Page  <title>  https  loading 40%`, since "A page's
  address in its modeline" `*web: <host>*  Page  https  <site><path>  <title>  loading 40%`,
  through `Editor::set_page_line`. The title is the page's, its control, bidi and invisible
  characters left out and cut at 256 bytes, as a terminal's title is, which the modeline cuts
  again to fit.
  `https` for an `https:` address, `not secure` for `http:` and `data:`, nothing for
  `about:blank`: certificate errors are refused (B4), so the scheme says enough. `loading N%`
  shows while the page loads, from CEF's `OnLoadingStateChange` and `OnLoadingProgressChange`
  (`Event::Loading` and `Event::Progress`, a load handler beside the display handler).
- **Carried over a restart** (V4): once the state is exported, each page buffer is added to its
  buffers as its name, its address and its title (`"page"`), on the stand-in a window that
  shows it already has, or as a buffer of its own. The new instance makes the page buffer again
  under that name, and the page loads when the buffer is shown, once the instance before has
  gone (B2's later end of CEF). Its history, its scroll, its forms and whether it was loading
  stay behind; cookies stay in the profile. The state goes over the restart's pair or the dev
  socket only, never to disk. A build without the browser makes no page buffer: the windows
  that showed one show `*scratch*`, and `*Messages*` says how many pages were not carried.
- **The state's version stays 5:** a buffer's `"page"` is optional, as its `"listing"` is, and a
  reader that does not know it takes the entry as a stand-in for `*scratch*`. So a restart from
  an oso built before this, as the author's install at 9cb41569b, to one with it, and back,
  goes on: nothing is refused, and only the pages are not carried back.
- **New public items:** in oso-browser, `Event::Loading` and `Event::Progress`.

### B3a. Keys over a page, and which page has the keyboard

The author's answers for B3, through the orchestrator (2026-12-01): the keys oso keeps are fixed
in code, as a terminal's are, and not in `config.toml` (Q1, which changes "Keys, the mouse and
focus" above); `g`, `l`, `r` and `w` work from B3, and `f`, `F` and `&` say that they come in
B4 (Q2); a float waits up to 150 ms for the page's snapshot (Q3, B3c); a second window's
dimmed snapshot carries "Shown in another window." on its top line (Q4, B3d).

- **The keyboard:** after each event, a page has it only when its buffer shows in the selected
  window, whose text its view covers, and no prompt, search, menu, jump or replace of oso's is
  open; a key sequence or a prefix argument under way does not take it away, so that the page's
  field keeps its focus through `C-x b`. oso gives it through CEF (`Cef::allow_focus`, which
  calls the host's `SetFocus`), as making the child view the first responder does not reach the
  view inside the page that takes keys. Otherwise oso's view has it. CEF's own wish to give a
  page the keyboard, from a script or a load (`OnSetFocus`), is refused for every page but that
  one, so that a page never takes the keys typed into oso's prompt.
- **Which keys are oso's** (`dispatch::page`), asked by the window layer before the page's view
  sees a key (`Handler::claims_key`, which now also gets `ChildInput`):
  - every key, while the view with the keyboard is not the one oso gave it to;
  - none while the input method composes in the page, and none for the key after `C-q`;
  - every key while a prompt, a search, a menu, a jump, a replace, a key sequence or a prefix
    argument of oso's is under way;
  - oso's own keys, in a field or not: `C-x`, `M-x`, `C-c`, `C-g`, `C-u`, `C-h`, `C-q`, the
    floating terminal's `` C-` ``, `C-~` and ``C-M-` ``, and any key with Super;
  - outside a field one types in, the keys the page buffer's keymap binds: `f`, `F`, `l`, `r`,
    `g`, `&` and `w`.
  - (later, "Copy and paste on a page") the Edit menu's keys, in a field or not: `M-c`, `C-w`,
    `M-v`, `M-a`, `M-z` and `M-Z`.
  A key oso takes goes through its keymaps as any key does; one it leaves goes to the page and
  never reaches oso, its lossage or a keyboard macro.
- **In a field:** the window layer reads what the view with the keyboard says of its text, as
  AppKit's text input asks it: a view that gives the input method a context takes text, which
  Chromium's does only in a field one types in, and secure input on counts as a field whoever
  holds it, as Chromium turns it on in a password field; `hasMarkedText` says it composes. So
  `IsSecureEventInputEnabled`, the window layer's dev-only import until now, is in builds with
  the browser too, and `just release-safety` no longer looks for it in a release build with the
  browser.
- **The page's commands,** each `Person`, in its keymap: `browser-reload` (`g`), `browser-back`
  (`l`), `browser-forward` (`r`), `browser-copy-address` (`w`, to the kill ring and the
  clipboard, not concealed), `browser-quote-key` (`C-q`), and `browser-link-hints` (`f`),
  `browser-link-hints-new-page` (`F`) and `browser-open-in-brave` (`&`), which say they come in
  B4.
- **The dev socket's native keys:** `post-native-keys`, in dev builds only, posts keys to oso's
  own event queue (`NSApp postEvent:atStart:`), which AppKit then sends through `sendEvent:` as
  it sends the person's, so that a check drives the keys oso takes first and the page's view
  with no event of the system's. The window layer makes only printable keys with Control or
  Shift, Command with a letter but `q`, `w`, `h` and `m` and with neither Shift nor Control,
  `RET`, `DEL`, `英数` and `かな`; never Option. `just release-safety` checks that no release
  build has it.
- **New public items:** in oso-platform, `ChildInput`, the argument `claims_key` gains,
  `ChildView::has_focus`, and, in dev builds, `Window::post_key` and `PostedKey`; in
  oso-browser, `Cef::go_back`, `go_forward`, `reload` and `allow_focus`; in oso-core,
  `BrowserRequest::Reload`, `Back`, `Forward`, `CopyAddress` and `QuoteNext`.
- **Checked in the app** with `just dev-bundle` (CEF 158.0.6) and a scratch state directory,
  through `post-native-keys`, with `data:` pages whose script writes the last key into the
  title: outside a field, `a` and `n` went to the page, `f` said that hints come in B4, `C-q f`
  sent `f` to the page, `g` loaded it again, `w` copied its address, and `l` and `r` went back
  from `about:blank` and forward again; in an `input`, a `textarea`, a `contenteditable` and a
  password field, `f`, `g`, `w` and `a` went to the page, and `C-x b` opened oso's prompt, which
  took the keyboard from the page and gave it back on `C-g`.
- **A hidden page's keyboard** (fixed 2026-12-02, after the author lost every key): AppKit
  gives the keyboard of a view it hides to the window itself, which takes no key and beeps,
  and `C-x 0` in a page's window hid the page's view before oso looked at the keyboard, so oso
  saw no child view holding it and left it there. Now oso's view takes it after each event
  whenever no page should have it, whoever has it (`Window::focus_oso` does nothing when
  oso's view has it), and the window layer gives oso's view a key that comes while the window
  itself or nothing has the keyboard, before AppKit sends it on. Checked with `just
  dev-bundle` and `post-native-keys`: `C-x 0` in the page's window and in the other one,
  `C-x b` away from the page and `kill-buffer` on it each left the keys working in oso, and
  in the page when it was selected.
- **A key sent to a window the person cannot see** (fixed 2026-12-03, after the author lost
  every key with a page shown in another window, no prompt open and a click bringing them
  back; nothing reached the lossage). Inside oso's window a page cannot keep the keys: a key
  over a page that should not have them is oso's (`claims_key`), and oso's view takes the
  keyboard after the event. But AppKit sends keys to the key window, and oso's process has
  windows of the browser's own: Chrome's dialogs, as WebAuthn's, and the windows of
  extensions, which oso makes fully clear and orders out (B5b-1). Should one the person cannot
  see be the key window, or none be, every key goes there or nowhere, never through oso's
  path. Now the window layer's first look at a key-down or a change of the modifiers sent to
  no window, or to a window of the app that is ordered out, in the Dock or fully clear, makes
  oso's window the key window again, if it is shown, and goes on as if the key had been sent
  to it; it logs which window it was (its class, number and whether it is shown), the clue
  should it happen again, and the window delegate logs oso's window gaining and losing the
  keyboard. A window the person sees, such as Chrome's WebAuthn dialog, keeps its keys.
  Checked with `just dev-bundle` and `post-native-keys` aimed at the key window, through a
  probe not kept: with a clear window ordered in and key, `C-p` was lost before (the cursor
  stayed, the lossage had nothing) and moved the cursor after, the log naming the window;
  after a WebAuthn dialog on `localhost` closed, oso's window was key again when no such
  window was there, and the clear one was when it was. Which window took the author's keys
  is not known: their log was not kept. Since 2026-12-05 oso's window also takes the
  keyboard back as soon as it loses it to such a window, or to none, while the app is active:
  the window delegate marks the loss, and the window layer looks where the keyboard went once
  AppKit is done with the change, before the run loop waits. Before, oso's cursor showed the
  window without the keyboard until the next key. A window the person sees, or another app,
  keeps the keyboard, and the look at the next key stays for a window that takes it while
  oso's window does not have it.

### B3b. The mouse, the selected window and the input method

- **A click in a page** reaches oso first: the window layer's `sendEvent:` tells the handler of a
  press of the left or the right button over a child view, and of its release, as oso's view
  tells one over it, and then lets the event go on to the page. oso's own mouse handling then
  selects the window under it (ADR 0183), unless oso holds input, as for a click anywhere; after
  the event the page that window shows gets the keyboard through CEF, before the page's view
  sees the click. A click while a prompt is open selects nothing, and the keyboard stays oso's,
  though the page still gets the click. The wheel goes to the page's view as AppKit sends it.
- **Not built:** `Event::Focused`, from CEF's `OnGotFocus`, which the plan had for this and the
  author approved: AppKit gives a click to the page's view alone, and whether CEF's
  `OnSetFocus` lets such a focus through no longer matters once oso has given the page the
  keyboard before the click arrives.
- **The dev socket's clicks:** `post-native-click`, in dev builds only, posts a left click, with
  no modifier, to oso's own event queue, at a pixel or a cell inside the window's content
  (`contentLayoutRect`), never on the title bar or its buttons. `just release-safety` checks
  that no release build has it.
- **New public items:** in oso-platform, in dev builds, `Window::post_click`.
- **Checked in the app** with `just dev-bundle`, a scratch state directory and two windows side
  by side, each with a `data:` page: a click in the page of the window not selected selected
  it, and the next key went to that page; a click while `M-x`'s prompt was open selected
  nothing.
- **On every new CEF major,** a check of the input field's signal is in "Updates and signing"
  (from B3a's residuals).
- **E5, the input method,** checked by the author on 2026-12-01 with their own keyboard and
  Japanese input source (Karabiner: `Esc` sends `英数`), on a `data:` page with an `input`, a
  `textarea`, a `contenteditable` and a password field, in `just dev-bundle`:
  - Composition in each field works as in a browser: the candidate window shows by the field
    and follows the segment being converted.
  - While composing, oso takes no key, as B3a has it: `C-g` does nothing, `英数` leaves the
    composition, `C-h` deletes as Backspace does, and `C-x b` goes to the input method; once
    committed, `C-x b` is oso's again, and typing goes on after `C-g`.
  - A password field types ASCII with no composition, with the kana input source on.
  - Outside a field, with the kana input source on, `f` is oso's and composes nothing, and the
    page scrolls with Space and Down.
  - `*scratch*` takes Japanese as before, and the page's field again after it.
  - Seen then, and B3c's: `C-x b`'s prompt is a float over the window's text (ADR 0072), so it
    shows under the page's view and cannot be seen while a page fills the window. The echo
    area, below the windows, is not covered.

### B3c. Floats over a page: the page's snapshot

The author's choices (2026-12-01, through the orchestrator): a float over a page is drawn over a
still picture of it (Q10 (a)); the float waits up to 150 ms for the picture, then shows over the
page's background until it comes (Q3 (a)).

- **When:** after each frame, oso looks for a pane of a float's layers that shares a cell with
  the text of a window a page's view covers (`app::draw::pages`, 127 ns a frame with 4 pages
  and 61 panes, measured in a release build, and no allocation once its two lists have room).
  For each such page, oso asks for a snapshot, and keeps the view shown while it waits: the
  float, drawn under the view, shows once the snapshot does. Past 150 ms the view is hidden
  anyway, and the float shows over the page's background until the snapshot comes. Once no
  float covers the page, its view shows again. CEF is not told the page is hidden meanwhile
  (`WasHidden`), so it goes on drawing, unseen, and the next snapshot is fresh.
- **The snapshot:** DevTools' `Page.captureScreenshot`, JPEG at quality 90 with
  `optimizeForSpeed`, `fromSurface`, through `SendDevToolsMessage` and a message observer
  registered with the page at its first message, with no port (`oso-browser::devtools`). The
  observer copies only answers to oso's own messages, by page and id, at most 32 MiB each.
  Each message is sent with the most bytes its caller reads of the answer, never past 32 MiB
  (`Cef::devtools`' `most`, 2026-12-05): the observer refuses a longer answer by the length
  CEF gives, before any of it is copied, so a page cannot make oso copy more than the
  feature reads. An answer no feature awaits (a script's last call, a click, a wheel's turn)
  is taken at most 4 KiB.
  Only the newest snapshot asked of a page is awaited; one not answered in 3 s is no longer.
- **Off the UI thread:** a thread of its own, `oso-page-shot`, reads the answer (`{"data":
  "<base64>"}` and nothing else) and decodes the picture with CoreGraphics
  (`oso-platform::image`), refusing one wider or taller than twice the view, before any pixel
  is decoded. The UI thread copies CEF's answer and uploads the pixels to the GPU.
- **Drawing:** the window's text pane shows the picture (`PaneContent::Image`), as wide as the
  window's text, to scale, cut at its bottom, under the floats, which are in front as ever.
  oso-render keeps one texture a picture by its id while a pane shows it, uploads it again
  when its version changes, and drops it after the first frame that does not show it.
- **E6,** measured with `just dev-bundle` in an 800 x 600 window at a scale of 1, a page of
  coloured bands, `M-x` opened and closed twelve times: a snapshot came 24 to 33 ms after it was
  asked (24 KB of JPEG), and was read and decoded in 2.7 to 4.0 ms; the first of a page came in
  200 ms, past the wait, so its float showed over the background first. `M-x` and `C-x b` showed
  over the snapshot in oso's own frame, as the dev socket's screenshot shows it, and `C-g`
  showed the page again. A full Retina window is about ten times the pixels; its times are not
  measured yet. *Measured later ("A page at a scale of 2"):* 68 to 79 ms from the ask to the
  decoded picture, and its frame stays under 5 ms.
- **The dev socket's screenshot** builds its frame with the pages' windows too, so it shows
  the snapshot as the window does.
- **New public items:** in oso-platform, `image::{decode, Rgba}`; in oso-browser,
  `devtools::{CaptureFormat, MAX_ANSWER, screenshot_image}`, `Cef::capture` and
  `Event::Captured`; in oso-render, `PaneContent::Image`, `ImageView` and `PaneImage`. The
  workspace's `objc2-core-graphics` gains its `CGDataProvider` feature and
  `objc2-core-foundation` its `CFData` one, with no new crate.

### B3d. A page in a second window: its dimmed snapshot

The author's choice (Q4, 2026-12-01, through the orchestrator): a window that shows a page while
another window has its view shows the page's snapshot dimmed, with "Shown in another window." on
its top line, as "Pages" planned (V3).

- **Drawing:** the snapshot is the one B3c takes, drawn as wide as the window's text, to scale,
  half way to the text's background, and a pane of its own in front of its top row says "Shown
  in another window." in the comment face, over the text's background. Until a snapshot comes,
  the window shows the buffer's dim text, as B2b built it.
- **When it is taken:** after the frame in which a window first shows the page elsewhere, after
  each load of the page ends, and with each snapshot taken for a float over the page's view.
  Not on a timer: a page that changes by itself shows its change in the other window at its next
  load or float.
- **Kept only while shown:** a page shown in no window, or closed, drops its snapshot, which is
  a site's pixels; the next window to show it elsewhere takes a new one. While a window shows
  it, the snapshot stays in memory; its texture stays on the GPU only while a pane draws it.
- **Checked in the app** with `just dev-bundle`, a `data:` page whose band takes another
  colour at each load, in two windows side by side, looked at in oso's own screenshots: the
  other window showed the dimmed snapshot under its line; after `browser-reload` it showed the
  new colour; with `M-x` open, the window with the view showed its snapshot under the float and
  the other its dimmed one; and after the page was shown nowhere and then in two windows again,
  a new snapshot was taken and shown. Snapshots came 20 to 41 ms after they were asked.
- No new public item.

### B4a. Addresses, searches, history and stop

The author's choices for B4, through the orchestrator (2026-12-01): six pull requests, B4a to
B4f; the address prompt completes over the history; `o` and `O` read an address on a page;
Brave Search by default; the history's bounds below, never shown to agents.

- **Reading an address:** `browser-open` (`O` on a page; `C-c w` anywhere since "`C-c w` for
  `browser-open`" below) and `browser-go` (`o`) ask the host,
  which holds the history, to open a prompt, "Open URL or search:" or "Go to URL or search:",
  that completes over it, the newest first, each row an address with its page's title at its
  end. While anything is typed, `RET` gives what is typed, until the person moves to a row
  (`Editor::prefer_typed_input`), as a browser's address bar does: a row a site's address made
  never stands in for typed text unasked. With nothing typed, the newest row is selected. The
  prompt keeps no minibuffer history of its own, as the browser's history is its completion and
  `browser-history-clear` forgets it whole. Its answer runs `browser-open-address` or
  `browser-go-address`, which run by themselves read with no completion; `browser-go`'s answer
  opens nothing if another page was selected meanwhile. `M-n` in `browser-go`'s prompt gives the
  address the page shows. An answer that a secret was yanked into is refused, as it would go to
  a site or a search engine. All are `Person`.
- **What is made of it** (`app::browser::address`), at most 4096 bytes: an address that starts
  with `http://`, `https://` or `data:`, or is `about:blank`, is taken as it is; with no white
  space, a host, with a port and a path or not, opens over `https://`, or `http://` for
  `localhost`, `127.0.0.1` and `[::1]` (a host is four dotted numbers, or labels of letters,
  digits and `-`, the last a top-level domain, as "Top-level domains" below says); another
  scheme is refused, and the echo area names it if it is at most 32 characters, in text agents
  do not read; anything else goes to the search engine, its words encoded whole, letters, digits and `-._~` as they
  are, a space as `+`, every other byte as `%XX`. The host checks the result against the page
  rule (`address::page_address`, which moved there from the commands) again before it opens it.
- **Top-level domains** (the author, 2026-12-22; before, any last label of two letters or more, or
  `xn--`, made a host, so `opencode.el` opened an address that does not exist). In either case of
  letters, a name's last label is one of (`app::browser::tld`):
  - the DNS root zone's, from IANA's `tlds-alpha-by-domain.txt`, embedded byte for byte. IANA
    states no licence for it; `crates/oso/third-party.md` says so, and how to refresh it by hand.
    oso never fetches it. A domain newer than the copy searches until then;
  - those of IANA's "Special-Use Domain Names" registry (RFC 6761): `alt`, `example`, `invalid`,
    `local`, `localhost`, `onion` and `test`;
  - those private networks use, as RFC 6762's appendix G lists them: `corp`, `home`, `internal`
    (which ICANN's board reserved for private use, resolution 2024.07.29.06), `intranet`, `lan`
    and `private`. Neither these nor the special-use names are in the root zone; they are
    addresses so that a private name is not sent to the search engine, and for that such a name
    may also have `_` in it and a `.` at its end.

  Any other name searches. `https://` in front opens it, and so does a port, which says that it is
  an address: with one, the last label is any word, as before. A file's name whose ending is a
  top-level domain, such as `main.rs`, still opens as an address. A top-level domain typed in
  Unicode searches, as oso does not turn it into its `xn--` form; one under an ASCII top-level
  domain, such as `例え.jp`, opens.
- **`[browser] search`** in `config.toml`: an `https://` address of printable ASCII, at most 2048
  bytes, with `%s` once where the words go; Brave Search's by default. Read when an address
  opens.
- **`browser-go`** loads the address in the page's main frame (`Cef::load`); a page with no
  browser, not yet shown or closed while hidden, opens at it once shown. **`browser-stop`** (no
  key) stops its load (`Cef::stop`).
- **The history** (`app::browser::history`): `browser/history` under the state directory, mode
  `0600`, one JSON object a line, an address, its title and the time of its last visit, the
  newest first. A page's address goes in, or first, only when a load of it ends; a title that
  comes after gives the entry its title where it stands, so a page that changes its address or
  its title with no load moves nothing. Only `http:` and `https:` addresses of printable ASCII,
  at most 2 KiB (a longer one is not kept), each once, without their fragment, which may hold a
  token, and never one with a user or a password, whose host a row's start could hide; a title
  as the modeline shows it, at most 256 bytes. So the list is a few MiB at most. At most 10,000
  addresses, none older than 90 days nor later than a day ahead, at most 8 MiB. A thread of its
  own reads it once at start, as `sessions` reads its record, and writes it 1 s after the last
  change, whole, through `history.part`, reading it again first and merging what another
  instance wrote, each address at its latest visit, as the recent files do (ADR 0148); before an
  exit or a restart, its write runs with the other records' and is waited for within the same
  second. A clear is kept in the file as its time, before which no visit counts, so another
  instance's write does not bring the visits back. A file it could not read is never replaced; a
  clear then says so. No command of the agent channel reads it. `browser-history-clear`
  (`Person`) asks, then forgets it, here and on disk.
- **Checked in the app** with `just dev-bundle` (CEF 158.0.6), a scratch state directory and
  configuration, through the dev socket and `post-native-keys`, with `https://example.com/` and
  one search on Brave Search: `browser-open` opened `example.com` over `https://`; `O` on the
  page opened the prompt with the history; words opened Brave Search's page in a new buffer;
  `o` with `M-n` gave the page's address, and `mailto:` was refused and named; the history file
  was `0600`, and both addresses were in the prompt after oso quit and started again.
- **Open:** E6 on a Retina window. The check's window opened on a display at a scale of 1, so a
  wider window would not have measured it; the author is to measure it once on a Retina screen.
  *Closed by "A page at a scale of 2".*
- **New public items:** in oso-browser, `Cef::load` and `Cef::stop`; in oso-core,
  `BrowserRequest::AddressPrompt`, `Go`, `Stop` and `ClearHistory`, `Open` now holding what was
  typed, which the host reads, and `Editor::prefer_typed_input`.

### B4b. Link hints

The author's choices (2026-12-01, through the orchestrator): Vimium's letters, `sadfjklewcmpgh`,
upper case on yellow; `F` opens in the other window; and, for a page that moves an element
after it was labelled, nothing is clicked.

- **`f`** (`browser-link-hints`) labels the selected page's links, buttons, fields and other
  clickable elements in view, **`F`** (`browser-link-hints-new-page`) its `http:` and `https:`
  links only. oso asks the page over the DevTools protocol for its main frame
  (`Page.getFrameTree`), makes an isolated world in it (`Page.createIsolatedWorld`), and calls
  its hint script there (`Runtime.evaluate`), which the page's scripts cannot reach. The script
  looks at most 50,000 elements, open shadow roots included, and labels at most 1,000 whose
  middle nothing covers, with labels of one length so that none starts another, drawn in a
  closed shadow root of an element of its own over the page, its style set `!important`.
- **While hints are up,** the dispatcher reads every key with their keymap, in place of the
  others, and the page does not have the keyboard, in place of reading the letters through
  `OnPreKeyEvent` as "Browsing" planned: a typed character runs `browser-hint-key`,
  `DEL` `browser-hint-back`, `C-g` and `ESC` `browser-hint-cancel`, and any other key ends them
  and runs nothing. The echo area shows what was typed. One call of the script is awaited at a
  time, and letters typed meanwhile wait for it.
- **Once one label is left,** the script reads its element's box again: if it moved more than
  4 CSS pixels since it was labelled, nothing is done and the echo area says "The page moved
  the link". A field gets the keyboard (`focus()`); anything else is clicked at its middle,
  oso sending the mouse's press and release (`Input.dispatchMouseEvent`), which the page takes
  as the person's, and only while the page still shows the address it had when the hints
  started and is not loading. The labels are hidden inside their shadow root, and their
  element goes only after the click. Every answer of the script carries a word oso gave it for
  the session, so that no other world's answer is taken. For `F`, the link's address, if a page
  may open it and it is at most 2 KiB, opens in a new page buffer shown in the other window, which a frame with one window
  gets by splitting below; the selected window stays on the page.
- **Hints end** when one is followed, when no label starts with what was typed, on `C-g` or a
  key they do not take, when a load of the page starts, when it closes or leaves the selected
  window, or when an answer has not come in 3 s, which the loop wakes for. The script then takes
  its labels away.
- **oso-browser:** `devtools::Request` writes only these requests, a snapshot, the frame tree, a
  world, a call of one of `scripts`' fixed scripts with its strings escaped as JSON, and a click
  at a finite place in a bound; no other method or script reaches a page from oso.
  `Cef::devtools` sends one, in place of `Cef::capture`, and its answer comes as
  `Event::Answered`, in place of `Event::Captured`. Up to 16 messages of a page are awaited at
  once, the oldest dropped past that; a snapshot still waits only for the newest asked. The
  scripts are JavaScript in `src/scripts/`, built in. The tip crate reads an answer of at most
  64 KiB, and only its expected shape.
- **Checked in the app** with `just dev-bundle` (CEF 158.0.6) and a scratch state directory,
  through `post-native-keys` and one `post-native-click`, on a `data:` page whose handlers write
  the title, and `https://example.com/`: `f` and a label clicked a button and a link, and
  focused an input, which then took the next letter; in the input, `f` went to the page; a
  letter no label starts with, `C-g`, and `DEL` then `C-f` took the labels away and ran
  nothing; a button that moved every 40 ms gave "The page moved the link" and was not clicked;
  `F` and its label split the frame and opened `example.com` below, the page above staying
  selected. oso's own screenshot cannot show the labels, as it draws a page's snapshot only
  under a float, and no key opens one while hints are up.
- **New public items:** in oso-browser, `devtools::Request`, `scripts` with `scripts::Call`,
  `Cef::devtools` and `Event::Answered` (`Cef::capture` and `Event::Captured` are gone); in
  oso-core, `BrowserRequest::Hints`, `HintKey`, `HintBack` and `HintCancel`. `guardrails/layers.txt`
  gains `scripts` below `devtools`.

### B4c. A page as text

The author's choices (2026-12-01, through the orchestrator): `t` reads the page into a buffer
shown in the other window and selected; a second `t` on the same page reads it into the same
buffer; `RET` on a link's mark or its line in the list opens it in a new page.

- **`t`** (`browser-page-text`) reads the selected page's text as it shows, over the same path
  as link hints (B4b): the main frame, an isolated world, and `oso-browser`'s fixed text script
  there, in place of the main frame's `innerText` that "Browsing" planned, so that links can be
  marked. The script walks the document's body in order, leaving out elements with
  `display: none` or `visibility: hidden` and `script`, `style`, `noscript`, `template`,
  `iframe` and `object`, ends a line at each block and `br`, folds white space but in `pre`,
  and gives the text in parts with each link's number after its text, the links' addresses,
  and the document's own address: at most 200,000 elements, 4 Mi characters, 10,000 links and
  an address of 2 KiB, a longer one given empty.
- **Off the UI thread:** the script's answer, at most 16 MiB, carrying the session's word and
  naming the document the reading began on, is read on a thread of its own, `oso-page-text`
  (the frame's and the world's answers, read on the UI thread, at most 64 KiB). The thread
  builds the buffer's whole text and its highlights: the page's title and address, an empty
  line, the text, its control characters but line ends and tabs as spaces, no more than one
  empty line in a row, cut at 4 MiB with a note, then `Links:` and one line `[n] ADDRESS` for
  each; a line's leading spaces go, in `pre` too. The UI thread puts them in at O(1)
  (`Editor::set_internal_reloaded`). A load of the page ends a reading, and only the newest
  reading's text is put in.
- **The buffer,** `*Page: HOST*` (oso-core's `Editor::add_page_text_buffer`, `Mode::PageText`),
  is named after the page's host in ASCII, as a page buffer is, not its title as first planned:
  agents list buffers' names, and a title is a site's text. It is internal, so it is never
  saved, written, copied in an emergency or carried over a restart, but listed and killed as
  the person's; read-only; and withheld from agents, as it is a site's text from the person's
  page. It belongs to its page: a second `t` reads the page into it again, and another page of
  the same host gets `<2>`. It shows in the window after the page's, a frame with one window
  split below, and is selected.
- **`RET`** (`browser-page-text-follow`) on a mark `[n]` or a listed line opens that link in a
  new page buffer in the other window, the text staying selected, if it is an `http:` or
  `https:` address of at most 2 KiB that a page may open; the echo area names its host. Only
  the marks oso wrote count, by their place in the text, and only they are drawn as links: text
  the page wrote that looks like a mark opens nothing.
- **Checked in the app** with `just dev-bundle` (CEF 158.0.6), a scratch state directory and
  `post-native-keys`, on a `data:` page with links, a hidden paragraph, `pre`, a bell, bidi
  controls and a `[2]` the page wrote, and `example.com/one` and `/two`: `t` showed
  `*Page: data*` below, selected, the hidden paragraph left out, the bell a space, the bidi
  controls boxed, and only oso's marks drawn as links; `RET` on the page's `[2]` said "No link
  here", on a `javascript:` link's mark that it is not one a page opens, and on a mark and on a
  listed line opened `example.com` in the other window, the text staying selected; a second `t`
  read the page into the same buffer.
- **New public items:** in oso-browser, `scripts::Call::PageText`; in oso-core,
  `Mode::PageText`, `Editor::add_page_text_buffer`, and `BrowserRequest::PageText` and
  `FollowPageLink`. oso-core's free name for a new terminal, page or page text now counts
  internal buffers too.

### B4d. Refusals, downloads, and no password manager

The author's choices (2026-12-01, through the orchestrator): credentials are 1Password's only
(Q3 (a)); downloads go to `~/Downloads`, a number on a taken name, never opened (Q5 (a)); a
page's writing of the clipboard after a gesture is accepted; a profile that turns on Chromium's
experiments is refused; checks download into their own state directory.

- **Schemes** (`handlers::navigation`): every frame loads only `http:`, `https:`, `data:`,
  `blob:`, `about:blank` and `about:srcdoc` (`navigation::may_load`, over `PAGE_SCHEMES`, which
  B5 widens for oso's extensions); anything else, `file:`, `chrome:` and `about:flags` among
  them, is cancelled in `OnBeforeBrowse`, reading at most 64 UTF-16 units of the address. No app
  is started for a scheme (`OnProtocolExecution`). A new tab (`OnOpenURLFromTab`) is refused;
  popups are B4e's.
- **Certificate errors** are cancelled at once, with no way past them, and a client
  certificate is never given.
- **Permissions** (`handlers::permissions`): the camera, the microphone, the screen, a place,
  notifications, the clipboard's reading and every other permission Chromium asks about are
  refused without asking. `document.execCommand`'s copy and paste are off in every page
  (`javascript_access_clipboard`, `javascript_dom_paste`). A page may still write the clipboard
  through `navigator.clipboard` after a gesture, as in Chromium, oso's own clicks included:
  accepted (the author's choice).
- **What was refused** in a page's main frame is said in the echo area once for each kind
  until the page loads again (`app::browser::refusals`, `Event::Refused`). After a refused
  certificate, the modeline says `certificate refused` in place of `https` until the next load
  after the error page's. A `file:` link of a web page never reaches oso: Chromium stops it
  first.
- **No password manager or autofill:** the loading thread, before CEF loads, sets
  `credentials_enable_service`, `credentials_enable_autosignin`,
  `profile.password_manager_leak_detection`, `autofill.profile_enabled` and
  `autofill.credit_card_enabled` to false in the profile's own `Default/Preferences`, writing it
  whole through a `.part` only when one is not false, at every start (`app::browser::profile`).
  A `Preferences` that cannot be read or is no JSON object keeps the browser off, and is left as
  it is.
- **Open: CEF's preference API.** Setting them through the global request context, once CEF
  had started or in `OnContextInitialized`, stopped oso: `cef_value_create` traps inside the
  framework (158.0.6, `SIGTRAP`), for a reason not found yet. The file is written instead.
- **Chromium's experiments:** the loading thread reads the profile's `Local State`, at most
  4 MiB, before CEF loads, and refuses to start the browser if it lists any
  `browser.enabled_labs_experiments` or cannot be read: CEF may make those switches of its own
  command line, which oso's list of switches would not see.
- **Downloads** (`handlers::downloads`, `app::browser::downloads`): CEF tells oso of each with
  the suggested name and the address, and waits. On `oso-download-name`, oso makes the name
  safe (no path separator, control, bidi or invisible character, no leading dot, at most 200
  bytes with its extension) and takes the first free one, `NAME (2).EXT` and on, in
  `~/Downloads`, or, while `OSO_STATE_DIR` is set, in its `downloads/`, made private; then CEF
  goes on there with no dialog (`Cef::download_to`), or the download is refused
  (`Cef::refuse_download`) if there is no such directory. The echo area says when it starts and
  ends, naming the file, kept from agents; `*Messages*` says only its size, its host and the
  directory. oso opens nothing it downloads.
- **E10, the quarantine attribute:** Chromium sets `com.apple.quarantine` on each download
  itself (flags `0281`, with `kMDItemWhereFroms`), so oso sets none.
- **Checked in the app** with `just dev-bundle` (CEF 158.0.6), a scratch state directory,
  `post-native-keys` and link hints, a page served by `python3 -m http.server` on 127.0.0.1,
  and `expired.badssl.com` and `self-signed.badssl.com`: the camera, a place, notifications and
  reading the clipboard were refused, and said so; a `mailto:` link was refused and named;
  two downloads of `report.pdf` became `report.pdf` and `report (2).pdf`, and one named with a
  right-to-left override `_fdp.exe`, each quarantined, `*Messages*` naming no file; both
  certificate errors were refused, the modeline saying `certificate refused`, until the page
  went elsewhere; the profile's preferences were false before and after a run, a login form
  submitted saved no login and added no autofill entry.
- **New public items:** in oso-browser, `Event::Refused` with `Refusal`, `Event::Download` with
  `DownloadState` (`Asked` gives the download's `address`, from which oso takes the host),
  `Cef::download_to` and `Cef::refuse_download`.

### B5a. The extensions' packages, and uBlock Origin Lite

The author's choices (2026-12-01, through the orchestrator): only uBlock Origin Lite and
1Password, each installed with its signature verified (Q12 (a)); both from the Chrome Web
Store's update service, trusting Google's signature, the store's publisher proof and the IDs
oso pins, uBlock Origin Lite included, whose GitHub releases are unsigned ZIPs (C1); a new
version that asks for more is said in `*Messages*` and used (C3); `M-x browser-extension` and no
page key (C4); `[browser] extensions = ["ublock-origin-lite"]` unless `config.toml` says, with
1Password and its host only when `"1password"` is listed (C5). The orchestrator chose to verify
and unpack afresh at every start (C2). This replaces "Extensions" above where they differ: no
list, no recorded hashes.

- **The pinned list** is `oso_browser::extensions::EXTENSIONS`: a name for `config.toml`, a
  title, and the store ID the package's developer key must give
  (`ddkjiahejlhfcafbddmgiahcphecmpfh` for uBlock Origin Lite). `[browser] extensions` takes only
  those names; an unknown one is said and skipped, and a value that is no list is said and loads
  none. 1Password joins in B5b.
- **Fetching** (`extensions::check`), on the updater's thread after each look for CEF, daily
  unless `[browser] update = "off"`, and at `browser-update-check`: for each extension listed,
  B7a's `curl` asks
  `https://clients2.google.com/service/update2/crx?prodversion=<Chromium>&acceptformat=crx3&x=id%3D<ID>%26uc`,
  with only the Chromium version of the CEF build `oso.app` holds, the format and the one ID,
  at most 64 KiB in 60 s. The answer must be printable ASCII with one `app` for that ID and one
  `updatecheck` whose `codebase` is on `https://clients2.googleusercontent.com/crx/blobs/`, of
  plain characters, ending `.crx`; its size at most 96 MiB. A version not newer than the
  newest kept is not fetched, so none goes back. The package's size and SHA-256 must be the
  answer's, which only guards against a cut download: the trust is the package's own proofs. An
  answer that the store has no such extension (`error-unknownApplication`) marks it withdrawn,
  and none of its versions loads until the store offers it again. A failed look at the
  extensions waits for the next daily look; only CEF's failure is retried after 3 hours.
- **Verifying** (`extensions::crx`), as Chromium's `components/crx_file/crx_verifier.cc` does:
  `Cr24`, format 3, a header of at most 64 KiB holding none of ZIP's end-of-directory tokens,
  its protocol buffer read strictly (a signed header or a proof's key or signature given twice,
  a group, a field cut short: refused), at most 16 proofs, every one verified over `CRX3
  SignedData\0`, the signed header's length and bytes, and the archive, hashed once. The ID the
  signed header declares must be the pinned one, a proof's key must give it, and a proof must be
  by the store's publisher key (`ecdsa_2017_public`, SHA-256 `61f7f2a6…6367cf`). The Security
  framework verifies each (`oso_platform::signature::verify_digest`, which reads the key's
  `SubjectPublicKeyInfo`: RSA with PKCS #1 v1.5, a modulus of at most 8,192 bits and an exponent
  of at most 33, or ECDSA over P-256, each only in its own field). The archive is written out
  from the same reading that is verified, so what is unpacked is what was verified. Then the
  manifest alone is taken out, and must give the version offered and no `key`.
- **Kept** as `browser/extensions/<name>/<version>.crx`, the package as fetched, the two newest;
  nothing unpacked is kept, as a process of the same user could change it. `extensions/lock`
  keeps one check at a time, and its work directory `extensions/fetch-<random>/` goes once 2
  hours old.
- **At each start of CEF** (`extensions::prepare`), on a thread of its own,
  `oso-browser-extensions`, beside `Framework::load` on `oso-browser-load`: the newest kept
  package of each listed extension is verified while its archive is written into a new private
  `browser/extensions-run/<random>/`, which must be a ZIP; `tar` extracts it and a walk allows
  only directories and files with one name (at most 20,000 entries, 512 MiB and a depth of 32);
  and its developer key is written into `manifest.json` as `key`, so that Chromium names the
  unpacked copy by the store's ID. A package that fails is said, and the one kept before it is
  tried. The instance holds `<random>.lock` while CEF runs; a start sets aside the directories
  whose lock no one holds and deletes them on a thread of their own, also when it loads none,
  as Chromium writes into a loaded extension's directory (`_metadata/generated_indexed_rulesets/`
  again here).
- **Loading:** `Settings::extensions` gives CEF the IDs and directories; the switches oso adds
  are `--load-extension` and `--disable-extensions-except`, both with those directories (a path
  holding a comma is refused), so an extension that an external provider or a policy names
  stays off; with none, `--disable-extensions`. Any of these from elsewhere was dropped already,
  as every switch not oso's. On every new CEF major, someone checks that `--load-extension`
  still loads them: Chrome's own builds turned the switch off
  (`DisableLoadExtensionCommandLineSwitch`), CEF's did not.
- **Pages wait for CEF's context:** with an extension loaded, a page made right after
  `CefInitialize` never loaded its first address (it stayed at 10%, and asked the server
  nothing). `OnContextInitialized` now tells oso (`Event::ContextReady`), and pages are made
  only after it.
- **`chrome-extension:`** (B4d's `navigation::may_load`): a frame, the main one or another,
  loads it, or a `blob:` of it, only with the ID of an extension this start loaded, which the
  64 units read hold (`chrome-extension://` and 32 letters are 51). An address of another ID is
  refused and said. uBlock Origin Lite's web-accessible pages use dynamic addresses, whose host
  is a random GUID, not its ID: frames at them are refused too. So its "strict block" page does
  not show, and oso says it refused a `chrome-extension:` address; the site stays blocked either
  way. Its picker and zapper, which need a toolbar's tab, do not work in Alloy anyway. A web
  page that goes to a page of the extension that is not web-accessible meets Chromium's own
  refusal first (`chrome-extension://invalid/`).
- **`browser-extension`** (`Person`, no key) reads, with completion, a page of a loaded
  extension: its popup (`action.default_popup`) or its settings (`options_ui.page` or
  `options_page`), a path of plain characters, and opens it in a page buffer named
  `*web: <title>*`. A popup opened as a page does not know the person's page (`tabs.query`
  finds none in Alloy), so a site's filtering is set in uBlock Origin Lite's settings. Before
  the browser has started, it says the extensions load with the browser.
- **What the person is told:** a version fetched and verified (echo area and `*Messages*`),
  and what it asks to reach that the one before did not (its permissions and hosts, optional
  ones, its scripts' pages and who may message it), or that it could not be compared; an
  extension the store withdrew; a failed check (`*Messages*`, both when asked); at a start, an
  extension not fetched yet, withdrawn, or a package refused.
- **`fetching`,** a new module of `oso-browser` below `update` and `extensions`, holds what both
  fetch and unpack with: B7a's `curl` and bounded runs, tar's arguments, and their files (work
  directories, locks, random names, removing a tree). `extensions` reads from `update` only the
  CEF build `oso.app` holds. oso-browser depends on `serde_json` (with `browser`), for the
  manifest, and on `proptest` for its tests.
- **Checked** by unit tests on three packages made for them by
  `src/extensions/testdata/make.py` (a developer RSA key and a stand-in publisher EC key, not
  kept): proofs, another ID, no publisher, no developer proof, a proof in the other kind's
  field, a changed or cut package, CRX2, `CrOD`, a header too large, ZIP tokens, duplicate
  fields, bounded RSA keys, a manifest with a `key`, a stand-in store's answers, a withdrawn
  extension, an older version, the permissions added, the fallback to the version before, the
  switches with extensions and with none, archives that climb out, hold a link or are no ZIP,
  removing a start's directory no one holds; a proptest fuzz target on the header parser, and
  one that changes any one byte of a package, refused each time. The real store packages of
  uBlock Origin Lite (2026.1124.1811) and 1Password (8.12.46.29) verify; with another ID, they
  are refused.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state directory, the daily
  look off): the real check, run from an ignored test against the store only, fetched and
  verified uBlock Origin Lite in 0.85 s; the browser loaded it by its store ID; on a page
  served from 127.0.0.1, a `fetch` of `securepubads.g.doubleclick.net` failed in 2 to 16 ms and
  its `gpt.js` did not load, while generic cosmetic filtering did not hide `.adsbygoogle` in
  the extension's default mode; `browser-extension` opened the settings ("uBO Lite —
  Dashboard") and the popup; a page sent to 1Password's ID was refused; no window but oso's
  opened.
- **Cost, accepted (the orchestrator, 2026-12-01),** measured on an Apple M5 Pro: verifying and
  unpacking uBlock Origin Lite (9 MB, about 1,000 files) took 264 to 573 ms, beside the
  framework's load (about 140 ms when cached), so the first page waits that much longer.
  `CefInitialize` took 323 to 333 ms with it, against 37 ms without, on the UI thread, once a
  process: Chromium loads the extension inside it, and CEF 158 has no call to load one after.
  So a key typed while the browser starts may wait about a third of a second, once. B5c starts
  CEF only after 300 ms with no input, and found the time is mostly the extension's rulesets.
- **New public items:** `oso_platform::signature::{KeyKind, Sha256, verify_digest}`;
  `oso_browser::extensions` (`EXTENSIONS`, `Extension`, `check`, `Report`, `Fetched`,
  `prepare`, `Prepared`, `Loaded`, `Page`), `Settings::extensions` and `Event::ContextReady`;
  oso-core's `BrowserRequest::{ExtensionPrompt, ExtensionPage}`. Commands: `browser-extension`,
  `browser-extension-page`.

### B4e-1. What a page asks: dialogs, authentication and files

The author's choices (2026-12-01, through the orchestrator): B4e is two pull requests, this
one and the popups'; a question before a page is left is answered "leave"; HTTP authentication
over `http:` is allowed, said to be not encrypted; a page's questions past three in one load are
refused; a folder chooser is refused; each upload is confirmed with its real path, and a chooser
of several asks whether to choose another; an embedded page's dialog names its own site.

- **Held, then answered** (`handlers::dialogs`): JavaScript's `alert`, `confirm` and `prompt`
  (`OnJSDialog`), a site's or a proxy's HTTP authentication (`GetAuthCredentials`, on CEF's IO
  thread) and a chooser of one file or several (`OnFileDialog`) are held, CEF's callback kept,
  and told to oso with the address of the frame or the request that asks (`Event::Dialog`,
  `Event::Auth`, `Event::FileChooser`), which answers later (`Cef::answer_dialog`,
  `Cef::answer_auth`, `Cef::choose_files`). A question of a page that is not open, as one that
  closed meanwhile, is given back at once. A question before a page is left is answered "leave";
  a folder chooser and a save chooser are refused (`Refusal::FileChooser`). When CEF resets a
  page's dialogs, as it navigates, they are given back (`Event::DialogsReset`), and the questions
  of a page that closes too. CEF's own dialogs are never shown. CEF gives a login to `GetAuthCredentials` only with
  the switch `disable-chrome-login-prompt`, which oso adds and allows; without it, Chrome's own
  login prompt, which oso cannot show, took it.
- **When they open** (`app::browser::questions`, deciding in `questions::state`; ADR 0072's
  second exception): only while oso's window has the keyboard, the page that asks is selected
  and has it, and no prompt, key sequence or composition is under way, as for the install
  question; otherwise the question waits. The keys of its first 500 ms and a held key's repeats
  are dropped, and a keyboard macro's replay stops at it. One question waits for each page;
  another that comes meanwhile is answered no. A page's main frame load asks at most three
  dialogs and three authentications, answered or dismissed; the rest are answered no, and the
  echo area says "The page's further questions are refused" once. A question whose prompt cannot
  open waits again, but a chooser ends.
- **A page whose chooser is open has no keyboard** (added 2026-12-20), from the chooser's first
  moment to its end, between its prompts and while a path is checked too. Before, the page had it
  back for a moment after each answer; a page that takes that, with no file there, as a chooser
  cancelled then ignored the files. A chooser ends by its files, by a no, by its page's close, by
  its main frame's new document or its renderer's end (`Event::ChooserReset`), or by a prompt that
  cannot open. A check of a path that takes longer than 5 s is given up and the path asked again,
  so that no page is without the keyboard for good.
- **How they read:** a dialog "Page HOST says: MESSAGE", or "An embedded page at FRAME on HOST
  says: MESSAGE" when the frame that asks is another site's; the hosts in ASCII, MESSAGE a
  site's text on one line, without control, bidi or invisible characters, at most 300
  characters. `alert` is dismissed by RET or `C-g`; `confirm` is a `y`/`n` question, `n` and
  `C-g` saying no; `prompt` reads a text, filled with the page's default, `C-g` cancelling. An
  authentication reads a user name, "Page HOST (not encrypted) asks for a user name (REALM): ",
  the marker there when the address that asks is `http:`, then a password as a passphrase; `C-g`
  at either cancels it. A chooser reads a path as `C-x C-f` does, from `~/`, RET giving what is
  typed unless a row was moved to; once checked, it asks "Upload REALPATH to HOST?", and a
  chooser of several then "Choose another file to upload to HOST?", `n` or `C-g` giving the files
  said yes to. One the person ends with no file says "No file was given to HOST" in the echo area,
  kept from agents for a page withheld from them (added 2026-12-20). Each answer runs a `Person` command, `browser-page-answer`, `-confirmed`,
  `-password` or `-file`, which asks the host (`BrowserRequest::PageAnswer`); only an answer from
  the question's own prompt counts, and one that a secret was yanked into is refused.
- **A file given** is checked on `oso-page-file`: an absolute path to a regular file, neither
  its name nor the name it leads to one that may hold secrets (ADR 0044); else the echo area
  says why and the chooser asks again.
- **New public items:** in oso-browser, `Dialog`, `Event::Dialog`, `Event::DialogsReset`,
  `Event::Auth`, `Event::FileChooser`, `Event::ChooserReset`, `Refusal::FileChooser`, `Cef::answer_dialog`,
  `Cef::answer_auth` and `Cef::choose_files`; in oso-core, `BrowserRequest::PageAnswer`.

### B5b-1. What an extension opens, and no files

Before 1Password could be turned on, the orchestrator asked that two things be closed: the
browsers an extension makes, which had none of oso's handlers, and an unpacked extension's
access to files. The author's choice (D1, 2026-12-01, through the orchestrator): a page of a
loaded extension and an `http:` or `https:` page that an extension opens become page buffers
in the other window, with an echo saying so; anything else is refused; the browser Chrome made
is closed at once in every case. The orchestrator chose a dev-only probe extension to check it
(D2).

- **A browser oso did not make** (`handlers::foreign`): `chrome.windows.create` and
  `chrome.runtime.openOptionsPage` make a browser of Chrome's own style, in a window of its own,
  which CEF gives the client `GetDefaultClient` names; before, that was none, so the browser
  was unmanaged. Now it is oso's foreign client: each address its main frame would load is
  cancelled in `OnBeforeBrowse` and told to oso (`Event::Opened`, cut to 4,096 UTF-16 units),
  and in `OnAfterCreated` its window is made fully clear, with no animation, and ordered out
  (`oso_platform::window::hide_foreign_window`), then the browser is closed. Its popups and new
  tabs are refused, its dialogs suppressed and its permissions refused, as a page's.
  `chrome.tabs.create` throws in Alloy, which has no window of tabs, and opens nothing.
- **What it would have loaded** (`app::browser::extensions`): a page of a loaded extension, or
  an `http:` or `https:` page of at most 2 KiB, opens in a new page buffer in the other window,
  and the echo area says "<extension> opened one of its pages" or "An extension opened
  <host>"; anything else is refused, naming only its scheme.
- **Chrome's window on screen:** sampled every 10 ms with the window list, before the change
  two windows of 1,200 by 1,366 points were on screen, opaque for about 70 ms and closing for
  about 350 ms in all. After it, on a fresh start and later, every sample of them was fully
  clear; a window shown for less than 10 ms cannot be ruled out.
- **No files:** Chromium gives an extension loaded unpacked access to files
  (`extensions.settings.<ID>.newAllowFileAccess`), and with `<all_urls>` its service worker
  read `file:///etc/hosts` (213 bytes). Setting the preference false in `Default/Preferences`
  before the start did nothing: Chromium keeps extensions' settings in `Secure Preferences`,
  whose values are guarded by a MAC, and dropped the ones oso wrote, keeping `true`. So when it
  unpacks a package, oso takes files out of what the extension may reach
  (`extensions::manifest`, `confine_hosts`): `<all_urls>` becomes `*://*/*`, `http:` and
  `https:`, and a pattern of `file:` goes, in its permissions and hosts, the optional ones and
  its content scripts' pages. Which pages may load its web-accessible resources is left as it
  is. And no request of oso's own pages fetches a file (`navigation::may_fetch`, in
  `OnBeforeResourceLoad`), an extension's page shown in a page buffer included. A handler of
  the request context (`GetDefaultRequestContextHandler`) was tried and did not see a service
  worker's requests; it was taken out.
- **The probe** (dev builds only): `[browser] extensions` may name `oso-probe`, an extension of
  oso's own in `oso-browser`'s test data (`src/extensions/testdata/probe/`, made into
  `probe.crx` by `make.py` with a developer key of its own), proved by the tests' stand-in
  publisher, whose hash only the dev build's `app::browser::probe` holds; `extensions::prepare`
  takes it as a `Probe`. Its page reads a file from the page, its service worker and an
  offscreen document, and calls `tabs.create` (its own page, a web page, a file),
  `windows.create` and `openOptionsPage`, writing what came of each in its title. `just
  release-safety` checks that a release build holds neither its name nor its ID.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state directory, a page
  served from 127.0.0.1): the probe's three reads were refused; its window and options page
  opened as `*web: oso probe*<2>` and `<3>`, saying "oso probe opened one of its pages"; its
  three `tabs.create` threw; and uBlock Origin Lite, with `*://*/*` in place of `<all_urls>`,
  still blocked the ad host's request.
- **New public items:** `oso_platform::window::hide_foreign_window`;
  `oso_browser::extensions::Probe` and `prepare`'s probe; `Event::Opened`.

### B4e-2. A page's new windows

The author's choices (2026-12-01, through the orchestrator): CEF makes a new window and oso
takes it, rather than opening its address again (P1 (a)); it shows in the other window, which is
selected unless the page asked for it behind (P2 (a)); at most three a load of its opener (P3
(a)); one that closes itself kills its buffer and leaves the window (P4 (a)); the echo area says
"Opened a window from HOST" (P5 (a)).

- **Made in a view of oso's** (`handlers::popups`): the app keeps one hidden child view aside
  while CEF runs and is ready, the size of the selected window's text, and gives it to CEF
  (`Cef::set_popup_parent`). `OnBeforePopup` puts the new window in it, a child view as every
  page is, with Alloy's style and the clipboard settings every page has (B4d); the client is
  the opener's, oso's. `OnAfterCreated` keeps the new browser as a page, with the reference CEF
  gave, and tells oso (`Event::Popup { opener, page, address, foreground }`); the app takes the
  view as that page's, in a page buffer `*web: HOST*` of its own, and sets aside another. So
  `window.opener`, a form posted to a new window and what the opener writes into a blank one
  stay as Chromium has them. If CEF gives one up (`OnBeforePopupAborted`), the view waits again.
- **Refused** (`Refusal::Popup`), and said once a load in the echo area: a new window without the
  person's click or key (`PopupRefused::NoGesture`), past three in one load of its opener's main
  frame (`TooMany`, "The page's further windows are refused"), or while another is being made or
  none is set aside (`Busy`). A Cmd-click on a link stays a new tab, refused (B4d).
- **Shown** in the other window (`App::other_window`), selected unless CEF says it was asked for
  behind (`NEW_BACKGROUND_TAB`); the echo area says "Opened a window from HOST", the new
  address's host if it is `http:` or `https:`, else the opener's, in ASCII. Chromium itself
  refuses a new window without a gesture before CEF asks oso (`window.open` gives `null`), so
  `NoGesture` is a second guard.
- **Closing itself:** a page whose browser closes when oso did not ask, as a new window does with
  `window.close()`, kills its buffer; the windows that showed it show another. Pages oso closes
  for a restart or an exit are marked as oso's closing first.
- **While the pages close** for an exit or a restart (2026-12-05): no view is set aside any
  more, and a new window that comes then is closed within the same wait, never shown: one CEF
  makes after the pages were asked to close, or one made before whose `Event::Popup` oso had
  not handled yet. On exit, where oso handles no event, the wait also closes every open page
  oso did not ask (`Cef::open_page_ids`), and the spare view, which holds such a page, is
  taken out once CEF says it closes. `Cef::open_pages` counts a new window CEF is making, so
  CEF does not end meanwhile. Before, such a page stayed open through the wait: the exit
  waited the whole second and left `CefShutdown` out, and a restart stayed.
- **New public items:** in oso-browser, `Event::Popup`, `Refusal::Popup`, `PopupRefused` and
  `Cef::set_popup_parent`; `Cef::open_page_ids` (2026-12-05).

### B5b-2. 1Password, and its host

The author's choices (2026-12-01, through the orchestrator): 1Password loads only when
`[browser] extensions` lists `"1password"`, and its native messaging host is named only then
(C5); a check in the app may let the extension's host try the author's desktop app, which
refuses a browser it does not trust (W1).

- **1Password** joins `EXTENSIONS` (`1password`, ID `aeblfdkhhhdcdjpifhhbdiojplfjncoa`),
  fetched, verified and unpacked as uBlock Origin Lite is; `[browser] extensions` takes its
  name. The default stays uBlock Origin Lite alone.
- **Its host** (`extensions::native_hosts`), the one process CEF starts that is not a helper,
  outside `oso-platform::process`: before each start of CEF, on the loading thread, oso writes
  `NativeMessagingHosts/com.1password.1password.json` in the profile of that start, mode 0600,
  whole through a `.part`, naming the helper
  `/Applications/1Password.app/Contents/Library/LoginItems/1Password Browser Helper.app/Contents/MacOS/1Password-BrowserSupport`
  and only the 1Password extension's origin. It does so only while 1Password is listed and the
  helper is signed by a certificate Apple issued to 1Password's team, `2BUA8C4S2C`, as
  `com.1password.browser-support` (`oso_platform::signature::check_signed_by_team`, strict,
  with nested code); otherwise the manifest is removed, the start says why, and the extension
  works without the desktop app. Anything else in that directory is removed, and said.
  Chromium starts the host with no call of CEF's, so, unlike a helper's, its launch is not in
  the spawn log; "What CEF spawns" in `security.md` says so. A
  manifest for another browser's profile, or the system's, is not oso's to remove; which of
  those Chromium reads is not checked.
- **Each extension is got ready on a thread of its own,** so the first page waits for the
  longest, not for their sum: both together took 221 ms.
- **Checked** by unit tests (the manifest written, named for the extension alone, removed when
  1Password is no longer listed or the helper is signed otherwise, strangers removed; the
  signature's team and name, and text that would read as more of the requirement) and an
  ignored one against the installed helper.
- **Checked in the app** (`just dev-bundle`, ad hoc, a scratch state directory, the daily look
  off, a login form served from 127.0.0.1): the real check fetched and verified 1Password
  8.12.46.29 from the store in 1.05 s; both extensions loaded; the manifest was written as
  above; 1Password opened no tab or window. The extension, not signed in, put nothing in the
  form's fields, with the manifest rewritten by B5b-1 or not, and started no host, also with its
  popup open. That Chromium starts a host from this profile's manifest was checked apart, with
  the dev-only probe, which now asks a host `com.oso.probe` placed by hand (`/usr/bin/true`):
  "Native host has exited.", so it was found and started; B0's manifest was in the same place,
  the profile that is CEF's root cache path. So the extension starts its host only once it is
  set up, which, with filling and saving, is the author's check (E11) with their installed oso,
  signed with their Developer ID in `~/Applications`, as only they may use their 1Password.
- **New public items:** `oso_browser::extensions::native_hosts`;
  `oso_platform::signature::check_signed_by_team`.

### B4f. Brave and the site rule

The author's choices (2026-12-01, through the orchestrator): every site opens in oso but those a
list in `config.toml` sends to Brave, with no question at a first visit (Q6 (b)); a listed site a
page goes to opens in Brave after the person's click or key, and is refused otherwise (B1 (a));
a listed host takes its subdomains (B2 (a)); an address typed at a listed site opens in Brave at
once (B3 (a)); the spawn log leaves the address out (B4 (a)); the list is `[browser]
brave_sites` (B5 (a)).

- **The list** (`config/browser.rs`): `brave_sites`, hosts of ASCII letters, digits, `-` and `.`
  with no empty label, at most 253 bytes each and 256 in all, lowercased and kept once; one that
  is not is said and skipped. Read after each event: the app gives CEF a changed list at once
  (`Cef::set_brave_sites`). A host takes its subdomains, `example.com` `www.example.com`, not
  `badexample.com` (`oso_browser::brave_site`, which reads only an `http:` or `https:`
  address's host).
- **In CEF** (`handlers::brave`): `OnBeforeBrowse` stops a main frame going to a listed site,
  redirects included, and `OnBeforePopup` a new window at one; oso is told
  (`Event::BraveSite { page, address, gesture }`). The main frame's whole address is read only
  while sites are listed; else only its scheme, as before. While sites are listed, an `http:`
  or `https:` address that cannot be checked goes nowhere, in oso or Brave: one longer than
  what is read whose host did not end within it, or one with a user or a password, whatever
  its host (approved by the orchestrator, 2026-12-01). The frame or window is stopped and the
  echo area says "This address cannot be checked for Brave: refused here"
  (`Refusal::Unchecked`); `brave_site` gives no host for such an address, so one typed goes to
  the page, whose frame refuses it.
- **In the app** (`app/browser/brave.rs`): a stopped site opens in Brave if the person's click or
  key started it in the page the selected window shows, at most once a second from pages, so one
  click cannot open many and a page in no window none; else the
  echo area says "HOST goes to Brave: refused here". An address typed in `browser-open` or
  `browser-go`, and a link `F` or a page's text opens in a new page, at a listed site opens in
  Brave with no page buffer made. `&` (`browser-open-in-brave`, `BrowserRequest::OpenInBrave`)
  opens the page's own address there; a page not on `http:` or `https:` says "This page cannot
  open in Brave". The echo area says "Opening HOST in Brave", then "Opened HOST in Brave", or
  why not.
- **The opener** (`oso_platform::process::open_in_brave`): `/usr/bin/open -b com.brave.Browser`
  and the address, on macOS only, for an `http` or `https` address of at most 2 KiB of a URL's
  own characters but a quote (`open` is a program with no shell behind it, and the address is
  its last argument); off macOS it says it cannot. It is waited for on `oso-brave`, as other
  openers are (`app/opener.rs`), and logged with its arguments left out. The openers' guard
  (`openers.rs`, ADR 0191) lets only `app/browser/brave.rs` call it, once.
- **New public items:** in oso-browser, `Event::BraveSite`, `Refusal::Unchecked`, `brave_site`
  and `Cef::set_brave_sites`; in oso-platform, `process::open_in_brave`; in oso-core,
  `BrowserRequest::OpenInBrave`.

### B5c. Starting CEF after a pause in input

*Amended by "Starting ahead":* the rule below holds while a page wants CEF now, shown in a window
or an agent's; CEF loaded with none waiting starts only after 5 s with no input.

The follow-up B5a named, approved by the orchestrator (2026-12-01): `CefInitialize` holds the UI
thread about 300 ms with uBlock Origin Lite, so it now waits for the person's input to pause.

- **The rule** (`app/browser/start.rs`): once the loading thread has checked and loaded the
  framework and got the extensions ready, CEF starts when the loop is next idle and 300 ms have
  passed since the person's last key, input method event, wheel turn or mouse button, a move of
  the pointer that did nothing not counted; input that goes on holds it 2 s at most from the
  load, so a page never waits for the person to stop. The rule is the same with no extension.
  The loop wakes for it at that time (`browser_start_deadline`), and not while a restart holds
  the browser. Keys the control socket sends straight to commands do not count; keys posted
  through the window layer do.
- **What is logged** once CEF's context is ready, at `info`: the loading thread's time, the
  wait, `CefInitialize` and the time from its return to the context.
- **Measured** on an Apple M5 Pro, a dev bundle on a scratch state with uBlock Origin Lite
  (2026.1124.1811), `about:blank`, three runs each: the loading thread took 213 to 222 ms with
  the framework cached; with no input the wait was under a millisecond; with a key posted every
  100 ms for 1 s it was 1.19 to 1.20 s, 300 ms after the last; for 3 s it was 2.00 s.
  `CefInitialize` took 273 to 323 ms with the extension and 36 to 37 ms without.
- **Where the time goes:** the framework's symbols are stripped, so a sample of the UI thread
  names no function; instead, with the unpacked directory swapped by hand in an uncommitted
  build:
  - the directory Chromium had loaded grew from 9 MB to 47 MB: it wrote an index of each of the
    extension's 56 declarative rulesets in `_metadata/generated_indexed_rulesets`, though its
    manifest enables 6;
  - loading that directory again, with its indexes, took 283 to 310 ms, no faster than a fresh
    one: Chromium indexes an unpacked extension's rulesets at each load, so keeping the
    directory between starts (against C2) would not help;
  - with the 6 enabled rulesets only, 158 to 161 ms; with none, 70 to 72 ms.

  So about 220 ms of the 300 is the rulesets: about 90 ms for the 6 the extension enables, and
  130 ms for the 50 it does not.
- **Proposed, for the author:** leaving the rulesets the manifest does not enable out of the
  unpacked manifest would save about 130 ms, but the extension's settings could then no longer
  turn those filter lists on. Nothing changes until the author decides.
- **Decided (the author, 2026-12-04), and built** (`extensions::rulesets`, called by
  `prepare`): the unpacked copy declares only the rulesets the extension enables. The entries of
  the manifest's `declarative_net_request.rule_resources` whose `enabled` is `false` go, and
  the ruleset files stay on disk, unread. uBlock Origin Lite's own `rulesets/ruleset-details.json`
  loses the same entries; each kept entry stays as it was, read and written as JSON. This is the
  one file oso writes besides the manifest, approved by the orchestrator for this reason: the
  extension checks a ruleset's ID against that file, not the manifest. Chromium installs an
  unpacked extension again at each start, so the rulesets it enables go back to the manifest's
  each time, and the extension sends its whole stored choice to `updateEnabledRulesets` in one
  call. With the manifest alone changed, an ID the person had turned on before stayed in that
  call, and Chromium refused all of it. So a default list the person had turned off was on
  again at each start. That was checked in a scratch profile, with EasyPrivacy off and `jpn-1`
  on in the extension's stored choice. With both files changed, the extension drops the unknown
  ID from its stored choice by itself, and the call goes through.
- **Only together, and only when both are as expected:** the manifest's rulesets must be in the
  form Chromium reads (a list of objects, each with an ID of its own and `enabled` true or
  false). `ruleset-details.json`, at most 1 MiB, must be a JSON list of objects that names the
  same IDs, each once. Otherwise neither file changes and the extension loads all its rulesets,
  as it would on its own, so a new version in another form starts slower but never with fewer
  filters. The package and its proofs are untouched: they are verified as fetched, and the
  files are written only in the copy. 1Password 8.12.48.25 declares one ruleset, enabled, and
  has no such file, so it loads as before.
- **Measured again** the same way (Apple M5 Pro, a dev bundle with CEF 158.0.6 on a scratch
  state, uBlock Origin Lite 2026.1127.1828, a page served from 127.0.0.1, no input). For
  "before", the call was taken out. `CefInitialize` took 291 to 369 ms with the 56 rulesets
  (5 runs) and 152 to 175 ms with the 6 (11 runs), about 160 ms less. The loading thread's
  time did not change (212 to 226 ms). The copy holds 6 indexes and is 39 MB once loaded. On
  the page, a request to `/pogoadkit.js` (an EasyList rule) failed in under 15 ms both ways,
  and one to `/ad/js/lpjs.js` (only in the Japanese list, `jpn-1`) reached the server with
  the 6.
- **A list the person turned on before** is in the extension's stored choice
  (`rulesetConfig.enabledRulesets` in its storage), which oso does not touch. With `jpn-1`
  written there in a scratch profile and all 56 rulesets declared, `jpn-1` was on and
  `/ad/js/lpjs.js` was blocked. With the 6, the extension starts and filters with the lists
  it keeps, and its stored choice loses `jpn-1` at that start. EasyPrivacy, turned off
  beside it, stayed off, and a rule only it has (`/__ssobj/core.js`) let the request through
  once the extension had started. Its settings list only the 6 lists ("Default 3/4",
  "Malware protection, security 2/2", no regional ones), so there is nothing to turn on that
  would fail. CEF's locale is `en-US` here (`navigator.languages` gave `en-US,en`), so the
  extension's defaults by language add no list.
- **No new public items.**

### B6a. The agent's pages, its list, and what it reads

The author's answers for B6, through the orchestrator (2026-12-01), each the recommended one:
an agent's page shows in no window and goes on drawing, and the person sees it with `C-x b`
(Q1); the tree is Chromium's accessibility tree (Q2); the list limits the loads of main frames
and other frames, not other requests (Q3); a lent page stays lent while its host is the same
(Q4); a lent page allows everything but `browser_open`, its fields' values hidden and no typing
in a password or card field, no click in an extension's or another origin's frame (Q5); an
agent's page's new window is refused and said (Q6); at most 4 agent's pages at once, closed when
their connection goes or with `browser_close`, which the plan gains (Q7); and three pull
requests, B6a (the context, the list, opening, reading and the log), B6b (acting) and B6c
(lending) (Q8).

- **The agents' contexts** (`oso_browser::handlers::agent`, `runtime/agent.rs`): an agent's
  pages are made with a client of their own in a request context of its connection's own with no
  cache path, which CEF keeps in memory (`cef_request_context_create_context`), so two agents
  share no cookie or storage. A connection's first page makes its context
  (`Cef::agent_ready`, by an owner number the app gives the connection), and no page is made
  until CEF says it is ready (`OnRequestContextInitialized`, `Event::AgentReady`): one made
  before stopped oso. Once none of a connection's pages is left, oso lets its context go
  (`Cef::forget_agent_context`). A structure of CEF's that oso passes to CEF loses a reference
  there, so oso adds one first (`handlers::add_reference`): without it, a second page in the
  same context stopped oso.
- **An agent does not start the browser on its own** (the author's choice, 2026-12-01): CEF's
  start starts processes, loads the person's extensions and writes their profile (ADR 0085's
  rule for `Person`). A `browser_open` while CEF has not started asks the person, as the
  channel's other questions do (`agent/start.rs`): "Agent: An agent asks to start the browser
  for HOST. Start it? (y or n)", the host in ASCII, opened once the person is free, answered
  only from the window after a quiet moment, its reply held until then. `y` starts CEF and
  opens the page; `n` or `C-g` refuses it, and the agent is told. One such question at a time:
  another agent's `browser_open` meanwhile is refused, to try again. Its connection going
  closes it.
  *Amended (the author, 2026-12-05, agent names):* the question names the agent, as every
  browser question does (see "Lending"): "Agent: "claude" (pid 123) wants to start the browser
  for HOST. Start it? (y or n)".
- **What an agent's page is refused**, in its client: every frame, the main one and the others,
  redirects included, loads only `about:blank`, `about:srcdoc` and an address whose host the
  list holds, over `https:`, or over `http:` on the person's own machine (`localhost`,
  `127.0.0.1`, `[::1]`), never with a user or a password, nor longer than the 4,096 UTF-16
  units oso reads of it, whose user could pass for a listed host where it is cut; a main frame never loads a site that goes to Brave, which it does not
  open either. What was stopped comes as `Event::AgentRefused`. A new window is refused and
  said; a JavaScript dialog is dismissed (an `alert` closed, a `confirm` no, a `prompt`
  nothing, a page always let go); an authentication gets no credentials; a file chooser is
  cancelled; nothing downloads; permissions are refused as for every page. Nothing of an
  agent's page reaches the person as a question, and what it is refused goes to
  `*Browser log*`, never the echo area.
- **The list:** `[browser] agent_sites` in `config.toml`, hosts as `brave_sites` takes them,
  each with its subdomains, none by default; given to CEF when it changes
  (`Cef::set_agent_sites`) and checked by the app before a load (`oso_browser::agent_site`).
- **The channel's methods** (`channel/protocol/browser.rs`) and `oso mcp`'s tools of the same
  names, listed only by a build with the browser (`channel/mcp/browser_tools.rs`):
  `browser_open` (an address, in a new page or the agent's page `page`; it answers once the
  load ends, or within 8 s, saying it still loads), `browser_pages`, `browser_text`,
  `browser_tree` (a page and an `offset`) and `browser_close`. `browser_open` and
  `browser_close` wait while the person is in the middle of something, as `run` does; the
  others answer as `text` does. A build without the browser refuses them all. A connection
  sees only its own pages, by their buffers' ids.
- **The pages** are page buffers (`app/browser/agent.rs`), named as any, marked `agent` first in
  their modeline, opened in a hidden view the size of the selected window's text, never
  discarded, never carried over a restart, never in the history; a person who shows one with
  `C-x b` sees it as any page. Checked: a page shown in no window for 18 s ran its animation
  frames and timers throughout.
- **What an agent reads** (`app/browser/agent/reading.rs`): a page's text by B4c's script in an
  isolated world, and its tree by `Accessibility.getFullAXTree` (`devtools::Request::AxTree`),
  each read off the UI thread (`oso-agent-read`), the tree at most 100,000 nodes into at most
  5,000 rows of a role, a name, `[ref=n]` for a node with a DOM node and its state
  (`agent/tree.rs`, with a proptest fuzz target), from an answer of at most 8 MiB, kept while the
  page shows the same address, given in parts of at most 64 KiB with `next_offset`, a byte or a
  row from which the next part starts. Every title, address, text and tree is a
  site's text (`agent/fence.rs`): a body goes between two lines with a word drawn for that reply,
  control characters as spaces, bidi and invisible characters as `[U+XXXX]`, and each reply
  says that its text is a web page's, not oso's or the person's.
- **`*Browser log*`** (oso-core's `Editor::browser_log`), internal, withheld from agents and
  listed for the person: each open, load, refusal and close, with the page's buffer and the
  address without its query or fragment, or only the host of an open refused before it loaded,
  at most 1,000 rows.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state directory and
  configuration with `agent_sites = ["127.0.0.1"]`, the dev probe extension loaded, pages
  served on 127.0.0.1, a test client of the channel): the person's page sent its cookie and the
  agent's page none; `Target.getTargets`, in an uncommitted build, showed the probe's service
  worker in the person's context only; the agent's addresses were neither in oso's history nor
  in the profile; a redirect to 127.0.0.2 and a frame at `localhost` were stopped and said;
  dialogs were dismissed and a window opened with no gesture got `null`; a fifth page was
  refused, and the four closed when the client went; text and tree came fenced, a page's own
  `<<<end …>>>` inside the fence. Then, with two clients and CEF not started: the first `browser_open`
  asked the person; `n` refused it and started nothing, `y` started CEF and opened the page; a
  cookie the first client's page set was sent by its later page and not by the second client's,
  whose `browser_pages` listed only its own page and which was refused the first's.
- **Open: CEF's content settings.** Setting one on the agent's context
  (`set_content_setting`) stopped oso, inside the framework, before and after the context was
  ready, as B4d's preference API did; B6a sets none.
- **What the person types** into an agent's page shown with `C-x b` is in its tree, a field's
  `value`, as the agent reads it; a password field's Chromium hides.
- **New public items:** in oso-browser, `AgentRefusal`, `agent_site`, `Event::AgentRefused`,
  `Event::AgentReady`, `Cef::agent_ready`, `Cef::open_agent`, `Cef::set_agent_sites`,
  `Cef::forget_agent_context`, `Cef::agent_owners` and `devtools::Request::AxTree`; in oso-core,
  `Editor::browser_log`.

### B6b. What an agent does in its pages

The author's choices (2026-12-01, through the orchestrator): an agent's acts are synthetic, a
script's click and a field's value set, not input events (Q1 (a)); a picture is a JPEG at most
1,280 pixels wide, at quality 70 (Q2 (a)).

- **Why synthetic.** A page may write the clipboard, open a window or download only after a
  person's click or key, which Chromium knows by the input event's user activation. DevTools'
  input (`Input.dispatchMouseEvent` and its kin) carries that activation whatever sends it: a
  click oso sent an agent's page that way let it write the person's clipboard, though the page
  was shown in no window and had no focus, and denying the permission over the page's own
  DevTools session took no effect. A script's click carries none: with it the page was refused
  all three. So oso never sends an agent's page input events; every act is one of
  `oso_browser::scripts`' fixed acts (`src/scripts/agent.js`): `click`, `fill`, `submit`,
  `scroll`, `scrollPage` and `viewport`.
- **What it costs.** A site that takes only a person's click (`event.isTrusted`), and what needs
  user activation, opening a window, writing the clipboard, downloading, full screen or a
  popup's prompt, does not work for an agent. The tools say so.
- **How an act is done** (`app/browser/agent/acting.rs`): the node the page's last tree named
  (`[ref=n]`, its DOM node's backend id) is made an object of oso's isolated world in the main
  frame (`DOM.resolveNode`, `devtools::Request::ResolveNode`), and the act called on it
  (`Runtime.callFunctionOn` with `userGesture` false, `Request::CallOn`). An act first brings
  the node into view, and does nothing if what is at its middle is neither it nor inside it
  (covered), or if it has no size; a text the tree named acts through its element. What an
  agent types goes to the page only as a JSON string argument of the fixed act, never in its
  function. The world is kept for each page until it loads. A tree read before the page's last
  load, or at another address, names nothing: the agent reads it again. One act a page at a
  time; a load the act's click or form began answers it as done, with the page loading.
- **The methods** (`channel/protocol/browser.rs`) and tools: `browser_click` (`ref`),
  `browser_type` (`ref`, `text` of at most 4,096 characters, `enter`, which sends the field's
  form with `requestSubmit`, or tells a field with no form Enter), `browser_scroll` (`ref`, or
  `direction` up or down by most of a screen) and `browser_screenshot`. A field is an `input`
  that takes text, a `textarea`, a `select` (by an option's value or label) or an editable
  element; filling sets its value and tells its `input` and `change`. The first three wait
  while the person is in the middle of something, as `run` does; a picture answers as `text`
  does.
- **The picture:** the page's view, its size asked of the page (`viewport`), taken with a clip
  scaled to at most 1,280 pixels wide (`Page.captureScreenshot`, `Request::CaptureClip`), its
  answer read on `oso-agent-shot` and given as base64 of at most 900 KiB within the channel's
  line, which `oso mcp` gives as an image. Text in a picture is a page's too.
- **Fields of a lent page (B6c):** `fill` reads the field it fills, its kind and its type, before
  it sets anything, so B6c refuses there, on a lent page only, a password field and a card's
  (`autocomplete="cc-…"`), as Q5 has it. An agent's own page takes them.
- **`*Browser log*`** gets a row for each act; for `browser_type`, how many characters, never
  what was typed.
- **Checked in the app** (`just dev-bundle`, a scratch state directory, a page on 127.0.0.1): a
  button was clicked; a covered one was refused, not clicked; a text field, a password field
  and a select were filled and the form sent, the server seeing their values; a tree read
  before a load was refused after it; a script's click on a button that writes the clipboard
  was refused (`NotAllowedError`), on a link with a target opened no window and made no
  request, on a download link made no request and saved nothing; the page scrolled; a picture
  came, 792 by 560 pixels, showing the page; oso's own window, buffer and modeline did not
  move. The same click as a DevTools input event let the page write the clipboard (above), so
  the check wrote no picture of it.
- **New public items:** in oso-browser, `devtools::Request::ResolveNode`, `CallOn` and
  `CaptureClip`, and `scripts::Call::AgentClick`, `AgentFill`, `AgentSubmit`, `AgentScroll`,
  `AgentScrollPage` and `AgentViewport`.

### B6c. Lending a person's page

The author's answers for B6c (2026-12-02, through the orchestrator), each the recommended one:
with one agent connected the page goes to it, with several the person chooses by the
connection's name (Q1); the person says `y` first (Q2); `a` on a page lends it or ends its
loan (Q3); `browser_close` on a lent page ends the loan and leaves the page (Q4); a dialog the
page opens within a second of the agent's act is dismissed, not asked (Q5).

- **Lending** (`app/browser/agent/lending.rs`): `browser-lend-page` (`a` on a page) and
  `browser-end-loan`, both `Person`. The page must be open, at `http:` or `https:` with a plain
  host, and the person's own, not an agent's. With several agents connected, a prompt reads
  which (`browser-lend-to`), each named `session NAME` for a session oso hosts, else as the
  system names its process, as `"claude" (pid 123)`, cleaned to one plain line. The question,
  ADR 0072's `y` or `n`, dropping keys in its first 500 ms as the install's does: "Lend
  *web: HOST* to AGENT? It acts as you on HOST and sees what the page shows." Its last words
  are the author's addition (2026-12-02), as a picture shows what the page shows, the fields'
  values included. `y` (`browser-lend-page-confirmed`) lends it if the agent is still connected and
  the page still shows the same site. The modeline says `lent` first; `*Browser log*` keeps
  the loan, its acts and its end.
  *Amended (the author, 2026-12-05, agent names):* "as the system names its process" is the
  process the connection's question named (ADR 0085, `channel::question::agent`): for
  `oso mcp`, the process that started it, as `"claude" (pid 123)`, not the bridge itself, which
  is `oso`; `oso mcp (pid N)` when it has no parent but the system's first process. A session's
  name past 24 characters loses its middle (`session start-…end-of-name`); `*Agent*` keeps the
  whole name from the connection's row. A lending whose question the frame as it is would cut
  asks nothing and lends nothing, and the echo area says the window is too narrow to ask.
  *Amended (whom the choice holds, 2026-12-29):* it held only connected agents, and one alone was
  asked about with no choice. After a restart that could be another session than the one the person
  talked with, which was not connected and could not be chosen. Now (`app/agent/borrowers.rs`):
  - It holds every agent let in and every session that runs. A session whose oso tools are not
    connected has its row with the reason; choosing it lends nothing, and the echo area says to
    ask it to look at oso's browser pages and lend again (the author, 2026-12-29). There is no
    loan that waits: a loan is to a connection only.
  - With more than one it is always shown, also if only one is connected (the author,
    2026-12-29). One alone goes straight to the question, which names it, or to that reason.
  - A device is lent by the same rule (the author, 2026-12-29;
    [ADR 0357](0357-a-device-pane.md), step 7).
  - First comes the session the frame's tree's selected window shows, then those other windows
    show, those of the space in front, those elsewhere, and agents from outside oso. In each
    group the one that changed last is first. Each row says where it is.
  - Nothing tells an agent that it could be lent to, or connects one. With the channel off there
    is no choice, as no session can connect then: "No agent is connected: agent-channel-start
    lets one connect" stays.
- **A loan is of a site**, the host in ASCII, lowercased, and the port if the address names
  one (`127.0.0.1:8765`), not the scheme: stricter than Q4's host, as another port on a host is
  another service (the author's choice, 2026-12-02). It ends when the page's main frame shows another site (`Event::Address`),
  with `browser-end-loan` or `a`, when the agent's connection goes or the channel stops, when
  the page closes, at a restart, which carries none, and with the agent's `browser_close`.
  Every reading and act checks the site again. What the agent was reading or doing in the page
  ends with the loan.
- **What the agent may do** on a lent page, which `browser_pages` lists with `lent: true`, by
  its buffer's id, to that connection only: read its text, its tree and its picture, click,
  type and scroll, as on its own (B6a, B6b), but as the person, in their request context with
  their cookies. It opens no address in it, and `browser_close` gives it back. Its tree gives
  no node's value, nor the children of a field one types in (`textbox`, `searchbox`,
  `spinbutton`, `combobox`), which repeat it: a select's options are left out too, and it is
  still filled by an option's label. `fill` refuses, on a lent page only, a password field and
  one whose `autocomplete` names a payment card's part (`cc-…`): `scripts::Call::AgentFill`'s
  `guarded`. An `iframe`, `frame`, `object` or `embed` is neither clicked nor filled on any
  page: its inside, another site's or an extension's, is another document an act in the main
  frame's world never reaches, and an element in it has no node in the main frame's tree. A
  lent page shown in no window goes on drawing and is never discarded, as an agent's page; once
  its loan ends it is hidden as any.
  *Amended (the author, 2026-12-23, frames):* an agent reads and acts inside a page's frames
  too, each node by a ref of its own, through the page or, for a frame of another process, a
  DevTools session (ADR 0313, "Find in frames of other sites"). On a lent page these are the
  frames at the page's own host and port and at those the question names: "Lend *web: HOST* to
  AGENT? It acts as you on HOST and in the page's frames from HOST2, HOST3, and sees what the
  page shows." It names at most four, those shown largest first, and only as many as it shows
  whole; a frame at any other host is said to be there, not lent. A page read unlent (ADR 0293)
  gives its own host's frames only, an agent's own page all of them, and an extension's frame
  is never one. An act on the `iframe` element itself is still refused. `browser_open` in a
  lent page takes the page's own address with another fragment, moved to by a fixed script with
  no load and no user activation; any other address is refused as before.
- **The guard.** From before each of the agent's acts on a lent page until a second after it
  ended (`Cef::guard_page`), CEF refuses the page's new windows, downloads (`can_download` and
  `on_before_download`), JavaScript dialogs, dismissed as an agent's page's are (an `alert`
  closed, a `confirm` no), and file choosers, each said as `Refusal::Guarded` in the echo area,
  in `*Browser log*` and in the page's `refused` for its agent; oso refuses its sites for Brave.
  A synthetic act gives no user activation already (B6b); the guard stops also what a page
  does without one, as `location` set to a download. A download's request still reaches the
  site, as CEF asks about a download only once its answer has come: nothing is saved, and the
  person is not asked. The person's own act within that second is refused too.
- **Checked in the app** (`just dev-bundle`, a scratch state directory, pages on 127.0.0.1, a
  test client of the channel): the person lent a page that had their cookie, and the question
  named the page, the agent and `127.0.0.1:8765`; the modeline said `lent`; the agent's
  `browser_pages` listed it, its text showed the person's cookie, and its tree no value the
  person had typed. A click and typing in a text field and a select went through; a password
  field, a `cc-number` field and an `iframe` were refused, and so was `browser_open` in the page.
  A click whose script set `location` to a download made its request, but nothing was saved or
  asked, the echo area, the log and the agent's `refused` saying so; a `confirm` was dismissed
  unasked. A script's `window.open` and file chooser never reached CEF, as Chromium refuses both
  without user activation. The person's own click a few seconds later asked the person as
  usual. The loan ended with `browser_close`, which left the page, with a link the person
  followed to `localhost`, after which the agent's acts were refused, with `browser-end-loan`,
  and when the client went; `*Browser log*` held each loan, act, refusal and end.
- **What stays open:** the person's typing in a lent page shows in its picture, and the page's
  text and contenteditable regions are the page's text, which the agent reads.
- **New public items:** in oso-browser, `Cef::guard_page`, `Refusal::Guarded` and
  `scripts::Call::AgentFill`'s `guarded`; in oso-core, `BrowserRequest::Lend`, `EndLoan`,
  `LendTo` and `LendConfirmed`.

### An agent asks for a site off its list

The author's choices (2026-12-02, through the orchestrator), amending Q4's list above: an
agent's `browser_open` of a site off the list asks the person, `y` or `n`; `y` lets agents
open that host, only itself, from now on, and `n` refuses it; only `browser_open` asks;
one question at a time; with CEF not started, one question asks both.

- **What is asked about** (`app/browser/agent/start.rs`): an `https:` address, or `http:` on
  the person's own machine, with no user or password and a host of plain ASCII
  (`oso_browser::agent_host`), whose host neither `[browser] agent_sites` lists nor the person
  let agents open. Any other address, a host in other letters (to be given in its `xn--` form)
  and a site for Brave are refused unasked, as before. A host the person refused is refused the
  same connection unasked until it goes.
- **The question**, the channel's, opened once the person is free, answered only after a quiet
  moment, closed when its connection goes, naming the agent as a lending does and the host in
  ASCII, never the address's path or query: "Agent: "claude" (pid 123) wants to open HOST. Let
  agents open it from now on? (y or n)", its keys' verbs `remember` and `refuse`. With CEF not
  started: "… wants to start the browser and open HOST. Start it, and let agents open HOST
  from now on?", whose `y` starts it too. A start alone asks as B6a did. One question at a
  time: another `browser_open` that needs one meanwhile is refused, to try again.
  *Amended (the author, 2026-12-05, agent names):* with CEF not started, in fewer words: "…
  wants to open HOST. Start the browser, and let agents open HOST from now on?". A question
  the frame as it is would cut, whose `…` could hide what `y` does, is not asked: the agent is
  told the person's window is too narrow, to try again later.
- **What is kept** (`agent/remembered.rs`): each host in `browser/agent-sites` under the state
  directory, mode `0600`, one a line, at most 1,000; read once on `oso-agent-sites`, then
  each change applied to what the file holds by then and written whole through a `.part`, so
  another instance's change stays; a file it could not read is never replaced. CEF is given
  them apart from the list (`Cef::set_agent_hosts`): each is only itself, not its subdomains.
  `config.toml` is never written, as the author tangles it from a file of their own.
  `browser-agent-site-forget` (`Person`) reads one of them, with them as its completion, and
  forgets it; pages already open stay, and their next load of the host is stopped.
- **The file is the person's:** the agent channel's `open` refuses it, and a buffer that visits
  it is withheld from agents.
- **A link, a redirect or a frame** off the list and the hosts let is stopped and told, as
  before; a main frame's refusal says to `browser_open` the address to ask.
- **Checked in the app** (`just dev-bundle`, a scratch state directory and configuration with
  `agent_sites = ["127.0.0.1"]`, pages on 127.0.0.1, two test clients): with CEF not started, a
  `browser_open` at `localhost` asked one question, whose `y` started CEF, opened the page and
  kept `localhost` in a file of mode `0600`; the next open asked nothing. Forgotten with
  `browser-agent-site-forget`, the host was asked about again; `n` refused it, and the same
  client's next open was refused unasked, while the other client was asked, and its `y`
  kept the host. A link to `[::1]` was stopped with no request made, the agent told to
  `browser_open` it to ask; the channel's `open` of the file was refused. While one question
  was open, another client's `browser_open` was refused by the channel's own wait for the
  person, before oso's one-question rule.
- **New public items:** in oso-browser, `agent_host` and `Cef::set_agent_hosts`; in oso-core,
  `BrowserRequest::AgentSitesPrompt` and `ForgetAgentSite`.

### An agent shows the person a page

The author's choices (2026-12-02, through the orchestrator): an agent may ask to show the
person an address as a page of the person's own, with their cookies, history and extensions,
in a window split off the selected one every time, the selection staying. The person is asked
every time, `y` or `n`, and nothing of an answer is remembered (*amended, the author,
2026-12-05:* `y` now also lets agents show the person that host from now on, "Hosts let
show" below). An agent's own pages, which
`browser_open` opens, are never shown to the person and carry none of their sign-ins: an agent
that told the person it had "opened" a pull request it could not show was the reason.

- **`browser_show`** (`Change`, held for the person as `browser_open` is): `{"address":
  "https://github.com/o/r/pull/1"}`. Its description, and `browser_open`'s, say which one the
  person sees. *Added (2026-12-02, the author's wish):* in a build with the browser,
  `oso mcp`'s instructions say to show the person a page, or open a link they ask for, with
  `browser_show`, never `open` or another browser, and `browser_show`'s description says it is
  the tool for a link the person asks to open: the person wants such a link in oso's browser.
  *As amended by [ADR 0255](0255-what-oso-tells-claude-says-why-and-drops-rituals.md):* each
  description says the routing once, and the paragraph on whose pages are whose ends only
  `browser_open`'s and `browser_pages`'; the reading tools end with its last sentence, and
  `browser_click` and `browser_type` with what a lent page allows.
- **What may be shown** (`app/browser/agent/show.rs`): an `https:` address, or `http:` on the
  person's own machine, with no user or password and a host of plain ASCII
  (`oso_browser::agent_host`), all of it printable ASCII with no space or backslash, its host
  and port at most 100 characters and what comes after them at most 120: an agent
  percent-encodes the rest. The cap on the host, the orchestrator's (2026-12-02), keeps a long
  host from pushing the path out of the question's three rows. As the question would open, it
  is not asked if the frame as it is would cut it with `…`, which a narrow one does (in a
  frame 800 pixels wide, its float is about 58 columns, and a path of 120 characters was cut):
  the agent is told to give a shorter address (the orchestrator's choice, to keep the
  author's "the whole address"; `Editor::agent_question_fits`, which lays the label out as
  the question would be). A frame made narrower while it is open may cut it still. `[browser] agent_sites` and the hosts let agents open play no part, and the hosts let agents show
  the person let nothing of what agents open.
  A site for Brave opens in Brave, as the person's link would.
- **The question**, the channel's as B6a's (opened once the person is free, answered only
  after a quiet moment, closed when its connection goes), names the agent as a lending does
  and shows the whole address, as it will load, since the site gets it with the person's
  cookies: "Agent: "claude" (pid 123) wants to show you ADDRESS as your page, signed in as
  you. Open it in a new window? (y or n)", its keys' verbs `open` and `refuse`. With CEF not
  started: "… wants to start the browser and show you ADDRESS as your page, signed in as you.
  Start it and open it in a new window?", whose `y` starts it too. For a site for Brave: "…
  wants to open ADDRESS in Brave. Open it?". One question at a time, shared with
  `browser_open`'s: another call that needs one meanwhile is refused, to try again.
  *Amended (the author, 2026-12-05):* for a host not let yet, the question says that `y` keeps
  it, in fewer words, to fit a frame 800 pixels wide: "Agent: "claude" (pid 123) wants to show
  you ADDRESS, signed in as you. Open it, and let agents show you HOST from now on? (y or n)",
  or with CEF not started "… wants to start the browser and show you ADDRESS, signed in as you.
  Start it, open it, and let agents show you HOST from now on?", its keys' verbs `remember` and
  `refuse`. Where that question would be cut, the question as before is asked instead, and its
  `y` keeps nothing; where that one would be cut too, the agent is told to give a shorter
  address, as before (the author's choice, after the check in the app below found the first
  wording cut in such a frame: its float is 59 columns, three rows of label). The questions
  for a site for Brave, for a host on the person's own machine, and for a host let but with
  CEF not started, are as before.
  *Amended again (the author, 2026-12-05, agent names):* in fewer words still, so that with
  CEF not started a typical address fits a frame 800 pixels wide, which neither question
  above did: "Agent: "claude" (pid 123) wants to show you ADDRESS, signed in as you. Open it?
  (y or n)", or with CEF not started "… wants to show you ADDRESS, signed in as you. Start the
  browser and open it?", and, keeping the host, "… Start the browser, open it, and let agents
  show you HOST from now on?". "As your page" and "in a new window" go: "signed in as you"
  says the page is the person's. The agent is named as a lending names it, as amended.
  *Amended (the author, 2026-12-05, question rows):* a question's label now takes the rows it
  needs, up to half the frame's text area (ADR 0075, as amended), so in a frame 800 pixels wide
  every question here shows whole, the longest address and host let included. The fallback from
  the question that keeps the host to the one that does not, and the refusals for a question the
  frame would cut, stay as the guard for a frame too short or narrow for its rows.
- **`y`** opens the page in a window split off the selected one, at the right if it is at least
  160 columns wide, else below, as a transcript's address opens (ADR 0198,
  `open_page_in_split`), the page named as the person's are; a window too small to split opens
  nothing, and the agent is told. It answers at once, without waiting for the load. The page is the
  person's: the agent cannot read it, act on it or close it, and is told so, and that the
  person may lend it (`browser-lend-page`). **`n`**, or closing the question, refuses it; the
  author chose that the same address is asked about again the next time, not refused unasked.
  `n` keeps nothing, as before the amendment.
- **Hosts let show** (*amended, the author, 2026-12-05*, `agent/remembered.rs`'s
  `SHOW_SITES`): `y` to a question that says so also lets agents show the person that host,
  only itself, as `browser_open`'s hosts are (`github.com` does not let `gist.github.com`),
  any port and path. A host on the person's own machine is never kept, and every show of one
  asks, with no "from now on" (the author, 2026-12-05, from the security review): kept with
  no port, a `y` to one local server would let agents show every other, with the person's
  cookies, unasked. As Chromium reads hosts, that is `localhost` and any name under it, every
  address of `127.0.0.0/8` and `::1`, the unspecified addresses, an IPv4 address mapped into
  IPv6, and an IPv4 address in another form than four decimal parts (`127.1`, `2130706433`);
  a name a resolver maps to the person's machine is not known (`show.rs`'s `keepable`). In a
  dev build, `OSO_DEV_SHOW_KEEP_HOST` names one such host that is kept, for a check in the
  app with pages on `127.0.0.1`. It is kept in `browser/show-sites` under the state directory, a file
  apart from `browser/agent-sites`, as showing opens the page in the person's own signed-in
  profile while `browser_open`'s pages are the agent's own: letting one lets nothing of the
  other. The file is kept as `agent-sites` is: mode `0600`, one host a line, at most 1,000,
  read once on `oso-show-sites`, each change applied to what it holds by then and written whole
  through a `.part`, never replaced when it could not be read, never in `config.toml`; the
  channel's `open` refuses it, and a buffer that visits it is withheld from agents, either
  list's file's name matched after normalising the path. The check also follows links: the
  path is judged again where it led once the file is found, and the channel's save asks on its
  thread, right before it writes, whether it would write either list's file or its `.part` by
  any name (2026-12-05). The guard is in every build, with the browser or without, as both
  share the state directory, and agents cannot change those buffers, even while shown, as the
  person's next save would write it (2026-12-06). CEF is not told of them: a shown page is the
  person's, which no list limits.
- **Shown unasked:** a `browser_show` of a host let opens at once, as after a `y`, once CEF
  runs; with CEF not started, the start is asked about as before (B6a), with no "from now on".
  It still goes through the channel's wait for the person, and takes no question's turn. One
  page is shown unasked at most every 2 seconds, across every connection (the author,
  2026-12-05; first planned for each connection, made one for all as every session oso hosts
  has a connection of its own): a call sooner is refused, "you showed the person a page a
  moment ago: try again in a moment", and is not asked about, so that agents cannot split the
  person's windows as fast as they call; they still split until the selected window has no
  room. The number of pages shown unasked is not capped, by the author's choice for now. What `browser_show` refuses, a site
  for Brave, which is asked about every time and never kept, and the start of CEF are as
  before. `*Agent*` and `*Browser log*` say "HOST shown to the person, unasked, as they let
  agents show it".
- **`browser-show-site-forget`** (`Person`) reads one of the hosts let show, with them as its
  completion, and forgets it: the next `browser_show` of it asks again. Pages already shown
  stay. It is a command of its own, beside `browser-agent-site-forget`, as the two lists let
  different things and a host may be on both.
- **The amendment checked in the app** (`just dev-bundle`, a frame of 800 by 600, a scratch
  state directory and configuration, `OSO_DEV_SHOW_KEEP_HOST=127.0.0.1`, pages on 127.0.0.1,
  two test clients): with CEF not started, the question that would keep the host was cut, so
  the question as before was asked, whose `y` started CEF, opened the page and kept nothing.
  With CEF running, the shorter question showed whole in three rows, verbs `remember` and
  `refuse`; `y` opened the page and kept `127.0.0.1` in a file of mode `0600`, and the next
  show opened below, unasked, the selection staying. Two clients' shows at once opened one
  page unasked and refused the other, "a moment ago", with no question; after 2 seconds the
  other's opened unasked. A show of `localhost` asked with no "from now on", and `n` kept
  nothing. `browser-show-site-forget` offered `127.0.0.1` and forgot it, and the next show
  asked again. The channel's `open` of the file, by its path, through a subdirectory and
  `..`, and in other capitals, was refused.
- `*Agent*` and `*Browser log*` name the host, never the rest of the address.
- **Checked in the app** (`just dev-bundle`, a frame of 800 by 600, a scratch state directory and
  configuration, pages on 127.0.0.1, two test clients): with CEF not started, one question
  asked to start it and show the page; `y` started it and split the selected window below,
  which stayed selected, for `*web: 127.0.0.1*`. A cookie a shown page set was sent by the
  next shown page, and not by the agent's own `browser_open` of the same address; the agent's
  `browser_pages` listed none of the shown pages, and reading one was refused. After `n`, the
  same address was asked about again. Another client's call while the question was open was
  refused by the channel's own wait. A site for Brave was asked about as such, and refused
  with `n`, so Brave did not start. A path of 120 characters was cut in the question, which
  led to the check above.
- **New public items:** in oso-core, `Editor::agent_question_fits`. With the amendment
  (approved by the author, 2026-12-05): `BrowserRequest::ShowSitesPrompt` and
  `ForgetShowSite`.

### `C-c w` for `browser-open`

The author's choice (2026-12-02), through the orchestrator: `browser-open` gets a global key,
`C-c w`, and keeps `O` on a page.

- **Why:** B4a bound `browser-open` to `O` in the page keymap only, and `M-x` leaves out a
  command bound in some keymap but in none active, as Emacs does (ADR 0076). So from B4a on,
  `M-x` listed `browser-open`, the way to the first page, only on a page. The page's other
  commands stay out of `M-x` elsewhere, as meant.
- **The key** (`bindings::browser::BINDINGS`) is in the default global keymap of a build with
  the browser only, as the commands are. No default keymap binds `C-c w`: not the global one,
  its menus (`C-c t`, `C-c a`, `C-c j`), a major mode's, session mode's (`C-c C-w` is
  `session-worktree`) or a page's, where `C-c` is always oso's (B3a). As the other global `C-c`
  keys, it does not apply in a terminal's buffer, where only the terminal's own `C-c` keys and
  `C-c a` do (ADR 0143). A key of
  `[keys.global]` on `C-c w`, such as `docs/dev/ui.md`'s example menu, takes its place.
- No new public item.

### Copy and paste on a page

The author's report and choices (2026-12-02, through the orchestrator): Command-C and Command-V
did nothing on a page; the Mac's keys should copy, paste, cut and select all, in a field or
not, `M-x` staying oso's, so cut is `C-w`; undo and redo come with them. After the review, the
author kept the keys oso's outside a field too, as in Chromium, knowing what a stray `M-v` gives
a page (below); the orchestrator let a keyboard macro's replay do them.

- **Why they did nothing:** `M-c` and `M-v` went to the page, as B3a meant, but Chromium on
  macOS does a browser's copy and paste through the app's Edit menu: a Command key the page
  leaves goes to `[NSApp mainMenu] performKeyEquivalent:`, whose `copy:` and `paste:` reach the
  page's view. oso has no menu, so nothing took them.
- **No Edit menu:** a menu's key equivalents are looked up before oso's own view sees a key, so
  one would take `M-c`, `M-v` and their kin from oso's buffers too. Instead oso takes the Edit
  menu's keys from a page, in a field or not (`dispatch::page::edit_key`), and the page buffer's
  keymap runs `browser-copy` (`M-c`), `browser-cut` (`C-w`, Emacs's `kill-region`, which
  AppKit's standard key bindings leave unbound in a field), `browser-paste` (`M-v`),
  `browser-select-all` (`M-a`), `browser-undo` (`M-z`) and `browser-redo` (`M-Z`), each `Person`.
  They do CEF's frame commands in the frame with the page's focus, or its main frame
  (`Cef::edit`), as a browser's Edit menu does. The page sees no `keydown` for these keys, only
  its `copy`, `cut` and `paste` events; a site that reads the key itself does not get it.
- **The clipboard:** each is the browser's command, not a script's, so it runs whatever B4d
  takes from a page's scripts: `document.execCommand`'s copy and paste stay off, and a page's
  `navigator.clipboard.readText()` stays refused. Chromium writes and reads the system's
  clipboard itself; oso's kill ring does not hold what a page copied. A paste, as Command-V in
  Chromium, gives the page what the clipboard holds, every type of it, through its `paste`
  event's `clipboardData`, in a field or not: outside a field, where `M-v` is
  `scroll-down-command` in oso's other buffers, a page that listens reads the clipboard
  though nothing shows. The author chose this, as in Chromium, over taking the keys only in a
  field.
- **A password field:** as in Chromium, copy and cut do nothing there (Blink's
  `Editor::CanCopy`), and paste works.
- **An agent's page** (B6a) shown with `C-x b` takes none of them: the echo area says so, and
  the person's clipboard goes to no agent. A page the person lent (B6c) stays theirs, and they
  copy and paste in it as in any, but not while it is guarded, for a second after its agent's
  act: copy, cut and paste are refused then, as the agent's click or fill may have moved the
  page's focus to another field, where the person's paste would land (`edit_refused` in
  `app/browser/input.rs`).
- **A keyboard macro** records these keys as any, and its replay does them in the page selected
  then: the macro is the person's.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state and configuration
  directory, a page on 127.0.0.1 whose script sent its events and values to its server, keys
  through `post-native-keys`): `M-v` in an `input` pasted a fixed string put on the clipboard,
  with no `keydown` in the page; `M-a` and `C-w` in a `textarea` cut its text to the clipboard,
  `M-z` brought it back and `browser-redo` cut it again; in a password field `M-a`, `M-c` and
  `C-w` copied and cut nothing, firing no event, and `M-v` pasted; outside a field `M-a` and
  `M-c` copied the page's text; after a key the page took, `navigator.clipboard.readText()` was
  refused (`NotAllowedError`); `M-x` opened oso's prompt; on an agent's page (`agent_sites`
  holding 127.0.0.1, opened by a test client's `browser_open`) `M-v` pasted nothing and the
  echo area said why.
- **New public items:** in oso-browser, `Cef::edit` and `Edit`; in oso-core,
  `BrowserRequest::Edit { page, edit }` and `PageEdit`.

### Vimium's keys

The author's choice (2026-12-02, through the orchestrator): a page gets Vimium's keys for
scrolling and history, and the keys Q11 and B3a chose line up with Vimium's. Outside a field
one types in:

| Key | Command | Before |
|---|---|---|
| `j`, `k` | `browser-scroll-down`, `browser-scroll-up`: a step, 60 CSS pixels, Vimium's `scrollStepSize` | the page's |
| `d`, `u` | `browser-scroll-half-down`, `browser-scroll-half-up`: half the view's height | the page's |
| `g g` | `browser-scroll-top` | `g` was `browser-reload` |
| `G` | `browser-scroll-bottom` | the page's |
| `H`, `L` | `browser-back`, `browser-forward` | `l` and `r` |
| `r` | `browser-reload` | `browser-forward` |

`l` is the page's again. `f`, `F`, `&`, `w`, `o`, `O`, `t`, `a`, `C-q` and the Edit menu's keys
stay as they were. In a field these letters are the page's, as B3a says.

- **How a page scrolls:** a turn of the mouse wheel at the middle of the page's view
  (`devtools::Request::Wheel`, `Input.dispatchMouseEvent` of type `mouseWheel`), sent with no
  answer awaited, as a hint's click is; for `g g` and `G`, through the page's host instead ("To
  an end", below). Chromium scrolls what is under that place as it does
  for the person's wheel: an element that scrolls of its own, as many sites' main column, a
  frame from another site, or the page, and it stops at the end. A fixed script in an isolated
  world, calling `scrollBy` on the element it finds, was the other way: it would reach only the
  main frame's elements, not a frame from another site, and a page that scrolls on its own
  wheel handler, as a long list that draws only its rows in view, would not move. No script
  runs for these keys. As for the person's wheel, a page sees the `wheel` event, and a map
  under the middle of the view zooms instead.
- **The amounts** (`turn` in `app/browser/input.rs`): a step is 60 CSS pixels; half the
  view is half the height of the page's view, the window's text, in CSS pixels: its points over
  the page's zoom (ADR 0313, As built, "Zoom"); `g g` and `G` turn the wheel by 100,000,000
  points, past the longest page Chromium lays out, so the scroll stops at the end.
- **To an end** (the author, 2026-12-30): `g g` and `G` send CEF's own wheel event
  (`Cef::scroll_to_end`, `SendMouseWheelEvent`), at the same place, in points of the view, which
  the page's zoom does not change. A turn over DevTools, as these keys sent it before, counts as
  a trackpad's touch, and Chromium stretches the page by a twentieth of what is left of the turn
  past its end, with no bound: the page was out of sight for about 0.75 s and back after 1.2 s.
  CEF's event has no phase, as a wheel with notches has none, and stretches nothing.
  - **While a trackpad's scroll goes on**, the fingers not lifted yet, Chromium takes the turn
    as a part of it, and the page still stretches as before. In the momentum after it, it does
    not.
  - **A page that grows** as it is scrolled is no longer followed. Before, the long stretch
    happened to push such a page on for about a second as more of it loaded. Now `G` goes to the
    end as it is at the press, and another `G` goes on. Turning again while the page grows was
    the other way: it needs a timer, and a page that handles the wheel itself would see several
    turns for one key.
- **`g` is a prefix** of the page buffer's keymap: `dispatch::page` takes it from the page, as
  it takes every key the keymap binds or starts, and the next key is oso's in a field or not,
  as any key of a sequence under way. The page keeps its focus meanwhile. `g g` goes to the
  top; `g` and any other key runs nothing and sends the page nothing, and the echo area says
  `g x is undefined`, as for oso's other prefixes; Vimium drops such a key too. `C-g` cancels.
- **A site's own keys:** `j`, `k`, `d`, `u`, `G`, `H`, `L` and `r` no longer reach a page outside
  a field. A site that binds them, as GitHub's and Gmail's `j` and `k`, gets them with `C-q`
  first, as Vimium's users pass a key.
- **Who:** the six scroll commands are `Person`, as the page's others are, so an agent never
  runs them. On an agent's page (B6a) that the person shows with `C-x b`, they scroll as
  `browser-reload` and `browser-back` act there: they read nothing of the page.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state and configuration
  directory, pages on 127.0.0.1 whose script sent their `wheel`, `scroll`, `keydown` and load
  events to their server, keys through `post-native-keys`): on a page 8,021 CSS pixels long in
  a view 560 high, each key turned the wheel at the view's middle (396, 280) and the page saw no
  `keydown`: `j` scrolled to 60 and `k` back to 0, `d` to 280 and 560, `u` back to 280, `G` to
  7,461, the bottom, and `g g` to 0; `g x` said `g x is undefined` and the page saw nothing; `l`
  went to the page. On a page whose document does not scroll and whose main column, a `div`
  under a fixed header, does, `j`, `d`, `G` and `g g` scrolled the `div` to 60, 340, 7,480 and 0,
  the document staying at 0. `H` went back to the long page and `L` forward again; `r` loaded
  the page again. With a field's focus, `j` and `G` went to the page as `keydown`s.
- **New public items:** in oso-core, `BrowserRequest::Scroll { page, by }` and `PageScroll`; in
  oso-browser, `devtools::Request::Wheel { x, y, delta_y }` and, since 2026-12-30,
  `Cef::scroll_to_end`.

### The list of pages

The author's choices (2026-12-02, through the orchestrator), each the recommended one: the open
pages are listed in a buffer float, as enghi's task list (ADR 0193), not a completion or a
buffer of its own (Q1); the agents' pages are listed, marked (Q2); `RET` on a page another
window shows selects that window (Q3); and a page's icon is the one the page names, Blink's
`/favicon.ico` when it names none (Q4), in later pull requests: the first draws a letter in its
place. The keys are `C-c b` and `T` on a page, Vimium's key for searching the open tabs.

- **`browser-list-pages`** (`Person`, `app/browser/page_list.rs`) shows `*Pages*` in a buffer
  float at the completion's place, 20 rows tall: a row a page buffer, then a blank line and the
  keys. A row is the page's icon, for now its host's first letter or digit in capitals, or `·`
  for an address with none; its title; its address; and its marks. The person's pages come
  first, as `C-x b` orders buffers (ADR 0171), then the agents' pages, marked `agent`; a page
  lent to an agent is marked `lent`. A page the window beneath the float shows is marked
  `here`, one another window shows `shown`. The row chosen first is the first not marked
  `here`, so `C-c b RET` goes back to the page before, as `C-x b RET` does. The chosen row is
  a bar across the float, as a completion's chosen candidate, and no cursor shows: a buffer
  float in `Mode::PageList` draws its point's row so (`draw::float::buffer`).
- **Its keys** (`Mode::PageList`): `RET` goes to the chosen page: nothing more if the window
  beneath shows it, else the window whose text its view covers, else another that shows it, else
  it shows in the window beneath, and the float closes. `k` closes the chosen page, as a kill of
  its buffer does, and the next row is chosen; `g` writes the list again; `n`, `p`, `C-n`, `C-p`
  and the arrows choose; `q` and `C-g` close it, as any buffer float's. With no page open, the
  echo area says so and no float opens.
- **What it shows of a page withheld from agents** (ADR 0198): its title and address, as of the
  others. `*Pages*` is withheld from agents whether the float shows or not, and the channel's
  state names only the float's buffer, never a row.
- **A site's text:** a title and an address lose their control, bidi and invisible characters,
  as a prompt's label takes them (`names::one_line`), and each is cut with `…` to its column, by
  the cells oso draws. A title takes the room the addresses leave, and at least 45% of it.
- **The rows** are written again after each event while the float is open, only where they
  changed, and only those that fit: a title that changes, a page that closes or another that
  opens shows at once. The chosen page stays chosen as rows move, and its row stays in view.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state directory and
  configuration, pages on 127.0.0.1, a test client of the channel): with three of the person's
  pages, one in two windows side by side, and the client's page, `C-c b` listed the person's
  three, the most recent first, then the client's marked `agent`; a title with U+202E showed
  without it, cut with `…`. The row chosen first was the page before. `n` and `RET` showed
  that page in the selected window and closed the float; `C-c b RET` on a page marked `shown`
  selected the other window, which showed it. `k` on the agent's page closed it, the next row
  chosen; `q` and `C-g` closed the float, its buffer gone; `T` on a page opened it, and the
  dev socket's state named the float's buffer and none of its rows.
- **Icons in the rows** (the second pull request): `oso-render` draws a column of small
  pictures, `PaneContent::Icons`, one a row from its pane's top, each as large as fits the row's
  height and the pane's width, to scale and centred, on whole pixels; a row with none shows
  nothing. A frame draws at most 64 pictures, up from 16, the windows' snapshots and a list's
  icons together, each its own texture, dropped once no pane shows it. The list of pages gives
  each page's icon, once one came (`Page::icon`, the third pull request's), to the frame for
  the lines it wrote (`draw::Beneath::icons`), and the float draws them over each line's first
  two cells, where the row then has no letter. A buffer float of another mode draws none.
- **The icons fetched** (the third pull request): a page's `OnFaviconURLChange` tells oso the
  addresses it names for its icon, Blink's `/favicon.ico` among them when it names none, at
  most 8, the one it prefers first; one longer than 4096 UTF-16 units is dropped, not cut. For a
  person's page, oso asks CEF for the first over `http:`, `https:` or `data:`
  (`Cef::download_favicon`, `DownloadImage` as a favicon, brought down to 32 points), then the
  next while one fails. CEF fetches it as the page's renderer would and decodes it there, in
  the sandbox; the browser process reads the picture at twice the scale, as premultiplied RGBA,
  and keeps it only if each side is from 1 to 64 pixels and its bytes are four a pixel. Only
  the last asked of a page is told, and only while it is open. An agent's page fetches no icon.
  Icons are kept in memory only, on their pages, at most 128 of them, about 2 MiB. The list's
  icons are drawn a layer above the float's text, whose first cells they cover.
- **Chromium fetches icons too:** its own favicon service fetches every page's icon, an
  agent's page's as well, and keeps the person's pages' in the profile's `Favicons` database,
  as Chrome does; this was so before the list (until "Chromium's own records", which deletes
  that database at each start and end). CEF does not hand that copy out, so oso asks
  for its own: an icon is fetched twice, the second time mostly from the HTTP cache. An agent's
  page fetches only from the agent's sites, so its icon reaches no further than its page.
  *Amended:* oso's own reads only the cache, see "An icon fetched once".
- **Withheld pages' icons on disk:** that database maps each page's address to its icon's
  (`icon_mapping.page_url`), so a page withheld from agents (ADR 0198) left its address there.
  *Amended:* settled by "Chromium's own records".
- **Checked in the app** (icons, on 127.0.0.1): a 16-pixel PNG, an ICO of 16 and 32 pixels
  (its 32 taken) and a 2000-pixel PNG (brought down to 64) each drew in its row; a broken file
  and a page with none (`/favicon.ico` 404) kept the row's letter; with icons sent `no-store`,
  each was fetched twice, by Chromium and by oso; an agent's page's icon was fetched by
  Chromium only, never asked by oso; nothing panicked.
- **New public items:** in oso-core, `Mode::PageList`, `BrowserRequest::ListPages`,
  `BrowserRequest::PageList` and `PageListAct`; in oso-render, `PaneContent::Icons`; in oso-browser, `Event::FaviconAddresses`,
  `Event::Favicon`, `Favicon` and `Cef::download_favicon`.

### Bluetooth

Signing in to a Google site killed the installed oso (main 877e4c678, CEF 158.0.6): macOS ended
it, as a page's sign-in made it ask for Bluetooth and its `Info.plist` had no
`NSBluetoothAlwaysUsageDescription`. The author's decision (2026-12-03, through the
orchestrator): oso's browser does not use Bluetooth, and nothing may end oso; WebAuthn stays,
so that a security key over USB and a site's other ways in keep working.

- **What asked:** the sign-in called WebAuthn, and Chrome's WebAuthn dialog went to the hybrid
  transport (a phone, by QR code and Bluetooth), which asks macOS for Bluetooth when it has not
  been answered (`AuthenticatorRequestDialogController::EnsureBleAdapterIsPoweredAndContinue`,
  `BleAdapterManager::RequestBluetoothPermission`,
  `BluetoothLowEnergyAdapterApple::RequestSystemPermission`); `BluetoothAdapterMac` asks by
  calling `+[IOBluetoothDevice pairedDevices]` on a pool thread, which is where the crash
  report's thread was. Read in Chromium 158.0.8127.89's source.
- **Why Chromium's own guard let it through:** Chromium skips Bluetooth for WebAuthn when the
  process's *responsible* process has no Bluetooth text
  (`base::DoesResponsibleProcessHaveBluetoothMetadata`), for Chromium started from a terminal.
  But a process responsible for itself is taken to be Chrome, whose `Info.plist` has the text,
  and passes without a look; `oso.app` opened from the Finder or the Dock is responsible for
  itself.
- **No switch stops it:** content adds the hybrid transport to every request but immediate
  mediation (`GetWebAuthnTransports`), Chrome gives every request with its dialog the hybrid
  transport's key (`ChromeAuthenticatorRequestDelegate::ConfigureDiscoveries`), and the
  discovery is left out only by the guard above, by `IsLowEnergySupported`, which is a constant
  on macOS but for tests, or with no such key. No WebAuthn feature turns it off
  (`device/fido/public/features.cc`), and `WebAuthenticationFilter` matches sites and
  authenticators' IDs, not transports. The testing API's virtual authenticators would replace
  USB keys too, and turning WebAuthn off (`--disable-blink-features=WebAuth`) loses USB keys
  and passkeys.
- **So macOS asks the person, once.** `Info.plist` holds
  `NSBluetoothAlwaysUsageDescription`: "oso's browser does not use Bluetooth, so please choose
  Don't Allow." With it, hybrid's question is macOS's, asked once for the app; the person
  refuses, and Chrome's dialog says Bluetooth is not allowed, its other ways (a USB key,
  another way to sign in) left. Allowing it would let hybrid use Bluetooth: the text says
  not to. The key is checked by a unit test in `handlers::process`.
- **The other ways a page reaches Bluetooth are off**, by switches oso adds to the browser
  process, which Chromium copies to the renderers: `--disable-blink-features=WebBluetooth`
  (`navigator.bluetooth` is gone; Web Bluetooth asks no permission, only a chooser, so the
  permission handler never saw it), `WebIdentityDigitalCredentials` and
  `WebIdentityDigitalCredentialsCreation` there too (digital credentials' cross-device flow
  uses Bluetooth behind the same guard, `CrossDeviceTransactionImpl`), and `WebSerialAPI` added
  to `--disable-features` (Web Serial lists Bluetooth serial ports when a page asks for one,
  `SerialPortManagerImpl::GetDevices`). `--disable-blink-features` joined the list of
  switches kept.
- **The other usage texts** (those Chrome 158 ships, in its `InfoPlist.strings`):
  - Camera and microphone (`NSCameraUsageDescription`, `NSMicrophoneUsageDescription`) and
    system audio (`NSAudioCaptureUsageDescription`, only through screen capture): oso refuses a
    media request in `OnRequestMediaAccessPermission`, and CEF then denies it with no device
    (`media_access_query.cc`), before Chromium asks macOS; `--enable-media-stream`, which skips
    the handler, is dropped as off the list. Neither is entitled under the hardened runtime
    either (`oso.app` has no entitlements).
  - Location (`NSLocationUsageDescription`): refused at the permission prompt, before Chromium
    asks macOS, and not entitled either.
  - Passkeys in iCloud Keychain (`NSWebBrowserPublicKeyCredentialUsageDescription`): Chromium
    uses them only in a process with Apple's web-browser public-key-credential entitlement
    (`icloud_keychain_sys.mm`, `ProcessHasEntitlement`), which oso lacks.
  - The local network (`NSLocalNetworkUsageDescription`): no crash report names it; reports
    from other apps say that without it macOS blocks local-network connections without asking,
    which was not checked here. The media router, which looked for devices, is off (B1d); a
    page the person opens on the local network is the one way left, and whether it loads is
    a question of its own. (2026-12-05: macOS asked without the key, so it has a text now,
    "Devices and the local network".)
  - `NSBluetoothPeripheralUsageDescription` is the key macOS used before
    `NSBluetoothAlwaysUsageDescription`, below oso's macOS 11.
  So only Bluetooth needs a text, for the reason above; the others are refused or unreachable.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state directory, opened
  with `open -n` so that it was responsible for itself, pages on `localhost`, bound to
  127.0.0.1): with the key taken out of the bundle's `Info.plist`, a page calling
  `navigator.credentials.get` with an empty `allowCredentials`, and the phone chosen in
  Chrome's dialog, ended oso as the installed one had (TCC,
  `NSBluetoothAlwaysUsageDescription`, `+[IOBluetoothDevice pairedDevices]`). With the key,
  macOS asked, oso went on, and the page got `NotAllowedError` once the dialog closed. A page
  then found `navigator.bluetooth`, `navigator.serial` and `DigitalCredential` undefined, and
  `navigator.credentials.get` with `digital` gave `NotSupportedError`.

### Find in a page

The author's choices (2026-12-03, through the orchestrator): a page has a find, started with
`/` as Vimium's and with `C-s` and `C-r` as isearch's; what is typed goes to a prompt, and the
page marks the matches and scrolls to the current one as it is typed, the prompt saying which
it is of how many (`3/17`). It is oso's own script, not CEF's `Find`, so that it finds as
isearch does, migemo included; open shadow roots are searched; the matches are drawn as boxes
in a closed shadow root, Chrome's find's yellow and its orange for the current one, not with
`CSS.highlights`.

- **The keys:** `/` (`browser-find`) outside a field, as the page buffer's other letters;
  `C-s` (`browser-find`) and `C-r` (`browser-find-backward`) in a field or not, as the Edit
  menu's keys (`dispatch::page::find_key`), as Chromium's own find is its Command-F. Each is
  `Person`, and on an agent's page (B6a) the echo area says that a find works only on the
  person's own pages. A page the person lent (B6c) is theirs, so it can be searched; while it
  is lent, the agent's screenshots and reads see the marks, the scroll and the selection, and
  so may tell what was looked for.
- **The prompt:** a text prompt, `Find in page: ` (or `Find backward in page: `), with the
  history `browser-find`, so the input method, `DEL`, `C-y` and `M-p` work in it as in any.
  It reads on the echo row, not in a float, and ends the row with its keys, `C-s next  RET
  stop  C-g leave` (ADR 0315, Q7, step 9).
  While it is open, its keymap is the minibuffer's with `C-s` (`browser-find-next`) and `C-r`
  (`browser-find-previous`), the next match and the one before, round the ends; with nothing
  typed, either takes the last string found, as isearch does. `RET` (`browser-find-done`) ends
  the find there and selects the current match, which the page keeps (and `M-c` copies);
  `C-g`, or anything else that closes the prompt, takes the marks away and scrolls the page and
  what scrolled in it back to where they were. The prompt says `3/17`, `1/10000+` past the
  script's bounds, or `No match`.
- **What it looks for** (`Editor::page_find`, in oso-core): as isearch with migemo on
  (ADR 0116, `[search] migemo`): romaji that gives kana looks for every string migemo's pattern
  matches, the string, its kana in each form and its full-width letters, and a dictionary's
  words while they fit, at most 1,024 strings besides the words, 2,048 with them, as many as
  the script takes, and 64 KiB in all; past that the words go, and past it without them the
  string is looked for as it is. Anything else is looked for as it is, and a string of more
  than 4 KiB is not looked for (the prompt says it is too long). Case is ignored unless an upper-case letter is typed. The pattern is not
  handed to the page as a regular expression: migemo's is written for the `regex` crate, whose
  escapes JavaScript's `u` flag refuses, so the script gets the strings, escapes them itself
  and joins them with `|`. A string that would use a dictionary oso has not read asks for the
  person's, as isearch's does, and not while a buffer that may hold secrets shows (ADR 0044).
  That regular expression is JavaScript's, not the `regex` crate's, though AGENTS.md has oso
  use only that crate: it runs in the page's renderer, not in oso's process, is made only of
  escaped literal strings, and its runs are bounded (below), so the rule, which is for the
  linear time of oso's own matching, does not reach it.
- **The script** (`oso-browser/src/scripts/find.js`), in an isolated world of the page's main
  frame made as link hints' is (B4b), called with `Runtime.evaluate`, the strings escaped as
  JSON strings: it reads the text nodes of the document and of its open shadow roots, leaving
  out `script`, `style`, `textarea`, `select`, frames and the like, into one string with a line
  break at the start and the end of each block element and between a shadow root's text and
  its host's children, so that a match runs across inline elements (`nee<b>dle</b>`) but not
  across blocks or into a shadow tree. Closed shadow roots are not searched, nor frames of
  another site; a frame of the page's own process is, by a script of its own (ADR 0313, As
  built, "Find in frames"). A match
  whose element `checkVisibility` says is hidden is not counted. The first call finds where the
  view's text starts (or backward, ends), and every string is found from there, as isearch
  finds from where it began: the current match is the first at or after it, or backward the
  last before it.
- **Bounds:** 2 Mi characters of text and 200,000 text nodes are read, of at most 1,000,000
  nodes looked at, 10,000 matches kept, 2,048 strings and 128 Ki characters taken, and one call
  matches for at most 50 ms, looked at between windows of the text and every 256 matches; a
  window is 16 Ki characters for up to 16 strings and less for more (down to 1 Ki), so that
  one regular expression's run is bounded; past any of them the count is what was found, with
  `+`. At most 1,000 boxes are drawn, those in view, their places all read before any is made,
  so the page lays out once; again on each scroll and resize, from an animation frame, and
  100 ms after the page changes. The text is read again on the next call after the page
  changes (a `MutationObserver`), but not more often than every 500 ms, so a page that changes
  all the time is not read at every key; the current match is kept by its place.
- **Drawing:** a box over each part of a match in view, in a closed shadow root of an element
  of oso's over the page, as link hints' labels are: `rgba(255, 235, 0, 0.45)` and
  `rgba(255, 140, 0, 0.6)` for the current one. The boxes are in a box of the shadow root's that
  takes no pointer and clips them (`contain: strict`): the page's scripts can restyle oso's
  element, as it is in the document, but neither hit-testing it (`elementFromPoint`) nor its
  size tells them where the boxes are. `CSS.highlights` would have painted under the
  text, but its registry is the document's, shared by every world, so the page's scripts could
  read the ranges marked, which is what the person typed; and its `::highlight()` rule would
  have had to go in the document's style sheets, which the page reads too, and in each shadow
  root's to reach the text there.
- **Under the prompt:** the prompt reads on the echo row (ADR 0315, step 9), so nothing
  covers the page, which stays live: the marks and the scroll show as the page draws them.
  After an answer of the script's that says the view changed (other boxes, or the same ones
  elsewhere), a warm snapshot (ADR 0313, L4) is old (`Shot::changed`). Where a float covers
  the page all the same, as a prompt nested in the find's, the snapshot is taken again, so the
  marks and the scroll show under it, some 30 ms later; at most one is taken at a time. Before
  step 9 the prompt was a float over the top of the page, which showed as its snapshot (B3c)
  while the find went on.
- **What the page sees:** an element of oso's at the end of the document while the find is up
  (not what it holds), the page and its scrolling elements scrolled as each key moves the
  current match, and after `RET` the current match as the document's selection, which
  `getSelection()` reads, as Chrome selects the match when its find closes. A match in what the
  page lets the person edit (`contenteditable`) is not selected, so that the keys typed next
  do not go into it. It is not given the string, the strings migemo made or the marks, but as
  with Chrome's own find, a page made for it can guess from where it was scrolled at each key,
  and from the selection, what was looked for. Nothing of the page's text leaves the page but
  the counts, and neither the string nor the page's text is logged; `PageFind` and
  `FindStrings` print only how many strings they hold.
- **Answers** are read as link hints' are: one awaited at a time, at most 4 KiB, only the
  expected shape, carrying the find's word. A string typed or a step asked meanwhile waits for
  it; only the newest string is sent. One not answered in 3 s is given up, and nothing is
  asked again until the prompt's text changes. A find started while the page loads waits for
  the load; a load once the find has reached the page stops it there, the prompt saying so,
  and nothing of it goes to the new document, which may be another site's. `RET` before the
  script has the page ends the find at once. The find ends with its prompt, or when its page
  closes or leaves the window beneath the prompt.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state and configuration
  directory, a page on 127.0.0.1 whose script sent its scroll, selection, `keydown`s and the
  count of the document's children to its server, keys through `post-native-keys` and the dev
  socket): `/` opened the prompt; `needle` found 6, `Needle` among them, one across a `b`, one
  in a scrolling `div` and one in an open shadow root, and not one in a `display: none`
  paragraph; `C-s` stepped to 2/6, 3/6 and 4/6, the page scrolling to 1,268 and then to 2,929
  with the `div` at 530; `C-r` went back, and `C-s` went round; `C-g` scrolled the page and the
  `div` back to 0 and took oso's element away; `kana` found かな and カナ, and `RET` left the page
  at 1,305 with カナ selected; with the focus in an `input`, `x` went to the page and `C-s`
  opened the prompt, where `C-s` took `kana`, the last string found; `C-r` from the top found
  the first match and then went round to the last. The dev socket's screenshot showed the
  current match orange and the others yellow under the prompt. After the reviews: a page whose
  script gave oso's element `pointer-events: auto`, a `transform`, `overflow: scroll` and a
  size, and hit-tested the view every 0.7 s, hit only that element's own box (the same 50
  points) and read the same scroll size whatever the marks were; `a.b`, `(x)`, `$1`, `\d` and
  `a/b` each found only their own text, `a.b` not `axb`; a match in a `contenteditable` box was
  scrolled to but not selected after `RET`, and the focus stayed out of it; a page that
  reloaded itself during a find left the prompt saying the find stopped, and its new document
  got no element of oso's, then or for the keys after.
- **Measured** (the same build, timings taken in the script for the check and then taken out,
  a 2.9 MB page of 40,000 paragraphs, `kana` typed and `C-s` five times): the first call read
  the page in 66 ms, every later key took at most 7 ms in the page and every step at most 1 ms,
  with `1/10000+` past the bound; oso's key latency stayed at 1.3–2.9 ms (unoptimized build).
  While the prompt covers the page, its view is hidden, and Chromium gives it no animation
  frames but the ones a snapshot takes.
- **New public items:** in oso-core, `BrowserRequest::Find { page, backward }`, `FindStep {
  backward }` and `FindDone(String)`, `Editor::page_find` and `PageFind`; in oso-browser,
  `scripts::Call::FindSet`, `FindStep` and `FindEnd`, and `scripts::FindStrings`.

### The pump's fallback while the browser is quiet

The author's later list asked for the pump's work for nothing while a page shows; the author
approved an adaptive fallback (2026-12-05, through the orchestrator).

- **What it was:** with a still page shown, the 1/30 s fallback called CEF 28 times a second
  with nothing to do (p50 11 µs), against CEF's own asks 4 times a second. Those calls were most
  of the ones that held the main thread about 10 ms (B2's limit): a call that comes within 10 ms
  of a task CEF has waiting works on until that task has run.
- **Why a fallback at all:** with none, CEF stopped asking a few seconds after a page's load,
  and the page's title, set every 200 ms by its script, stayed at its first. CEF's external pump
  does not ask for every call its work needs, so a fallback must call it now and then.
- **The rule** (`app/browser/pump.rs`): the fallback is 1/30 s while the browser is busy, and
  for a quarter of a second after the last sign of it: a call was asked for at once, a page
  loads or opens, CEF told oso something, or the person's key, wheel or button came, a key over
  a page included (which may go to the page's own view, `page_claims_key`). oso gives CEF work
  it may not ask for (a command, an agent's act, an answer to a page's question), so `Cef` asks
  the pump for a call at once whenever oso calls it on a page, opens one or answers a question.
  While the browser is quiet, the fallback doubles after each call, up to 1 s. Other events of
  oso's, as a terminal's output or a redraw, leave it quiet. Calls CEF asks for come at their
  time as before.
- **Measured** (`just dev-bundle`, CEF 158.0.6, a scratch state with uBlock Origin Lite, pages
  on 127.0.0.1, the dev log's pump summary):

  | | asked by CEF | the fallback | oso's CPU |
  |---|---|---|---|
  | Before, still page, 65 s | 244 calls, 5 over 8 ms | 1856 calls (28/s), 11 over 8 ms | 0.55 s a minute |
  | After, still page, 65 s | 231 calls, 6 over 8 ms | 308 calls (5/s), 5 over 8 ms | 0.18 s a minute |
  | Before, `browser-reload` six times, 45 s | 511 calls, 24 over 8 ms | 1251 calls (28/s), 25 over 8 ms | |
  | After, the same, 45 s | 399 calls, 22 over 8 ms | 372 calls (8/s), 10 over 8 ms | |

  From `browser-reload` to the page's new title in the modeline: 37–56 ms before, 37–53 ms
  after, each after 6 s of quiet; the dev socket's `get-state`, polled for the title, is itself
  an event. A letter typed into a page's field after 10 s of quiet (the dev socket's
  `post-native-keys`, which AppKit sends to the page's view as a person's key) showed in the
  page's title 33–55 ms after, the first of six 100 ms. A page whose script changed its title
  every 200 ms showed each change on time.
- **The limit stays:** CEF's own asked calls still hold the main thread up to 10 ms now and
  then, as B2 records.
- **Seen beside it:** with uBlock Origin Lite, the first page after CEF starts brings one asked
  call of 100 to 137 ms; none without the extension, none for a second page. It is inside CEF,
  whose symbols are stripped, most likely the extension's start (its stored choice of rulesets
  given to Chromium, which loads their indexes). oso cannot shorten it.
- **No new public items.**

### What CEF reaches on its own

The author asked why CEF connected to www.google.com when only pages on 127.0.0.1 were open,
and for it to stop (2026-12-05, through the orchestrator).

- **Seen:** a scratch profile's `Network Persistent State` named `https://www.google.com`, and
  CEF's network process held a QUIC and a TCP socket to it, with only a 127.0.0.1 page open.
- **The causes**, from a Chromium net log (`--log-net-log`, in a build for the check only, not
  kept) and `lsof` on oso's own child processes. CEF asks four things of Google with no page
  asking:
  - `https://www.google.com/async/folae?…`, AI Mode's eligibility check, 1 to 4 s after the
    start, as a site of `google.com` for cookies: with a profile signed in to Google, its
    cookies would go with it. Its answer also names a report address at
    `csp.withgoogle.com`. Off with the feature `AimEnabled`.
  - A preconnect to `https://www.google.com/`, the default search engine. Off with
    `PreconnectToSearch`.
  - `http://clients2.google.com/time/1/current`, in plain HTTP: the network time query. Off
    with `NetworkTimeServiceQuerying`.
  - `https://safebrowsing.googleapis.com/v4/threatListUpdates:fetch?…&key=dummytoken`, about 4
    minutes after the start: Safe Browsing's list updates, with the placeholder key CEF's
    builds carry, so they protect nothing. No switch of 158.0.6 stops them; the profile's
    preference `safebrowsing.enabled`, which oso now sets to false with the password manager's
    (`app/browser/profile.rs`, B4d), does.
- **The change:** the three features join oso's `--disable-features`
  (`handlers/process.rs`), and the preference joins those oso turns off. Each was checked by
  taking it out again: its request came back. `--disable-background-networking` stopped none
  of the four, so oso does not add it.
- **Checked** (`just dev-bundle`, CEF 158.0.6, a new scratch profile with uBlock Origin Lite, a
  page on 127.0.0.1): for 5 minutes, the net log had no address but 127.0.0.1, the only name
  looked up was 127.0.0.1, `lsof` saw no socket of CEF's processes to another host, and
  `Network Persistent State` named no server.
- **Still open:** a profile signed in to a site, or with the person's own extensions, was not
  checked; 1Password's extension talks to 1Password, as it must. The check ran with
  `[browser] update = "off"`; oso's own update checks are recorded in their steps (B1, B5).
- **No new public items.**

### Chromium's own records

The page list's notes left open that Chromium's `Favicons` database keeps the address of a page
withheld from agents (ADR 0198). Its other records do more: the author chose to stop them and
delete them (2026-12-05, through the orchestrator).

- **What Chromium kept** in the profile's `Default` directory, read from a scratch profile:
  `History` held every page shown, its address, title and visit count, and its visits; `Top
  Sites` listed the same addresses; `Network Action Predictor` kept their hosts; `Favicons`
  mapped page addresses to their icons. oso uses none of them: its history is its own file,
  which keeps a withheld page out. So a withheld page's address and title stayed in the
  profile.
- **The change** (`app/browser/profile.rs`):
  - the preference `history.saving_disabled` is set true with those oso turns off (B4d), so
    Chromium saves no history, top sites or visited links;
  - on the loading thread before `CefInitialize`, and on a thread of its own once `CefShutdown`
    returns, oso deletes `Favicons`, `History`, `Top Sites`, `Network Action Predictor`,
    `Shortcuts` and `Visited Links`, each with its `-journal`, from the profile's `Default`
    directory. The list is fixed: no pattern, no walk. Each is deleted only if it is a regular
    file, by its own name in the opened directory, never through a link; a name that is anything
    else is left, and keeps the browser off with a message, as a profile file oso cannot read
    does. An exit waits for the deletion at most 250 ms; a crash leaves them to the next start.
- **What it costs:** a visited link's colour does not last past a restart; Chromium fetches a
  page's icon again at each start (mostly from the HTTP cache), as its database no longer
  holds it.
- **What stays:** the HTTP cache, cookies and sites' storage hold what any page left, a
  withheld page's among them; they are what a profile is for, and stay. While CEF runs,
  `Favicons` maps a page shown to its icon: the preference does not stop that, so the database
  goes at the end.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.6, a scratch state and configuration
  with `agent_sites = ["127.0.0.1"]`, pages on 127.0.0.1, the files read with `sqlite3`
  read-only): the profile came with three pages and their titles in `History` and in `Top
  Sites` from earlier builds; at the start they were gone, and Chromium made its files anew,
  empty. With a person's page with an icon shown for 15 s, `History` held no page, `Top Sites`
  only Chromium's own web store entry and the predictor none; `Favicons` mapped the page to its
  icon. An agent's page, opened through `oso mcp`, left its title, address and icon nowhere in
  the profile, its cache included. After the exit, which `CefShutdown` ended in 38 ms, none of
  the six files nor their journals was there, and nothing was refused.
- **No new public items.**

#### The shared database (2026-12-06)

The W probe found a `data:` download's page in `Default/shared_proto_db`, which outlived the
deletion above: every download any page made kept its addresses there across restarts. The
author approved a follow-up after W (2026-12-06, through the orchestrator).

- **What it is,** from Chromium's source read on `main`, not on the 158 tag CEF 158 is built
  from: leveldb_proto's shared database, one LevelDB for nearly every client of
  `ProtoDbType`, with `metadata/` holding each client's migration state and corruption count.
  Its download records (`DOWNLOAD_DB`, `DownloadDBImpl`) keep each download's chain of
  addresses, referrer, the page it came from, its paths, state and request headers, a finished
  download's too until it is removed. Its other clients are features of Chrome's and Android's;
  which of them CEF 158 makes was not checked.
- **Deleting it** is a new profile to Chromium: with no directory, the shared database is made
  empty with new metadata, each client is marked as moved to it, and nothing fails or comes back
  from elsewhere. Chromium deletes the whole directory itself after five failed starts.
- **The change** (`app/browser/profile.rs`): `shared_proto_db` is deleted whole with the six
  files, before `CefInitialize` and after `CefShutdown`, only if it is a directory, by its name
  in the opened `Default` directory, with `Directory::remove_tree`: a name at a time from each
  directory's own descriptor, following no link, never into another file system. A link or a
  file at that name is left, and a tree that cannot be deleted whole keeps the browser off with
  a message, as for the files.
- **What it costs:** a download interrupted by a quit cannot be resumed after a restart, as its
  record is gone; oso has no resume, and says such a download failed. Its partial file stays in
  the downloads directory. The other clients start again empty at each start; oso shows nothing
  of them.
- **No new public items.** Not checked in the app: the W probe's finding stands for what was
  there, and unit tests delete a scratch tree, leave a link and a file, and keep what a link
  inside leads to.

### Devices and the local network

The device APIs Chromium 158 still gave pages after "Bluetooth", and the local network, which
macOS 15 and later ask the person about. The author's decisions (2026-12-05, through the
orchestrator): the local network gets a usage text naming its one use; Web Share is off.

- **The local network.** macOS asks before an app reaches the local network: a page on a
  local address or a `.local` name, and a page's WebRTC, whose host candidates Chromium names
  over multicast DNS, so an ordinary site's video call can ask too. Unlike Bluetooth, macOS
  never ends the app for it. Apple's note (TN3179) does not say what it does for an app with
  no text; seen in use, macOS asked without the key, and each differently signed build of
  oso is listed on its own in its settings, as it knows an app by its signature. It asks for
  the app that started the helper, and CEF 158 starts its network service as oso's, so the
  text is in `oso.app`'s `Info.plist` only: "oso's browser needs your local network only for
  pages you open on it, such as a router's page. If you do not open such pages in oso, choose
  Don't Allow." A unit test in `handlers::process` checks it. An ad-hoc-signed dev bundle may
  be asked again after a rebuild.
- **A page's requests to the local network** are Chromium's to check (Local Network Access):
  on by default for its own requests, WebSockets and WebTransport, each asking a permission
  that oso refuses (`OnShowPermissionPrompt`). Its WebRTC check is off by default; oso turns
  it on, `LocalNetworkAccessChecksWebRTC` in `--enable-features`, which joined the switches oso
  adds names to. So once the person allows the local network for the pages they open there,
  another site still does not reach it.
- **Off:** WebUSB (`WebUSB` in `--disable-features` and `--disable-blink-features`), WebHID
  (`WebHID` in `--disable-features`), and Web Share (`WebShare` in `--disable-blink-features`),
  which opens macOS's share sheet. oso's browser has no use for them.
- **Web Bluetooth is off in the browser process too**, by Chromium's kill switch for its
  permission: `--force-fieldtrials=PermissionsKillSwitch/oso` with
  `--force-fieldtrial-params=PermissionsKillSwitch.oso:Bluetooth/blocked`, which
  `ChromeBluetoothDelegate::AllowWebBluetooth` reads before it touches the adapter. oso adds
  both; one from elsewhere is dropped first, as neither is on the list kept.
- **Kept:** Gamepad, which reads only game controllers, asks macOS nothing and has no switch;
  Web MIDI, whose permission oso refuses. Web NFC, Smart Card, Web Printing and Direct Sockets
  are not given to pages on macOS.
- **Checked in the app** (`just dev-bundle`, CEF 158.0.7, opened with `open -n`, a scratch
  state directory, a page on `localhost` bound to 127.0.0.1): the page found `navigator.usb`,
  `navigator.hid`, `navigator.share`, `navigator.serial` and `navigator.bluetooth` undefined,
  and `navigator.getGamepads` a function. In a build for the check alone, with Web Bluetooth
  left in Blink, `navigator.bluetooth.getAvailability()` gave `false`, and `requestDevice`
  after a click gave `NotFoundError: Web Bluetooth API globally disabled.`, with no question
  from macOS.

### An icon fetched once

The author's later list asked that a page's icon be fetched once, not by Chromium and again by
oso, and chose: oso reads Chromium's copy from the HTTP cache, after Chromium's own request; an
icon the cache does not keep (`no-store`) shows the page's letter, with no second fetch
(2026-12-05, through the orchestrator).

- **How** (`oso_browser::handlers::favicons`, `handlers::navigation`): oso's download of an
  `http:` or `https:` icon (`Cef::download_favicon`, `DownloadImage`) carries a fragment,
  `#oso-favicon`, in place of any of its own: a fragment is never sent, nor part of the cache's
  key. The resource request handler sees the request as a favicon's (`RT_FAVICON`) with the
  mark, and sets `UR_FLAG_ONLY_FROM_CACHE` on it. A `data:` icon is read as before.
- **When the cache has nothing yet:** oso may ask before Chromium's request has written the
  icon. A download that finds nothing waits for Chromium's own request for that page and
  address to end (`OnResourceLoadComplete`, unmarked, `RT_FAVICON`), then reads the cache once
  more; if that ended first, at once. A wait ends after 3 s, as when Chromium has the icon in
  its `Favicons` database and fetches nothing: the download then fails, and the page keeps its
  letter or tries its next address, also from the cache only. The retries go out from the pump's
  call on the main thread, which the end of Chromium's request asks for at once.
- **What changes for privacy:** each icon request that leaves is Chromium's own, with what its
  favicon service sends (the page's site's cookies by the site's rules, as before); oso's
  sends nothing. An agent's page fetched no icon of oso's before, and still does not.
- **Checked** (`just dev-bundle`, CEF 158.0.6, a new scratch profile, a server on 127.0.0.1
  that logged each request): in a spike, oso's marked request reached the handler as a
  favicon's and took the flag; with the change, a page whose icon was sent with
  `max-age=3600` and one whose icon was sent `no-store` were each opened, twice over: the
  server had one request for each icon, the list of pages drew the first's icon, and the
  second's row kept its letter.
- **No new public items.**

### Starting ahead

The author's later list asked what is left of the start's stall: `CefInitialize` holds the main
thread 160 to 270 ms with uBlock Origin Lite since B5c's rulesets (median about 200 ms), and the
first page waits for the loading thread and that call. The author chose (2026-12-05, through the
orchestrator): start CEF ahead, but only for a person who uses the browser, after 5 s without
input and never while a restart holds it, with `[browser] start` to say otherwise; a start ahead
that fails says nothing.

- **Who uses the browser** (`app/browser/ahead.rs`): their pages showed an address within the
  last 14 days, as the history (B4a) keeps it. 14 days, so that a person who opens a page a
  week or so apart keeps the start ahead, and one who stopped does not pay for it for long.
  Pages carried over a restart (B2c) loaded CEF before this, as soon as the restart stayed, and
  still do; while none of them is shown, CEF starts as ahead.
- **`[browser] start`:** `"ahead"` starts ahead whatever the history says; `"first-page"` only
  when a page asks, as before; with neither, the history decides, once read. It is read while
  oso is idle, so a change applies at once.
- **When:** CEF loads once oso has had no key, input method event, wheel turn or mouse button
  for 5 s, from the instance's start, and the loop wakes for it then. Once loaded, it starts
  after 5 s with no input again, however long that takes, while no page wants it. A page
  shown in a window, or an agent's, wants it: then B5c's rule holds, 300 ms after the last
  input and at most 2 s after the load. Never while a restart holds the browser, nor while
  oso leaves.
- **What is said:** a start ahead shows no "Starting the browser…", and what its load or
  `CefInitialize` says fails, or an extension's notice at the load, goes to the log only,
  while no page wants the browser. The phase is kept, so a page opened later says how the
  browser went, as its buffer does.
- **What it costs** a person who uses the browser, measured before this change with no page
  open (Apple M5 Pro, a dev bundle with uBlock Origin Lite): oso's footprint went from 35 to
  114 MB, and CEF's helpers add about 155 MB (GPU 37, network 24, storage 20, the extension's
  renderer 49, a spare renderer 25), about 240 MB in all; five processes; the extension's
  unpacked copy, about 40 MB, is written at each start (B5); `CefShutdown` takes 25 to 55 ms
  more at exit. Nothing is shown and nothing reaches the network on its own ("What CEF reaches
  on its own").
- **Checked in the app** (dev bundle, scratch state, a page on 127.0.0.1): with a visit in the
  history and no setting, CEF loaded 5 s after launch and started (`CefInitialize` 147 to 196
  ms) with nothing in the echo area; the page opened later was made at once. With
  `"first-page"`, or with no history and no setting, CEF did not start; with no history and
  `"ahead"`, it did. A letter posted each second for 8 s held it back until 5 s after the
  last. The first page still costs one pump call of 66 to 70 ms: it comes when the page is
  made, 9 s after a start ahead as at once after a start for the page, so it is the page's,
  not CEF's start, and starting ahead does not remove it.
- **No new public items.**

### A page at a scale of 2

The author's later list asked what a page costs on a Retina screen against one at a scale of 1,
and whether the snapshots should be taken at 1x there. The author chose (2026-12-05, through
the orchestrator): record the numbers, change nothing, and keep the snapshots at the screen's
scale.

- **How it was measured:** `just dev-bundle`, a 1200 x 800 point window moved between an
  external display at a scale of 1 and 100 Hz and the built-in one at a scale of 2 and 120 Hz,
  pages on 127.0.0.1, over the dev socket; CPU time read from each process for 11 s.
- **A page that scrolls:** 99.9 frames a second at 1x (p50 10.0 ms, p99 11.9 ms), 120 at 2x
  (p50 8.3 ms, p99 10.3 ms), none dropped at either. CPU in the 11 s: the GPU helper 380 ms at
  1x and 450 ms at 2x, the renderers 420 and 510 ms, oso 220 and 210 ms.
- **A heavy animation:** 100 frames a second at 1x (p99 11.8 ms), 120 at 2x (p99 10.3 ms). The
  GPU helper 1,000 and 1,270 ms, the renderers 2,650 and 3,710 ms.
- **A float's snapshot (B3c):** 85 to 109 KB of JPEG at 1x, 247 to 277 KB at 2x; from the ask
  to the decoded picture 39 to 50 ms and 68 to 79 ms, of which the decode 9 and 31 ms, off the
  UI thread; the frame that uploads it 1.6 to 1.7 ms and 3.9 to 4.5 ms.
- **A key:** `M-x` over a page showed in 7 to 10 ms from the key to the screen at both scales.
- **What follows:** at 2x a page costs CEF's processes about a fifth more CPU, and a heavy
  page up to two fifths in its renderers, which is Chromium's drawing at the screen's pixels;
  oso's own share does not grow. A snapshot at 2x comes about 30 ms later and its upload frame
  takes 2 to 3 ms more, still well within a frame, while a 1x snapshot would draw the page
  behind a float at half the screen's pixels, blurred on a Retina screen. So the snapshots stay at the screen's scale, and nothing
  else changes.
- **No new public items.**


### A listed file in a page: `W`

Status: Accepted (the author, 2026-12-06, through the orchestrator), with the probes' findings
below. A security review read the first draft; the author chose to fix every finding and took
(a) for each question (Q-W1 to Q-W6). It is built in two pull requests: W-1, `oso-browser`'s
rules and network prediction off; W-2, dired's `W` and the app's file pages.

The author chose (b) for dired's `W` (`browse-url-of-dired-file`, ADR 0134): it opens the file
at point in oso's browser, not the system's. Until now no page loads `file:` at all:
`navigation::may_load` lets a frame load only `http`, `https`, `data`, `blob` and two `about:`
addresses, `may_fetch` cancels every `file:` request of any page, and `address::page_address`
refuses `file:` before oso asks CEF anything. This section says what changes and what does not.

What Emacs does (probed in `emacs -Q`, 32.0.50, with `browse-url` stubbed): `W` hands the
browser `file://` and the absolute path, each name percent-encoded as UTF-8 (`a b.html` gives
`a%20b.html`); a link goes by its own path; any file goes, a directory, `.` and `..` too; on
the header it says `No file on this line`. oso does not copy its character set (below).

#### What `W` opens (Q-W6 (a))

- **A regular HTML file only:** `.html`, `.htm` or `.xhtml`, judged on the name of its real
  place. Anything else says `W opens an HTML file`; `.`, `..` and a directory say `W opens a
  file; RET lists a directory`; the header says `No file on this line`. For a `file:` address
  Chromium takes the type from the extension and sniffs an unknown one, so a file with no
  extension could be shown as HTML.
- **A link** is followed to its real place (the loader's `resolve`), and the page loads the real
  place's address, so that what is judged is what loads.
- **Secrets.** A file that may hold secrets, judged as a visited file is (by the row's name and
  by its real place, ADR 0058), or any row of a listing that may hold them, says `W opens no
  file that may hold secrets`: a page buffer has no path, so oso's secret handling would not
  cover what it shows.
- **A file that is not regular at the moment of the check,** a FIFO or a device, is refused.
  The check and the load are not one step: a link or the file can be replaced between them, or
  before a reload. That is left, and said here; with no script, no network, no download and no
  agent (below), what such a swap can do is show another local file's text to the person, who
  asked to see a file.

#### The address

- **Its own encoding, not Emacs's.** oso writes `file://` and the real place's absolute path,
  percent-encoding every byte but ASCII letters, digits, `-`, `.`, `_`, `~` and `/`, so that
  `#`, `?`, `%`, `\`, a tab, a line break and control characters at either end cannot make the
  address name another file, part of a fragment or a query. A path that is not UTF-8 is
  encoded byte by byte the same way.
- **It must map back.** Before anything loads, oso decodes the address again and checks that it
  names exactly the real place it checked; one that does not, or longer than `ADDRESS_UNITS`
  (4096), is refused.
- **Compared exactly.** The allowed address is the one CEF reports for it, canonical, compared
  whole: a file page's main-frame addresses are read up to `ADDRESS_UNITS` and must come whole,
  in every check below, not only when sites go to Brave. CEF reports the address exactly as
  oso writes it (probed: `%20`, `%28`, `%C3%A9`, `%27`, `%25` and a bare `~` came back the same
  in `on_before_browse`, `on_before_resource_load` and the address change), so oso's own string
  is the one compared. The fragment is left out of the comparison: everything from the first
  `#`, which oso's encoding never writes in the path, is cut from the address before it is
  compared, as back and forward reach `page.html#part` as a main-frame load (probed).
- **Kept apart from `page.address`.** The allowance is the app-side `Page`'s own field, set once
  by `W`; `page.address`, which CEF's address changes overwrite (`page_address`), is never read
  to decide what may load.

#### Only the person's `W` makes a file page

- The command is `Reach::Person`: the agent channel never runs it. Nothing else makes an
  allowance: a typed address (`page_address` and `resolve` still refuse `file:`), a link,
  `M-x browser-open`, a popup, an agent's tool (`agent_may_load` still refuses it, as its tests
  check), a carried state (below), or a dev socket call other than the person's keys.
- **Every browser made for a file page is made the file page's way,** in `open_browser`, the
  first time and each time again: after `discard_hidden_pages` closed it, when it is shown
  again, and anywhere else a page's browser is made again. That way is: at `about:blank`, with
  `javascript = STATE_DISABLED` in its browser settings, its allowance registered with
  `Pages` by its new `PageId`, and only then the address loaded. The in-app check discarded a
  file page and showed it again (below). The page's history starts with that `about:blank`, which is not shown and goes
  nowhere: back from the file reaches it, a blank page, and forward returns to the file, the one
  address it may load.

#### What a file page is refused

- **Every other address in its main frame,** as a link, a form, `<meta refresh>`, a redirect or
  a fragment-less change of its own address: a file page's main frame loads only its allowed
  address, not as a redirect (`on_before_browse`'s last argument, ignored today). This is
  checked before the Brave rule, so a link from a file page never reaches Brave either. A
  same-document fragment (`#part`) is not asked about, and changes the address CEF reports
  with no `on_before_browse` (probed); a later main-frame load of the allowed address with a
  fragment, as back and forward make, passes, the fragment cut as above. A link to a site says so in the echo area
  and opens nothing (Q-W4 (a)).
- **Every window:** `on_before_popup` refuses any a file page asks for, before the Brave rule.
- **Its subframes:** an `iframe` keeps `may_load` as it is, so `file:` and any other scheme
  outside `PAGE_SCHEMES` are refused there; one of `http(s)` is refused by the network rule.
- **Files it uses** (Q-W3 (a)): no stylesheet, image, script or frame from disk. `may_fetch`
  sees the main frame's own load (probed: resource type main frame, from the file page's
  browser), so it lets through, for a file page only, exactly its allowed address, compared
  whole, and nothing else of `file:`. Every other `file:` request was refused there, the
  page's icon too; an `iframe` of a file was refused in `on_before_browse` first.
- **The network:** every `http:` and `https:` request of a file page is cancelled in
  `on_before_resource_load`, which has the page's browser, as is every request but its own
  address's and an inline `data:` or `blob:` one's. Network prediction is turned off for the
  whole profile, as CEF sets it only per request context: Chromium's
  `net.network_prediction_options` is set to never on the global context once it is ready, and
  on each agent's. No file page opens if that failed.
- **What that costs every page.** With prediction off, Chromium no longer resolves a link's
  host or opens a connection to it ahead of a click, nor prefetches or prerenders what a site's
  speculation rules or `<link rel=prefetch>` ask: an ordinary site's next page loads a little
  slower, by a DNS lookup and a connection's setup, and a site built on prerendering loads
  its next page as any other. Nothing else of browsing changes. The author accepted that cost
  (2026-12-06), as it also answers the prerender left below. Probed with scripts on (today's default) and a listener on the
  loopback address: an `img`, `<link rel=prefetch>`, `<a ping>` (resource type ping) and
  speculation rules' prefetch and prerender all reached the listener, each through
  `on_before_resource_load`; so that is where the rule goes. The prerender's request came with
  no `on_before_browse` at all, so no check of a file page may rest on `on_before_browse`
  alone. What is left is in "What the probes found".
- **Downloads:** every one from a file page is refused in `can_download`, which has the page:
  `<a download href="data:…">` needs no script.
- **Leaving it:** with links, popups and redirects refused, its history holds only its own
  address and the first `about:blank`.
- **A web link opened as an ordinary page, by the person only** (the author, 2026-12-06): `F`
  and a label, or `RET` on a link of the page's text, open a file page's `http(s)` link as a new
  ordinary page in the other window, as they do from any page; the file page itself loads
  nothing. They are the person's keys, as typing the address would be; a file link stays
  refused there too (`The link is not one a page opens`).

#### Scripts (Q-W1 (a))

- **None:** `javascript = STATE_DISABLED`, set when its browser is made and fixed for its life.
  This keeps "opening a file never executes anything" true of `W`.
- **Extensions.** No extension's content script runs there: `Manifest::confine_hosts` takes
  `file:` out of every manifest's matches. This holds only while no extension oso loads can be
  started on a file page: oso shows no extension's action button and runs no extension's
  command there. One that could would reach the page through `activeTab` and `scripting`, as
  Chromium gives an extension loaded unpacked file access. A later change that shows extension
  buttons over pages has to refuse them on file pages first.

#### Agents (Q-W2 (a))

- A file page is withheld from agents as a page opened from a secret is (ADR 0198): its buffer
  is named `*web*`, never after the row; its text, tree and screenshot are never given; its
  page-as-text buffer is withheld too. It cannot be lent: `lent_site` gives `None` for anything
  but `http(s)`.

#### Reload, back and forward, history, restart

- **Reload** loads the allowed address again; the file is read as it is then.
- **Back and forward** go between the file and the first `about:blank` only.
- **History** keeps none: `history.rs` records only `http(s)` addresses, and a test says
  `file:` is never kept. The Go prompt's `M-n` offers the page's address, which `resolve`
  refuses on `RET`, as it does now.
- **Chromium's own records** (probed): after visits, a reload, back and a quit, no file of
  the profile held a file page's address but `shared_proto_db`, Chromium's download records,
  where the `data:` download's page was written. With downloads from file pages refused, none
  is written; nothing else needs turning off. *Amended:* that directory is now deleted at each
  start and end for every page's downloads, see "Chromium's own records", "The shared
  database".
- **A restart** (Q-W5 (a)): a file page is not carried. `carry_pages` leaves file pages out by
  their mark, not by their address, and `page_handed_over` refuses a carried page whose address
  is `file:`, from any state, so no allowance is ever made from a state file. The window comes
  back on what it showed before.

#### The parts

- `oso-core`: `ListingRequest::Browse { buffer, line }`.
- `oso`: `browse-url-of-dired-file` on `W` in a listing, `Reach::Person`; the address is
  written and decoded in `dired/browse.rs`, which reads no disk; the app's dired checks the row
  from its table, looks at the file on a thread of its own, `oso-file-page`
  (`app/dired/browse.rs`), one look at a time, and asks the browser for a file page
  (`app/browser/file_page.rs`), shown in the other window as a link's page is,
  through one function, `window_for_new_page`, which a link's page in the other window uses too
  and the coming browser area can send elsewhere (the orchestrator, 2026-12-06); `app::browser` keeps the file page's mark and
  allowed address on its `Page`, makes each of its browsers the file page's way, leaves it out
  of what a restart carries and refuses one carried; all behind the `browser` feature (macOS on
  Apple silicon), with `W needs the browser` elsewhere.
- `oso-browser`: the per-page allowance in `Pages`; the checks in `on_before_browse`,
  `on_before_resource_load`, `on_before_popup` and `can_download` (`handlers/files.rs`); the
  settings for a page with no script; network prediction off (`handlers/prediction.rs`, with
  `cef_request_context_get_global_context` and `cef_value_create` found in the framework);
  `Cef::open_file_page`, which makes the page at `about:blank` with no script, registers its
  allowed address by its new id and only then loads it, refusing an address that is not
  `file:///` and a path of plain bytes and `%` escapes; and `Refusal::FilePage`, what a file
  page tried, which the echo area says. The public items were approved before the commit.

#### What the probes found (2026-12-06)

A dev build with a throwaway patch, never committed, logged what CEF asked and let only the
probe's own pages load from disk, with a scratch state and configuration and a listener on the
loopback address. Scripts were on, as for every page today.

| What the page did | Where CEF asked | Today |
| --- | --- | --- |
| its own main-frame load | `on_before_browse` (main) and `on_before_resource_load` (main frame) | let through by the patch |
| a stylesheet, `img`, icon of another file | `on_before_resource_load` | refused by `may_fetch` |
| `iframe` of a file | `on_before_browse` (subframe) | refused by `may_load` |
| a link and a form to a file | `on_before_browse` (main, gesture) | refused by `may_load` |
| `<meta refresh>` to a file, to the loopback | `on_before_browse` (main, no gesture, not a redirect) | file refused; loopback loaded |
| a link to the loopback | `on_before_browse` (main, gesture) | loaded |
| reload; back to `page.html#pinged` | `on_before_browse` (main, no gesture) | reload loaded; back refused, the fragment not in the allowance |
| `target=_blank` | `on_before_popup` first, then the new page's `on_before_browse` | a popup page made, its load refused |
| `img`, `rel=prefetch`, `<a ping>`, speculation prefetch and prerender to the loopback | `on_before_resource_load` only | all reached the listener |
| `<a download href="data:…">` | `can_download` | saved, and recorded in `shared_proto_db` |
| an address with `%20 %28 %C3%A9 %29 %27 %25 ~` | every callback | reported exactly as oso wrote it |

What was left then is settled by the in-app check below: speculation rules and
`rel=prefetch` reached nothing with scripts off and the rules in place; the prerender is
covered by network prediction off (Chromium gates speculation rules' prefetch and prerender on
it); DNS prefetch and preconnect make no request any callback sees, and network prediction off
turns them off; `f` and the page as text work with scripts off.

#### What the in-app check found (2026-12-06)

W-2's build with the `browser` and `dev` features, a scratch state and configuration,
synthetic pages and a listener on the loopback address, driven over the dev socket:

| What was done | What happened |
| --- | --- |
| `W` on the header; `.`, `..`, a directory; a `.txt` | `No file on this line`; `W opens a file; RET lists a directory`; `W opens an HTML file` |
| `W` on a link to `.ssh/keys.html` | `W opens no file that may hold secrets` |
| `W` on a link to `pages/page.html` | the real place's page in the other window, named `*web*`, the listing still selected |
| `W` on `a b#c.html` | `file:///…/a%20b%23c.html` |
| the page's inline script | did not run |
| a link to a site, to another file; `target=_blank`; `<a download>` | refused, each said: a site, another address, a new window, a download; nothing saved |
| a fragment link, `<a ping>` | stayed on the page; no ping reached the listener |
| `img`, `rel=prefetch`, speculation prefetch and prerender to the loopback | nothing reached the listener |
| `<meta refresh>` to the loopback; `o` with a loopback address | refused as a site; nothing reached the listener |
| `r`, `H`, `L` | the page stayed |
| `&`; `a` | `This page cannot open in Brave`; `Only an http or https page with a plain host is lent` |
| `f` hints; `t`, the page as text | both work with scripts off; the text buffer is `*Page: page*`, no file named |
| `RET` on the text's file link | `The link is not one a page opens` |
| `F`, and `RET` on the text's site link | the site opened as an ordinary page in the other window, the only requests the listener saw |
| the page discarded (`hidden_pages = 0`) and shown again | made again the file page's way: no script, links still refused |
| the browser's history | no `file:` address |

What the screenshot does not show, CEF's view being apart from it: the `iframe`, stylesheet and
`img` of other files; `may_request`'s tests cover them.

**A note for every check with the browser.** The updater's first look comes five minutes
after start in a state with no check yet; during this check it fetched CEF and uBlock Origin
Lite over the network, into the scratch state, which was then deleted. A check's scratch
configuration must set `[browser] update = "off"`.

#### The author's answers

- Q-W1 (a) no scripts; Q-W2 (a) withheld from agents; Q-W3 (a) no files from disk; Q-W4 (a)
  links to sites refused; Q-W5 (a) not carried; Q-W6 (a) HTML files only, by extension.
- After the in-app check: (a) `F` and the page text's `RET` may open a file page's web link as
  an ordinary page, the person's keys only.

### A page's address in its modeline

Status: Accepted (the author, 2026-12-07, through the orchestrator). Until now a page's address
showed only through `w` (copy) or the list of pages (`C-c b`). The author chose to show it in
the modeline, beside the title, and, when it is long, the host and the start of the path.

- **The line:** `*web: <host>*  Page  [agent|lent  ]https  <site><path>  <title>  loading 40%`.
  - oso's words come first: whose the page is, then `https`, `not secure` or `certificate
    refused`, as before. They are `PageMark` and `PageSecurity` in `oso_core::buffer::PageLine`,
    and the modeline writes their words itself, so no site's text can stand for them.
  - The site follows. For `http:` and `https:` it is the host and a port that is not the
    scheme's, with no scheme, as the word before says it, as Chromium's omnibox does. Then come
    the path, query and fragment, then the title and how far the page has loaded.
  - Only a host is a site that keeps its end when cut. Any other scheme's variable text goes in
    the dim path:
    - `data:` is the site, with its media type in the path when it has the form `type/subtype`,
      and never its data, which could read as another address;
    - `about:blank` is the site for a plain name, and its query or fragment is in the path;
    - `blob:` shows its inner `http(s)` host;
    - `file://` shows its path;
    - `chrome-extension://` shows its 32-letter ID, then its path;
    - any other scheme shows nothing.
  - A user or a password in the address never shows. The page's buffer and the list of pages,
    which showed the whole address until then, leave them out too (`names::without_userinfo`).
- **A cut address shows no site.** CEF's addresses come cut at 4096 UTF-16 units
  (`Event::Address`), and a cut one's user, long enough, could pass for its host
  (`https://a.a.….accounts.example.com@evil.test/` cut before its `@`). An address of 4096 units
  or more shows no site and no path, and its buffer is named `*web*` (V1 then gives way), as the
  agent's list already refuses a cut address (B6a).
- **Faces:** the site is drawn in the modeline's face, the path and the title dim
  (`Status::page_parts`), as Chromium dims all of an address but its host, so that no title
  passes for a site.
- **Narrowed** (`editor::status`'s `page`):
  - the title gives way first, then the path (at most 48 cells even in a wide window), then the
    buffer's name, then the space's and the project's names;
  - beside a site, the name goes all at once, leaving only the marker: `%%  Page  not secure
    127.0.0.1:8765`. The site names the host as the name does, and a name cut to its least,
    `*web: 1…`, told nothing in the browser's narrow area (the author, 2026-12-07, after the
    check in the app). A page with no site keeps its name down to 8 cells, as before;
  - the site goes last and keeps its end, where a host's telling labels are:
    `…com.sign-in.evil.test`, never `accounts.example.com…`;
  - oso's words and `loading` never give way to what the site wrote.
- **The host in Unicode where Chromium finds it safe.** This narrows V5 to the buffer's name,
  which stays ASCII.
  - The modeline asks CEF's `cef_format_url_for_security_display` (`Cef::origin_for_display`),
    that is, Chromium's `url_formatter::FormatUrlForSecurityDisplay`.
  - Its IDN spoof checker shows a label in Unicode only where ICU's highly restrictive level
    allows its scripts, with no Latin lookalike, deviation character or dangerous character. It
    also checks that the label's skeleton matches no top domain and that the TLD allows its
    script; otherwise the label shows in punycode. oso cannot repeat those rules, which need ICU
    and Chromium's data, so it asks.
  - It asks once per address change, on the main thread, for `http:` and `https:` only.
  - oso keeps CEF's answer only when every one of these holds:
    - it fits in 512 UTF-16 units;
    - it has the same scheme;
    - it holds no control, bidi, invisible or blank character, and none of `/`, `\`, `@`, `?`,
      `#` and `%`;
    - it names the address's own host: all ASCII, the same as the address's; otherwise the same
      port and as many labels, each ASCII label the same, and each other label where the
      address has punycode (`xn--`).
  - Otherwise, and before CEF runs, as for a page carried over a restart, the ASCII host shows.
- **The path as CEF gives it,** percent-encoded, which Chromium's canonical addresses are.
  Any character but printable ASCII that still comes is shown as the `%XX` of its UTF-8 bytes,
  not dropped, so the path never reads as another. At most 512 bytes are kept.
- **When it changes:**
  - It changes at each address CEF reports for the main frame (`OnAddressChange`): redirects, a
    fragment, `history.pushState`, back and forward. CEF reports an address once its load
    commits, so while a load is under way the address shown stays the committed one, as
    Chromium does for a load a page started.
  - A page with no browser yet (a new one, a carried one, or one discarded while hidden) shows
    the address it will open.
  - The line is made again only when its page's address, title, load, mark or refusal changed,
    so an event costs a page that stayed the same a comparison of a few numbers.
- **A page withheld from agents** (ADR 0198), such as a file page, shows no site and no path,
  only oso's words and its title, as before.
  - The agent channel never carries the modeline: `get-state` leaves it out, and no tool returns
    a picture of oso's window (`browser_screenshot` is CDP's picture of an agent's own page).
  - The dev socket's `get-state` and `screenshot`, in dev builds only, do carry it. They already
    carried a withheld page's title, and its address in the page buffer's text, which is
    unchanged.
- **What a site can change:** only its title, its path and the host it is on. All of these come
  after oso's words and are fitted after them. An agent writes nothing to the modeline; its
  pages and the pages lent to it are marked first, as before.
- **New public items:**
  - `oso_core::buffer::PageLine`, `PageMark` and `PageSecurity`;
  - `Buffer::page_line` and `Editor::set_page_line`;
  - `Status::page` and `Status::page_parts`;
  - `oso_browser::Cef::origin_for_display`, with `cef_format_url_for_security_display` in the
    table of functions found with `dlsym`.

### FedCM

Opening Notion crashed the installed oso's browser process every time, on a Mac whose oso
profile was signed in to Google (CEF 158.0.7): a null pointer read in CEF's main thread, under
oso's pump. The author's decision (2026-12-07, through the orchestrator): FedCM is blocked in
every profile oso's browser uses.

- **What crashed:** Google's sign-in on the page asked for FedCM (the browser's "Sign in with
  Google" account chooser). When the identity provider's accounts came back,
  `FederatedAuthRequestImpl` asked Chrome's dialog controller to show them. That code takes
  the tab's browser window (`TabInterface::GetBrowserWindowInterface`) and reads its type
  without checking it. On a CEF Alloy-style browser, which all of oso's are (they sit in oso's
  window, not in a Chrome window), CEF's tab gives no window. So the read is of a null pointer.
  No symbols for CEF 158 on macOS are published, so this was read from the framework's
  disassembly and the strings around each frame: CEF's tab's slot returns null, and the
  dialog code dereferences it. No oso callback was on the stack. Only a signed-in profile
  gets accounts back, so only a signed-in profile reaches the chooser.
- **No switch stops it:** FedCM shipped long ago, and Chromium 158 has no `FedCm` feature
  for `--disable-features` or `--disable-blink-features` to turn off.
- **What oso does:** once each request context is ready, the global one and each agent's,
  `handlers::fedcm` sets the default of the `FEDERATED_IDENTITY_API` content setting to block,
  and reads it back. That is the content setting behind Chrome's "Third-party sign-in" site
  setting. `FederatedAuthRequestImpl` checks it before it fetches any account, and refuses the
  page's request ("FedCM was disabled … via site settings"). So the chooser's code is never
  reached. As with network prediction, the setting is kept in the profile, and it is set
  again at each start.
- **The cost:** a site's FedCM sign-in, such as Google's One Tap chooser, does not show in oso's
  browser. Google Identity Services falls back to its popup or redirect flows, and a site's own
  "Continue with Google" button, as Notion's, is an OAuth popup or redirect, which oso's pages
  and pop-ups already carry.
- **Not reported upstream** for now (the author, 2026-12-07). Should CEF fix its Alloy tab, or
  Chromium check the window, the block can go, with a check that the chooser shows.


### Chromium's copy of `oso.app`

A permission given in System Settings to programs oso runs, such as Screen & System Audio
Recording, did not stay, and the "oso" row there had a generic icon (macOS 26). The author's
decision (2026-12-13, through the orchestrator): Chromium's copy is turned off.

- **The cause:** at each start of the browser process, Chromium's `CodeSignCloneManager`
  (`chrome/browser/mac/code_sign_clone_manager.mm`, crbug.com/338582873) copies the app with
  `clonefile`, as `oso.app.bundle` in a new directory under the per-user
  `/private/var/folders/…/X/<bundle id>.code_sign_clone/`, and makes the copy's main executable
  a hard link to the running one. The running oso's executable then has two names: `lsof` gave
  first the installed path, then the copy's, for one process; after `just install`, only the
  copy's is left. TCC names the responsible app by that path, and `tccd` logged that
  LaunchServices refused the copy as an app (OSStatus -10811). Only a clean quit deletes a copy,
  so they also piled up: dozens in two weeks, about 19 GB. How `oso-restart` starts the next
  instance is not the cause: any start makes a copy.
- **The fix:** `MacAppCodeSignClone` in the `--disable-features` of `handlers::process`, checked
  by a unit test. Chromium declares `BASE_FEATURE(kMacAppCodeSignClone,
  base::FEATURE_ENABLED_BY_DEFAULT)`, and the two-argument form names a feature after its
  identifier without the `k` (`base/feature.h`); branch 7339 spells out `"MacAppCodeSignClone"`.
- **The cost:** between an install that replaces `oso.app` and the restart, the running oso's
  on-disk signature no longer matches its code. Chromium's own check of it already fails
  without effect (B0, -67030).
- **By hand:** the copies made so far, and the System Settings row recorded under one, which
  is removed with "−" before the permission is given again.

### 1Password's tabs

In a page opened while 1Password was locked, pressing its icon in a field after unlocking opened
no menu, and could close the page's form, until the page was reloaded. The decisions
(the author, 2026-12-22): a script of oso's runs before 1Password's service worker
and answers for the tabs; a page out of sight is caught up later; and oso deletes the service
workers the profile keeps when that script changes.

- **The cause:** 1Password's worker tells pages of a lock or an unlock through
  `chrome.tabs.query`: `{}` for a lock, `{active: true}` for an unlock. In Alloy both find
  nothing (B0), so no page heard of the unlock. A page that thinks 1Password is locked answers
  a press by taking the focus from a password field, which closes a form that closes on losing
  it, and asks for an unlock instead of opening the menu. In a Chromium window, the same unlock
  reached the pages, and the menu opened.
- **The script** (`extensions/one_password_tabs.js`) replaces `chrome.tabs.query` in 1Password's
  worker, and answers only when Chromium finds no tab, and only two queries:
  - `{}`: every page that has messaged the worker in this session of the browser and still has
    a tab (`tabs.get`);
  - `{active: true}`: those of them in sight. Alloy calls every tab active, a hidden one too, so
    the script asks each page for its `document.visibilityState` (`scripting.executeScript`,
    which 1Password may use already); a page that has not answered in 500 ms counts as out of
    sight. It is not every page, as 1Password sends more than its lock this way, such as an item
    being dragged.

  Any other query, such as the one that picks the page for the popup, is Chromium's alone.
- **A page left out** of `{active: true}` is caught up once, when it next messages the worker: the
  script calls the listener 1Password's worker first gave `tabs.onActivated`, which Alloy never
  calls, for that tab. In Chrome that listener tells a page of the lock when it is shown.
- **What it may touch** is fixed by the decision: `tabs.query` (replaced), `tabs.get`,
  `scripting.executeScript` for `document.visibilityState` alone, `storage.session`,
  `runtime.onMessage` for tab IDs alone, and `tabs.onActivated`, whose `addListener` it wraps. It
  reads and logs no address and no content. The tab IDs are kept in `storage.session`, which is
  in memory, as Chromium stops an idle worker and starts it again.
- **How it is put there** (`Manifest::run_first`): in the copy unpacked for this start, once the
  package has verified, 1Password's worker is renamed `oso-theirs.js`, its bytes unchanged, and a
  file with its old name imports oso's script and then it. A worker that is no module, or a file
  already there by one of these names, leaves the worker as it is; 1Password loads, and
  `*Messages*` says why. The manifest still names the same path: with another path at the same
  version, 1Password's worker did not start at all in a profile that knew the old one.
- **A profile that ran 1Password before** goes on running the worker Chromium keeps for that
  version. So before `CefInitialize`, on the loading thread, `profile::forget_workers` deletes
  `Database` and `ScriptCache` in the profile's `Default/Service Worker`, as "Chromium's own
  records" deletes a tree, and writes the script to `oso-worker-script` in the profile. It does
  so only when that file does not already hold this script. A link or a file where a directory
  should be is left, `*Messages*` says so, the browser starts, and the next start tries again.
- **What it costs:** each time the script changes, every site's service worker registration goes
  too, and a push subscription with it, until the site registers again. `CacheStorage` stays.
- **A first press that does nothing** is left in one case: a page hidden at the unlock whose field
  1Password had already seen in use. Using that field again sends the worker nothing, so the
  press on the icon is the message that catches the page up, and answers as before the unlock,
  which may close a form that closes when it loses the focus; the next press opens the menu. A
  field not used before sends its message on taking the focus, and the first press works.
- **Also left:** a build without the script does not know the mark. If one runs a new version
  of 1Password first, the next build with the script finds its mark unchanged, and the script
  takes effect with 1Password's next version, or once `oso-worker-script` is deleted.
- **Not used:** a new path for the worker (above); answering `{active: true}` with every page
  (it would send hidden pages what is meant for the one in use); waiting for 1Password's next
  version instead of deleting (the fault would stay until then).
- **Checked** by unit tests (the files `run_first` writes and what it leaves alone; the trees that
  go once for each script, the rest of the profile kept, links left) and in the app (CEF 158.0.7,
  a scratch profile with the mock keychain, a hidden window, 1Password 8.12.50.20 with a stand-in
  for its account and its unlock, login forms served from this machine):
  - a page in sight at the unlock was told, and its menu opened with no reload; one hidden then
    was left out, and was caught up once, as above;
  - with one page shown and one hidden, both were still known, and only the shown one in sight,
    after each of 10 stops of the worker;
  - a profile that had run 1Password without the script ran it at its next start, nothing deleted
    by hand. A site's persistent login cookie (`HttpOnly`), local storage, IndexedDB and cache
    were all kept; its service worker's registration went, as expected. The start after that
    deleted nothing.

  Not checked: a real account and a real unlock, a login at a real site, push subscriptions.
- **New public item:** `oso_browser::extensions::Loaded::first`.
