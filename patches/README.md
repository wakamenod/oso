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
- **oso's changes** (ADR 0111), marked `oso:` there. Three in `src/stack.c`:
  - `stack_node_release` keeps the nodes of a node's links after the first in an array on the
    heap, where it released each by a recursive call. A chain of nodes with two links each, as
    nesting that a grammar reads two ways builds, took a stack frame per node: 512 KiB of `[{`
    lines in a Go file overflowed the syntax worker's 8 MiB stack in a release build, and
    aborted oso.
  - `stack_node_add_link`, which merges two readings of the same text, keeps the merges it is in
    the middle of in an array on the heap, where it merged the nodes before two others by a
    recursive call, a stack frame per level. It adds the same links in the same order, so a text
    parses to the same tree.
  - `stack__iter`, when it pops every reading whole at the text's end, counts the finished ones toward
    its limit of 64, where it counted only the open ones (ADR 0390). Only a text that ends with more
    than 64 readings can parse to another tree. Its test is kept apart.

  And one in `src/query.c` and `src/tree_cursor.{c,h}`:
  - a query looks for a node's later named siblings only if one of its patterns anchors a last
    child, with `.` before the closing bracket, the one thing that needs the answer. It looked
    for every node, and where no later sibling is named, as in lines of one repeated bracket,
    read all of them each time, between two times it asks whether to stop. A query gives the same
    matches. None of oso's queries has such an anchor; `last_child_tests.rs` in `oso-syntax`
    tests one that has.

  And one in `src/subtree.c`:
  - `ts_subtree_compare`, which picks one of two readings of the same text, passes over a pair that
    is the same tree, where it read all of both, node by node. Such a pair always compares equal, so
    a text parses to the same tree. In Kotlin, 256 KiB of functions with annotations took 23 times
    as many instructions. Upstream has the line since its commit
    `ac9e2f9890fd06a75339b43dd2335ed64be5c120` (2026-12-02), with a larger change to how it compares
    repetitions, which oso did not take.

  And one in `src/parser.c`:
  - a parse that the progress callback stopped goes on from the step it was in, so that a text
    parses to the same tree however often it is paused. The release drops three things at a pause:
    the token in hand and the loop's place, so that the token was read again in another state and
    the readings of a text went on in another order; the ranges that changed since the old tree, so
    that nodes were used again where the ranges no longer are the same; and how far the balancing of
    the finished tree had come, so that it went a step too far and some nodes ended in the wrong
    place. It pauses at the same places as before.
- **At a bump:** as for tree-sitter-yaml below, after reading the new release's `stack.c` for
  other recursion over the parse stack, and for these six changes. Upstream had not made the
  first as of 2026-12-14, nor the one in `src/parser.c` as of 2026-12-29; 0.27.1 has none of them,
  and a release with the commit named above has the one in `src/subtree.c`. For the one in
  `src/parser.c`, read what `ts_parser_parse` and `ts_parser__balance_subtree` keep between two calls; `pause_tests.rs` in `oso-syntax` tests it.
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

## tree-sitter-swift 0.7.4

- **Source:** `tree-sitter-swift-0.7.4.crate` from crates.io, sha256
  `2688c06564afa397313e0db17d140a73e2c6a47f3884794614246167c9dd5dfd` (the checksum crates.io's
  index gives it), from upstream commit `171fa3bc343233fe07f5e17205aaada33d778825`
  (`.cargo_vcs_info.json`, which calls the tree dirty: upstream generates `src/parser.c` when it
  publishes). Generated again from upstream's tag `0.7.4` with tree-sitter's CLI 0.27.1,
  `src/parser.c` differs in one line, a pragma for GCC. MIT, whose text in `LICENSE` is unchanged.
  The package's own `Cargo.lock`, and four `LICENSE` files of npm packages under `node_modules`
  that it holds by mistake, are kept as published; nothing reads them.
- **oso's changes** ([ADR 0346](../docs/dev/adr/0346-swift.md)), in `src/scanner.c`, marked `oso:`
  there:
  - a directive matched whole is looked at no further: text that ended in `#if` or `#endif` was
    read past the end of a string constant;
  - an unclosed `/*` runs to the text's end and is returned as a comment, as Swift reads it, where
    the scanner read to the end and failed, from each place again;
  - an empty saved state sets the count of a raw string's `#` to 0, where it stayed as it was;
  - the count is read back through `uint8_t`, as one of 128 or more came back wrong;
  - a `/*` that starts a string's text opens no comment, and one that may be a string's text is a
    comment only if it closes within 1,024 characters;
  - a raw string's last character is kept whole, as the low byte of some is a quote's;
  - a raw string opened by one `"` ends its search at the line's end, one of several lines with no
    closer runs to the text's end, and at most 255 `#` are counted.
  - Left as it is: a comment closed inside a string after a blank, `" /* x */"`, reads as a
    comment. Wrong colours only.
