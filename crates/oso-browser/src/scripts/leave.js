// oso's leaving of a field (ADR 0313, "Where the keys go"), run in an isolated world of the
// page's main frame, which the page's scripts cannot reach: the element that has the focus, in
// the document or in an open shadow root inside it, loses it, as `ESC` or `C-g` asked. A page
// could do this to itself; it gives the page nothing. One expression: an object made anew at
// each call, with `leave`.
({
  leave() {
    let focused = document.activeElement;
    while (focused && focused.shadowRoot && focused.shadowRoot.activeElement) {
      focused = focused.shadowRoot.activeElement;
    }
    if (focused && focused !== document.body && typeof focused.blur === "function") {
      focused.blur();
    }
    return {};
  },
});
