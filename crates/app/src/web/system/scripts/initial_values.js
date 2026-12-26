(() => {
  const before = new WeakMap();
  const touched = new WeakSet();
  const FIELDS = 'input, textarea';
  const remember = field => before.set(field, { value: field.value, checked: field.checked });
  const keep = field => {
    if (!before.has(field)) remember(field);
  };
  const keep_new = node => {
    if (node.matches?.(FIELDS)) keep(node);
    for (const field of node.querySelectorAll?.(FIELDS) ?? []) keep(field);
  };
  for (const type of ['input', 'change']) {
    document.addEventListener(type, event => touched.add(event.target), true);
  }
  new MutationObserver(records => {
    for (const record of records) {
      for (const node of record.addedNodes) {
        if (node.nodeType === Node.ELEMENT_NODE) keep_new(node);
      }
    }
  }).observe(document, { childList: true, subtree: true });
  // A value a page gives a field while it loads is what the person found there; one they typed before then is not.
  const settle = () => {
    for (const field of document.querySelectorAll(FIELDS)) {
      if (!touched.has(field)) remember(field);
    }
  };
  if (document.readyState === 'complete') settle();
  else addEventListener('load', settle);
  globalThis[Symbol.for('simpleharness.initial-values')] = before;
})()
