// Runs in a world of its own in each document before the first script of the page, which finds nothing of it. It has to be there
// that early: a page can turn a field for a password into a readable one before an agent ever looks at it.
(() => {
  if (globalThis.secrets) return;
  const read = (name) => {
    const { get } = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, name);
    return (field) => get.call(field);
  };
  const [valueOf, typeOf] = [read("value"), read("type")];
  const attribute = (field, name) => Element.prototype.getAttribute.call(field, name) ?? "";
  const isField = (node) => node instanceof HTMLInputElement;
  const isKind = (type, autocomplete) => type.toLowerCase() === "password" || /password|one-time-code/i.test(autocomplete);

  const own = `${performance.timeOrigin}-${Math.random()}`;
  const known = new WeakSet();
  const numbers = new WeakMap();
  const held = new Map();
  const given = new WeakMap();
  const framesWithFocus = new WeakSet();
  const closed = new Set();
  let next = 1;

  const isGiven = (field) => given.has(field) && given.get(field) === valueOf(field);
  const says = (what) => globalThis.simpleharnessHears?.(JSON.stringify(what));
  const tell = (number, value) => says({ holds: { field: `${own}-${number}`, value } });
  const holds = (field) => {
    if (isKind(typeOf(field), attribute(field, "autocomplete"))) known.add(field);
    const value = valueOf(field);
    // What an agent has written there it knows already.
    if (!known.has(field) || !value || isGiven(field)) return;
    if (!numbers.has(field)) numbers.set(field, next++);
    const number = numbers.get(field);
    if (held.get(number) === value) return;
    held.set(number, value);
    tell(number, value);
  };

  const watched = new WeakSet();
  const changes = new MutationObserver((all) => {
    for (const { target, attributeName, oldValue } of all) {
      if (!isField(target)) continue;
      const was = attributeName === "type" ? isKind(oldValue ?? "", "") : isKind("", oldValue ?? "");
      if (was) known.add(target);
      holds(target);
    }
  });
  const watches = (root) => {
    if (!watched.has(root)) {
      watched.add(root);
      changes.observe(root, { subtree: true, attributeFilter: ["type", "autocomplete"], attributeOldValue: true });
    }
    for (const field of root.querySelectorAll("input")) holds(field);
  };
  watches(document);

  const hears = (event) => {
    const path = event.composedPath();
    // What is in the shadow of an element is watched only from here.
    for (const root of path) if (root instanceof ShadowRoot) watches(root);
    if (isField(path[0])) holds(path[0]);
    // Of what is in a closed shadow one learns nothing but that somebody writes there.
    else if (event.type === "input" && !path[0].matches?.("textarea, select") && !path[0].isContentEditable) closed.add(path[0]);
  };
  for (const kind of ["pointerdown", "focusin", "keydown", "input", "change"]) {
    addEventListener(kind, hears, { capture: true, passive: true });
  }
  let draggedAt = -Infinity;
  const isTold = (event) => {
    if (event.type !== "pointermove") return true;
    if (!event.buttons || event.timeStamp - draggedAt < 300) return false;
    draggedAt = event.timeStamp;
    return true;
  };
  for (const kind of ["compositionstart", "compositionupdate", "compositionend", "input", "pointermove", "pointerup"]) {
    const touches = (event) => {
      if (event.isTrusted && isTold(event)) says({ touched: { surely: kind.startsWith("composition") } });
    };
    addEventListener(kind, touches, { capture: true, passive: true });
  }
  addEventListener("blur", () => {
    let front = document.activeElement;
    while (front?.shadowRoot?.activeElement) front = front.shadowRoot.activeElement;
    if (front instanceof HTMLIFrameElement && !front.contentDocument) framesWithFocus.add(front);
  }, { capture: true });

  globalThis.secrets = {
    // Many a page has a second field for the same, and shows the one or the other.
    knows: (field) => {
      holds(field);
      const value = valueOf(field);
      return known.has(field) || (value !== "" && [...held.values()].includes(value));
    },
    isGiven,
    gives: (field, value) => given.set(field, value),
    hadFocus: (frame) => framesWithFocus.has(frame),
    closed: () => [...closed].filter((element) => element.isConnected),
    tellsAgain: () => held.forEach((value, number) => tell(number, value)),
  };
})();
