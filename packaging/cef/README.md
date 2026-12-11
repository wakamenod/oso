# The CEF builds list

oso's browser updater installs a CEF build only when two sources agree: the tarball from
Spotify's CDN, and this repository's list of builds, with their size and SHA-256
([ADR 0206](../../docs/dev/adr/0206-a-browser-in-a-pane-through-cef.md), "Updates and signing").

The workflow `.github/workflows/cef-builds.yml` makes the list once a day, on `main` only. It
runs in two jobs:

- **find**, with a read-only token: `list.py` reads Spotify's index
  (`https://cef-builds.spotifycdn.com/index.json`), takes the stable macOS arm64 builds not yet
  listed, and for each one downloads the minimal distribution into a new empty directory,
  checks it against the index's size and SHA-1, computes its SHA-256, and reads the CEF,
  Chromium and API versions from `include/cef_version.h` and `include/cef_api_versions.h`. The
  headers are read from the compressed stream into memory; nothing is extracted or run.
- **publish**, with `contents: write` and no checkout: checks every new line against the
  format again, skips versions already listed, and appends them to `cef-builds.txt` on the
  branch `cef-builds`, as a fast-forward commit. It never writes to `main`.

## Bounds

- Builds whose minimal file appeared in the index more than 30 days before the run are never
  listed, so that the first run does not fetch the history.
- At most 3 builds a run, newest first; the rest wait for the next day.
- The index at most 64 MiB in 2 minutes; a build at most 400 MiB in 15 minutes, both by `curl`
  with `--proto =https`. The job stops after 45 minutes.
- A build that fails a check is not listed, and the run fails, so it is seen. The builds that
  passed are still published.

## The format, version 1

`cef-builds.txt` is ASCII, one entry per line, appended to and never rewritten. A line that
starts with `#` is a comment; an empty line is skipped. An entry has 9 fields, separated by
one space:

```
kind version api_min api_last address size sha256 appeared listed
```

| Field | Meaning |
|---|---|
| `kind` | `cef`. Extensions (B5) are to add their own kinds, with `-` for the API fields. |
| `version` | the index's `cef_version`, such as `158.0.6+g23f1736+chromium-158.0.8127.89`, checked against `CEF_VERSION` and `CHROME_VERSION_*` in the headers |
| `api_min`, `api_last` | `CEF_API_VERSION_MIN` and `CEF_API_VERSION_LAST`: the API versions the framework serves |
| `address` | `https://cef-builds.spotifycdn.com/cef_binary_<version>_macosarm64_minimal.tar.bz2`, with `+` written `%2B`; made from the version, not taken from the index |
| `size` | the tarball's size in bytes |
| `sha256` | the tarball's SHA-256, in lowercase hex |
| `appeared` | when the build's minimal file appeared in the index: its `last_modified`, the index's only date, in UTC to the second (`2026-11-25T05:31:04Z`) |
| `listed` | when the workflow checked the build, in UTC to the second |

For example:

```
cef 158.0.6+g23f1736+chromium-158.0.8127.89 13300 15800 https://cef-builds.spotifycdn.com/cef_binary_158.0.6%2Bg23f1736%2Bchromium-158.0.8127.89_macosarm64_minimal.tar.bz2 140851604 53f687e1a662820c352ceb884e342ddcf5ff1610bc166c4ae09f1e0cbb278d9d 2026-11-25T05:31:04Z 2026-11-30T13:06:40Z
```

The stable channel carries two majors side by side (156 and 158 in November 2026), and lines
are in the order the builds were listed. A reader orders builds by their CEF version, not by
their place in the file.

`appeared` against Chrome's stable release dates measures CEF's lag behind Chrome.

## Self-built builds

