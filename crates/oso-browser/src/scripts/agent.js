// oso's acts for an agent (ADR 0206, B6b), run in an isolated world of an agent's page, which the
// page's scripts cannot reach. Every act is synthetic: it gives the page no user activation, so
// that what a page may do only after a person's click or key, as writing the clipboard, opening
// a window or downloading, it may not do after an agent's. One expression: the acts' object,
// made once per world. Each answer carries the word oso gave the call. On a page the person lent
// an agent (B6c), a password field and a payment card's are never filled.
(globalThis.osoAgent ??= (() => {
  // The most characters an agent types into a field.
  const MOST_TEXT = 4096;
  // Input types that take no typed text.
  const NOT_TYPED = new Set([
    "button", "submit", "reset", "checkbox", "radio", "file", "image", "hidden", "color", "range",
  ]);
  // Elements that hold another document, whose inside an act here never reaches: an act on
  // one is refused, as it could only press on another site's frame or an extension's.
  const FRAMES = new Set(["iframe", "frame", "object", "embed"]);

  // Whether `el`, on a page the person lent, is a field the agent may not fill: a password, or
  // one whose autocomplete names a payment card's part (`cc-number`, `cc-csc` and the rest).
  function secretField(el) {
    if (el.localName === "input" && String(el.type).toLowerCase() === "password") return true;
    const tokens = String(el.getAttribute("autocomplete") || "").toLowerCase().split(/\s+/);
    return tokens.some((token) => token.startsWith("cc-"));
  }

  // The element `node` is, or, for text a tree named, the element it is in.
  function element(node) {
    if (node instanceof Element) return node;
    return node instanceof Node ? node.parentElement : null;
  }

  // Brings `el` into view and says where its middle is, and whether what is there is it, or
  // inside it: else something covers it, and nothing is done.
  function place(el) {
    if (!(el instanceof Element) || !el.isConnected) return { gone: true };
    el.scrollIntoView({ block: "center", inline: "center", behavior: "instant" });
    const box = el.getBoundingClientRect();
    if (!(box.width > 0 && box.height > 0)) return { hidden: true };
    const x = box.left + box.width / 2;
    const y = box.top + box.height / 2;
    const root = el.getRootNode();
    const hit = (typeof root.elementFromPoint === "function" ? root : document).elementFromPoint(x, y);
    const covered = !(hit && (hit === el || el.contains(hit)));
    return { x, y, covered };
  }

  function click(node, nonce) {
    const el = element(node);
    if (el instanceof Element && FRAMES.has(el.localName)) return { nonce, frame: true };
    const at = place(el);
    if (at.gone || at.hidden || at.covered) return { nonce, ...at };
    if (typeof el.focus === "function") el.focus({ preventScroll: true });
    el.click();
    return { nonce, clicked: true };
  }

  // Puts `text` in the field `el`, as a value set and its `input` and `change` told; with
  // `guarded`, never in a password field or a payment card's.
  function fill(el, text, guarded, nonce) {
    if (!(el instanceof Node) || !el.isConnected) return { nonce, gone: true };
    if (!(el instanceof Element)) return { nonce, notField: true };
    if (FRAMES.has(el.localName)) return { nonce, frame: true };
    if (guarded === true && secretField(el)) return { nonce, guarded: true };
    text = String(text).slice(0, MOST_TEXT);
    const tag = el.localName;
    if (tag === "input" || tag === "textarea") {
      if ((tag === "input" && NOT_TYPED.has(el.type)) || el.disabled || el.readOnly) {
        return { nonce, notField: true };
      }
      el.focus({ preventScroll: false });
      const proto = tag === "input" ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(el, text);
    } else if (tag === "select") {
      if (el.disabled) return { nonce, notField: true };
      const index = [...el.options].findIndex((o) => o.value === text || o.label === text);
      if (index < 0) return { nonce, noOption: true };
      el.selectedIndex = index;
    } else if (el.isContentEditable) {
      el.focus({ preventScroll: false });
      el.textContent = text;
    } else {
      return { nonce, notField: true };
    }
    el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
    return { nonce, filled: true };
  }

  // Sends `el`'s form, as Enter in its field would; with no form, tells the field Enter.
  function submit(node, nonce) {
    const el = element(node);
    if (!(el instanceof Element) || !el.isConnected) return { nonce, gone: true };
    const form = el.form || el.closest("form");
    if (form) {
      if (typeof form.requestSubmit === "function") form.requestSubmit();
      else form.submit();
      return { nonce, submitted: true };
    }
    for (const type of ["keydown", "keypress", "keyup"]) {
      el.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", bubbles: true, cancelable: true }));
    }
    return { nonce, entered: true };
  }

  function scroll(node, nonce) {
    const at = place(element(node));
    return { nonce, gone: !!at.gone, hidden: !!at.hidden };
  }

  // Scrolls the page by most of a screen, down or up.
  function scrollPage(down, nonce) {
    window.scrollBy({ top: (down ? 0.8 : -0.8) * window.innerHeight, behavior: "instant" });
    return { nonce, y: window.scrollY, height: document.documentElement.scrollHeight };
  }

  function viewport(nonce) {
    return { nonce, width: window.innerWidth, height: window.innerHeight, ratio: window.devicePixelRatio };
  }

  return { click, fill, submit, scroll, scrollPage, viewport };
})())
