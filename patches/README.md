# Patched third-party crates

oso builds these crates from the copies here, through `[patch.crates-io]` in the workspace's
`Cargo.toml`, instead of from crates.io. Each copy is the released crate unpacked as it was
published, then oso's change on its own commit, so that `git log -- patches/<crate>` shows the
release and the change apart. They are not workspace members: their manifests, lints and tests
stay their own. Each copy's files are listed with their SHA-256 in `patches/<crate>.sha256`, which
`crates/oso/tests/architecture` checks, with the `[patch.crates-io]` entries and the sections
here, one for one; `patches/` needs approval as dependencies do (AGENTS.md), and is stored as
bytes (`.gitattributes`), never with its line breaks converted.

## tree-sitter 0.27.1

- **Source:** `tree-sitter-0.27.1.crate` from crates.io, sha256
  `a5129de2ccc97808c4583d48f1fb44576d015cf241e432800572bda11ef30c3b` (the checksum crates.io's
  index gives it), from upstream commit `10eb5ac119eec9cb4267a8e035066473983f5f3a`
  (`.cargo_vcs_info.json`, path `lib`). MIT, whose text in `LICENSE` is unchanged. The
  package's own `Cargo.lock` is kept as published; a path dependency's lock file is not read.
- **oso's changes** (ADR 0111), both in `src/stack.c`, marked `oso:` there:
  - `stack_node_release` keeps the nodes of a node's links after the first in an array on the
    heap, where it released each by a recursive call. A chain of nodes with two links each, as
    nesting that a grammar reads two ways builds, took a stack frame per node: 512 KiB of `[{`
    lines in a Go file overflowed the syntax worker's 8 MiB stack in a release build, and
    aborted oso.
  - `stack_node_add_link`, which merges two readings of the same text, keeps the merges it is in
    the middle of in an array on the heap, where it merged the nodes before two others by a
    recursive call, a stack frame per level. It adds the same links in the same order, so a text
    parses to the same tree.
- **At a bump:** as for tree-sitter-yaml below, after reading the new release's `stack.c` for
  other recursion over the parse stack, and for these two changes. Upstream had not made the
  first as of 2026-12-14.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter` by hand, as
  for tree-sitter-yaml.

## tree-sitter-yaml 0.7.2

- **Source:** `tree-sitter-yaml-0.7.2.crate` from crates.io, sha256
  `53c223db85f05e34794f065454843b0668ebc15d240ada63e2b5939f43ce7c97` (the checksum crates.io's
  index gives it), from upstream commit `7708026449bed86239b1cd5bce6e3c34dbca6415`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged.
- **oso's change** ([ADR 0157](../docs/dev/adr/0157-highlighting-html-css-json-and-yaml.md)):
  one line of `src/scanner.c`, a bound on what the external scanner serializes, so that it stays
  within tree-sitter's serialization buffer.
- **At a bump:** read the new release's `build.rs` and scanner diff, as for every grammar
  (ADR 0111). If it carries the change, delete this copy and the `[patch.crates-io]` entry and
  take the crate from crates.io again. If it does not, unpack the new `.crate` here on its own
  commit, checking its sha256 against the checksum crates.io's index gives (a patched crate
  has none in `Cargo.lock`), and apply the change again on the next. Write the list again
  after each, with `shasum -a 256` over every file, sorted, paths from the copy's directory.
- `cargo audit` reads `Cargo.lock`, where a patched crate has no registry source, so it does
  not look this crate up: check RustSec for `tree-sitter-yaml` by hand at a bump, and when
  `just audit` runs for other dependencies.

## tree-sitter-ruby 0.23.1

- **Source:** `tree-sitter-ruby-0.23.1.crate` from crates.io, sha256
  `be0484ea4ef6bb9c575b4fdabde7e31340a8d2dbc7d52b321ac83da703249f95` (the checksum crates.io's
  index gives it), from upstream commit `71bd32fb7607035768799732addba884a37a6210`
  (`.cargo_vcs_info.json`). MIT, by its manifest; the package holds no `LICENSE` file, as its
  manifest's `include` leaves it out.
- **oso's change** ([ADR 0192](../docs/dev/adr/0192-c-c-plus-plus-ruby-and-bash.md)):
  upstream's commit `ad907a69da0c8a4f7a943a7fe012712208da6dee` (2026-03-10), its change to
  `src/scanner.c` only, bounding what the external scanner serializes, so that it stays within
  tree-sitter's serialization buffer and reads back as it was written. And upstream's `LICENSE`
  at that commit (MIT, unchanged since 2016), added so that the copy carries its notice.
- **At a bump:** as for tree-sitter-yaml above, adding `LICENSE` again if the package still
  holds none. A release after 0.23.1 that holds upstream's commit carries the change.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-ruby` by
  hand, as for tree-sitter-yaml.

