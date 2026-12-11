// oso's acts for an agent (ADR 0206, B6b), run in an isolated world of an agent's page, which the
// page's scripts cannot reach. Every act is synthetic: it gives the page no user activation, so
// that what a page may do only after a person's click or key, as writing the clipboard, opening
// a window or downloading, it may not do after an agent's. One expression: the acts' object,
// made once per world. Each answer carries the word oso gave the call. On a page the person lent
// an agent (B6c), a password field and a payment card's are never filled. An act that goes ahead
// starts a watch of what the page changes, which `settle` waits on and ends (ADR 0276).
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
  // Elements whose text is never the page's to read.
  const SKIPPED = new Set(["script", "style", "noscript", "template", "head"]);
  // The most nodes a watch keeps whose text may have changed, the most characters `settle` gives
  // of their text, and the most an element's text may be for a change of its attributes to give
  // it: past that, it is a part of the page, not what the act showed.
  const MOST_CHANGED = 200;
  const MOST_ADDED = 1000;
  const MOST_SHOWN = 2000;
  // How long a watch that no `settle` ends goes on, in milliseconds.
  const MOST_WATCH = 10000;

  // The document's own time origin, which a new document has anew and a script's route keeps:
  // an act's answer and `settle`'s carry it, so that oso tells the two apart.
  const origin = () => performance.timeOrigin;

  // What the page changed since the act began: when last, how many records, and the nodes whose
  // text may be new. The world's own: the page's scripts never see it.
  let watch = null;

  // Starts watching the page, but for changes of the attributes of `own`, the act's element; a
  // watch already running goes on unless `fresh`.
  function watchStart(own, fresh) {
    if (watch && !fresh) return;
    watchStop();
    // `changed` maps each node kept to whether it was kept for its attributes alone.
    const w = { last: performance.now(), records: 0, changed: new Map(), own, observer: null, timer: 0 };
    w.observer = new MutationObserver((records) => {
      w.last = performance.now();
      w.records += records.length;
      for (const record of records) {
        if (w.changed.size >= MOST_CHANGED) break;
        if (record.type === "childList") {
          for (const node of record.addedNodes) {
            if (w.changed.size >= MOST_CHANGED) break;
            w.changed.set(node, false);
          }
        } else if (record.type === "characterData") {
          w.changed.set(record.target, false);
        } else if (record.target !== w.own && !w.changed.has(record.target)) {
          w.changed.set(record.target, true);
        }
      }
    });
    w.observer.observe(document, {
      subtree: true,
      childList: true,
      characterData: true,
      attributes: true,
      attributeFilter: ["class", "style", "hidden", "open"],
    });
    w.timer = setTimeout(watchStop, MOST_WATCH);
    watch = w;
  }

  function watchStop() {
    if (!watch) return;
    watch.observer.disconnect();
    clearTimeout(watch.timer);
    watch = null;
  }

  // The text a changed node shows, on one line, or "" if it shows none.
  function shownText(node, attribute) {
    if (!(node instanceof Node) || !node.isConnected) return "";
    const el = node instanceof Element ? node : node.parentElement;
    if (!el || SKIPPED.has(el.localName) || el === document.body || el === document.documentElement) {
      return "";
    }
    if (typeof el.checkVisibility === "function" && !el.checkVisibility()) return "";
    if (attribute && String(el.textContent || "").length > MOST_SHOWN) return "";
    const text = node instanceof Element ? el.innerText : node.data;
    return String(text || "").replace(/\s+/g, " ").trim().slice(0, MOST_ADDED);
  }

  // Waits until the page has not changed for `quiet` milliseconds, or for `first` while nothing
  // has changed since the act, and while no element says it is busy (`aria-busy`), at most
  // `most` from now; then ends the watch and says whether it went quiet, how many records came,
  // and the text of what was added or shown, at most `MOST_ADDED` characters. A watch is started
  // if none runs, as in a document that has just loaded.
  function settle(quiet, first, most, nonce) {
    watchStart(null, false);
    const begun = performance.now();
    return new Promise((resolve) => {
      const check = () => {
        const w = watch;
        const now = performance.now();
        if (!w) return resolve({ nonce, quiet: false, records: 0, added: "", origin: origin() });
        const wait = w.records === 0 ? first : quiet;
        const calm = now - w.last >= wait && !document.querySelector("[aria-busy=true]");
        if (calm || now - begun >= most) return resolve(settled(w, calm, nonce));
        setTimeout(check, Math.max(10, Math.min(quiet, w.last + wait - now)));
      };
      setTimeout(check, 10);
    });
  }

  // What the watch `w` saw, as `settle` answers; the watch ends.
  function settled(w, quiet, nonce) {
    watchStop();
    // Each node's text, and only the outermost of those that give some.
    const texts = [...w.changed]
      .map(([node, attribute]) => [node, shownText(node, attribute)])
      .filter(([, text]) => text);
    const inside = (node) => texts.some(([other]) => other !== node && other.contains(node));
    let added = "";
    for (const [node, text] of texts) {
      if (added.length >= MOST_ADDED) break;
      if (inside(node) || added.includes(text)) continue;
      added += (added ? "\n" : "") + text;
    }
    const cut = added.length > MOST_ADDED;
    const text = cut ? added.slice(0, MOST_ADDED) : added;
    return { nonce, quiet, records: w.records, added: text, cut, origin: origin() };
  }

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
    watchStart(el, true);
    if (typeof el.focus === "function") el.focus({ preventScroll: true });
    el.click();
    return { nonce, clicked: true, origin: origin() };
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
    watchStart(el, true);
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
    return { nonce, filled: true, origin: origin() };
  }

  // Sends `el`'s form, as Enter in its field would; with no form, tells the field Enter.
  function submit(node, nonce) {
    const el = element(node);
    if (!(el instanceof Element) || !el.isConnected) return { nonce, gone: true };
    watchStart(el, false);
    const form = el.form || el.closest("form");
    if (form) {
      if (typeof form.requestSubmit === "function") form.requestSubmit();
      else form.submit();
      return { nonce, submitted: true, origin: origin() };
    }
    for (const type of ["keydown", "keypress", "keyup"]) {
      el.dispatchEvent(new KeyboardEvent(type, { key: "Enter", code: "Enter", bubbles: true, cancelable: true }));
    }
    return { nonce, entered: true, origin: origin() };
  }

  function scroll(node, nonce) {
    watchStart(null, true);
    const at = place(element(node));
    return { nonce, gone: !!at.gone, hidden: !!at.hidden, origin: origin() };
  }

  // Scrolls the page by most of a screen, down or up.
  function scrollPage(down, nonce) {
    watchStart(null, true);
    window.scrollBy({ top: (down ? 0.8 : -0.8) * window.innerHeight, behavior: "instant" });
    return { nonce, y: window.scrollY, height: document.documentElement.scrollHeight, origin: origin() };
  }

  function viewport(nonce) {
    return { nonce, width: window.innerWidth, height: window.innerHeight, ratio: window.devicePixelRatio };
  }

  return { click, fill, submit, scroll, scrollPage, viewport, settle };
})())
