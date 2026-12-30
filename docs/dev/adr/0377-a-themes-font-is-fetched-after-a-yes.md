# 0377. A theme's font is fetched after a yes

- Status: Accepted (the author, 2026-12-30)
- Date: 2026-12-30

## Context

A theme names a list of fonts, first a family with Japanese at exactly two cells, made from the Latin font
([ADR 0376](0376-themes-from-free-palettes.md), section 8). oso ships none of them and fetches none, so on a new Mac a theme does not look as it was
chosen, and the merged families cannot be had anywhere.

The author decided on 2026-12-29 and 2026-12-30:

- oso offers to download the merged family of the theme chosen, after a yes, into the person's own fonts folder.
- The seven families are not public. They are releases of the private repository of the dists ([ADR 0211](0211-publishing-a-dist.md)).
- One archive for each family.
- A no holds for the run. oso asks again at the next start.
- An oso that cannot fetch says one line, which names only a font the person can get themselves.

## Decision

### Which oso can fetch

All of these hold: it is built with the browser (macOS, Apple silicon), whose updater has the way to the repository; the family is one of those compiled
in; and the login keychain has the item `io.github.wakamenod.oso.dists` ([ADR 0212](0212-a-dist-updates-itself.md)).

- Before a yes, oso asks the keychain only for the item's attributes, on the updater's thread, never for the password. Its account is `OWNER/DISTS`, which
  the question names.
- The token is read after the yes. A dist reads it with no dialog. Another install may get macOS's own, as with `browser-update-check`.

### When it asks

