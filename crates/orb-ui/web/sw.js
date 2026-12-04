// The web app offline (crates/orb-ui/web): every file of the page is kept in a cache when it
// loads. The network comes first, so a new release is used as soon as it is online; without a
// network the kept files start the app. The files of older releases leave the cache when a newer
// page has loaded.
const CACHE = 'orb-338x';

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (e) => {
  const req = e.request;
  if (req.method !== 'GET' || new URL(req.url).origin !== self.location.origin) return;
  e.respondWith((async () => {
    const cache = await caches.open(CACHE);
    try {
      const res = await fetch(req);
      if (res.ok) {
        await cache.put(req, res.clone());
        if (req.mode === 'navigate') await prune(cache, await res.clone().text());
      }
      return res;
    } catch (err) {
      const kept = await cache.match(req, { ignoreSearch: true });
      if (kept) return kept;
      throw err;
    }
  })());
});

// Drops the build files (trunk's hashed names) the page `html` no longer loads.
async function prune(cache, html) {
  for (const k of await cache.keys()) {
    const name = new URL(k.url).pathname.split('/').pop();
    if (/-[0-9a-f]{16}(_bg)?\.(js|wasm)$/.test(name) && !html.includes(name)) {
      await cache.delete(k);
    }
  }
}
