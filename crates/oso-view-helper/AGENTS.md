# oso-view-helper

The view helper (ADR 0231): the executable that decodes pictures for oso, so that a crafted
file's bytes never reach a decoder in oso's own process. oso starts one per instance (step 3c)
and speaks `oso-view`'s protocol with it.

- `serve`: the helper's life. It takes its end of the channel at descriptor 3 with
  `ControlStream::inherited` (exit 2 if that is not a socket of its user), or on Windows its
  standard input and output with `helper_pipe::from_std_streams` (exit 2 if they are not
  pipes), loads ImageIO's decoders, enters the sandbox (exit 3 if it cannot: no decoding
  outside it, on any system; on Windows oso started it in the sandbox and entering checks it),
  checks the protocol's version in the first message (exit 5 if it is another build's), opens
  the mapping it brings (exit 4 if it cannot), then answers one request at a time until oso
  closes the channel (exit 0).
- `decode`: one request's answer. The file comes as a descriptor or handle and is read
  whole, at most `MAX_IMAGE_FILE` bytes (`file`); its format comes from its bytes, never its
  name (`sniff`); its size comes from its header and is checked against the limits before any
  pixel is decoded; then one frame is drawn at the size that fits, as straight RGBA, at the
  start of the mapping.
- The decoders: `raster` (PNG, JPEG, GIF, WebP and BMP through `image`, within its memory
  limit, with `profile` turning a still's colours into sRGB by its ICC profile), `vector` (SVG
  through `resvg`, resolving no image it names: no file and no other format), and `system` (HEIC, HEIF and TIFF through ImageIO, macOS only, whose bindings are
  `oso_platform::image_io`, with oso-platform's `view-decoders` feature, which only this crate
  turns on).
- Tests: `decode/tests.rs` answers requests in-process with crafted files (a tiny file that
  claims a huge size, a zlib bomb, a GIF of 10000 frames); `tests/helper.rs` runs the binary as
  oso does, and on Windows `tests/helper/windows.rs` in its sandbox.
- No `unsafe` (`#![deny(unsafe_code)]`) and no OS bindings here (ADR 0039). Nothing in this
  crate opens a path.
