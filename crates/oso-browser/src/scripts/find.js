// oso's find in a page (ADR 0206, "Find in a page"), run in an isolated world of the page's
// main frame, which the page's scripts cannot reach. One expression: the find's object, made
// once per world. The matches are marked by boxes drawn in a closed shadow root over the page,
// as the link hints' labels are, not by CSS.highlights, whose ranges a page's scripts could read.
// A page's frames each have a find of their own (ADR 0313, "Find in frames"): oso tags the element
// of each child frame it searches, and this frame's text keeps a slot where each tagged one is,
// so that oso puts that frame's matches there.
(globalThis.osoFind ??= (() => {
  // The most characters of text and text nodes read, nodes looked at, matches kept, and boxes
  // drawn.
  const MOST_CHARS = 2 * 1024 * 1024;
  const MOST_NODES = 200000;
  const MOST_VISITED = 1000000;
  const MOST_MATCHES = 10000;
  const MOST_BOXES = 1000;
  // The most strings looked for, and characters in them all.
  const MOST_STRINGS = 2048;
  const MOST_STRING_CHARS = 128 * 1024;
  // How long one call may match, in milliseconds, the text a regexp of up to 16 strings runs
  // over at a time (less for more), and how many matches are found between looks at the time.
  const BUDGET = 50;
  const WINDOW = 16 * 1024;
  const LOOK_EVERY = 256;
  // How often the text is read again while the page changes, and the boxes drawn again for a
  // change, in milliseconds; a scroll draws them at the next frame.
  const REREAD = 500;
  const REDRAW = 100;
  // What is never searched: what does not show as text, and what a person types in.
  const SKIPPED = new Set([
    "script", "style", "noscript", "template", "textarea", "select", "iframe", "frame",
    "object", "embed", "svg", "math", "head", "title",
  ]);
  // Elements whose start or end breaks the text, so that no match runs across them.
  const BREAKS = new Set([
    "address", "article", "aside", "blockquote", "br", "dd", "details", "dialog", "div", "dl",
    "dt", "fieldset", "figcaption", "figure", "footer", "form", "h1", "h2", "h3", "h4", "h5",
    "h6", "header", "hr", "li", "main", "nav", "ol", "p", "pre", "section", "summary", "table",
    "tbody", "td", "tfoot", "th", "thead", "tr", "ul", "button", "option", "img",
  ]);
  // The most frames' elements tagged, and slots kept.
  const MOST_SLOTS = 16;
  const MATCH = "rgba(255, 235, 0, 0.45)";
  const CURRENT = "rgba(255, 140, 0, 0.6)";

  let nonce = "";
  // The text read, `\n` between parts no match runs across, and where each node starts in it.
  let text = "";
  let nodes = [];
  let starts = [];
  let cut = false;
  // oso's key of each child frame's element it tagged, and where each tagged one is in `text`.
  let tags = new WeakMap();
  const owners = new Map();
  let slots = [];
  let stale = true;
  let observer = null;
  // The strings looked for, as a regexp, and what it matched: [start, end) in `text`.
  let sought = null;
  let matches = [];
  let current = -1;
  let more = false;
  let backward = false;
  // Where the find began, as an offset in `text`: the first text at or below the top of the
  // view, or backward, the end of the last above its bottom; -1 until the first call reads it.
  let origin = -1;
  // Where the page and what scrolled in it were when the find began.
  let scrolled = new Map();
  let pageScroll = null;
  let host = null;
  let root = null;
  let queued = false;
  let redrawTimer = 0;
  let readAt = -Infinity;
  // What the view showed after the last call, which oso's snapshot under its prompt follows.
  let shown = "";

  function read() {
    text = "";
    nodes = [];
    starts = [];
    slots = [];
    cut = false;
    readAt = performance.now();
    const parts = [];
    let length = 0;
    let visited = 0;
    let breakNext = false;
    const push = (s) => {
      parts.push(s);
      length += s.length;
    };
    // An explicit stack, no recursion: a node, or `null` for the end of a breaking element.
    const stack = [document.body || document.documentElement];
    while (stack.length > 0) {
      if (length >= MOST_CHARS || nodes.length >= MOST_NODES || ++visited > MOST_VISITED) {
        cut = true;
        break;
      }
      const node = stack.pop();
      if (node === null) {
        breakNext = true;
        continue;
      }
      if (node.nodeType === Node.TEXT_NODE) {
        const value = node.data;
        if (value.length === 0) continue;
        if (breakNext && length > 0) push("\n");
        breakNext = false;
        nodes.push(node);
        starts.push(length);
        push(value.length > MOST_CHARS - length ? value.slice(0, MOST_CHARS - length) : value);
        continue;
      }
      if (node.nodeType !== Node.ELEMENT_NODE && node.nodeType !== Node.DOCUMENT_FRAGMENT_NODE) {
        continue;
      }
      if (node === host) continue;
      // A child frame oso searches: its matches go here, and no match runs across it.
      const key = tags.get(node);
      if (key !== undefined) {
        if (slots.length < MOST_SLOTS) slots.push([key, length]);
        breakNext = true;
        continue;
      }
      const name = node.localName;
      if (name && SKIPPED.has(name)) continue;
      const breaks = !name || BREAKS.has(name);
      if (breaks) {
        breakNext = true;
        stack.push(null);
      }
      for (let child = node.lastChild; child; child = child.previousSibling) stack.push(child);
      // An open shadow root's text, apart from the light children's: no match runs across.
      if (node.shadowRoot) {
        stack.push(null);
        stack.push(node.shadowRoot);
      }
    }
    text = parts.join("");
    stale = false;
  }

  function watch() {
    if (observer) return;
    // A change only marks the text to read again, and draws the boxes again a little later.
    observer = new MutationObserver(() => {
      stale = true;
      if (redrawTimer || !host) return;
      redrawTimer = setTimeout(() => {
        redrawTimer = 0;
        queue();
      }, REDRAW);
    });
    observer.observe(document, { childList: true, subtree: true, characterData: true });
    addEventListener("scroll", queue, { capture: true, passive: true });
    addEventListener("resize", queue, { passive: true });
  }

  function unwatch() {
    observer?.disconnect();
    observer = null;
    clearTimeout(redrawTimer);
    redrawTimer = 0;
    removeEventListener("scroll", queue, { capture: true });
    removeEventListener("resize", queue);
  }

  // The index of the last node that starts at or before `offset`.
  function nodeAt(offset) {
    let low = 0;
    let high = starts.length - 1;
    while (low < high) {
      const mid = (low + high + 1) >> 1;
      if (starts[mid] <= offset) low = mid;
      else high = mid - 1;
    }
    return low;
  }

  // The range of the match [start, end), or null if its nodes left the page.
  function range([start, end]) {
    const first = nodeAt(start);
    const last = nodeAt(Math.max(start, end - 1));
    const a = nodes[first];
    const b = nodes[last];
    if (!a?.isConnected || !b?.isConnected) return null;
    const r = document.createRange();
    try {
      r.setStart(a, Math.min(start - starts[first], a.length));
      r.setEnd(b, Math.min(end - starts[last], b.length));
    } catch {
      return null;
    }
    return r;
  }

  function regexp(strings, ignoreCase) {
    const kept = [];
    let chars = 0;
    let dropped = false;
    for (const s of strings) {
      if (typeof s !== "string" || s.length === 0 || /[\n\0]/.test(s)) continue;
      if (kept.length >= MOST_STRINGS || chars + s.length > MOST_STRING_CHARS) {
        dropped = true;
        break;
      }
      kept.push(s);
      chars += s.length;
    }
    if (kept.length === 0) return null;
    // The longest first, so that the longest of those that start at a place is taken.
    kept.sort((a, b) => b.length - a.length);
    const longest = kept[0].length;
    const escaped = kept.map((s) => s.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&"));
    // The more strings, the less text a run of the regexp goes over, so that the budget,
    // looked at between runs, holds.
    const size = Math.max(1024, Math.floor((WINDOW * 16) / Math.max(16, kept.length)));
    try {
      const re = new RegExp(escaped.join("|"), ignoreCase ? "giu" : "gu");
      return { re, longest, size, dropped };
    } catch {
      return null;
    }
  }

  const visible = new Map();
  function shows(offset) {
    const el = nodes[nodeAt(offset)]?.parentElement;
    if (!el) return false;
    let seen = visible.get(el);
    if (seen === undefined) {
      seen = el.checkVisibility ? el.checkVisibility({ visibilityProperty: true }) : true;
      visible.set(el, seen);
    }
    return seen;
  }

  // Matches `sought` over the text, a window at a time, within the budget.
  function match() {
    matches = [];
    more = cut || Boolean(sought?.dropped);
    visible.clear();
    if (!sought) return;
    const { re, longest, size } = sought;
    const began = performance.now();
    let lastEnd = 0;
    for (let at = 0; at < text.length; at += size) {
      if (performance.now() - began > BUDGET) {
        more = true;
        return;
      }
      const piece = text.slice(at, Math.min(text.length, at + size + longest - 1));
      re.lastIndex = 0;
      let found;
      let looked = 0;
      while ((found = re.exec(piece)) !== null) {
        if (++looked % LOOK_EVERY === 0 && performance.now() - began > BUDGET) {
          more = true;
          return;
        }
        if (found[0].length === 0) {
          re.lastIndex++;
          continue;
        }
        if (found.index >= size) break;
        const start = at + found.index;
        const end = start + found[0].length;
        if (start < lastEnd || !shows(start)) continue;
        if (matches.length >= MOST_MATCHES) {
          more = true;
          return;
        }
        matches.push([start, end]);
        lastEnd = end;
      }
    }
  }

  function rectOf(i) {
    const r = range(matches[i]);
    return r ? r.getBoundingClientRect() : null;
  }

  // The first match whose box ends below the top of the view, -1 if none does: matches mostly
  // go down the page in the text's order.
  function nearView() {
    let low = 0;
    let high = matches.length - 1;
    let found = -1;
    while (low <= high) {
      const mid = (low + high) >> 1;
      const r = rectOf(mid);
      if (r && r.bottom > 0) {
        found = mid;
        high = mid - 1;
      } else {
        low = mid + 1;
      }
    }
    return found;
  }

  // Where the find begins, from the view: the text nodes mostly go down the page in order.
  function viewOrigin(up) {
    const r = document.createRange();
    // The box of the node, or of the next of the few after it that has one: a node of spaces
    // between elements, or one hidden, has none.
    const box = (i) => {
      for (let j = i; j < nodes.length && j < i + 64; j++) {
        try {
          r.selectNodeContents(nodes[j]);
        } catch {
          continue;
        }
        const rect = r.getBoundingClientRect();
        if (rect.width > 0 || rect.height > 0) return rect;
      }
      return null;
    };
    let low = 0;
    let high = nodes.length - 1;
    let found = -1;
    while (low <= high) {
      const mid = (low + high) >> 1;
      const rect = box(mid);
      const ok = rect !== null && (up ? rect.top < innerHeight : rect.bottom > 0);
      if (ok) found = mid;
      // Forward, the first that is; backward, the last.
      if (ok === up) low = mid + 1;
      else high = mid - 1;
    }
    if (found < 0) return up ? text.length : 0;
    return up ? starts[found] + nodes[found].length : starts[found];
  }

  // The current match after a search: from where the find began, as isearch searches from
  // where it began, round the end if none is that way.
  function choose() {
    current = -1;
    if (matches.length === 0) return;
    if (backward) {
      current = matches.length - 1;
      while (current >= 0 && matches[current][0] >= origin) current--;
      if (current < 0) current = matches.length - 1;
    } else {
      current = matches.findIndex(([start]) => start >= origin);
      if (current < 0) current = 0;
    }
  }

  // Remembers where `el` and the elements around it that scroll are, before a scroll moves them.
  function remember(el) {
    for (let at = el; at; ) {
      if (at.nodeType === Node.ELEMENT_NODE) {
        const scrolls = at.scrollHeight > at.clientHeight || at.scrollWidth > at.clientWidth;
        if (scrolls && !scrolled.has(at)) scrolled.set(at, [at.scrollLeft, at.scrollTop]);
        at = at.parentNode;
      } else if (at.nodeType === Node.DOCUMENT_FRAGMENT_NODE) {
        at = at.host;
      } else {
        at = at.parentNode;
      }
    }
  }

  function reveal() {
    if (current < 0) return;
    const r = range(matches[current]);
    if (!r) return;
    const inView = (box) => box.bottom > 0 && box.top < innerHeight && box.right > 0 &&
      box.left < innerWidth;
    let box = r.getBoundingClientRect();
    if (inView(box)) return;
    const el = r.startContainer.parentElement;
    if (!el) return;
    remember(el);
    el.scrollIntoView({ block: "center", inline: "nearest" });
    box = r.getBoundingClientRect();
    if (!inView(box)) scrollBy(0, box.top - innerHeight / 2);
  }

  function queue() {
    if (queued || !host) return;
    queued = true;
    requestAnimationFrame(() => {
      queued = false;
      draw();
    });
  }

  // Draws the boxes of the matches in view: their places are all read first, then the boxes
  // made at once, so the page lays out once. Gives what the view shows, as a short string.
  function draw() {
    if (!root) return "";
    const boxes = [];
    const first = matches.length === 0 ? -1 : nearView();
    for (let i = Math.max(first, 0); first >= 0 && i < matches.length; i++) {
      if (boxes.length >= MOST_BOXES) break;
      const r = range(matches[i]);
      if (!r) continue;
      const rects = r.getClientRects();
      if (rects.length > 0 && rects[0].top >= innerHeight) break;
      for (const box of rects) {
        if (box.width < 1 || box.height < 1 || box.bottom <= 0 || box.top >= innerHeight) continue;
        boxes.push([box.left, box.top, box.width, box.height, i === current]);
      }
    }
    // The marks are in a box the page cannot reach, which clips them and takes no pointer: the
    // page's scripts may restyle oso's element, but cannot learn where the marks are from it.
    const made = document.createElement("div");
    made.style.cssText =
      "position:fixed;left:0;top:0;width:100vw;height:100vh;overflow:hidden;contain:strict;" +
      "pointer-events:none;margin:0;padding:0;border:0";
    let sum = 0;
    for (const [left, top, width, height, isCurrent] of boxes) {
      const mark = document.createElement("div");
      mark.style.cssText =
        `position:absolute;left:${left - 1}px;top:${top}px;width:${width + 2}px;` +
        `height:${height}px;background:${isCurrent ? CURRENT : MATCH};` +
        "border-radius:2px;opacity:1;visibility:visible;pointer-events:none";
      made.appendChild(mark);
      sum = (sum * 31 + Math.round(left) * 7 + Math.round(top) + (isCurrent ? 1 : 0)) % 1000000007;
    }
    root.replaceChildren(made);
    return `${boxes.length}:${sum}`;
  }

  function begin(word) {
    end(false);
    nonce = word;
    tags = new WeakMap();
    owners.clear();
    origin = -1;
    scrolled = new Map();
    pageScroll = [scrollX, scrollY];
    host = document.createElement("div");
    host.style.cssText =
      "all:initial !important;position:fixed !important;left:0 !important;top:0 !important;" +
      "width:0 !important;height:0 !important;z-index:2147483646 !important;" +
      "pointer-events:none !important;display:block !important;transform:none !important;" +
      "opacity:1 !important;visibility:visible !important";
    root = host.attachShadow({ mode: "closed" });
    document.documentElement.appendChild(host);
    stale = true;
    watch();
  }

  // How many matches start before `offset`.
  function before(offset) {
    let low = 0;
    let high = matches.length;
    while (low < high) {
      const mid = (low + high) >> 1;
      if (matches[mid][0] < offset) low = mid + 1;
      else high = mid;
    }
    return low;
  }

  // The answer of a call, `changed` when the view shows other boxes than after the last; with
  // each tagged frame's slot: its key, how many matches come before it, and whether it is at
  // or after where the find began.
  function answer(view, chosen = current) {
    const changed = view !== shown;
    shown = view;
    const at = slots.map(([key, offset]) => [key, before(offset), offset >= origin]);
    const box = current >= 0 ? rectOf(current) : null;
    return {
      nonce, count: matches.length, current: current + 1, chosen: chosen + 1, more, changed,
      slots: at, top: box ? box.top : null,
    };
  }

  // Whether the text is to be read again: it changed, and was not read just now, so a page
  // that changes all the time is read at most every REREAD.
  const due = () => stale && performance.now() - readAt >= REREAD;

  // With `pick`, the match chosen is current and scrolled to; without, none is current, and
  // oso, which searches the page's frames too, makes one current with `at`.
  function set(strings, ignoreCase, back, word, pick = true) {
    if (word !== nonce || !host?.isConnected) begin(word);
    backward = back;
    sought = Array.isArray(strings) ? regexp(strings, ignoreCase) : null;
    if (origin < 0 || due()) read();
    if (origin < 0) origin = viewOrigin(backward);
    match();
    choose();
    // Across frames oso goes round the ends itself: the chosen match is only one that way.
    const ahead = backward ? current >= 0 && matches[current][0] < origin
      : current >= 0 && matches[current][0] >= origin;
    const chosen = pick || ahead ? current : -1;
    if (pick) reveal();
    else current = -1;
    return answer(draw(), chosen);
  }

  // The page changed since its text was read: it is read again, the current match kept by
  // its place. A change only redraws the boxes; the text is read again on the next call.
  function again() {
    if (!due() || !sought) return;
    const at = current >= 0 ? matches[current][0] : Math.max(origin, 0);
    read();
    match();
    current = matches.length === 0 ? -1 : matches.findIndex(([start]) => start >= at);
    if (matches.length > 0 && current < 0) current = 0;
  }

  function step(back, word) {
    if (word !== nonce) return answer(shown);
    again();
    if (matches.length === 0) return answer(draw());
    current = (current + (back ? matches.length - 1 : 1)) % matches.length;
    reveal();
    return answer(draw());
  }

  function end(keep) {
    const r = keep && current >= 0 ? range(matches[current]) : null;
    unwatch();
    host?.remove();
    host = null;
    root = null;
    // A match in what the page lets the person edit is not selected, as that would put the
    // keys typed next into it.
    const editable = (node) => {
      const el = node?.nodeType === Node.ELEMENT_NODE ? node : node?.parentElement;
      return Boolean(el?.isContentEditable);
    };
    if (r && !editable(r.startContainer) && !editable(r.endContainer)) {
      const selection = getSelection();
      selection?.removeAllRanges();
      selection?.addRange(r);
    } else if (!keep && pageScroll) {
      for (const [el, [left, top]] of scrolled) {
        if (el.isConnected) {
          el.scrollLeft = left;
          el.scrollTop = top;
        }
      }
      scrollTo(pageScroll[0], pageScroll[1]);
    }
    scrolled = new Map();
    pageScroll = null;
    shown = "";
    sought = null;
    matches = [];
    current = -1;
    nodes = [];
    starts = [];
    text = "";
    stale = true;
    return {};
  }

  // Makes the match `index`, from 1, current and scrolls to it; 0 makes none current.
  function at(index, word) {
    if (word !== nonce) return answer(shown);
    again();
    current = Number.isInteger(index) && index >= 1 && index <= matches.length ? index - 1 : -1;
    reveal();
    return answer(draw());
  }

  // Tags `el`, a child frame's element, with oso's `key`, for its slot.
  function tag(el, key, word) {
    if (word !== nonce || !host?.isConnected) begin(word);
    if (!(el instanceof Element) || !Number.isInteger(key)) return { nonce };
    if (!owners.has(key) && owners.size >= MOST_SLOTS) return { nonce };
    tags.set(el, key);
    owners.set(key, new WeakRef(el));
    stale = true;
    return { nonce, tagged: true };
  }

  // Scrolls this frame so that the point `y` CSS pixels below the top of the child frame
  // tagged `key` shows, its current match's top there, as `reveal` scrolls to a match; `end`
  // scrolls it back. Answers with where that point is now in this frame's view, `top`, for the
  // frame above.
  function show(key, y, word) {
    if (word !== nonce) return answer(shown);
    const el = owners.get(key)?.deref();
    let top = null;
    if (el?.isConnected && Number.isFinite(y)) {
      let point = el.getBoundingClientRect().top + el.clientTop + y;
      if (point < 0 || point >= innerHeight) {
        remember(el);
        scrollBy(0, point - innerHeight / 2);
        point = el.getBoundingClientRect().top + el.clientTop + y;
      }
      top = point;
    }
    return { ...answer(draw()), top };
  }

  return { set, step, at, tag, show, end };
})());
