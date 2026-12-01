// oso's dev-only probe (ADR 0206, B5b): opened as a page, it tries what an extension may do
// outside oso's pages, and writes what came of each into its title. Opened with `#child`, it
// only says so, for a page buffer an extension's tab became.
const results = {};

function tell() {
  document.title = JSON.stringify(results);
  document.getElementById('out').textContent = document.title;
}

function readFile() {
  const request = new XMLHttpRequest();
  try {
    request.open('GET', 'file:///etc/hosts', false);
    request.send();
    return 'read ' + request.responseText.length;
  } catch (e) {
    return 'refused';
  }
}

async function attempt(name, act) {
  try {
    await act();
    results[name] = 'asked';
  } catch (e) {
    results[name] = 'threw';
  }
  tell();
}

async function probe() {
  results.page = readFile();
  tell();
  const answer = await chrome.runtime.sendMessage({ to: 'worker' });
  results.worker = answer.worker;
  results.offscreen = answer.offscreen;
  tell();
  const own = chrome.runtime.getURL('page.html#child');
  await attempt('tab_own', () => chrome.tabs.create({ url: own }));
  await attempt('tab_web', () => chrome.tabs.create({ url: 'http://127.0.0.1:8765/probe-web.html' }));
  await attempt('tab_file', () => chrome.tabs.create({ url: 'file:///etc/hosts' }));
  await attempt('window', () => chrome.windows.create({ url: own + '-window' }));
  await attempt('options', () => chrome.runtime.openOptionsPage());
}

if (location.hash.startsWith('#child')) {
  document.title = 'oso probe ' + location.hash.slice(1);
} else {
  probe();
}
