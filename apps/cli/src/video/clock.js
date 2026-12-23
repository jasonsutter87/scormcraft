// Runs in the course's page before anything else in it, and takes over time.
//
// The player reads the clock, sets timers and plays media as it always does,
// but here an hour passes only when the recorder says so, one video frame at
// a time. So a slow computer drops no frames, and the same course always
// makes the same video. Sound isn't played: what was playing when is written
// down, and mixed afterwards.
(() => {
  if (window !== window.top) return;
  const FRAME = 1000 / 30;
  // The player's clock ticks every 50 ms and measures what has passed
  // (TICK_MS in crates/player-ui/src/app.rs). Here it ticks once a frame, so
  // movement is as smooth as the video.
  const TICK = 50;
  const EPOCH = 1735689600000;
  const wait = window.setTimeout.bind(window);

  let now = 0; // the page's time, ms
  let out = 0; // the video's time, ms: the same but for slides left out
  let ids = 0;
  const timers = new Map();
  let painters = new Map();

  Performance.prototype.now = () => now;
  Date.now = () => EPOCH + now;
  let seed = 1;
  Math.random = () => ((seed = (seed * 48271) % 2147483647) - 1) / 2147483646;

  const set = (f, ms, every, args) => {
    ms = Math.max(0, Number(ms) || 0);
    if (ms === TICK) ms = FRAME;
    timers.set(++ids, { f, at: now + ms, every: every ? Math.max(ms, 1) : 0, args });
    return ids;
  };
  window.setTimeout = (f, ms, ...args) => set(f, ms, false, args);
  window.setInterval = (f, ms, ...args) => set(f, ms, true, args);
  window.clearTimeout = window.clearInterval = (id) => void timers.delete(id);
  window.requestAnimationFrame = (f) => (painters.set(++ids, f), ids);
  window.cancelAnimationFrame = (id) => void painters.delete(id);
  window.requestIdleCallback = (f) => set(() => f({ didTimeout: false, timeRemaining: () => 10 }), 0, false, []);
  window.cancelIdleCallback = window.clearTimeout;

  // Let everything already under way in the page finish.
  const turn = () => new Promise((done) => {
    const c = new MessageChannel();
    c.port1.onmessage = () => (c.port1.close(), done());
    c.port2.postMessage(0);
  });
  const settle = async () => { await turn(); await turn(); };
  const within = (promise, ms) => Promise.race([promise, new Promise((r) => wait(r, ms))]);
  const event = (el, names) => new Promise((done) => names.forEach((n) => el.addEventListener(n, done, { once: true })));

  // ---- Sound and video ----------------------------------------------------

  const media = HTMLMediaElement.prototype;
  const own = (name) => Object.getOwnPropertyDescriptor(media, name);
  const real = { pause: media.pause, time: own('currentTime'), duration: own('duration'), volume: own('volume'), muted: own('muted') };
  const states = new WeakMap();
  const playing = new Set();
  const heard = [];
  const state = (el) => {
    if (!states.has(el)) states.set(el, { at: 0, playing: false, ended: false, broken: false, line: null });
    return states.get(el);
  };
  const length = (el) => real.duration.get.call(el);
  // Write down what has been heard of `el` since it last started or jumped.
  const close = (el) => {
    const s = state(el);
    if (s.line && out > s.line.from) {
      heard.push({ ...s.line, until: out, volume: real.muted.get.call(el) ? 0 : real.volume.get.call(el) });
    }
    s.line = null;
  };
  const open = (el) => {
    const s = state(el);
    s.line = { src: el.currentSrc || el.src, video: el instanceof HTMLVideoElement, from: out, at: s.at };
  };
  const start = (el) => {
    const s = state(el);
    if (s.playing || s.broken) return;
    if (s.ended) s.at = 0;
    s.ended = false;
    s.playing = true;
    playing.add(el);
    open(el);
    el.dispatchEvent(new Event('play'));
    el.dispatchEvent(new Event('playing'));
  };
  const stop = (el) => {
    const s = state(el);
    if (!s.playing) return;
    close(el);
    s.playing = false;
    playing.delete(el);
    el.dispatchEvent(new Event('pause'));
  };
  media.play = function () {
    start(this);
    return state(this).broken ? Promise.reject(new DOMException('no such sound', 'NotSupportedError')) : Promise.resolve();
  };
  media.pause = function () { stop(this); };
  Object.defineProperty(media, 'paused', { configurable: true, get() { return !state(this).playing; } });
  Object.defineProperty(media, 'ended', { configurable: true, get() { return state(this).ended; } });
  Object.defineProperty(media, 'currentTime', {
    configurable: true,
    get() { return state(this).at; },
    set(t) {
      const s = state(this);
      close(this);
      s.at = Math.max(0, Number(t) || 0);
      s.ended = false;
      if (s.playing) open(this);
      s.moved = true;
    },
  });

  // Something that starts by itself is started here instead, before the
  // browser has loaded enough of it to do so.
  const adopt = () => {
    for (const el of document.querySelectorAll('video[autoplay], audio[autoplay]')) {
      el.removeAttribute('autoplay');
      real.pause.call(el);
      start(el);
    }
    for (const el of playing) {
      // Gone from the page with its slide. (The narration never was in it.)
      if (state(el).seen && !el.isConnected) stop(el);
      else if (el.isConnected) state(el).seen = true;
    }
  };

  const known = async (el) => {
    const s = state(el);
    if (el.readyState < 1 && !el.error) {
      await within(event(el, ['loadedmetadata', 'error']), 15000);
    }
    if (el.readyState < 1) {
      s.broken = true;
      stop(el);
    }
  };

  const play = (ms) => {
    for (const el of [...playing]) {
      const s = state(el);
      const end = length(el);
      s.at += ms / 1000;
      if (!(s.at >= end)) continue;
      if (el.loop && end > 0) {
        close(el);
        s.at = 0;
        open(el);
      } else {
        close(el);
        s.at = end;
        s.playing = false;
        s.ended = true;
        playing.delete(el);
        s.moved = true;
        el.dispatchEvent(new Event('ended'));
      }
    }
  };

  // Put each video on the picture it should show.
  const seek = async () => {
    let any = false;
    for (const el of document.querySelectorAll('video')) {
      const s = state(el);
      if (s.broken || !(s.playing || s.moved)) continue;
      s.moved = false;
      any = true;
      await known(el);
      if (s.broken) continue;
      if (burn) {
        // Its subtitles in the video's language, or the first it has.
        const all = [...el.textTracks];
        const one = all.find((t) => t.language === burn) ?? all[0];
        if (one) one.mode = 'showing';
      }
      const to = Math.max(0, Math.min(s.at, length(el) - 0.05));
      if (Math.abs(real.time.get.call(el) - to) > 0.001) {
        const there = event(el, ['seeked', 'error']);
        real.time.set.call(el, to);
        await within(there, 5000);
      }
    }
    return any;
  };

  // ---- What the page shows ------------------------------------------------

  let burn = null; // the language a video's own subtitles are drawn in, if they are
  let changed = true;
  let added = true;
  const look = new MutationObserver((list) => {
    changed = true;
    if (list.some((m) => m.type === 'childList' || m.attributeName === 'src' || m.attributeName === 'style')) added = true;
    adopt();
  });
  look.observe(document, { subtree: true, childList: true, characterData: true, attributes: true });
  addEventListener('load', () => (changed = true), true);

  // Wait until the pictures and fonts on the page can be drawn.
  const asked = new Set();
  const drawn = async () => {
    if (!added) return;
    added = false;
    const waits = [];
    for (const i of document.images) if (i.getAttribute('src')) waits.push(i.decode().catch(() => {}));
    for (const el of document.querySelectorAll('.scormcraft-player *')) {
      const css = getComputedStyle(el);
      for (const v of [css.backgroundImage, css.maskImage, css.borderImageSource]) {
        if (!v || v === 'none' || !v.includes('url(')) continue;
        for (const [, url] of v.matchAll(/url\("([^"]+)"\)/g)) {
          if (asked.has(url) || url.startsWith('#') || url.includes('/#')) continue;
          asked.add(url);
          const i = new Image();
          i.src = url;
          waits.push(i.decode().catch(() => {}));
        }
      }
    }
    await within(Promise.all(waits), 10000);
    await within(document.fonts.ready, 10000);
  };

  // CSS animations and transitions (slide transitions, mostly).
  const ages = new WeakMap();
  const animate = (ms) => {
    let any = false;
    for (const a of document.getAnimations()) {
      const age = ages.has(a) ? ages.get(a) + ms : 0;
      const end = a.effect ? Number(a.effect.getComputedTiming().endTime) : 0;
      ages.set(a, age);
      if (a.playState === 'finished') continue;
      any = true;
      a.pause();
      if (age >= end) a.finish();
      else a.currentTime = age;
    }
    return any;
  };

  // ---- For the recorder ---------------------------------------------------

  const slide = () => document.querySelector('[data-slide-id]')?.getAttribute('data-slide-id') ?? null;

  const run = async (ms) => {
    const end = now + ms;
    for (;;) {
      let next = null;
      for (const [id, t] of timers) if (t.at <= end + 0.01 && (!next || t.at < next[1].at)) next = [id, t];
      if (!next) break;
      const [id, t] = next;
      now = Math.max(now, Math.min(t.at, end));
      if (t.every) t.at += t.every;
      else timers.delete(id);
      if (typeof t.f === 'function') t.f(...t.args);
      await settle();
    }
    now = end;
    const due = painters;
    painters = new Map();
    for (const f of due.values()) f(now);
    await settle();
  };

  // ---- What a learner does ------------------------------------------------

  let acts = {}; // by slide, as answers.rs has them
  let here = null; // the slide they are for, how long it has been up, and the next
  let since = 0;
  let next = 0;
  const missed = new Set();

  const target = (act) => {
    const q = act.question && [...document.querySelectorAll('[data-question]')].find((e) => e.dataset.question === act.question);
    switch (act.do) {
      case 'check': return q?.querySelectorAll('input')[act.n];
      case 'type': return q?.querySelector('input[type=text]');
      case 'lift': return document.getElementById(`scormcraft-tile-${act.tile}`);
      case 'put': return q?.querySelectorAll('.scormcraft-place')[act.n]?.querySelector('.scormcraft-put');
      case 'submit': return q?.querySelector('.scormcraft-question-footer button');
      case 'click': return [...document.querySelectorAll('[data-id]')].find((e) => e.dataset.id === act.block);
      case 'goOn': return document.querySelector('.scormcraft-feedback-dialog .scormcraft-modal-actions button:last-child');
    }
  };
  const act = (what) => {
    const el = target(what);
    if (!el) {
      if (what.do !== 'goOn') missed.add(here);
      return;
    }
    // A long question scrolls to what is being done.
    if (what.question) el.scrollIntoView({ block: 'nearest' });
    if (what.do === 'type') {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el, what.text);
      el.dispatchEvent(new Event('input', { bubbles: true }));
    } else {
      el.click();
    }
  };
  const live = async () => {
    const now = slide();
    if (now !== here) {
      here = now;
      since = 0;
      next = 0;
      return;
    }
    since += FRAME;
    const due = acts[here] ?? [];
    while (next < due.length && due[next].at <= since) {
      act(due[next++]);
      await settle();
    }
  };

  window.__scormcraftVideo = {
    // What to do on each slide, and the language videos show subtitles in.
    direct(list, language) {
      acts = list;
      burn = language;
    },
    // The slides where something couldn't be done.
    missed: () => [...missed],
    // While the course loads: whether its first slide can be drawn.
    async ready(nudge) {
      await run(nudge ? 1 : 0);
      if (!document.querySelector('.scormcraft-scaler')) {
        const said = document.querySelector('.scormcraft-error');
        return { ready: false, error: said ? said.textContent : null };
      }
      adopt();
      await drawn();
      animate(0);
      await seek();
      changed = true;
      return { ready: true, error: null };
    },
    // Go on by up to `most` frames, stopping at the first that looks different.
    // Slides in `skip` pass without taking any of the video's time.
    async frames(most, skip) {
      let frames = 0;
      let skipped = 0;
      let moved = changed;
      changed = false;
      const was = slide();
      while (frames + skipped < most && !moved) {
        for (const el of [...playing]) await known(el);
        await run(FRAME);
        play(FRAME);
        await live();
        await settle();
        const left = skip.includes(slide());
        await drawn();
        const active = animate(FRAME);
        const video = await seek();
        await settle();
        if (left) skipped++;
        else { frames++; out += FRAME; }
        moved = changed || active || video || slide() !== was;
        changed = false;
        if (left) moved = slide() !== was;
      }
      return { frames, skipped, moved, slide: slide() };
    },
    // Everything heard so far, with times in ms and places in the sound in s.
    heard() {
      for (const el of [...playing]) { close(el); open(el); }
      return heard;
    },
  };
})();
