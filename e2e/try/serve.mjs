// Serves the in-browser studio (scripts/build-try.sh) the way the site does:
// files under /try/, and the studio's page for any other /try/ address.
import { createServer } from 'node:http';
import { readFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { extname, join, resolve, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const here = fileURLToPath(new URL('.', import.meta.url));
const root = resolve(process.env.E2E_TRY_DIR ?? join(here, '../../target/try-site/try'));
const port = Number(process.env.E2E_TRY_PORT ?? 8096);
if (!existsSync(join(root, 'index.html'))) {
  console.error(`no build in ${root}: run scripts/build-try.sh first`);
  process.exit(1);
}
const TYPES = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.css': 'text/css',
  '.json': 'application/json', '.wasm': 'application/wasm', '.svg': 'image/svg+xml', '.png': 'image/png',
  '.ico': 'image/x-icon', '.woff2': 'font/woff2',
};

createServer(async (req, res) => {
  const path = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  if (!path.startsWith('/try')) return res.writeHead(404).end();
  let file = resolve(root, '.' + path.slice('/try'.length));
  if (file !== root && !file.startsWith(root + sep)) return res.writeHead(404).end();
  let body = await readFile(file).catch(() => null);
  if (!body) {
    // A missing file is a 404; an address inside the studio is its page.
    if (extname(path) || path.startsWith('/try/api/')) return res.writeHead(404).end();
    file = join(root, 'index.html');
    body = await readFile(file);
  }
  res.writeHead(200, { 'content-type': TYPES[extname(file)] ?? 'application/octet-stream', 'cache-control': 'no-store' }).end(body);
}).listen(port, '127.0.0.1');
