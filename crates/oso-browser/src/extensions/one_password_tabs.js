// oso's own, loaded before 1Password's service worker (ADR 0206, "1Password's tabs").
// CEF's Alloy style has no tabs: chrome.tabs.query finds none, so 1Password tells no open page
// that it was unlocked. This answers, and only when Chromium finds none, the two queries it
// tells pages by: {} with every page that has messaged the worker, {active: true} with those in
// sight. A page left out as out of sight is caught up once, when it next messages the worker, by
// 1Password's own tabs.onActivated listener, which Alloy never calls. Every other query stays
// Chromium's. It reads and logs no address or content, and keeps only tab IDs, for the browser's
// session, as the worker stops and starts within it.
const KEY = "oso-tabs";
const query = chrome.tabs.query.bind(chrome.tabs);
const ids = new Set();
const leftOut = new Set();
let activated;

const kept = chrome.storage.session.get(KEY).then(
  ({ [KEY]: stored }) => {
    stored?.ids.forEach((id) => ids.add(id));
    stored?.leftOut.forEach((id) => leftOut.add(id));
  },
  () => {},
);
const keep = () =>
  chrome.storage.session.set({ [KEY]: { ids: [...ids], leftOut: [...leftOut] } }).catch(() => {});

// The first listener is the worker's own; one added later only watches for a moment.
const add = chrome.tabs.onActivated.addListener.bind(chrome.tabs.onActivated);
chrome.tabs.onActivated.addListener = (listener) => {
  activated ??= listener;
  add(listener);
};

chrome.runtime.onMessage.addListener((_, sender) => {
  const id = sender.tab?.id;
  if (!(id > 0)) return;
  kept.then(() => {
    const isNew = !ids.has(id);
    ids.add(id);
    const wasLeftOut = leftOut.delete(id);
    if (isNew || wasLeftOut) keep();
    if (wasLeftOut) activated?.({ tabId: id, windowId: -1 });
  });
});

// Alloy calls every tab active, so the page is asked; one that does not answer is not in sight.
const inSight = (tabId) =>
  Promise.race([
    chrome.scripting
      .executeScript({ target: { tabId }, injectImmediately: true, func: () => document.visibilityState })
      .then(([answer]) => answer?.result === "visible", () => false),
    new Promise((resolve) => setTimeout(resolve, 500, false)),
  ]);

const known = async (activeOnly) => {
  await kept;
  const found = await Promise.all(
    [...ids].map(async (id) => {
      // A page that closed has no tab; its ID stays for the session, and is passed over.
      const tab = await chrome.tabs.get(id).catch(() => null);
      if (!tab || !activeOnly) return tab;
      if (await inSight(id)) return tab;
      leftOut.add(id);
      return null;
    }),
  );
  if (activeOnly) await keep();
  return found.filter(Boolean);
};

chrome.tabs.query = (asked, callback) => {
  const names = Object.keys(asked ?? {});
  const active = names.length === 1 && asked.active === true;
  const answer = query(asked).then((tabs) =>
    tabs.length === 0 && (names.length === 0 || active) ? known(active) : tabs,
  );
  if (!callback) return answer;
  answer.then(callback);
};
