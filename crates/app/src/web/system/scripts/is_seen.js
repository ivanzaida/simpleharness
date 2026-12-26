document.visibilityState === 'visible' ||
  new Promise(seen => document.addEventListener('visibilitychange', seen, { once: true }))