## tree-sitter-bash 0.25.1

- **Source:** `tree-sitter-bash-0.25.1.crate` from crates.io, sha256
  `9e5ec769279cc91b561d3df0d8a5deb26b0ad40d183127f409494d6d8fc53062` (the checksum crates.io's
  index gives it), from upstream commit `a06c2e4415e9bc0346c6b86d401879ffb44058f7`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The package's own
  `Cargo.lock` is kept as published; a path dependency's lock file is not read.
- **oso's change** ([ADR 0192](../docs/dev/adr/0192-c-c-plus-plus-ruby-and-bash.md)): two
  lines of `src/scanner.c`, where a brace range's digits are read, take `iswdigit`, a character
  class check that also takes code points above 255, as the rest of the scanner's checks do.
- **At a bump:** as for tree-sitter-yaml above. Upstream has not made the change as of
  2026-11-29.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-bash` by
  hand, as for tree-sitter-yaml.

## tree-sitter-dart 0.3.0

- **Source:** `tree-sitter-dart-0.3.0.crate` from crates.io, sha256
  `973ff905142c61200ef0bf5e226f03a5f20a9a7d3a0ae2c4c86cdb42f98b63eb` (the checksum crates.io's
  index gives it), from upstream commit `4928e18ce0c6a11ebd2bfb9db3766c70b17ad4dc`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The package's own
  `Cargo.lock` is kept as published; a path dependency's lock file is not read.
- **oso's change** ([ADR 0343](../docs/dev/adr/0343-dart-and-flutter.md)), in `src/scanner.c`,
  marked `oso:` there:
  - an unclosed block comment, `/*` or `/**` with no closer, runs to the text's end and is
    returned, as Dart reads it, where the scanner read to the end and failed;
  - the scanner looks for no string's text in error recovery, where it read on to the end of the
    line. Error recovery asks at every position, so before these two changes crafted text cost
    the square of its length: 16 KiB of `@` on one line was read 8,000 times over. The words of a
    string that error recovery skips are now read as code. Wrong colours only.
- **At a bump:** as for tree-sitter-yaml above. Upstream has not made the change as of
  2026-12-23.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-dart` by
  hand, as for tree-sitter-yaml.

## tree-sitter-lua 0.5.0

- **Source:** `tree-sitter-lua-0.5.0.crate` from crates.io, sha256
  `8daaf5f4235188a58603c39760d5fa5d4b920d36a299c934adddae757f32a10c` (the checksum crates.io's
  index gives it), from upstream commit `10fe0054734eec83049514ea2e718b2a56acd0c9`
  (`.cargo_vcs_info.json`). MIT, by its manifest; the package holds no `LICENSE` file, though
  its manifest's `include` names one. The package's own `Cargo.lock` is kept as published; a
  path dependency's lock file is not read.
- **oso's change** ([ADR 0228](../docs/dev/adr/0228-org-mode-showing-org-files-and-tangling.md)),
  in `src/scanner.c`, marked `oso:` there:
  - an unclosed long bracket's content, `[[`, `[=[` or `--[[` with no closer, runs to the
    text's end and is returned, as Lua reads it, where the scanner read to the end and failed;
  - the scanner returns false at once in error recovery, the only state where a string's and a
    comment's content are both valid. Error recovery asks at every position, so before these
    two changes crafted text cost the square of its length: 64 KiB of `[=` took 5.6 s.
  - Left as it is: a long bracket's level is a `u8`, so 256 or more `=` wrap and a shorter
    closer ends it. Wrong colours only.
  - And upstream's `LICENSE.md` at commit `10fe0054734eec83049514ea2e718b2a56acd0c9` (MIT,
    unchanged since 2021-08-08), added so that the copy carries its notice; the manifest's
    `include` names `LICENSE`, which upstream does not have.
- **At a bump:** as for tree-sitter-yaml above, adding `LICENSE.md` again if the package still
  holds none. Upstream has not made the change as of 2026-12-05.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-lua` by
  hand, as for tree-sitter-yaml.
