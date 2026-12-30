# 0211. Publishing a dist

- Status: Accepted (the author, 2026-12-02); amended by
  [ADR 0212](0212-a-dist-updates-itself.md) (the build number) and by
  [ADR 0272](0272-building-the-dist-on-the-authors-macbook.md) (the zip from the same Mac, as another user), and by
  [ADR 0271](0271-dev-installs-fetch-the-self-built-cef.md) (the self-built CEF's releases and index), and by
  the author on 2026-12-12 (the smoke run before publishing), and by
  [ADR 0377](0377-a-themes-font-is-fetched-after-a-yes.md) (the fonts' releases)
- Date: 2026-12-02

## Context

[ADR 0210](0210-building-the-distribution-on-the-mac-mini.md) builds a dist on the Mac mini and
leaves the zip in the `dist` user's `~/oso-dist/out/dist-N/`. The author's work Mac has to get
it from somewhere it can reach, and a later ADR lets a dist install fetch newer ones itself.

The author chose (2026-12-02): the zips go to the Releases of a private GitHub repository of
the author's own, published by the author from their own Mac with their own `gh` login. The
work Mac reads them with a read-only fine-grained token kept in its keychain. GitHub serves a
release asset through one redirect, to `release-assets.githubusercontent.com`, which may be
followed once, over HTTPS, never with the token; and oso warns before the token expires.

Nothing about the route is trusted. A dist install takes a build only for its signature (the
Team ID read from its own, and Apple's notarization) and its build number; that is the later
ADR's. What is published here only says which builds exist and where.

## Decision

### Where

- A private repository of the author's, `OWNER/DISTS` here; its name is in no file of this
  repository. It holds:
  - for each dist, a release whose tag is `dist-N`, with one asset,
    `oso-<version>-arm64.zip`, as `just dist` made it;
  - on its default branch, one file, `dists.txt`, the index below.
- Nothing else is in it but a README, made with it so that it has a default branch: no code,
  no workflow, no other release. (Replaced: the self-built CEF's `cef-…` releases, since ADR 0271,
  and the themes' fonts, `fonts-N`, since ADR 0377, are in it too.)

### Who publishes

- The author, by hand, on their own Mac, with their own `gh` login: `just dist-publish N`, with
  `OSO_DIST_HOST` naming the ssh destination (`dist@HOST`) and `OSO_DIST_REPOSITORY` the
  private repository. The `dist` user on the Mac mini stays without GitHub credentials
  (ADR 0210).
- It takes the zip from the Mac mini through `dist`'s forced command, which gains one more
  word: `ssh dist@HOST get dist-N` writes `~/oso-dist/out/dist-N/`'s zip to its output and
  nothing else. The name is checked as a build's is; it refuses while a build runs and when
  its output is a terminal; there is no other word. The download is held to 600 MiB.
- Before it publishes, the author's Mac checks the zip again, apart from the Mac that made it:
  it unpacks it into a new private directory (`ditto -x -k` with no resource forks, extended
  attributes, quarantine or ACLs), which must hold `oso.app` alone, and the app must pass
  `codesign --verify --strict --deep`, `xcrun stapler validate` and `spctl --assess`, which
  must call its source "Notarized Developer ID". It must hold the `distribution` mark, and a
  version and a `cef-version` of the index's form. The asset's name is made from that version,
  so it is the name `just dist` gave the zip. N must be above every N in the index, and there
  must be no release `dist-N` yet.
- Then it runs `app-bundle.sh smoke` on the zip to be published (ADR 0205, amendment of
  2026-12-12): unpacked afresh by this other user, its files and libraries checked, and oso and
  the view helper started with scratch folders and no environment of the author's. A failure
  stops the publish before anything reaches GitHub. (Amended by the author, 2026-12-12.)
- Then it creates the release `dist-N` as a draft with the zip, reads it back (one asset, of
  that name and size, and of the zip's SHA-256 when GitHub gives one), adds the line to
  `dists.txt` and writes it through the contents API, naming the blob it read, so two publishes
  at once cannot both write it, and only then makes the release public. If a step fails after
  the draft, the draft stays, unlisted in the index, and it says so; the author deletes it.

### The index, `dists.txt`

- Printable ASCII, lines ending in `\n`, at most 64 KiB. The first line is `oso-dists 1`.
  Each other line is one build, in rising N, one line per N:

  ```text
  dist N VERSION CEF SIZE SHA256 ASSET DATE
  ```

  - `N`: as the tag, 1 to 9 digits, no leading zero.
  - `VERSION`: oso's version, as CFBundleShortVersionString holds it (`0.1.0`).
  - `CEF`: the bundle's `cef-version`.
  - `SIZE`: the zip's bytes, at most 629145600 (600 MiB).
  - `SHA256`: the zip's, 64 lower-case hex digits.
  - `ASSET`: the release asset's numeric id.
  - `DATE`: when it was published, `YYYY-MM-DD`, UTC.
- A line that does not fit makes the whole index unread. A reader takes the line with the
  highest N; older lines stay so that an install can tell what it missed.

### How it is read (for the later ADR)

- The index: `GET https://api.github.com/repos/OWNER/DISTS/contents/dists.txt` with
  `Accept: application/vnd.github.raw`, which GitHub answers with the file itself, with no
  redirect.
- The zip: `GET https://api.github.com/repos/OWNER/DISTS/releases/assets/ASSET` with
  `Accept: application/octet-stream`, which GitHub answers with a redirect to
  `release-assets.githubusercontent.com`. That one redirect is followed, to that host alone,
  over HTTPS, without the token; the address is signed and needs none.
- The token is sent to `api.github.com` alone, and never on a command line or in the
  environment, where other processes could read it.
- The token is fine-grained, made by the author for `OWNER/DISTS` alone, with Contents
  read-only (and the Metadata read-only GitHub adds), and an expiry of at most a year. GitHub
  answers a request made with it with a `github-authentication-token-expiration` header, from
  which oso warns 14 days before.

### The repository

- `just dist-publish N` runs `packaging/macos/dist-publish.sh publish N`. The index's checking
  and writing is a subcommand of its own, `index-add INDEX LINE`, tested by
  `dist-publish-test.sh` in `just script-tests` on sample files.
- `dist-build.sh` gains `get dist-N`.
- `docs/dev/dist-build.md` gains making `OWNER/DISTS`, the work Mac's token and publishing,
  with placeholders.

#### As built (2026-12-02)

- `index-add` is tested on: a line added to an index, to one with no build yet and with no
  index at all; the largest size; the same and a lower N; a size past 600 MiB; malformed lines
  (a leading zero, ten digits, an upper-case or short SHA-256, a CEF that is not a CEF version,
  a version with a letter, asset 0, another date form, a field too many, two spaces); indexes
  with no header, a bad line, lines out of order, an N twice, a size past 600 MiB, no last
  newline, a carriage return, a tab; an empty index, a missing one, one past 64 KiB, and one
  that a line would take past it.
- The test runs on macOS and Linux and skips elsewhere, as publishing runs on macOS only.
- `get` was tried on a stand-in home: it writes the zip, and refuses a malformed name, a build
  that is not there, extra words and a running build.

## Changes to accepted ADRs

- [ADR 0210](0210-building-the-distribution-on-the-mac-mini.md), "What `dist` runs": the forced
  command also takes `get dist-N`, which only reads a finished build's zip; it unlocks, builds
  and signs nothing.

## Consequences

- A dist is checked twice before anyone can install it: on the Mac mini by `just dist`, and on
  the author's Mac by `dist-publish`.
- A stolen read token shows the builds; it cannot change them. A stolen `gh` login of the
  author's, or GitHub itself, can publish anything, change the index, or stop publishing: a
  dist install then refuses what is not signed and notarized for the author's Team ID, and an
  older build by its number, but cannot see that publishing stopped, except by the public CEF
  builds list it still reads (ADR 0205, amendment of 2026-12-02).
- Anyone who can log in as `dist` over ssh can read a finished zip, as the author can.
- GitHub sees each fetch, from the work Mac's address.

## Alternatives considered

- **`dist` publishes from the Mac mini with a write token:** one step fewer, but a token that
  can publish would sit where a build's code runs, and no second Mac would check the zip. The
  author weighed it, with the token in a keychain of its own, and chose their own Mac.
- **The Releases API's JSON as the index:** no file to keep, but oso would read a large JSON
  answer from the network, whose fields GitHub may change, and a build's CEF version would
  not be in it.
- **The index as a release asset:** a second redirect to follow for a small file.
- **A public repository:** no token, but a browser build with the author's signature would be
  given to anyone.
