// oso's acts for an agent (ADR 0206, B6b), run in an isolated world of an agent's page, which the
// page's scripts cannot reach. Every act is synthetic: it gives the page no user activation, so
// that what a page may do only after a person's click or key, as writing the clipboard, opening
// a window or downloading, it may not do after an agent's. One expression: the acts' object,
// made once per world. Each answer carries the word oso gave the call. On a page the person lent
// an agent (B6c), a password field and a payment card's are never filled. An act that goes ahead
// starts a watch of what the page changes, which `settle` waits on and ends (ADR 0276). Several
// fields are filled at once only if each can be (`fillAll`), and `settle` then says whether each
// kept what was put in it, never what it holds.
(globalThis.osoAgent ??= (() => {
  // The most characters an agent types into a field, and the most fields filled at once.
  const MOST_TEXT = 4096;
  const MOST_FIELDS = 20;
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

  // The fields the last `fillAll` filled, each with what it put there, until another act starts:
  // `settle` says whether each kept it.
  let filled = null;

  // Starts watching the page, but for changes of the attributes of `own`, the act's element; a
  // watch already running goes on unless `fresh`.
  function watchStart(own, fresh) {
    if (fresh) filled = null;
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
    const kept = filled ? filled.map(([el, text]) => holds(el, text)) : undefined;
    filled = null;
    return { nonce, quiet, records: w.records, added: text, cut, origin: origin(), kept };
  }

  // Whether the field `el` still holds `text`, as `put` put it there.
  function holds(el, text) {
    if (!(el instanceof Element) || !el.isConnected) return false;
    const tag = el.localName;
    if (tag === "input" || tag === "textarea") return el.value === text;
    if (tag === "select") {
      const option = el.options[el.selectedIndex];
      return !!option && (option.value === text || option.label === text);
    }
    return el.isContentEditable && el.textContent === text;
  }

  // Whether `el`, on a page the person lent, is a field the agent may not fill: a password, or
  // one whose autocomplete names a payment card's part (`cc-number`, `cc-csc` and the rest).
  function secretField(el) {
    if (el.localName === "input" && String(el.type).toLowerCase() === "password") return true;
    const tokens = String(el.getAttribute("autocomplete") || "").toLowerCase().split(/\s+/);
    return tokens.some((token) => token.startsWith("cc-"));
  }

  // The element `node` is, or, for text a tree named, the element it is in; none for a node of
  // another document than this world's, as each frame's nodes are acted on in its own world.
  function element(node) {
    if (node instanceof Node && node.ownerDocument !== document) return null;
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

  // Why `text` cannot go in the field `el`, or "" if it can: with `guarded`, a password field
  // or a payment card's is never one.
  function unfillable(el, text, guarded) {
    if (!(el instanceof Node) || !el.isConnected || el.ownerDocument !== document) return "gone";
    if (!(el instanceof Element)) return "notField";
    if (FRAMES.has(el.localName)) return "frame";
    if (guarded === true && secretField(el)) return "guarded";
    const tag = el.localName;
    if (tag === "input" || tag === "textarea") {
      const typed = !(tag === "input" && NOT_TYPED.has(el.type));
      return typed && !el.disabled && !el.readOnly ? "" : "notField";
    }
    if (tag === "select") {
      if (el.disabled) return "notField";
      return [...el.options].some((o) => o.value === text || o.label === text) ? "" : "noOption";
    }
    return el.isContentEditable ? "" : "notField";
  }

  // Puts `text` in the field `el`, which `unfillable` let, as a value set and its `input` and
  // `change` told.
  function put(el, text) {
    const tag = el.localName;
    if (tag === "input" || tag === "textarea") {
      el.focus({ preventScroll: false });
      const proto = tag === "input" ? HTMLInputElement.prototype : HTMLTextAreaElement.prototype;
      Object.getOwnPropertyDescriptor(proto, "value").set.call(el, text);
    } else if (tag === "select") {
      el.selectedIndex = [...el.options].findIndex((o) => o.value === text || o.label === text);
    } else {
      el.focus({ preventScroll: false });
      el.textContent = text;
    }
    el.dispatchEvent(new InputEvent("input", { bubbles: true, inputType: "insertText", data: text }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  // Puts `text` in the field `el`; with `guarded`, never in a password field or a payment
  // card's.
  function fill(el, text, guarded, nonce) {
    text = String(text).slice(0, MOST_TEXT);
    const why = unfillable(el, text, guarded);
    if (why) return { nonce, [why]: true };
    watchStart(el, true);
    put(el, text);
    return { nonce, filled: true, origin: origin() };
  }

  // Puts `texts[i]` in the field `first`, then each of `others` in order, only if every one can
  // take its text; then clicks the element after the fields, if `click`, or sends the last
  // field's form, if `enter`. Answers each field that cannot, `failed` as `[index, why]`, the
  // element to click at the index past the fields, and fills none.
  function fillAll(first, texts, guarded, click, enter, nonce, ...others) {
    const els = [first, ...others];
    const count = Array.isArray(texts) ? Math.min(texts.length, MOST_FIELDS) : 0;
    if (count === 0 || els.length !== count + (click === true ? 1 : 0)) return { nonce, failed: [] };
    const fields = els.slice(0, count).map((el, i) => [el, String(texts[i]).slice(0, MOST_TEXT)]);
    const failed = [];
    fields.forEach(([el, text], i) => {
      const why = unfillable(el, text, guarded);
      if (why) failed.push([i, why]);
    });
    let target = null;
    if (click === true) {
      target = element(els[count]);
      if (target instanceof Element && FRAMES.has(target.localName)) failed.push([count, "frame"]);
      else {
        const at = place(target);
        const why = at.gone ? "gone" : at.hidden ? "hidden" : at.covered ? "covered" : "";
        if (why) failed.push([count, why]);
      }
    }
    if (failed.length) return { nonce, failed };
    watchStart(null, true);
    for (const [el, text] of fields) put(el, text);
    filled = fields;
    if (target) {
      if (typeof target.focus === "function") target.focus({ preventScroll: true });
      target.click();
      return { nonce, filled: count, clicked: true, origin: origin() };
    }
    if (enter === true) {
      const sent = submit(fields[count - 1][0], nonce);
      return { ...sent, filled: count, origin: origin() };
    }
    return { nonce, filled: count, origin: origin() };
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

  // Moves the document to the fragment `hash`, only while its address without one is `base`: so
  // it never loads anything, whatever the page did meanwhile.
  function fragment(base, hash, nonce) {
    if (location.href.split("#", 1)[0] !== base) return { nonce, elsewhere: true };
    watchStart(null, true);
    location.hash = hash;
    return { nonce, moved: true, origin: origin() };
  }

  // The addresses of the frames that show, the largest first.
  function frames(nonce) {
    const shown = [...document.querySelectorAll("iframe, frame")].slice(0, 200).map((el) => {
      const box = el.getBoundingClientRect();
      return [box.width * box.height, String(el.src || "")];
    });
    const largest = shown.filter(([size, src]) => size > 1 && src && src.length <= 2048);
    largest.sort(([a], [b]) => b - a);
    return { nonce, frames: largest.slice(0, 16).map(([, src]) => src) };
  }

  function viewport(nonce) {
    return { nonce, width: window.innerWidth, height: window.innerHeight, ratio: window.devicePixelRatio };
  }

  return { click, fill, fillAll, submit, scroll, scrollPage, fragment, frames, viewport, settle };
})())
