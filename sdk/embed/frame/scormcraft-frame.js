// The page a course plays in, on the site that has the courses. It gives the
// package its SCORM API, and tells the app that opened it how the learner does.
//
// The app and the course are kept apart: with the courses on a site of their
// own, a package can read or change nothing in the app. All that goes between
// them is on one private channel, which the app hands over at the start.

import { clean, costOf, FORMAT, MAX_TOTAL, startOf } from './record.js';
import { readManifest } from './manifest.js';
import { newPart, Session } from './scorm.js';

const $ = (id) => document.getElementById(id);
const HERE = new URL('./', location.href);

/** The page `path`, if it is in the folder `folder` of this site. */
function within(folder, path) {
  let url;
  try { url = new URL(path, folder); } catch { return null; }
  return url.origin === HERE.origin && url.origin !== 'null' && url.pathname.startsWith(folder.pathname) && !/%2e|%2f|%5c/i.test(url.pathname) ? url : null;
}

function hosts() {
  return (document.querySelector('meta[name="scormcraft-hosts"]')?.content ?? '').split(/\s+/).filter(Boolean);
}

class Course {
  constructor(port, { course, saved, learner, retake, labels }) {
    this.port = port;
    this.learner = learner ?? {};
    this.labels = { previous: 'Previous', next: 'Next', part: 'Part of the course', ...labels };
    const had = clean(saved);
    port.onmessage = ({ data }) => { if (data?.type === 'close') this.close(); };
    // A new start would be saved over what the app has.
    if (saved && !had) {
      this.fail('The saved place can’t be read.');
      return;
    }
    this.record = had && !retake ? had : startOf(had);
    this.open(String(course)).catch((e) => this.fail(e.message));
  }

  fail(why) {
    $('message').textContent = why;
    this.port.postMessage({ type: 'failed', message: why });
  }

  /** Find out what there is to open, and open what the learner had open. */
  async open(course) {
    const page = /\.html?$/i.test(course);
    const at = within(HERE, page || course.endsWith('/') ? course : `${course}/`);
    if (!at) throw new Error('The course isn’t in the folder of this page.');
    if (page) this.parts = [{ id: 'course', title: '', href: at.href, about: {} }];
    else {
      const res = await fetch(new URL('imsmanifest.xml', at));
      const text = res.ok ? await res.text() : '';
      // Many sites answer with a page of their own where there is no file.
      if (/<(\w+:)?manifest[\s>]/.test(text)) {
        const found = readManifest(text, (href) => within(at, href)?.href ?? null);
        this.old = found.old;
        this.parts = found.parts;
      } else {
        // A course exported as a website has no manifest.
        const index = new URL('index.html', at);
        if (!(await fetch(index)).ok) throw new Error('There is no course here.');
        this.parts = [{ id: 'course', title: '', href: index.href, about: {} }];
      }
    }
    this.record.all = this.parts.length;
    // A part the package no longer has would keep the course from ever being done.
    for (const id of Object.keys(this.record.parts)) if (!this.parts.some((p) => p.id === id)) delete this.record.parts[id];
    if (this.parts.length > 1) this.list();
    const start = this.parts.findIndex((p) => p.id === this.record.at);
    this.show(Math.max(0, start));
  }

  list() {
    const { labels } = this;
    $('previous').textContent = labels.previous;
    $('next').textContent = labels.next;
    $('part').setAttribute('aria-label', labels.part);
    $('part').replaceChildren(...this.parts.map((p, i) => new Option(p.title || String(i + 1), String(i))));
    $('previous').onclick = () => this.show(this.at - 1);
    $('next').onclick = () => this.show(this.at + 1);
    $('part').onchange = () => this.show(Number($('part').value));
    $('parts').hidden = false;
  }

