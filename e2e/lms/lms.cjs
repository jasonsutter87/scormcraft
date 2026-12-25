// A small LMS for one learner, to try SCORM packages in. It keeps to the
// standards (see rte.js) and shows what a course reported, and what it got
// wrong. The tests use it, and run.mjs starts it by hand.
//
// It is no judge of what a particular LMS does: only that LMS is.
const { createServer } = require('node:http');
const { execFileSync } = require('node:child_process');
const { mkdtempSync, readFileSync, realpathSync, rmSync, statSync } = require('node:fs');
const { tmpdir } = require('node:os');
const { basename, extname, join, sep } = require('node:path');

const TYPES = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json',
  '.svg': 'image/svg+xml', '.png': 'image/png', '.jpg': 'image/jpeg', '.webp': 'image/webp', '.mp3': 'audio/mpeg', '.mp4': 'video/mp4', '.woff2': 'font/woff2', '.vtt': 'text/vtt', '.xml': 'text/xml',
};
const html = (s) => String(s).replace(/[&<>"]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;' })[c]);
const plain = (s) => s.replace(/&lt;/g, '<').replace(/&gt;/g, '>').replace(/&quot;/g, '"').replace(/&apos;/g, "'").replace(/&amp;/g, '&');

/** What an LMS reads from a package's manifest before it can open it. */
function readManifest(xml) {
  const version = /<schemaversion>\s*([^<]+?)\s*<\/schemaversion>/.exec(xml)?.[1];
  if (!version) throw new Error('the manifest has no schemaversion');
  const item = /<item\b[^>]*identifierref="([^"]+)"[^>]*>\s*<title>([^<]*)<\/title>/.exec(xml);
  if (!item) throw new Error('the manifest has nothing to open');
  const resource = [...xml.matchAll(/<resource\b[^>]*>/g)].map((m) => m[0]).find((r) => r.includes(`identifier="${item[1]}"`));
  const href = /\bhref="([^"]+)"/.exec(resource ?? '')?.[1];
  if (!href) throw new Error('what the manifest opens has no page');
  if (!/adlcp:scorm[tT]ype="sco"/.test(resource)) throw new Error('what the manifest opens is not a SCO, so it would get no API');
  const mastery = /<adlcp:masteryscore>\s*([\d.]+)\s*</.exec(xml)?.[1];
  return { version: version === '1.2' ? '1.2' : '2004', title: plain(item[2]), href: plain(href), mastery: mastery === undefined ? undefined : Number(mastery) };
}

const seconds = (t) => {
  if (!t) return 0;
  if (!t.startsWith('P')) { const [h, m, s] = t.split(':').map(Number); return h * 3600 + m * 60 + s; }
  const part = (r) => Number(r.exec(t)?.[1] ?? 0);
  return part(/(\d+)H/) * 3600 + part(/T.*?(\d+)M/) * 60 + part(/([\d.]+)S/);
};

class Lms {
  courses = [];
  #server = createServer((req, res) => this.#answer(req, res).catch((e) => { res.writeHead(500).end(String(e)); }));

