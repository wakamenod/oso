// oso's script for jejeje's submit (ADR 0227), on an AtCoder task's submit page. `languages`
// runs in an isolated world of oso's and reads the languages the form offers; `fill` runs in
// the page's main world, where the page's own code editor is, and puts a language and the code
// in the form. Neither clicks, sends the form or touches its submit button: the person does.
// One expression, made anew at each call and kept nowhere, so that the main world gets no name
// of oso's. Every answer carries the word oso gave the call. The code and the language come as
// arguments, never in this text.
(() => {
  // Strict, so that no function of the page's, called from here, reaches these arguments.
  "use strict";
  // The most languages read, and the most characters of a language's label or value.
  const MOST_LANGUAGES = 500;
  const MOST_LABEL = 200;
  // The most UTF-16 units of code put in: AtCoder takes 512 KiB, never fewer units than bytes.
  const MOST_CODE = 512 * 1024;

  // Whether `doc` is the document of `origin`'s page at `path`, as its location, which a page
  // cannot redefine, says.
  function at(doc, origin, path) {
    const where = doc.location;
    return !!where && where.origin === origin && where.pathname === path;
  }

  // Whether `el` shows, as far as the page's style goes.
  function shown(el) {
    if (typeof el.checkVisibility === "function") return el.checkVisibility();
    return el.getClientRects().length > 0;
  }

  // The language select of the task the form shows: AtCoder keeps one for each task under
  // `#select-lang`, the others hidden.
  function languageSelect(doc) {
    let all = [...doc.querySelectorAll("#select-lang select")];
    if (all.length === 0) all = [...doc.querySelectorAll('select[name="data.LanguageId"]')];
    const enabled = all.filter((select) => !select.disabled);
    return enabled.find(shown) || enabled[0] || null;
  }

  // Tells the page that `el`'s value changed, as a person's choice would: `input` and
  // `change`, which bubble, so that the page's own handlers (its select boxes, its editor's
  // mode) follow. Synthetic events, with no user activation.
  function tell(el) {
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  // The languages the form offers, as `[value, label]`: an option with no value, as a
  // placeholder is, and a disabled one, are left out.
  function languages(origin, path, nonce) {
    if (!at(document, origin, path)) return { nonce, wrongPage: true };
    const select = languageSelect(document);
    if (!select) return { nonce, noForm: true };
    const found = [];
    let cut = false;
    for (const option of select.options) {
      if (option.disabled || option.value === "") continue;
      if (found.length >= MOST_LANGUAGES) {
        cut = true;
        break;
      }
      const value = String(option.value);
      const label = String(option.label || option.textContent || "").trim();
      if (value.length > MOST_LABEL || label === "") continue;
      found.push([value, label.slice(0, MOST_LABEL)]);
    }
    return { nonce, languages: found, cut };
  }

  // Puts the task `task`, the language of value `language` and `code` in the form of `doc`,
  // the page's document, and brings the code into view. The code goes in the page's editor
  // (Ace, which keeps itself as its element's `env.editor`) and in the form's own text area,
  // which the form sends. Where the document is comes first, from its location, which no code
  // of a page's can redefine, before anything a page could have replaced is called.
  function fill(doc, origin, path, task, language, code, nonce) {
    if (!at(doc, origin, path)) return { nonce, wrongPage: true };
    if (typeof code !== "string" || code.length > MOST_CODE) return { nonce, tooLong: true };
    const tasks = doc.querySelector('select[name="data.TaskScreenName"]');
    if (tasks && !tasks.disabled && task && tasks.value !== task
        && [...tasks.options].some((option) => option.value === task)) {
      tasks.value = task;
      tell(tasks);
    }
    const select = languageSelect(doc);
    const box = doc.getElementById("editor");
    const editor = box && box.env && box.env.editor;
    const plain = doc.querySelector('textarea[name="sourceCode"]');
    if (!select && !editor && !(plain instanceof HTMLTextAreaElement)) return { nonce, noForm: true };
    let picked = false;
    if (select && [...select.options].some((option) => option.value === language && !option.disabled)) {
      select.value = language;
      tell(select);
      picked = true;
    }
    let filled = false;
    if (editor && typeof editor.setValue === "function") {
      editor.setValue(code, -1);
      filled = true;
    }
    if (plain instanceof HTMLTextAreaElement && !plain.disabled) {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value").set.call(plain, code);
      tell(plain);
      filled = true;
    }
    if (!filled) return { nonce, noEditor: true, language: picked };
    const seen = box && shown(box) ? box : plain;
    if (seen && shown(seen)) seen.scrollIntoView({ block: "center", behavior: "instant" });
    return { nonce, filled: true, language: picked };
  }

  return { languages, fill };
})()
