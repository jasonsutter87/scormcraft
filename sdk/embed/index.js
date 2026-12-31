// Opens a course inside a web app: in a dialog, in a place on the page, or over
// the whole window. See README.md.

import { clean, FORMAT, resultOf } from './frame/record.js';

export { resultOf };

const LABELS = { close: 'Close', loading: 'Loading…', previous: 'Previous', next: 'Next', part: 'Part of the course' };
/** How long the frame may take to answer, and to let the course go. */
const START_MS = 20_000;
const CLOSE_MS = 4000;
/** How long after a save that failed it is tried again. */
const AGAIN_MS = [1000, 3000, 10_000, 30_000];

const CSS = `
:host { all: initial; display: contents; }
:host([data-inline]) { display: block; height: 100%; }
dialog { box-sizing: border-box; padding: 0; border: 0; background: #fff; color: #1c1c28; overflow: hidden; }
dialog::backdrop { background: rgba(16, 18, 30, .6); }
dialog.modal { width: min(var(--width, 1120px), 94vw); height: min(var(--height, 780px), 92vh); border-radius: 14px; box-shadow: 0 24px 64px rgba(0, 0, 0, .35); }
dialog.fullscreen { width: 100vw; height: 100vh; height: 100dvh; max-width: none; max-height: none; }
.box { display: flex; flex-direction: column; height: 100%; font: 16px/1.4 system-ui, sans-serif; color: #1c1c28; }
header { display: flex; align-items: center; gap: 12px; padding: 6px 6px 6px 18px; border-bottom: 1px solid #d5d5de; }
header strong { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font-weight: 600; }
button { font: inherit; min-width: 44px; min-height: 44px; border: 0; border-radius: 10px; background: none; color: inherit; cursor: pointer; }
button:hover { background: #ececf2; }
button:focus-visible { outline: 3px solid #1a56db; outline-offset: -3px; }
.room { position: relative; flex: 1; min-height: 0; }
iframe { position: absolute; inset: 0; width: 100%; height: 100%; border: 0; }
p { position: absolute; inset: 0; margin: auto; height: fit-content; padding: 24px; text-align: center; }
p:empty { display: none; }
@media (max-width: 640px) { dialog.modal { width: 100vw; height: 100vh; height: 100dvh; max-width: none; max-height: none; border-radius: 0; } }
`;

/** Open a course. Returns at once; the options and what it returns are in index.d.ts. */
export function openCourse(options) {
  return new OpenCourse(options);
}

class OpenCourse {
  #o;
  #port = null;
  #newest = null;
  #saving = null;
  #ends;
  #over = false;
  #told = '';
  #done = false;

