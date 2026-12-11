# 0264. Stripping metadata from the clipboard's image

- Status: Accepted (the author, 2026-12-11, through the coordinator)
- Date: 2026-12-11

The author approved the draft with each recommended choice: EXIF's Orientation is kept alone,
written anew (Q1); the colour profile is kept whole, its residual written down (Q2); PNG's
`pHYs` is kept (Q3).

## Context

[ADR 0142](0142-attaching-the-clipboard-s-image-to-a-session.md) attaches the clipboard's image
to a hosted session by path. Its decision 5 copies PNG, JPEG, GIF and WebP "as they came". Such
images carry what the person did not mean to send:

- EXIF: GPS coordinates, the camera, lens and their serial numbers, the time, the software,
  and a thumbnail that can show the picture before it was cropped.
- XMP and IPTC: names, places, keywords and edit history. A macOS screenshot carries XMP in an
  `iTXt` chunk.
- JPEG `COM`, PNG `tEXt`, `zTXt`, `iTXt` and `tIME`, WebP `EXIF` and `XMP ` chunks, GIF
  comments and application extensions.
- Secondary images: JPEG MPF and data after the end, such as depth and gain maps.

All of it reaches Claude Code, and from there the model's provider.

oso links no image decoder ([ADR 0231](0231-images-and-pdfs.md), the `no_decoders` guard), and
ADR 0142 sends a TIFF to `sips` in a child process so that no decoder runs in oso's process.
Metadata sits in the container, beside the pixel data, so it can be removed by walking the
container without decoding a pixel. `sips` carries a TIFF's EXIF and XMP into the PNG it
writes (measured: `eXIf` and `iTXt` chunks, an `iCCP` profile).

## Decision

1. **Before an image is kept, its container is walked and only what shows the image is kept**
   (`sessions::images::strip`, private to the tip crate, a module per format). The walk reads
   lengths, markers and types, never pixel data. The result is ranges of the clipboard's bytes
   and a few small parts made anew, written into the new file with no second copy of the
   image. It runs on the `oso-images` Keeper thread, where the file is written (ADR 0142,
   decision 7), before anything is written.
2. **What is kept is a list per format, and everything else is dropped**, so a part a new
   writer adds is never let through because nobody named it:
   - JPEG: SOI, DQT, DHT, DAC, the SOF markers, DRI, DNL, each SOS with its scan's data
     (stuffed bytes and restart markers included) and EOI; the colour profile (`APP2
     ICC_PROFILE`) and Adobe's colour transform (`APP14 Adobe`). Dropped: APP0 (JFIF and JFXX,
     with their thumbnails), APP1 (EXIF, XMP), the other APP2 (MPF, FlashPix), APP3 to APP15
     (IPTC, JUMBF and C2PA among them), COM, fill bytes, and anything after EOI.
   - PNG: IHDR, PLTE, IDAT, IEND, tRNS, the colour chunks (gAMA, cHRM, sRGB, iCCP, cICP, mDCV,
     cLLI, sBIT), bKGD, pHYs, and APNG's acTL, fcTL and fdAT. Dropped: tEXt, zTXt, iTXt, tIME,
     eXIf, iDOT (Apple's, whose offsets to IDAT would be wrong once a chunk before it goes),
     caBX, every other ancillary chunk, and anything after IEND.
   - WebP: a simple file's one image chunk; an extended file's VP8X, the first ICCP, ANIM,
     ANMF, ALPH, VP8 and VP8L. Dropped: EXIF, XMP, unknown chunks, a simple file's chunks after
     its image, and anything after the RIFF's end. VP8X's flags are made to match what is kept
     (alpha and animation as they were, the profile's and EXIF's by what is kept, XMP's off,
     reserved bits zero), and the RIFF length is written anew.
   - GIF: the header, the screen and image descriptors, colour tables, the images' LZW data,
     Graphic Control Extensions, and a `NETSCAPE2.0` or `ANIMEXTS1.0` extension that holds the
     loop count and nothing else. Dropped: comments, plain text, every other application
     extension (XMP, ICC among them), and anything after the trailer.
3. **EXIF's Orientation is kept alone, written anew.** When the first EXIF (JPEG `APP1`, PNG
   `eXIf`, WebP `EXIF`) can be read and its first directory holds an Orientation of 2 to 8, oso
   writes a new EXIF in the old one's place whose one entry is that Orientation, 26 bytes after
   JPEG's `Exif\0\0`. An Orientation of 1, none, or an EXIF it cannot read drops the EXIF whole.
