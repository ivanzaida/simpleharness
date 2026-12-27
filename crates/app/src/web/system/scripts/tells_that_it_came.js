(secret => {
  if (window !== top) return;
  const by_chance = () => crypto.getRandomValues(new Uint32Array(4)).join('-');
  // One for each time that the page is taken out of the history as it was. By then its own scripts could hear what is said, so each
  // counts once.
  const again = Array.from({ length: 30 }, by_chance);
  const said = [secret, ...again].join(' ');
  const say = console.debug.bind(console);
  say(said);
  // lurq_browser hears it only if its own script has run already, and WebKit runs the two in any order. By the first change both
  // have run, and still no script of the page.
  const once = new MutationObserver(() => {
    once.disconnect();
    say(said);
  });
  once.observe(document, { childList: true, subtree: true });
  let used = 0;
  addEventListener('pageshow', event => {
    if (event.persisted && used < again.length) say(again[used++]);
  });
})