  async start(port = 0) {
    await new Promise((done, fail) => { this.#server.once('error', fail); this.#server.listen(port, '127.0.0.1', done); });
    this.url = `http://127.0.0.1:${this.#server.address().port}`;
    return this.url;
  }

  async stop() {
    this.#server.closeAllConnections();
    await new Promise((done) => this.#server.close(done));
    for (const c of this.courses) rmSync(c.dir, { recursive: true, force: true });
  }

  /** Take in a package, as an upload would. Returns the course. */
  add(zip) {
    const dir = realpathSync(mkdtempSync(join(tmpdir(), 'simple-lms-')));
    execFileSync('unzip', ['-q', zip, '-d', dir]);
    const about = readManifest(readFileSync(join(dir, 'imsmanifest.xml'), 'utf8'));
    const course = { id: this.courses.length + 1, file: basename(zip), dir, ...about, data: {}, total: 0, launches: 0, ended: true, calls: [], wrong: [], attempts: [] };
    this.courses.push(course);
    return course;
  }

  /** What the learner's record says now, in the same words for both versions. */
  record(c) {
    const d = c.data;
    if (c.version === '1.2') {
      const status = d['cmi.core.lesson_status'];
      return { completed: ['completed', 'passed', 'failed'].includes(status), passed: status === 'passed' ? true : status === 'failed' ? false : undefined, score: d['cmi.core.score.raw'], location: d['cmi.core.lesson_location'] };
    }
    const success = d['cmi.success_status'];
    return { completed: d['cmi.completion_status'] === 'completed', passed: success === 'passed' ? true : success === 'failed' ? false : undefined, score: d['cmi.score.raw'], location: d['cmi.location'] };
  }

  /** What the API starts with. */
  #open(c) {
    const old = c.version === '1.2';
    const exit = c.data[old ? 'cmi.core.exit' : 'cmi.exit'];
    const again = c.launches > 0;
    // A 2004 course that didn't ask to be suspended has ended its attempt: the
    // next launch is a new one, with nothing kept (RTE 2.1.1). SCORM 1.2 says
    // nothing about it, and LMSes keep what was there.
    if (!old && again && exit !== 'suspend') {
      c.attempts.push(this.record(c));
      c.data = {};
      c.total = 0;
    }
    const entry = !again ? 'ab-initio' : exit === 'suspend' ? 'resume' : '';
    delete c.data[old ? 'cmi.core.exit' : 'cmi.exit'];
    delete c.data[old ? 'cmi.core.session_time' : 'cmi.session_time'];
    c.launches += 1;
    c.ended = false;
    const h = Math.floor(c.total / 3600), m = Math.floor(c.total / 60) % 60, s = (c.total % 60).toFixed(2).padStart(5, '0');
    Object.assign(c.data, old ? {
      'cmi.core.student_id': 'tess-7', 'cmi.core.student_name': 'Tester, Tess', 'cmi.core.credit': 'credit', 'cmi.core.lesson_mode': 'normal', 'cmi.core.entry': entry,
      'cmi.core.total_time': `${String(h).padStart(4, '0')}:${String(m).padStart(2, '0')}:${s}`, 'cmi.launch_data': '',
      'cmi.core.lesson_status': c.data['cmi.core.lesson_status'] ?? 'not attempted',
    } : {
      'cmi.learner_id': 'tess-7', 'cmi.learner_name': 'Tess Tester', 'cmi.credit': 'credit', 'cmi.mode': 'normal', 'cmi.entry': entry === '' ? 'ab-initio' : entry,
      'cmi.total_time': `PT${h}H${m}M${s}S`,
      'cmi.completion_status': c.data['cmi.completion_status'] ?? 'unknown', 'cmi.success_status': c.data['cmi.success_status'] ?? 'unknown',
    });
    return c.data;
  }

  #report(c, { data, calls, wrong, ended }) {
    c.data = data;
    c.calls.push(...calls);
    c.wrong.push(...wrong);
    if (!ended) return;
    c.ended = true;
    const old = c.version === '1.2';
    c.total += seconds(data[old ? 'cmi.core.session_time' : 'cmi.session_time']);
    // With a mastery score in the manifest, a 1.2 LMS decides who passed (RTE 3.4.4).
    const raw = data['cmi.core.score.raw'];
    if (old && c.mastery !== undefined && raw) data['cmi.core.lesson_status'] = Number(raw) >= c.mastery ? 'passed' : 'failed';
  }

  async #answer(req, res) {
    const { pathname, searchParams } = new URL(req.url, 'http://lms');
    const send = (type, body, status = 200) => res.writeHead(status, { 'content-type': type, 'cache-control': 'no-store' }).end(body);
    if (pathname === '/rte.js') return send('text/javascript', readFileSync(join(__dirname, 'rte.js')));
    const [, what, id, ...rest] = pathname.split('/');
    const c = this.courses[Number(id) - 1];
    if (pathname === '/') return send(TYPES['.html'], this.#list());
    if (!c) return send('text/plain', 'Not here', 404);
    if (what === 'report' && req.method === 'POST') {
      // Another site's page can't write here: it can't send this type unasked.
      if (req.headers['content-type'] !== 'application/json') return send('text/plain', 'JSON only', 415);
      let body = '';
      for await (const part of req) body += part;
      this.#report(c, JSON.parse(body));
      return send('text/plain', 'ok');
    }
    if (what === 'launch') {
      const lms = JSON.stringify({ version: c.version, url: `/report/${c.id}`, data: this.#open(c) }).replace(/</g, '\\u003c');
      const page = `/course/${c.id}/${c.href}`;
      // In a frame, or in a window of its own with the API in the one that opened it.
      const show = searchParams.has('window')
        ? `<button onclick="window.open('${html(page)}', 'course', 'width=1100,height=800')">Open the course</button>`
        : `<iframe src="${html(page)}" title="Course" allow="fullscreen; autoplay" style="position:fixed;inset:0;width:100%;height:100%;border:0"></iframe>`;
      return send(TYPES['.html'], `<!doctype html><html lang="en"><title>${html(c.title)}</title><script>window.LMS=${lms}</script><script src="/rte.js"></script>${show}`);
    }
    if (what === 'course') {
      let file;
      try { file = realpathSync(join(c.dir, decodeURIComponent(rest.join('/')))); } catch { return send('text/plain', 'Not in the package', 404); }
      if (!file.startsWith(c.dir + sep) || !statSync(file).isFile()) return send('text/plain', 'Not in the package', 404);
      return send(TYPES[extname(file).toLowerCase()] ?? 'application/octet-stream', readFileSync(file));
    }
    return send('text/plain', 'Not here', 404);
  }

  #list() {
    const rows = this.courses.map((c) => {
      const r = this.record(c);
      const said = [c.launches ? (r.completed ? 'Completed' : 'Not completed') : 'Not opened yet', r.passed === undefined ? '' : r.passed ? 'passed' : 'failed', r.score ? `score ${r.score}` : ''].filter(Boolean).join(', ');
      const wrong = c.wrong.length ? `<p class="bad">Broke the rules:</p><ul class="bad">${c.wrong.map((w) => `<li>${html(w)}</li>`).join('')}</ul>` : c.launches ? '<p class="good">Kept to the rules so far.</p>' : '';
      const values = Object.entries(c.data).map(([k, v]) => `<tr><td>${html(k)}<td>${html(String(v).slice(0, 120))}`).join('');
      return `<section><h2>${html(c.title)}</h2><p>${html(c.file)}, SCORM ${c.version}. <strong>${said}.</strong></p>
        <p><a href="/launch/${c.id}">Open</a> · <a href="/launch/${c.id}?window">Open in a new window</a></p>${wrong}
        ${values ? `<details><summary>What it reported</summary><table>${values}</table></details>` : ''}</section>`;
    });
    return `<!doctype html><html lang="en"><meta name="viewport" content="width=device-width"><title>A simple LMS</title><style>
      body{font:16px/1.5 system-ui;max-width:760px;margin:40px auto;padding:0 20px;color:#1c1c28}section{padding:16px 20px;margin:16px 0;border:1px solid #d5d5de;border-radius:10px}
      h2{margin:0;font-size:19px}p{margin:6px 0}.bad{color:#a3122b}.good{color:#12653a}table{font:13px ui-monospace,monospace;border-spacing:10px 2px;overflow-wrap:anywhere}td{vertical-align:top}</style>
      <h1>A simple LMS</h1><p>One learner, Tess Tester. Go back here and reload to see what a course reported.</p>${rows.join('')}`;
  }
}

module.exports = { Lms, readManifest };