- **At a bump:** as for tree-sitter-yaml above. Upstream has fixed the first and the fourth in no
  release, and has open issues for the fifth (664) and the sixth (673), as of 2026-12-23.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-swift` by
  hand, as for tree-sitter-yaml.

## tree-sitter-python 0.25.0

- **Source:** `tree-sitter-python-0.25.0.crate` from crates.io, sha256
  `6bf85fd39652e740bf60f46f4cda9492c3a9ad75880575bf14960f775cb74a1c` (the checksum crates.io's
  index gives it), from upstream commit `293fdc02038ee2bf0e2e206711b69c90ac0d413f`
  (`.cargo_vcs_info.json`). Its C, `grammar.js`, `build.rs` and `lib.rs` are byte for byte those of
  that commit. MIT, whose text in `LICENSE` is unchanged. The package's own `Cargo.lock` is kept as
  published; nothing reads it.
- **oso's changes** ([ADR 0347](../docs/dev/adr/0347-python.md)), in `src/scanner.c`, marked `oso:`
  there:
  - an indentation is saved only where both its bytes fit: some 510 levels wrote a byte past the
    1,024 of the buffer, and tree-sitter ended the process;
  - at most 4,096 characters of comments and of lines joined by `\` are read before an indent or a
    dedent. Past that none is decided there, and the scanner is asked again after the next comment.
    It read all of them again after each: 128 KiB of comments took more than a second. A block with
    more comments than that after it may hold some of them.
- **At a bump:** as for tree-sitter-yaml above.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-python` by
  hand, as for tree-sitter-yaml.

## tree-sitter-make 1.1.1

- **Source:** `tree-sitter-make-1.1.1.crate` from crates.io, sha256
  `c5998dc7cbcbdab19fae8aefef982bf2d6544513d8d2e69cc44aec4c63810104` (the checksum crates.io's
  index gives it), from upstream commit `5e9e8f8ff3387b0edcaa90f46ddf3629f4cfeb1d`
  (`.cargo_vcs_info.json`). MIT, by its manifest; the package holds no `LICENSE` file, as its
  manifest's `include` leaves it out, so upstream's is added, to carry its notice. It has no external
  scanner.
- **oso's change** ([ADR 0349](../docs/dev/adr/0349-makefile-dockerfile-and-justfile.md)): the
  grammar is upstream's at commit `70613f3d812cbabbd7f38d104d60a409c4008b43`, after the release:
  `grammar.js`, `src/parser.c`, `src/grammar.json`, `src/node-types.json` and `src/tree_sitter/`, byte
  for byte. It reads brackets in `$(shell …)` and in values, a comment after an assignment, and
  the functions `let`, `intcmp` and `guile`. tree-sitter's CLI 0.27.1 made the same `parser.c` from
  its `grammar.json`, but for the version number in it.
- **At a bump:** as for tree-sitter-yaml above, adding `LICENSE` again if the package still holds
  none. A release after 1.1.1 that holds that commit carries the change.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-make` by hand,
  as for tree-sitter-yaml.

## tree-sitter-php 0.26.0

- **Source:** `tree-sitter-php-0.26.0.crate` from crates.io, sha256
  `1fe289445372ee2671ec665866ea497f0677826bc1ab3221923d45a44c6b79b5` (the checksum crates.io's
  index gives it), from upstream commit `5c10d02ee7baab9c3dc3b269707bf8376b332b12`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The package's own `Cargo.lock`
  is kept as published; nothing reads it. Compared on 2026-12-27: every C file and header of the
  release is byte for byte that of the upstream commit.
- **oso's changes** ([ADR 0366](../docs/dev/adr/0366-php.md)), marked `oso:` there:
  - in `common/scanner.h`, at most 4,096 characters of blanks and `//` comments are read ahead for a
    `?>` after a statement. It read all of them again after each comment: 256 KiB of comments took
    more than four seconds. A statement with no `;` is an error if more than that many blanks, and no
    comment, stand before its `?>`. With comments it ends after some of them, not before the first.
  - in `Cargo.toml`, `cc` 1.2 where the release asks for 1.15, as one `cc` builds every grammar. Its
    build script is byte for byte that of 0.25.3, which asks for 1.2.
