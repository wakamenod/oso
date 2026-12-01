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

// Whether Chromium finds the probe's native messaging host, `com.oso.probe`, which a check puts
// in the profile's `NativeMessagingHosts/` by hand: "Native host has exited." means it was found
// and started, "Specified native messaging host not found." that it was not.
function nativeHost() {
  return new Promise((done) => {
    chrome.runtime.sendNativeMessage('com.oso.probe', { ping: 1 }, () => {
      const error = chrome.runtime.lastError;
      done(error ? error.message : 'answered');
    });
  });
}

async function probe() {
  results.native = await nativeHost();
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
