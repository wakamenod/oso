# Third-party assets in oso-render

oso-render embeds icons from [Lucide](https://lucide.dev), to draw some one-cell marks as
images ([ADR 0231](../../docs/dev/adr/0231-images-and-pdfs.md), step 2). They are SVG files,
not a crate, so `cargo deny` does not see them; this list keeps track of them by hand.

## How they are kept

- **As released:** each file in `src/sprite/lucide/` is the icon of that name from the npm
  package `lucide-static` at the version below, byte for byte, its licence comment included.
  oso changes none of them; how it draws them is in `src/sprite.rs`.
- **Oso's own marks are apart:** `src/sprite/oso/` holds what was drawn for oso, the arrow at the
  chosen row of an agent's questions. It is no icon of Lucide's, so the table leaves it out.
- **Only those used:** an icon is added when a mark needs it and removed when none does.
- **Their licence:** the package's `LICENSE`, unchanged, is
  `licenses/lucide-ISC-and-feather-MIT.txt`. Lucide is ISC; the icons Lucide took from Feather
  are MIT, and that file lists them. Both licences are among `deny.toml`'s allowed ones.
- **What oso does differently from the files:** a mark is drawn as large as its cell's square
  holds its paths, past the blank border of Lucide's 24 grid, and each stroke at least 1.5 device
  pixels wide, about a font mark's weight at small sizes; in larger cells a stroke is Lucide's
  own. The spinner is `loader-circle` turned 36° a frame.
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
| `x` | MIT (Feather) | `✗` failed |
| `play` | ISC | `▶` working, standing still |
| `git-pull-request-arrow` | ISC | `◆` ready for review |
| `bell` | ISC | `●` done: its turn ended, not yet seen |
| `coffee` | ISC | `○` idle: seen, waiting |
| `circle-stop` | ISC | `■` stopped |
| `loader-circle` | ISC | `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏` the spinner's frames |
| `lock` | MIT (Feather) | `%` a read-only buffer, in a header's pill |
| `circle` | MIT (Feather) | `○` an option not taken where one is taken, in an agent's questions float |
| `disc` | ISC | `●` the option taken where one is taken, in an agent's questions float |
| `square` | MIT (Feather) | `☐` an option not taken where several may be, in an agent's questions float |
| `square-check` | ISC | `☑` an option taken where several may be, in an agent's questions float |
| `arrow-down` | MIT (Feather) | `↓` the rows below a transcript's view |
| `circle-x` | MIT (Feather's `x-circle`) | `✕` a message that says something failed, on the echo row or in a toast |
| `folder` | ISC | `▣` a directory, before its name in a list of files or buffers |
| `globe` | ISC | `◍` a web page, in a list of buffers |
| `square-terminal` | ISC | `▥` a terminal, in a list of buffers |
| `message-square` | ISC | `▢` a session, in a list of buffers |
| `list` | ISC | `▤` a list or a log of oso's, in a list of buffers |
