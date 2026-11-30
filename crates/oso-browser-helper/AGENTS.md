# oso-browser-helper

The executable of oso's browser helper apps (ADR 0206): `main` calls
`oso_browser::run_helper` and exits with its code. Nothing else belongs here: the helper's
life is in `oso-browser`'s `helper` module, and no oso code runs in a renderer.

- Depends on `oso-browser` only, through its own `browser` feature; the binary has
  `required-features = ["browser"]`, so a workspace build neither makes it nor turns the
  feature on for oso.
- `just install` with `OSO_BROWSER=1` and `just dev-bundle` copy it into
  `oso.app/Contents/Frameworks/oso Helper.app` and `oso Helper (Renderer).app`
  (`packaging/macos/browser-bundle.sh`).
