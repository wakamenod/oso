// oso's link hints (ADR 0206, B4b), run in an isolated world of the page's main frame, which
// the page's scripts cannot reach. One expression: the hints' object, made once per world.
(globalThis.osoHints ??= (() => {
  // The most labels, and the most elements looked at for them.
  const MOST_HINTS = 1000;
  const MOST_LOOKED = 50000;
  // How far the element may have moved, in CSS pixels, since it was labelled.
  const MOVED = 4;
  const ROLES = new Set([
    "link", "button", "checkbox", "radio", "switch", "tab", "menuitem", "option", "treeitem",
  ]);
  const TEXT_INPUTS = new Set([
    "", "text", "search", "email", "url", "tel", "password", "number", "date", "time",
    "datetime-local", "month", "week",
  ]);
  let host = null;
  let hints = [];
  // oso's word for this session, which every answer carries, so that only this world's
  // answers are taken as the hints'.
  let nonce = "";
  // The longest address `F` gives.
  const MOST_ADDRESS = 2048;

  const webLink = (el) => el.localName === "a" && /^https?:/i.test(el.href || "");

  function clickable(el, linksOnly) {
    if (linksOnly) return webLink(el);
    const name = el.localName;
    if (name === "a") return el.hasAttribute("href");
    if (["button", "select", "textarea", "summary"].includes(name)) return !el.disabled;
    if (name === "input") return el.type !== "hidden" && !el.disabled;
    const editable = el.getAttribute("contenteditable");
    if (editable !== null && editable !== "false") return true;
    if (ROLES.has(el.getAttribute("role"))) return true;
    return el.hasAttribute("onclick");
  }

  function field(el) {
    const name = el.localName;
    if (name === "textarea" || name === "select") return true;
    if (name === "input") return TEXT_INPUTS.has(el.type);
    const editable = el.getAttribute("contenteditable");
    return editable !== null && editable !== "false";
  }

  // The part of the element in view, if any of it shows and nothing covers its middle.
  function shown(el) {
    if (el.checkVisibility && !el.checkVisibility({ opacityProperty: true, visibilityProperty: true })) {
      return null;
    }
    for (const r of el.getClientRects()) {
      const left = Math.max(r.left, 0);
      const top = Math.max(r.top, 0);
      const right = Math.min(r.right, innerWidth);
      const bottom = Math.min(r.bottom, innerHeight);
      if (right - left < 1 || bottom - top < 1) continue;
      const x = (left + right) / 2;
      const y = (top + bottom) / 2;
      const hit = el.getRootNode().elementFromPoint?.(x, y);
      if (hit && hit !== el && !el.contains(hit) && !hit.contains(el)) continue;
      return { left, top, x, y };
    }
    return null;
  }

  function collect(root, linksOnly, found, looked) {
    for (const el of root.querySelectorAll("*")) {
      if (found.length >= MOST_HINTS || ++looked.count > MOST_LOOKED) return;
      if (clickable(el, linksOnly)) {
        const box = shown(el);
        if (box) found.push({ el, box });
      }
      if (el.shadowRoot) collect(el.shadowRoot, linksOnly, found, looked);
    }
  }

  // Labels of one length, so that none starts another.
  function labels(count, alphabet) {
    let length = 1;
    while (alphabet.length ** length < count) length++;
    const out = [];
    for (let n = 0; n < count; n++) {
      let label = "";
      for (let i = 0, rest = n; i < length; i++, rest = Math.floor(rest / alphabet.length)) {
        label = alphabet[rest % alphabet.length] + label;
      }
      out.push(label);
    }
    return out;
  }

  function cancel() {
    host?.remove();
    host = null;
    hints = [];
    return { nonce };
  }

  function show(alphabet, linksOnly, word) {
    cancel();
    nonce = word;
    const found = [];
    collect(document, linksOnly, found, { count: 0 });
    if (found.length === 0 || alphabet.length < 2) return { nonce, count: 0 };
    host = document.createElement("div");
    host.style.cssText =
      "all:initial !important;position:fixed !important;left:0 !important;top:0 !important;" +
      "width:0 !important;height:0 !important;z-index:2147483647 !important;" +
      "pointer-events:none !important;display:block !important;transform:none !important;" +
      "opacity:1 !important;visibility:visible !important";
    const root = host.attachShadow({ mode: "closed" });
    const names = labels(found.length, alphabet.toLowerCase());
    hints = found.map(({ el, box }, n) => {
      const span = document.createElement("span");
      span.textContent = names[n].toUpperCase();
      span.style.cssText =
        `position:fixed;left:${box.left}px;top:${box.top}px;padding:0 2px;` +
        "background:#ffd84d;color:#000;border:1px solid #b58f00;border-radius:2px;" +
        "font:bold 11px/1.2 Menlo,monospace;white-space:nowrap;opacity:1;visibility:visible";
      root.appendChild(span);
      return { el, box, label: names[n], span, linksOnly };
    });
    document.documentElement.appendChild(host);
    return { nonce, count: hints.length };
  }

  function type(typed) {
    const text = typed.toLowerCase();
    const left = hints.filter((hint) => hint.label.startsWith(text));
    for (const hint of hints) hint.span.style.display = left.includes(hint) ? "" : "none";
    if (left.length === 0) {
      cancel();
      return { nonce, none: true };
    }
    if (left.length > 1) return { nonce, more: left.length };
    const [{ el, box, linksOnly, span }] = left;
    // Hidden inside the closed shadow root, which the page cannot watch: the overlay itself
    // stays until oso has clicked, so that its going says nothing to the page.
    span.style.display = "none";
    // The page may have moved another element under the label since it was drawn.
    const now = shown(el);
    if (!now || Math.abs(now.left - box.left) > MOVED || Math.abs(now.top - box.top) > MOVED) {
      return { nonce, moved: true };
    }
    if (linksOnly) return { nonce, open: el.href.length <= MOST_ADDRESS ? el.href : "" };
    if (field(el)) {
      el.focus();
      return { nonce, focus: true };
    }
    return { nonce, click: true, x: now.x, y: now.y };
  }

  return { show, type, cancel };
})());
