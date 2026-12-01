// oso's dev-only probe: whether an offscreen document, which has no browser of oso's, reads a
// file: address.
chrome.runtime.onMessage.addListener((message, _, answer) => {
  if (message.to !== 'offscreen') return false;
  const request = new XMLHttpRequest();
  try {
    request.open('GET', 'file:///etc/hosts', false);
    request.send();
    answer('read ' + request.responseText.length);
  } catch (e) {
    answer('refused');
  }
  return false;
});
