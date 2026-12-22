// Waits until nothing in the page has changed for a while. A clock or an advertisement never stops, so not for long.
new Promise((done) => {
  const began = performance.now();
  let last = began;
  const watch = new MutationObserver(() => (last = performance.now()));
  watch.observe(document, { childList: true, subtree: true, characterData: true });
  const look = setInterval(() => {
    const now = performance.now();
    if (now - last < 400 && now - began < 3_000) return;
    clearInterval(look);
    watch.disconnect();
    done(true);
  }, 50);
})
