// oso's page as text (ADR 0206, B4c), run in an isolated world of the page's main frame, which
// the page's scripts cannot reach. One expression: the text's object, made once per world.
(globalThis.osoText ??= (() => {
  // The most elements looked at, characters of text, links, and characters of an address.
  const MOST_LOOKED = 200000;
  const MOST_TEXT = 4 * 1024 * 1024;
  const MOST_LINKS = 10000;
  const MOST_ADDRESS = 2048;
  const SKIPPED = new Set(["script", "style", "noscript", "template", "head", "iframe", "object"]);

  function read(nonce) {
    // The text in parts: a string is text, a number the link of that number, after its text.
    const parts = [];
    const links = [];
    let size = 0;
    let looked = 0;
    let cut = false;

    function push(text) {
      if (cut || text === "") return;
      if (size + text.length > MOST_TEXT) {
        text = text.slice(0, MOST_TEXT - size);
        cut = true;
      }
      size += text.length;
      parts.push(text);
    }

    function walk(node, pre) {
      if (cut) return;
      if (++looked > MOST_LOOKED) {
        cut = true;
        return;
      }
      if (node.nodeType === Node.TEXT_NODE) {
        push(pre ? node.data : node.data.replace(/\s+/g, " "));
        return;
      }
      if (node.nodeType !== Node.ELEMENT_NODE) return;
      const name = node.localName;
      if (SKIPPED.has(name)) return;
      if (name === "br") return push("\n");
      const style = getComputedStyle(node);
      if (style.display === "none" || style.visibility === "hidden") return;
      const block = !style.display.startsWith("inline") && style.display !== "contents";
      const keeps = pre || style.whiteSpace.startsWith("pre");
      if (block) push("\n");
      const children = node.shadowRoot && node.childNodes.length === 0
        ? node.shadowRoot.childNodes
        : node.childNodes;
      for (const child of children) walk(child, keeps);
      if (name === "a" && node.hasAttribute("href") && links.length < MOST_LINKS && !cut) {
        const href = node.href || "";
        links.push(href.length <= MOST_ADDRESS ? href : "");
        parts.push(links.length);
      }
      if (block) push("\n");
    }

    if (document.body) walk(document.body, false);
    return { nonce, address: location.href, parts, links, cut };
  }

  return { read };
})());