  mark() {
    if (this.parts.length < 2) return;
    this.parts.forEach((p, i) => { $('part').options[i].text = `${this.record.parts[p.id]?.completed ? '✓ ' : ''}${p.title || i + 1}`; });
    $('part').value = String(this.at);
    $('previous').disabled = this.at === 0;
    $('next').disabled = this.at === this.parts.length - 1;
  }

  async show(i) {
    if (this.busy) return;
    this.busy = true;
    await this.leave();
    this.busy = false;
    if (this.closed) return;
    this.at = i;
    const part = this.parts[i];
    this.record.at = part.id;
    // A package's own id could be any word, also one an object already has.
    if (!Object.hasOwn(this.record.parts, part.id)) this.record.parts[part.id] = newPart();
    const kept = this.record.parts[part.id];
    const about = { ...part.about, previous: i > 0, next: i + 1 < this.parts.length };
    const room = MAX_TOTAL - Object.entries(this.record.parts).reduce((n, [id, p]) => n + (id === part.id ? 0 : costOf(p.values)), 0);
    this.sessions = (this.old === undefined ? [true, false] : [this.old]).map((old) => new Session({
      old, part: kept, about, room, learner: this.learner, changed: (now) => this.changed(now), ended: (nav) => this.ended(nav),
    }));
    delete window.API;
    delete window.API_1484_11;
    for (const s of this.sessions) window[s.old ? 'API' : 'API_1484_11'] = s.api();
    this.frame = document.createElement('iframe');
    this.frame.title = part.title || document.title;
    this.frame.allow = 'autoplay; fullscreen; clipboard-write';
    this.frame.src = part.href;
    document.body.append(this.frame);
    this.mark();
    this.changed(true);
  }

  /** Let the package go. It may still report as its page closes. */
  async leave() {
    if (!this.frame) return;
    this.leaving = true;
    const frame = this.frame;
    await new Promise((done) => {
      frame.onload = done;
      setTimeout(done, 1500);
      frame.src = 'about:blank';
    });
    for (const s of this.sessions) s.close();
    frame.remove();
    this.frame = null;
    this.leaving = false;
    this.changed(true);
  }

  /** Tell the app: at once when the package asks to save, else soon. */
  changed(now) {
    clearTimeout(this.soon);
    if (now) this.tell('saved');
    else this.soon = setTimeout(() => this.tell('saved'), 1000);
  }

  tell(type) {
    for (const s of this.sessions ?? []) s.flush();
    this.mark();
    this.port.postMessage({ type, record: this.record });
  }

  /** The package ended its session itself. */
  ended(nav) {
    if (this.leaving || this.closed) return;
    const target = /^\{target=(.+)\}(?:choice|jump)$/.exec(nav)?.[1];
    const to = target ? this.parts.findIndex((p) => p.id === target) : nav === 'continue' ? this.at + 1 : nav === 'previous' ? this.at - 1 : -1;
    // Not in the middle of the package's own call.
    setTimeout(() => {
      if (this.parts[to]) this.show(to);
      else if (this.parts.length === 1 || ['exitAll', 'suspendAll', 'abandonAll'].includes(nav)) this.port.postMessage({ type: 'exit' });
    });
  }

  async close() {
    if (this.closed) return;
    this.closed = true;
    await this.leave();
    clearTimeout(this.soon);
    this.tell('closed');
  }
}

let begun = false;
addEventListener('message', (e) => {
  if (begun || e.source !== parent || parent === window || e.data?.scormcraft !== FORMAT || e.data.type !== 'start' || !e.ports[0]) return;
  const allowed = hosts();
  begun = true;
  if (allowed.length && !allowed.includes(e.origin)) {
    e.ports[0].postMessage({ type: 'failed', message: 'This site may not show courses from here.' });
    return;
  }
  if (typeof e.data.title === 'string') document.title = e.data.title;
  new Course(e.ports[0], e.data);
});
if (parent !== window) parent.postMessage({ scormcraft: FORMAT, type: 'ready' }, '*');
