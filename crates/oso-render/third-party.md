# Third-party assets in oso-render

oso-render embeds SVG files from five sets, to draw one-cell marks and icons as images:
[Lucide](https://lucide.dev) for marks
([ADR 0231](../../docs/dev/adr/0231-images-and-pdfs.md), step 2),
five shapes of [Material Design Icons](https://pictogrammers.com/library/mdi/) and two of
[Octicons](https://primer.style/octicons/) for how something is going and for an error's mark
([ADR 0301](../../docs/dev/adr/0301-errors-that-look-like-errors-and-messages-as-toasts.md)), and
[Devicon](https://devicon.dev) and one shape of [Nerd Fonts](https://www.nerdfonts.com) for
files' languages (both [ADR 0355](../../docs/dev/adr/0355-marks-and-icons.md)). They are files, not
crates, so `cargo deny` does not see them; this list keeps track of them by hand.

Some of its themes copy a palette of others too: see [Theme palettes](#theme-palettes).

## How Lucide's are kept

- **As released:** each file in `src/sprite/lucide/` is the icon of that name from the npm
  package `lucide-static` at the version below, byte for byte, its licence comment included.
  oso changes none of them; how it draws them is in `src/sprite.rs`.
- **Oso's own marks are apart:** `src/sprite/oso/` holds what was drawn for oso, the arrow at the
  chosen row of an agent's questions and the icons of ADR 0355. They are no icons of Lucide's, so
  the table leaves them out.
- **Only those used:** an icon is added when a mark needs it and removed when none does.
- **Their licence:** the package's `LICENSE`, unchanged, is
  `licenses/lucide-ISC-and-feather-MIT.txt`. Lucide is ISC; the icons Lucide took from Feather
  are MIT, and that file lists them. Both licences are among `deny.toml`'s allowed ones.
- **What oso does differently from the files:** a mark is drawn as large as its cell's square
  holds its paths, past the blank border of Lucide's 24 grid, and each stroke at least 1.5 device
  pixels wide, about a font mark's weight at small sizes; in larger cells a stroke is Lucide's
  own.
- **At a bump:** fetch the new `lucide-static` tarball, check its integrity against the npm
  registry's, copy the icons used and the `LICENSE` again, and update the table.

## lucide-static 1.88.0

Tarball `lucide-static-1.88.0.tgz`, npm integrity
`sha512-/E43zb8yw9O9PKXZQjH9lxf/5Bqq5FhRgVx23y+b+WlHhLsMxjUMo6N59L6A18DVjBx31GRGek303JI4Ia+/2A==`.

| Icon | Licence | Marks |
|---|---|---|
| `chevron-down` | MIT (Feather) | `▾` an open fold, `▼` a fold's placeholder |
| `chevron-right` | MIT (Feather) | `▸` a closed fold |
| `triangle-alert` | MIT (Feather's `alert-triangle`) | `⚠` needs input |
| `lock` | MIT (Feather) | `%` a read-only buffer, in a header's pill |
| `circle` | MIT (Feather) | `○` an option not taken where one is taken, in an agent's questions float |
| `disc` | ISC | `●` the option taken where one is taken, in an agent's questions float |
| `square` | MIT (Feather) | `☐` an option not taken where several may be, in an agent's questions float |
| `square-check` | ISC | `☑` an option taken where several may be, in an agent's questions float |
| `arrow-down` | MIT (Feather) | `↓` the rows below a transcript's view |

## Material Design Icons 7.4.47

Tarball `svg-7.4.47.tgz` of the npm package `@mdi/svg`, npm integrity
`sha512-WQ2gDll12T9WD34fdRFgQVgO8bag3gavrAgJ0frN4phlwdJARpE6gO1YvLEMJR0KKgoc+/Ea/A0Pp11I00xBvw==`.
Files in `src/sprite/mdi/` are as released, byte for byte. The package's `LICENSE`, unchanged, is
`licenses/material-design-icons.txt`.

The author and the version an icon came in are as the package's `meta.json` gives them.

| Icon | Author | Since | Licence | Mark |
|---|---|---|---|---|
| `alert-circle-outline` | Google | 1.5.54 | Apache 2.0 | `✕` a message that says something failed, on the echo row or in a toast |
| `close-octagon-outline` | Simran | 1.5.54 | Apache 2.0 | `✗` failed: a session, a call |
| `bell-outline` | Google | 1.5.54 | Apache 2.0 | `●` done: its turn ended, not yet seen |
| `coffee-outline` | Google | 1.8.36 | Apache 2.0 | `○` idle: seen, waiting |
| `stop-circle-outline` | Simran | 1.6.50 | Apache 2.0 | `■` stopped |

## Octicons 19.44.0

Tarball `octicons-19.44.0.tgz` of the npm package `@primer/octicons`, SHA-256
`ad1d76770de6a9b041a4c7e669669ccac3663b6529ff0a241245c049af5f484f`, npm integrity
`sha512-QkvD8hhD3/9NW2PazZe1zUAjnsO0HjYriofbShIKwnzZ8s/XOeKn1RsEU9h1zIqxqUx+0rGsVTOBuzxpRgcc9w==`.

- **As released:** each file in `src/sprite/octicons/` is the package's file of that name in `build/svg/`, byte
  for byte. SHA-256 of `sync-16.svg`: `3301bbcd87299dd029fe3a3fd4e07fc47caa518b3511f7f4ee01d43a11ed4924`; of
  `git-pull-request-16.svg`: `d9363b57e81ae8444a934b20453169239af3a4836bb603f28f0997aecd61bdda`.
- **Its licence:** MIT, the package's `LICENSE`, unchanged, as `licenses/octicons-MIT.txt`.

| Icon | Marks |
|---|---|
| `git-pull-request-16` | `◆` ready for review |
| `sync-16` | `▶` and `…` working, standing still; `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` the spinner's frames, turned 36° a frame |

## devicon 2.18.0

Tarball `devicon-2.18.0.tgz`, npm integrity
`sha512-jmLZPdTfO9d0GlnTX8Qw2SxZj71My6WAVEZtgmWErVju/uSUqmk2hxKzXo9Pw7IfqV9PEwcOKrywZA1etryRPA==`.

- **As released:** each file in `src/sprite/devicon/` is `icons/NAME/FILE` of the package, byte for
  byte. oso draws it in one colour of its theme, not in the file's.
- **Only those used:** an icon is added when a language needs it and removed when none does.
- **Their licence:** MIT, the package's `LICENSE`, unchanged, as `licenses/devicon-MIT.txt`.
- **The logos are their owners' trademarks.** The licence covers the drawings and gives no right to
  the marks. oso uses each only to say which language a file is in.
- **At a bump:** fetch the new tarball, check its integrity against the npm registry's, copy the
  icons used and the `LICENSE` again, and update the table.

| Icon | Files |
|---|---|
| `bash-plain` | shell scripts |
| `c-original` | C |
| `cplusplus-plain` | C++ |
| `css3-plain` | CSS |
| `dart-plain` | Dart |
| `docker-plain` | Dockerfiles |
| `emacs-original` | Emacs Lisp |
| `go-plain` | Go |
| `haskell-plain` | Haskell |
| `html5-plain` | HTML |
| `java-plain` | Java |
| `javascript-plain` | JavaScript |
| `json-plain` | JSON |
| `kotlin-plain` | Kotlin |
| `lua-plain` | Lua |
| `markdown-original` | Markdown |
| `ocaml-plain` | OCaml |
| `terraform-plain` | Terraform |
| `php-plain` | PHP |
| `python-plain` | Python |
| `react-original` | TSX |
| `ruby-plain` | Ruby |
| `rust-original` | Rust |
| `svelte-plain` | Svelte |
| `swift-plain` | Swift |
| `typescript-plain` | TypeScript |
| `vuejs-original` | Vue |
| `yaml-plain` | YAML |

## Nerd Fonts 3.5.1

One shape, from the tag `v3.5.1` (commit `b894ea7803af6aade63d60a4381e006098ec9c4d`) of
`ryanoasis/nerd-fonts`. No font is embedded.

- **As released:** `src/sprite/nerd-fonts/toml_nf.svg` is the repository's `src/svgs/toml_nf.svg`,
  byte for byte: SHA-256 `d64691c064fa306a35f62fde371af902da1b77cc02ea136f0e0af4a2ad60f615`. The
  repository says that a name in `_nf` is of its own set.
- **Its licence:** MIT, as the repository's `LICENSE` says of source files in no folder with a
  licence of its own. That file, unchanged, is `licenses/nerd-fonts.txt`; its other part, the SIL
  Open Font License, is for the fonts, which oso does not use.

| Icon | Files |
|---|---|
| `toml_nf` | TOML |

## Theme palettes

Colour values, copied by hand into `src/theme/palettes/`
([ADR 0376](../../docs/dev/adr/0376-themes-from-free-palettes.md)). No file of theirs is embedded.

- **As released:** in each theme's file, the constants are the palette's colours by its own names,
  unchanged. Every other colour there is oso's, worked out from them.
- **Their licences:** each repository's licence file, unchanged, is in `licenses/`.
- **A test keeps this list:** a theme with a palette of others and no row here, or no licence text,
  fails it (`src/theme/borrowed.rs`).
- **At an update:** read the licence again at the new revision, then change the colours, the row and
  the test's list together.

| Theme | Palette and author | Repository, revision read | Licence | What oso changed |
|---|---|---|---|---|
| `dracula` | Dracula Classic, by Dracula Theme | `dracula/dracula-theme`, `f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d` | MIT, `licenses/dracula-MIT.txt` | comments are lighter: `#8390b7` for `#6272a4` |
| `alucard` | Alucard Classic, by Dracula Theme | `dracula/dracula-theme`, `f7dd2bb6a8a35637a398e8a8a3a0bab5174aa18d` | MIT, `licenses/dracula-MIT.txt` | nothing |
| `tokyo-night` | Tokyo Night, by Folke Lemaitre, after the theme by Enkia | `folke/tokyonight.nvim`, `590951094a8f0b422b17c45788500fd719de86aa`; `enkia/tokyo-night-vscode-theme`, `7c0f11eaef322f293621ca7befe462214b7ea468` | Apache License 2.0, `licenses/tokyonight-Apache-2.0.txt`; Enkia's theme MIT, `licenses/tokyo-night-MIT.txt` | comments are lighter: `#7b82a3` for `#565f89` |
| `catppuccin-mocha` | Catppuccin Mocha, by Catppuccin | `catppuccin/palette`, `07d02aa110ef9eb7e7427afca5c73ba9cf7f8ebd` | MIT, `licenses/catppuccin-MIT.txt` | nothing |
| `kanagawa-dragon` | Kanagawa Dragon, by Tommaso Laurenzi | `rebelot/kanagawa.nvim`, `bb85e4bfc8d89b0e62c8fa53ccdd13d12e2f77b3` | MIT, `licenses/kanagawa-MIT.txt` | comments are lighter: `#7a837a` for `#737c73` |
| `rose-pine` | Rosé Pine, by Rosé Pine | `rose-pine/neovim`, `ff483051a47e27d84bdef47703538df1ed9f4a47` | MIT, `licenses/rose-pine-MIT.txt` | nothing |
| `gruvbox-dark-hard` | Gruvbox, dark hard, by morhetz, from the port by NpX | `ellisonleao/gruvbox.nvim`, `48262cda6a8a921b159c8ec3e21b48ccd870b7b2`; `morhetz/gruvbox`, `ef8864bb42bf244f0295d1c5a403b27e3d139695` | MIT, `licenses/gruvbox-MIT.txt`; morhetz's, which has no licence file, says MIT/X11 in its readme | comments are lighter: `#938475` for `#928374` |
| `moonfly` | moonfly, by vim-moonfly-colors authors | `bluz71/vim-moonfly-colors`, `2b11ac6a8c9c1befac06c0069d0c465991b06340` | MIT, `licenses/moonfly-MIT.txt` | nothing |
| `oxocarbon` | oxocarbon, by Riccardo Mazzarini | `nyoom-engineering/oxocarbon.nvim`, `cd6523a0836d6e8ee823d343149fd06c7b71fdde` | MIT, `licenses/oxocarbon-MIT.txt` | comments are lighter: `#7f7f7f` for `#525252`; a terminal's colours 1, 2, 3 and 5 are other colours of the palette than in its editor theme |
| `vague` | vague, by Alberto Hernandez | `vague-theme/vague.nvim`, `73f8aaa866bf3d14dd0b0ab9e48c11794c1cb7ab` | MIT, `licenses/vague-MIT.txt` | comments are lighter: `#7d7d91` for `#606079` |
| `cyberdream` | cyberdream, by Scott McKendry | `scottmckendry/cyberdream.nvim`, `70626af44ea8bca570851411f812a3fbda0855cd` | MIT, `licenses/cyberdream-MIT.txt` | nothing |
| `flexoki-light` | Flexoki light, by Steph Ango | `kepano/flexoki`, `8d723bac4a9ac46adfdf99d42155286977aac72a` | MIT, `licenses/flexoki-MIT.txt` | nothing |
| `everforest-dark-hard` | Everforest, dark hard, by sainnhe | `sainnhe/everforest`, `755cfac99d7390ca5c23de120a5145267e73f496` | MIT, `licenses/everforest-MIT.txt` | comments are lighter: `#8b978f` for `#859289` |
