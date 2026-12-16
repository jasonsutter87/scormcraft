// What the Mac app's Rust asks of its window: the page work the browser
// build does through web-sys. Installed once per window as `window.scormcraft`.
(() => {
  if (window.scormcraft) return;
  const FOCUSABLE = 'a[href],button:not([disabled]),input:not([disabled]):not([type=hidden]),select:not([disabled]),textarea:not([disabled]),[tabindex]:not([tabindex="-1"])';
  const returns = new Map();
  const openers = new Map();
  const byId = (id) => document.getElementById(id);
  const visible = (root, sel) => [...root.querySelectorAll(sel)].filter((e) => e.getClientRects().length > 0);
  const onKeys = (root, handler) => {
    if (root.hasAttribute('data-scormcraft-keys')) return;
    root.setAttribute('data-scormcraft-keys', '');
    root.addEventListener('keydown', handler);
  };
  const origin = () => {
    const el = document.activeElement;
    if (!el) return null;
    const menu = el.closest('[role="menu"]');
    return (menu && openers.get(menu.id)) || el;
  };
  window.scormcraft = {
    remember(token) {
      const el = origin();
      if (el) returns.set(token, el);
    },
    restore(token) {
      const el = returns.get(token);
      returns.delete(token);
      if (el && el.isConnected) el.focus();
    },
    trap(id) {
      const root = byId(id);
      if (!root) return;
      onKeys(root, (e) => {
        if (e.key !== 'Tab') return;
        const all = visible(root, FOCUSABLE);
        if (!all.length) { e.preventDefault(); root.focus(); return; }
        const first = all[0], last = all[all.length - 1], at = document.activeElement;
        if (e.shiftKey && (at === first || at === root)) { e.preventDefault(); last.focus(); }
        else if (!e.shiftKey && at === last) { e.preventDefault(); first.focus(); }
      });
    },
    menu(id, opener) {
      const root = byId(id);
      if (!root) return;
      for (const k of [...openers.keys()]) if (!byId(k)) openers.delete(k);
      const el = returns.get(opener);
      if (el) openers.set(id, el);
      const ITEMS = '[role="menuitem"]:not([disabled])';
      const first = visible(root, ITEMS)[0];
      if (first) first.focus();
      onKeys(root, (e) => {
        const all = visible(root, ITEMS), n = all.length;
        if (!n) return;
        const at = all.indexOf(document.activeElement);
        const next = (step) => (at < 0 ? (step > 0 ? 0 : n - 1) : (at + step + n) % n);
        let to;
        if (e.key === 'ArrowDown' || (e.key === 'Tab' && !e.shiftKey)) to = next(1);
        else if (e.key === 'ArrowUp' || (e.key === 'Tab' && e.shiftKey)) to = next(-1);
        else if (e.key === 'Home') to = 0;
        else if (e.key === 'End') to = n - 1;
        else return;
        e.preventDefault();
        all[to].focus();
      });
    },
    refocus(id, fallback) {
      if (document.activeElement && document.activeElement.id === id) {
        setTimeout(() => { const el = document.querySelector(fallback); if (el) el.focus(); }, 0);
      }
    },
    selectAll(id) {
      const el = byId(id);
      if (!el) return;
      el.focus();
      const range = document.createRange();
      range.selectNodeContents(el);
      const sel = window.getSelection();
      sel.removeAllRanges();
      sel.addRange(range);
    },
    blur(id) { const el = byId(id); if (el) el.blur(); },
    typed(id) { const el = byId(id); return el ? [el.innerHTML, el.offsetHeight] : null; },
    anchor(id) {
      const el = byId(id);
      if (el) { const r = el.getBoundingClientRect(); return [r.left + 8, r.top + 8]; }
      return [window.innerWidth / 2, window.innerHeight / 2];
    },
    capture(id, pointer) { const el = byId(id); if (el) try { el.setPointerCapture(pointer); } catch (_) {} },
    overflowsRight(id) { const el = byId(id); return !!el && el.getBoundingClientRect().right > window.innerWidth; },
    // A selector's box, in client pixels.
    rect(sel) {
      const el = document.querySelector(sel);
      if (!el) return null;
      const r = el.getBoundingClientRect();
      return { left: r.left, top: r.top, width: r.width, height: r.height, right: r.right, bottom: r.bottom };
    },
    // Every element matching `sel`: its attributes `attrs` and its box.
    boxes(sel, attrs) {
      return [...document.querySelectorAll(sel)].map((el) => {
        const r = el.getBoundingClientRect();
        const a = {};
        for (const k of attrs || []) a[k] = el.getAttribute(k);
        return { attrs: a, left: r.left, top: r.top, width: r.width, height: r.height };
      });
    },
    size() { return [window.innerWidth, window.innerHeight]; },
    // Save `bytes` (base64) as a file the user picks; through the app's
    // save dialog, not the web view.
    focusSelector(sel) { const el = document.querySelector(sel); if (el) el.focus(); },
  };
})();