4. **What cannot be walked is refused, never kept as it came.** The echo area says why, and
   nothing is written:
   - `The clipboard's image is not the PNG it claims to be; nothing is attached`: its bytes do
     not start as the clipboard's type says.
   - `The clipboard's PNG is damaged; nothing is attached`: it ends early, a length or marker in
     it is wrong, or it has no image data.
   - `The clipboard's PNG has a part oso cannot check for metadata; nothing is attached`: a part
     that must be kept to show it and that the walk does not know, such as a PNG critical chunk,
     a JPEG marker outside the list (hierarchical frames, `JPGn`), or a chunk in a WebP frame
     other than ALPH, VP8 and VP8L.
   - A type the walk does not know is refused the same way. Only PNG, JPEG, GIF, WebP and TIFF
     are read from the clipboard (ADR 0142, decision 3), so HEIC and AVIF do not reach it.
5. **A TIFF's PNG is stripped too.** `sips` writes it to `NAME-sips.png`, taken first as an
   empty file of oso's own, as ADR 0142 takes the PNG's name. oso reads it back, at most 64 MiB
   (twice `MAX_IMAGE`: a compressed TIFF can hold more pixels than its size says), walks it as
   any PNG, writes the result to `NAME.png`, and removes `NAME-sips.png` whatever happens.
6. **An image with nothing to drop is written byte for byte as it came.**
7. Pictures a native session's messages bring (ADR 0231, step 8) are not stripped: they come
   from Claude Code's own transcript, not from the person's clipboard.

## Changes to accepted ADRs

- [ADR 0142](0142-attaching-the-clipboard-s-image-to-a-session.md), decision 5: "The other
  types are copied as they came" now reads: the other types, and the PNG a TIFF becomes, are
  stripped of their metadata as ADR 0264 says, or refused. Decision 7's `oso-images` thread
  also strips. The echo area's refusals gain ADR 0264's.

## Consequences

- A screenshot or photo reaches the session without where, when or with what it was taken,
  and without names, comments, thumbnails or secondary images.
- A rotated photo still shows upright.
- The colour profile stays, so a Display P3 screenshot or a wide-gamut photo keeps its colours.
  Residual: a profile carries its own creation date, the maker and model of the device it was
  made for, and a description and copyright in words. These can name the display (a monitor's
  model), the calibration tool, or a name the person gave a profile they made. Its PNG
  `iCCP` chunk also holds the profile's name.
- `pHYs` stays: it says the density (144 dpi for a Retina screenshot), nothing about the person.
- HDR gain maps, JPEG MPF's secondary images and C2PA provenance are dropped.
- An image a viewer might still show but the walk cannot follow is refused; the person can save
  it and attach it by path.
- The pixels themselves can show private things (a screenshot's contents). This ADR does not
  change them.
- The walk costs one pass over the image: JPEG's scan data is searched for markers byte by
  byte, the other formats skip by length. Memory stays as ADR 0142 says, except that a TIFF's
  PNG is read back, at most 64 MiB, while the TIFF's bytes are held.
- Tests: images built in the tests with every kind of metadata, each piece marked, come out
  exactly as the same image without them; `sips` reads each result at its size on macOS; every
  truncation and thousands of seeded changes never panic, and what they give strips to itself
  again.

## Alternatives considered

- **Re-encoding the pixels** drops everything by construction, but needs a decoder in oso's
  process or a trip through the view helper, and changes the image.
- **A crate** (`img-parts`, `little_exif`): a new dependency to review, and they remove known
  metadata rather than keep a list.
- **Removing a list of known metadata**: a new or vendor chunk would pass. romacs works this
  way and keeps JPEG COM and PNG tIME.
- **Dropping EXIF whole**: a phone's photo would show sideways (Q1, b).
- **Refusing a rotated image** (Q1, c).
- **Dropping the colour profile**: no residual, but a Display P3 image would be read as sRGB and
  look duller (Q2, b).
- **Keeping a profile only if its description is a standard one** (sRGB, Display P3, Adobe RGB,
  Generic RGB): about 60 more lines walking ICC's tags (Q2, c).

## Questions

Put to the author on 2026-12-11, the recommended option first. The author chose (a) on each.

1. **EXIF's Orientation.** (a) Keep that tag alone, written anew. (b) Drop all EXIF.
   (c) Refuse a rotated image.
2. **The colour profile.** (a) Keep it whole, and write its residual down. (b) Drop it.
   (c) Keep it only when its description is a standard one.
3. **PNG's `pHYs`.** (a) Keep it. (b) Drop it.
