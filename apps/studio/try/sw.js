// The in-browser studio at /try keeps its files (uploads, imports, theme
// fonts) in Cache Storage. This worker serves them at the addresses a server
// would, under /try/api/, so pictures and fonts load as usual. Nothing else
// is touched: the studio's own files come from the site.
const CACHE = 'scormcraft-try-v1';

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (url.origin !== self.location.origin || e.request.method !== 'GET' || !url.pathname.startsWith('/try/api/')) return;
  e.respondWith(
    caches.open(CACHE)
      .then((c) => c.match(url.pathname))
      .then((r) => r || new Response('not found', { status: 404, headers: { 'content-type': 'text/plain' } }))
  );
});
