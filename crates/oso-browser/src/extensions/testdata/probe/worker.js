// oso's dev-only probe (ADR 0206, B5b): what the service worker may read, and an offscreen
// document's, told back to the page that asks.
async function readFile() {
  try {
    const answer = await fetch('file:///etc/hosts');
    return 'read ' + (await answer.text()).length;
  } catch (e) {
    return 'refused';
  }
}

async function offscreenRead() {
  try {
    await chrome.offscreen.createDocument({
      url: 'offscreen.html',
      reasons: ['DOM_PARSER'],
      justification: 'oso probe',
    });
  } catch (e) {
    return 'no document';
  }
  return await chrome.runtime.sendMessage({ to: 'offscreen' });
}

chrome.runtime.onMessage.addListener((message, _, answer) => {
  if (message.to !== 'worker') return false;
  (async () => answer({ worker: await readFile(), offscreen: await offscreenRead() }))();
  return true;
});