When the CDN has no build with a fix oso needs, a maintainer may build CEF and list it in
`self-builds.txt` here, on `main`, through a reviewed pull request
([ADR 0266](../../docs/dev/adr/0266-shipping-a-cef-we-build-ourselves.md)). `just dist`
reads that file from the checkout of the `dist-N` tag it builds, so the author's signature on
the tag covers the SHA-256. A dev install reads it too
([ADR 0271](../../docs/dev/adr/0271-dev-installs-fetch-the-self-built-cef.md)): its updater the
copy compiled into it, and `just install` the checkout's. The daily workflow never writes
`main`, and a dist's updater never reads the file.

ASCII, one build a line, `#` for a comment:

```
self version api_min api_last file size sha256 built expires
```

| Field | Meaning |
|---|---|
| `version`, `api_min`, `api_last`, `size`, `sha256` | as in format 1, read from the tarball and its headers |
| `file` | `cef_binary_<version>_macosarm64_minimal.tar.bz2`, made from the version: a name, not an address |
| `built` | when the build ended, in UTC to the second |
| `expires` | the last day `just dist` takes it, `YYYY-MM-DD`, at most 30 days after `built` |

`python3 -I list.py self <tarball> --built <time>` prints the line. Each build also has a
record of how it was made in `self-built/<version>.md`.

`just dist` takes a self-built build only while it serves oso's API version, is newer than
every CDN build that does, and has not expired; it takes its tarball from `OSO_CEF_SELF_DIR`,
which only the dist build Mac's `dist-build.sh` sets, and checks a copy against the line. Once
the CDN has a build as new, the CDN's is taken and a warning says to remove the line; after
`expires`, while the CDN has nothing as new, `just dist` stops until a pull request removes or
renews it.

`just dist-release` also publishes each tarball in use to the private dists repository, as a
release `cef-<version>-<sha12>` that `cef-self.txt` there names (`just cef-self-publish`,
[dist-build.md](../../docs/dev/dist-build.md)). A dev install with the dists' token fetches it
from there when the line compiled into it names a build newer than every CDN build, has not
expired, and gives the tarball's SHA-256; `cef-self.txt` only says which asset holds it. An
expired line stops new fetches, and never removes a build already installed. `just install`
takes a kept tarball whose SHA-256 the checkout's line gives, and warns once the line has
expired; any other kept tarball is checked against the builds list as before.

## The nightly job

On the CEF build Mac, a launchd user agent runs `nightly/` at 02:00
([ADR 0267](../../docs/dev/adr/0267-a-nightly-self-built-cef-and-a-one-command-release.md)):
`just cef-nightly-install` sets it up, `just cef-nightly-run` runs it once by hand, and
`just cef-nightly-uninstall` removes it. It keeps its sources and output in `~/cef-build`.

- `launch.sh`, the copy launchd runs, brings the job's own clone of oso to `origin/main` and
  runs `nightly.py` from it with the system's Python in a clean environment.
- `nightly.py` skips the night when the Mac is outside 01:30 to 05:00, on battery, busy, in use
  or running the job already. Otherwise it asks `trigger.py` what to do: nothing, a pull request
  that removes the self line once the CDN is as new, or a build. A build fetches with CEF's
  `automate-git.py`, compiles, makes the minimal distribution, checks it, and opens a pull
  request with the line, the record (from `record.md.in`) and the security check of
  `ancestry.py`. It never merges.
- What it did last is in `~/cef-build/nightly/status`, each run's logs in
  `~/cef-build/nightly/runs/`. A failure also shows a macOS notification; after two failures
  of one target it stops building that target until the target changes or
  `~/cef-build/nightly/failures` is removed.

After the merge, `just dist-release` installs the tarball into `/usr/local/oso-dist/cef` for
the dist user, on this same Mac (ADR 0272), and makes the dist.

## Tests

```
python3 -I -B -m unittest discover -s packaging/cef
```

They use a made-up index and tarball, and no network, and check the committed
`self-builds.txt`. The nightly job's tests (`test_nightly_*.py`) play gitiles, chromiumdash and
every command with fakes, and `nightly/nightly-test.sh` checks the launcher and the plist. The find job runs them before `list.py`.