- When the person picks a theme (`load-theme`'s `RET`, `toggle-theme`) whose first font is not installed, and once after a start in such a theme.
- After a start it waits until the window has been drawn, no prompt is open and no key came for 2 s, so that a key meant for the text is no answer.
- Never in `load-theme`'s preview, on a reload of `config.toml`, after `oso-restart`, with `[theme] font = false`, or while a family `set-font` chose is in use.
- Once for each family in a run, whatever the answer was: `y`, `n`, `C-g`, or a yes that failed. Nothing is written to disk about it.

```text
Download JB Mono Square, the font of dracula? 16 MB from OWNER/DISTS on github.com, 72 MB in ~/Library/Fonts (y, n)
```

- Until it is there, the text is in the next font of the theme's list.
- **`theme-font-install`** asks for the theme in use at any time, also after a `n`. **`theme-font-cancel`** stops a download. Both are `Person`, with no key,
  and the question is the person's alone: an agent can neither open nor answer it.
- **Installed by hand, under any file names:** oso looks for the family's name, never for files or versions, so it asks nothing.

### Where oso cannot fetch

Once for each theme in a run, one line that leaves out the merged family:

```text
dracula's font: JetBrains Mono is not installed; using Menlo
```

It says nothing when the plain font is installed.

### What is compiled in

For each family: its name, the release asset's id, the archive's size and SHA-256, and the name, size and SHA-256 of each of its four fonts. A changed font
needs a new oso, and a new release.

- The repository's name is not among them, as ADR 0211 has it.
- There is no index file. The sums must be compiled in anyway, so an index would only be one more file to fetch, read strictly and keep right.

### Fetching

As a dist is fetched (ADR 0212), by the same code: `/usr/bin/curl` through `oso-platform::process`; the token on its standard input, to `api.github.com`
alone; one redirect, to `release-assets.githubusercontent.com` alone, without the token; at most the archive's size, in 30 minutes. The archive's size and
SHA-256 must be those compiled in before anything opens it.

- It runs on the updater's thread and takes `browser/lock`, so a font and an update wait for each other.
- `[browser] update = "off"` stops the daily look, not a font the person said yes to.
- The header shows how far it is, as for a dist.

### Unpacking and checking

- `/usr/bin/tar` with the updater's arguments, into a new private directory of oso's state, bounded in size and time.
- Then a walk: the four fonts, the README and the licence texts, regular files and directories only, no link, nothing else.
- Each font's size and SHA-256 must be those compiled in.

### Installing

- Into `~/Library/Fonts`, made with mode 700 if there is none. If it is a link, the person must own what it leads to.
- Free space is checked first: twice the four fonts.
- **Nothing is overwritten.** A font is copied under a temporary name and renamed only if no file has its name (`RENAME_EXCL`, as `oso_platform::file_meta`
  already does). A file with the same bytes counts as done. Another one stops the install, and oso names it.
- **All four or none.** If one fails, those this run placed are removed again, and no others. A font that was already there with the same bytes is not
  one this run placed, so it stays.
- **The temporary name** is `.oso-font-<32 random hex digits>.part`, new for each font and made only if no file has it. It does not end in `.ttf` or `.otf`,
  so that macOS does not register half a file.
- **After a crash.** Before the first copy, oso writes the family and the four temporary names into a record in its state directory. It removes the record
  when all four fonts are placed, or taken away again. If a record is left, the next start or install, holding `browser/lock`, removes the files of exactly
  the names in it, regular files only, and never looks for others by a pattern.
  - The fonts placed before the crash stay. At the next install they count as done by their bytes.
  - Until then the family may be there with fewer than four fonts. So while the record names it, oso asks as if it were not installed.
- The README and the licence texts are kept in oso's state directory, and the message names the folder.
- Once an install is done, oso never updates or removes its fonts.

### Showing it

macOS tells running programs that the fonts changed (`kCTFontManagerRegisteredFontsChangedNotification`). oso then tries the theme's list again. Tried on
2026-12-30 with one small font: two running programs heard of it 1.2 s after the file was there, and found the family at once. If nothing is heard in 10 s,
oso says that the font shows after the next start.

### Failure

One line with the reason, and `theme-font-install` to try again: no network, the token refused or expired, no such file, a size or a SHA-256 that is not the
one compiled in, no space, a name that is taken. `theme-font-cancel` and the end of oso stop curl. A directory left by a crash is removed at the next start, as
the updater's are.

### The release

- Tag `fonts-1`, with one `.tar.xz` for each family. A changed font gets a new release, `fonts-2`; a file is never replaced.
- **Nothing about fonts goes into `dists.txt`.** Every dist reads it strictly, and one line of another kind stops all updates.
- No dist lists releases or asks for the latest one. This was checked in the code of dist-1 to dist-33.
- It is uploaded by hand after the author's word, which comes after this ADR is accepted. The asset ids exist only then, so nothing that
  fetches is merged before.
- Each archive holds the licences of all it was made from. The fonts are under the SIL Open Font License 1.1.

### Where the code goes

- `oso_browser::update`: the packages, the fetch, the checks and the install, on `repository` as it is.
- `oso_platform::keychain`: whether there is an item, and its account. `tests/architecture/keychain.rs` allows it one caller, as `generic_password`.
- `oso_platform::text`: the notification.
- In oso: when to ask, the question, the two commands and what is said.

No new crate, crate edge or dependency.

## Changes to accepted ADRs

**[ADR 0211](0211-publishing-a-dist.md)** (Publishing a dist): "Nothing else is in it but a README, [...] no other release" is replaced. The repository
also holds the self-built CEF's `cef-…` releases, since [ADR 0271](0271-dev-installs-fetch-the-self-built-cef.md), and the fonts' `fonts-N`.

**[ADR 0212](0212-a-dist-updates-itself.md)** (A dist updates itself): the token, read "only for a check", is also read for a font the person said yes to, in
any install with the browser. The updater's thread runs that too.

**[ADR 0376](0376-themes-from-free-palettes.md)** (Themes from freely licensed palettes): "oso ships no font and fetches none" becomes: oso ships no font, and
fetches a theme's only after a yes. The line on a missing font leaves out a family this oso cannot fetch.

## Consequences

- The author's new Mac gets a theme's look with one key. It has to have the dists' token.
- Anyone else gets the plain Latin font if they install it, and is told its name.
- GitHub sees when a font was fetched, and from which address, as for a dist.
- A person in a theme whose font is missing is asked at every start, until they say yes, install it by hand, or set `[theme] font = false`.
- A font is parsed by macOS, in oso and in every program. What oso installs is what the author built, by its SHA-256.
- Linux and Windows builds have no such updater, so they fetch nothing.

## Alternatives considered

- **A public release:** anyone could have the fonts, with no token. The author chose the private repository.
- **The fonts in the app bundle:** nothing to fetch, but some 580 MB more in every dist.
- **Registering the font for oso alone,** without the fonts folder: no other program sees it, but the author wants it installed as any font is.
- **An index file in the repository,** as for dists: see "What is compiled in".
- **Asking only when a theme is picked:** no question at a start, but a person who keeps one theme would never be asked again after a no.
