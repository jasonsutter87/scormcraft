/* Keeps this course working when the connection drops.
 *
 * A service worker that looks after this folder only. The player asks it to
 * keep the course, and it saves a copy of each file listed below in this
 * browser. The network always comes first, so a learner who is online gets
 * what the host has now; a saved copy is used only when the host can't be
 * reached. Addresses outside the list are never saved, and the launch address's
 * query (which can hold an LMS's credentials) is never saved.
 */
"use strict";
const COURSE = "scormcraft-offline:" + /*COURSE*/ "" + ":";
const CACHE = COURSE + /*VERSION*/ "";
// Each file and its size in bytes.
const FILES = /*FILES*/ {};

const HOME = new URL(self.registration.scope);
const known = new Set(Object.keys(FILES));

/** The file of this folder a URL names, or null. */
function fileAt(url) {
  const u = new URL(url);
  if (u.origin !== HOME.origin) return null;
  let path, home;
  try { path = decodeURIComponent(u.pathname); home = decodeURIComponent(HOME.pathname); } catch (e) { return null; }
  if (!path.startsWith(home)) return null;
  return path.slice(home.length) || "index.html";
}

const address = (file) => new URL(file.split("/").map(encodeURIComponent).join("/"), HOME).href;
// An LMS may serve each launch from a new folder: copies are kept by the
// file's name, so the next launch finds them.
const key = (file) => new URL("/scormcraft-offline/" + file.split("/").map(encodeURIComponent).join("/"), HOME).href;

/** Save `file`, unless it is saved already. */
async function keep(cache, file) {
  if (await cache.match(key(file))) return;
  const res = await fetch(address(file), { cache: "no-cache" });
  // A sign-in page answers for everything once a session has ended. Some
  // hosts do send index.html to the folder itself.
  const moved = res.redirected && !(file === "index.html" && new URL(res.url).pathname === HOME.pathname);
  if (res.status !== 200 || moved) throw new Error(file + ": " + res.status);
  const body = await res.blob();
  // Some say so with a plain 200. A host may add to the page, not to the rest.
  const ours = file === "index.html" ? (await body.text()).includes("scormcraft-offline") : body.size === FILES[file];
  if (!ours) throw Object.assign(new Error(file + ": not the file that was exported"), { changed: true });
  const headers = new Headers(res.headers);
  for (const h of ["content-encoding", "content-length", "transfer-encoding"]) headers.delete(h);
  await cache.put(key(file), new Response(body, { headers }));
}

// Is in a copy once every file of it is.
const WHOLE = new URL("/scormcraft-offline//whole", HOME).href;

let keeping = null;
async function keepAll() {
  const cache = await caches.open(CACHE);
  let changed = null;
  for (const file of known) {
    // One file the host changes doesn't keep the others from being saved.
    try { await keep(cache, file); } catch (e) { if (!e.changed) throw e; changed = e; }
  }
  if (changed) throw changed;
  await cache.put(WHOLE, new Response(""));
  // An older worker may still be asked, while its successor fills its copy.
  if (self.registration.installing || self.registration.waiting || (self.serviceWorker && self.serviceWorker.state === "redundant")) return;
  // This version is whole, so older ones of the course can go.
  for (const name of await caches.keys()) {
    if (name.startsWith(COURSE) && name !== CACHE) await caches.delete(name);
  }
}

/** The file from this version's copy. Until that is whole, one of an earlier
 * version that is comes first: files of two versions don't work together. */
async function copy(file) {
  const cache = await caches.open(CACHE);
  if (!(await cache.match(WHOLE))) {
    for (const name of await caches.keys()) {
      if (!name.startsWith(COURSE) || name === CACHE) continue;
      const older = await caches.open(name);
      const res = (await older.match(WHOLE)) && (await older.match(key(file)));
      if (res) return res;
    }
  }
  return cache.match(key(file));
}

/** The saved copy, whole or the part a video or sound asked for. */
async function saved(file, request) {
  const res = await copy(file);
  const range = /^bytes=(\d*)-(\d*)$/.exec(request.headers.get("range") || "");
  if (!res || !range || (!range[1] && !range[2])) return res;
  const blob = await res.blob();
  const from = range[1] ? Number(range[1]) : Math.max(0, blob.size - Number(range[2]));
  const to = range[1] && range[2] ? Math.min(Number(range[2]), blob.size - 1) : blob.size - 1;
  const headers = new Headers(res.headers);
  headers.set("accept-ranges", "bytes");
  if (from > to) {
    headers.set("content-range", "bytes */" + blob.size);
    return new Response(null, { status: 416, headers });
  }
  headers.set("content-range", "bytes " + from + "-" + to + "/" + blob.size);
  return new Response(blob.slice(from, to + 1, blob.type), { status: 206, headers });
}

async function answer(file, request) {
  let res;
  try {
    res = await fetch(request);
    // What a proxy says when it can't reach the host.
    if (![502, 503, 504].includes(res.status)) return res;
  } catch (e) { /* no connection */ }
  return (await saved(file, request)) || res || Response.error();
}

self.addEventListener("install", () => self.skipWaiting());
self.addEventListener("activate", (e) => e.waitUntil(self.clients.claim()));
self.addEventListener("fetch", (e) => {
  const file = e.request.method === "GET" ? fileAt(e.request.url) : null;
  if (file) e.respondWith(answer(file, e.request));
});
self.addEventListener("message", (e) => {
  if (e.data !== "scormcraft-keep" || !e.source) return;
  keeping = keeping || keepAll().finally(() => { keeping = null; });
  e.waitUntil(keeping.then(() => e.source.postMessage("scormcraft-kept"), () => e.source.postMessage("scormcraft-not-kept")));
});
