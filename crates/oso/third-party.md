# Third-party data in oso

oso embeds one file of data that is not its own. It is no crate, so `cargo deny` does not see
it; this page keeps track of it by hand.

## IANA's list of top-level domains

`src/app/browser/tlds-alpha-by-domain.txt` lists the top-level domains in the DNS root zone. The
browser's address prompt uses it to tell an address from words to search for
([ADR 0206](../../docs/dev/adr/0206-a-browser-in-a-pane-through-cef.md), B4a).

- **Source:** <https://data.iana.org/TLD/tlds-alpha-by-domain.txt>, linked from
  <https://www.iana.org/domains/root/files>. oso keeps it byte for byte.
- **Version:** 2026122200, as its first line says.
- **SHA-256:** `12aeb221cad7ae4aaad0461875228db9df6babcbabade98dcf34c06b78a6e986`.
- **Terms:** no licence is stated, in the file or on the page that links it (read 2026-12-22).
  IANA's [licensing terms](https://www.iana.org/help/licensing-terms) put its protocol registries
  under CC0 1.0, and only those, so they do not cover this file. It is a public, factual list of
  names, which IANA publishes for download; the author chose to embed it knowing this.
- **When it is old:** a top-level domain newer than the copy is searched for, not opened, unless
  `https://` is typed in front or a port after it. One that has left the root zone still opens.

To refresh it, from the repository's root:

```sh
curl -fsS -o crates/oso/src/app/browser/tlds-alpha-by-domain.txt \
  https://data.iana.org/TLD/tlds-alpha-by-domain.txt
head -1 crates/oso/src/app/browser/tlds-alpha-by-domain.txt
shasum -a 256 crates/oso/src/app/browser/tlds-alpha-by-domain.txt
```

Then put the new version and SHA-256 above, read the diff, which should only add and remove
names, and run `cargo test -p oso --features browser tld` on an Apple silicon Mac.

The private and special-use names beside the list are in `src/app/browser/tld.rs`, from IANA's
[Special-Use Domain Names](https://www.iana.org/assignments/special-use-domain-names) registry and
RFC 6762's appendix G; look at the registry at a refresh too.