- **At a bump:** as for tree-sitter-yaml above, and compare the build script with this one before
  `cc` is changed again.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-php` by hand, as
  for tree-sitter-yaml.

## tree-sitter-haskell 0.24.1

- **Source:** `tree-sitter-haskell-0.24.1.crate` from crates.io, sha256
  `781de30e0d1ec8e6db4ed799d36ce1cedaf4684374dada45ebe2a8ea44c3f814` (the checksum crates.io's
  index gives it), from upstream commit `97288e585b0bd44199720280d067fa35bacd81ff`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The release was not compared
  with the upstream commit.
- **oso's change** ([ADR 0375](../docs/dev/adr/0375-haskell.md)), marked `oso:` in `src/scanner.c`: a
  type is read at most 4,096 characters ahead for its `=>` or an operator. The scanner is asked again
  at each token of the type, and read all that follows each time.
- **At a bump:** as for tree-sitter-yaml above, and look for other loops in the scanner that read
  ahead with no bound.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-haskell` by hand,
  as for tree-sitter-yaml.

## tree-sitter-ocaml 0.26.0

- **Source:** `tree-sitter-ocaml-0.26.0.crate` from crates.io, sha256
  `43adb10fcccbcbbce0f4adc9dab7cd55f0a5eafc2d71bd4c03fcc5d6767066e0` (the checksum crates.io's
  index gives it), from upstream commit `e3c9cf368f68bffd2f81188229aefa7b434eda65`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The release was not compared
  with the upstream commit. oso uses its grammars `ocaml` and `interface`; the third, `type`, is
  in the copy as it is in the release.
- **oso's changes** ([ADR 0378](../docs/dev/adr/0378-ocaml.md)), marked `oso:` in
  `common/scanner.h`:
  - nested comments are bounded;
  - the name of a quoted string, as `id` in `{id|a|id}`, is kept whole.
- **At a bump:** as for tree-sitter-yaml above.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-ocaml` by hand,
  as for tree-sitter-yaml.

## tree-sitter-c-sharp 0.25.2

- **Source:** `tree-sitter-c-sharp-0.25.2.crate` from crates.io, sha256
  `1aebf0e702362e056795aaf5058b52837b854ff3b992b8dd061c71ceb9ea90fb` (the checksum crates.io's
  index gives it), from upstream commit `6996b92739cc3e9014476f05771b9f1363d93d16`
  (`.cargo_vcs_info.json`). MIT, whose text in `LICENSE` is unchanged. The release was not compared
  with the upstream commit. The package's own `Cargo.lock` is kept as published; nothing reads it.
- **oso's change** ([ADR 0390](../docs/dev/adr/0390-csharp.md)), in `src/scanner.c`, marked `oso:`
  there: where the scanner reads ahead to tell a token, as whether a `<` opens a list of types or a `(`
  a lambda's parameters, the text ends for it after 512 characters. `csharp_grammar_tests.rs` in
  `oso-syntax` tests that longer code reads as it should; the other tests of the change are kept apart.
- **At a bump:** as for tree-sitter-yaml above.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-c-sharp` by hand,
  as for tree-sitter-yaml.

## tree-sitter-html 0.23.2

- **Source:** `tree-sitter-html-0.23.2.crate` from crates.io, sha256
  `261b708e5d92061ede329babaaa427b819329a9d427a1d710abb0f67bbef63ee` (the checksum crates.io's
  index gives it), from upstream commit `5a5ca8551a179998360b4a4ca2c0f366a35acc03`
  (`.cargo_vcs_info.json`). MIT, by its manifest; the package holds no `LICENSE` file, so upstream's
  at that commit is added, to carry its notice.
- **oso's change** ([ADR 0157](../docs/dev/adr/0157-highlighting-html-css-json-and-yaml.md)), marked
  `oso:` there: in `src/scanner.c`, a comment that is never closed takes the rest of the text, as a
  browser reads it. The release makes an error of its `<!--` and reads on after it.
- **At a bump:** as for tree-sitter-yaml above, adding `LICENSE` again if the package still holds none.
- `cargo audit` does not look this crate up either: check RustSec for `tree-sitter-html` by hand, as
  for tree-sitter-yaml.
