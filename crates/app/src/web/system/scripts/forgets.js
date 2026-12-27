(async () => {
  const all = async (list, forget) => {
    try {
      for (const one of (await list()) ?? []) forget(one);
    } catch {}
  };
  // One that the page still has open goes once the page does.
  await all(() => indexedDB.databases(), ({ name }) => indexedDB.deleteDatabase(name));
  await all(() => caches.keys(), name => caches.delete(name));
  await all(() => navigator.serviceWorker?.getRegistrations(), worker => worker.unregister());
})()