  constructor(options) {
    const o = { show: 'modal', title: 'Course', closeOnExit: true, ...options, labels: { ...LABELS, ...options.labels } };
    this.#o = o;
    const url = new URL(o.frame, document.baseURI);
    if (!/^https?:$/.test(url.protocol)) throw new TypeError('frame must be the address of scormcraft-frame.html');
    // There a package could do all that the app can: the frame's sandbox holds nothing back.
    if (url.origin === location.origin && !o.sameOrigin) throw new TypeError('frame is on the same address as the app, where a package can do all that the app can. Put the courses on a site of their own, or give sameOrigin: true if you trust them as your own code');
    if (!['modal', 'inline', 'fullscreen'].includes(o.show)) throw new TypeError('show must be modal, inline or fullscreen');
    if (o.show === 'inline' && !(o.into instanceof Element)) throw new TypeError('into must be the element to show the course in');
    /** Settles with the result once the course is closed and saved. */
    this.closed = new Promise((done) => { this.#ends = done; });
    /** How the learner stands, or null before the course has started. */
    this.result = null;
    this.#build(url);
    // The learner's place is read while the frame loads. The course doesn't
    // start without it: it would save a new start over it.
    const place = Promise.resolve().then(() => o.load?.());
    place.catch(() => {});
    this.#meet(url, place).catch((e) => this.#fail(e));
  }

  #build(url) {
    const { show, title, labels, into, size } = this.#o;
    this.host = document.createElement('div');
    const root = this.host.attachShadow({ mode: 'open' });
    const sheet = new CSSStyleSheet();
    sheet.replaceSync(CSS);
    root.adoptedStyleSheets = [sheet];
    const make = (tag, props = {}, ...inside) => {
      const e = Object.assign(document.createElement(tag), props);
      e.append(...inside);
      return e;
    };
    this.note = make('p', { textContent: labels.loading });
    this.note.setAttribute('role', 'status');
    this.frame = make('iframe', { title, allow: 'autoplay; fullscreen; clipboard-write' });
    // A course can't take the learner away from the app. With the frame on
    // another site than the app it can't reach into it either.
    this.frame.sandbox = 'allow-scripts allow-same-origin allow-forms allow-modals allow-popups allow-popups-to-escape-sandbox allow-downloads';
    this.frame.src = url.href;
    const room = make('div', { className: 'room' }, this.note, this.frame);
    if (show === 'inline') {
      this.host.dataset.inline = '';
      root.append(make('div', { className: 'box' }, room));
      into.append(this.host);
      return;
    }
    const close = make('button', { type: 'button', textContent: '✕', onclick: () => this.close() });
    close.setAttribute('aria-label', labels.close);
    this.dialog = make('dialog', { className: show }, make('div', { className: 'box' }, make('header', {}, make('strong', { textContent: title }), close), room));
    this.dialog.setAttribute('aria-label', title);
    for (const side of ['width', 'height']) if (size?.[side] > 0) this.dialog.style.setProperty(`--${side}`, `${Number(size[side])}px`);
    // Escape closes the course as the button does, and saves first.
    this.dialog.addEventListener('cancel', (e) => { e.preventDefault(); this.close(); });
    root.append(this.dialog);
    document.body.append(this.host);
    this.back = document.activeElement;
    this.dialog.showModal();
  }

  async #meet(url, place) {
    await new Promise((ready, late) => {
      const hear = (e) => {
        if (e.source !== this.frame.contentWindow || e.origin !== url.origin || e.data?.scormcraft !== FORMAT || e.data.type !== 'ready') return;
        clearTimeout(timer);
        removeEventListener('message', hear);
        ready();
      };
      const timer = setTimeout(() => { removeEventListener('message', hear); late(new Error('The course’s page didn’t answer.')); }, START_MS);
      addEventListener('message', hear);
    });
    const saved = await place;
    if (this.#over) return;
    // Text, or from a later version: a new start would be saved over it.
    if (saved != null && !clean(saved)) throw new Error('The saved place can’t be read. load must return what save was given.');
    const { port1, port2 } = new MessageChannel();
    this.#port = port1;
    port1.onmessage = ({ data }) => this.#hear(data);
    const { course, learner, retake, labels, title } = this.#o;
    const start = { scormcraft: FORMAT, type: 'start', course, saved: saved ?? null, learner: { id: learner?.id, name: learner?.name }, retake: !!retake, labels: { previous: labels.previous, next: labels.next, part: labels.part }, title };
    // Whether it was completed before is no news.
    this.#done = !retake && resultOf(saved).completed;
    this.frame.contentWindow.postMessage(start, url.origin, [port2]);
    this.note.textContent = '';
  }

  #hear(m) {
    if (m?.type === 'failed') return this.#fail(new Error(String(m.message).slice(0, 300)));
    if (m?.type === 'exit') {
      if (this.#o.closeOnExit && this.#o.show !== 'inline') this.close();
      return;
    }
    if (m?.type !== 'saved' && m?.type !== 'closed') return;
    // It comes from the course's site, so it is only believed to be a record.
    const record = clean(m.record);
    if (record) this.#take(record);
    if (m.type === 'closed') this.#gone?.();
  }

  #gone = null;

  #take(record) {
    this.result = resultOf(record);
    const text = JSON.stringify(record);
    if (text !== this.#newest?.text) {
      this.#newest = { record, text, saved: false };
      this.#save();
    }
    const { seconds, ...news } = this.result;
    if (JSON.stringify(news) !== this.#told) {
      this.#told = JSON.stringify(news);
      this.#call('onProgress', this.result);
    }
    if (this.result.completed && !this.#done) {
      this.#done = true;
      this.#call('onComplete', this.result);
    }
  }

  /** An app's own mistake in a callback doesn't stop the course. */
  #call(name, value) {
    try { this.#o[name]?.(value); } catch (e) { setTimeout(() => { throw e; }); }
  }

  /** Only the newest is saved, one at a time, so an older can't arrive last. */
  #save() {
    this.#saving ??= (async () => {
      for (let tries = 0; !this.#newest.saved;) {
        const now = this.#newest;
        try {
          await this.#o.save?.(now.record, resultOf(now.record));
          now.saved = true;
          tries = 0;
        } catch (e) {
          this.#call('onError', e instanceof Error ? e : new Error(String(e)));
          // The learner is leaving: twice more, then no longer kept waiting.
          if (this.#over && tries >= 2) return;
          const wait = AGAIN_MS[Math.min(tries++, AGAIN_MS.length - 1)];
          await new Promise((go) => { this.#hurry = go; setTimeout(go, wait); });
        }
      }
    })().finally(() => { this.#saving = null; });
    return this.#saving;
  }

  #hurry = null;

  #fail(e) {
    if (this.#over) return;
    this.note.textContent = e.message;
    this.frame.remove();
    this.#port?.close();
    this.#port = null;
    this.#call('onError', e);
  }

  /** Close the course. The learner's place is saved first; settles as `closed` does. */
  close() {
    if (this.#over) return this.closed;
    this.#over = true;
    (async () => {
      if (this.#port) {
        const gone = new Promise((done) => { this.#gone = done; setTimeout(done, CLOSE_MS); });
        this.#port.postMessage({ type: 'close' });
        await gone;
      }
      this.dialog?.close();
      this.host.remove();
      if (this.back?.isConnected) this.back.focus?.();
      this.#hurry?.();
      if (this.#newest) await this.#save();
      this.#port?.close();
      this.#call('onClose', this.result);
      this.#ends(this.result);
    })();
    return this.closed;
  }
}
