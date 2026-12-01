// The in-browser studio at /try keeps its files (uploads, imports, theme
// fonts) in Cache Storage. This worker serves them at the addresses a server
// would, under /try/api/, so pictures and fonts load as usual. Nothing else
// is touched: the studio's own files come from the site.
//
// It answers byte-range requests (206 Partial Content) like a server, so a
// long video or recording can be seeked before it has all loaded.
const CACHE = 'scormcraft-try-v1';

self.addEventListener('install', () => self.skipWaiting());
self.addEventListener('activate', (e) => e.waitUntil(self.clients.claim()));

self.addEventListener('fetch', (e) => {
  const url = new URL(e.request.url);
  if (url.origin !== self.location.origin || e.request.method !== 'GET' || !url.pathname.startsWith('/try/api/')) return;
  e.respondWith(serve(url.pathname, e.request.headers.get('range')));
});

function notFound() {
  return new Response('not found', { status: 404, headers: { 'content-type': 'text/plain' } });
}

/// The kept file, whole or the part `range` asks for.
async function serve(path, range) {
  const kept = await (await caches.open(CACHE)).match(path);
  if (!kept) return notFound();
  const headers = new Headers(kept.headers);
  headers.set('accept-ranges', 'bytes');
  // One range, "bytes=start-end", "bytes=start-" or "bytes=-suffix"; anything
  // else (several ranges, other units) gets the whole file, as servers may.
  const m = range && /^bytes=(\d*)-(\d*)$/.exec(range.trim());
  if (!m || (m[1] === '' && m[2] === '')) {
    return new Response(kept.body, { status: kept.status, headers });
  }
  const bytes = await kept.arrayBuffer();
  const size = bytes.byteLength;
  let start, end;
  if (m[1] === '') {
    start = Math.max(0, size - Number(m[2]));
    end = size - 1;
  } else {
    start = Number(m[1]);
    end = m[2] === '' ? size - 1 : Math.min(Number(m[2]), size - 1);
  }
  if (!(start < size) || start > end) {
    return new Response(null, { status: 416, headers: { 'content-range': `bytes */${size}` } });
  }
  headers.set('content-range', `bytes ${start}-${end}/${size}`);
  headers.set('content-length', String(end - start + 1));
  return new Response(bytes.slice(start, end + 1), { status: 206, headers });
}
