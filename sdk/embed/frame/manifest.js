// What a package's imsmanifest.xml says there is to open.

import { MAX_NAME, MAX_PARTS } from './record.js';

const named = (node, name) => [...node.children].filter((c) => c.localName === name);
const deep = (node, name) => [...node.getElementsByTagNameNS('*', name)];
const words = (node) => node?.textContent.trim() ?? '';
const attr = (node, name) => [...node.attributes].find((a) => a.localName === name)?.value ?? null;
const share = (s) => (s !== '' && Number.isFinite(Number(s)) ? Number(s) : null);

/**
 * The parts of a package, in order: `{ id, title, href, about }`, and whether
 * they are SCORM 1.2 (`old`). `inside(href, from)` turns a page's address into
 * one that is sure to be in the package, or null.
 */
export function readManifest(xml, inside) {
  const doc = new DOMParser().parseFromString(xml, 'text/xml');
  const root = doc.documentElement;
  if (!root || root.localName !== 'manifest' || deep(doc, 'parsererror').length) throw new Error('its imsmanifest.xml can’t be read');
  const version = words(deep(root, 'schemaversion')[0]);
  const old = /1\.2/.test(version) || !(/2004|1\.3/.test(version) || /adlcp_v1p3|imsss/.test(xml));
  const base = (node) => (node ? base(node.parentElement) + (node.getAttributeNS('http://www.w3.org/XML/1998/namespace', 'base') ?? '') : '');
  const pages = new Map(deep(root, 'resource').map((r) => [attr(r, 'identifier'), { href: attr(r, 'href'), base: base(r) }]));
  const all = named(root, 'organizations')[0];
  const some = all ? named(all, 'organization') : [];
  const org = some.find((o) => attr(o, 'identifier') === attr(all, 'default')) ?? some[0];
  const shared = new Map(deep(root, 'sequencing').map((s) => [attr(s, 'ID'), s]));
  const parts = [];
  // Its own id, unless that can't be one: too long, taken, or a word JavaScript keeps for itself.
  const idOf = (item) => {
    const id = attr(item, 'identifier');
    return id && id.length <= MAX_NAME && id !== '__proto__' && !parts.some((p) => p.id === id) ? id : `part-${parts.length + 1}`;
  };
  const walk = (node, depth) => {
    for (const item of named(node, 'item')) {
      const page = pages.get(attr(item, 'identifierref'));
      const url = page?.href ? inside(page.base + page.href + parameters(page.href, attr(item, 'parameters'))) : null;
      if (url && parts.length < MAX_PARTS) parts.push({ id: idOf(item), title: words(named(item, 'title')[0]), href: url, about: about(item, old, shared) });
      if (depth < 32) walk(item, depth + 1);
    }
  };
  if (org) walk(org, 0);
  // Without an organization a package is still its first page.
  if (!parts.length) {
    const page = [...pages.values()].find((p) => p.href && inside(p.base + p.href));
    if (!page) throw new Error('its imsmanifest.xml has nothing to open');
    parts.push({ id: 'course', title: '', href: inside(page.base + page.href), about: {} });
  }
  return { old, title: org ? words(named(org, 'title')[0]) : '', parts };
}

function parameters(href, extra) {
  const p = (extra ?? '').replace(/^[?&]+/, '');
  if (!p) return '';
  return p.startsWith('#') ? p : (href.includes('?') ? '&' : '?') + p;
}

function about(item, old, shared) {
  const own = (name) => words(named(item, name)[0]);
  const out = { launchData: own(old ? 'datafromlms' : 'dataFromLMS') };
  if (old) {
    const m = share(own('masteryscore'));
    if (m !== null) out.mastery = m;
    return out;
  }
  const limit = named(item, 'completionThreshold')[0];
  if (limit) {
    const least = share(attr(limit, 'minProgressMeasure') ?? words(limit));
    if (attr(limit, 'completedByMeasure') !== 'false' && least !== null) out.threshold = least;
  }
  const own2 = named(item, 'sequencing')[0];
  for (const s of [own2, own2 && shared.get(attr(own2, 'IDRef'))]) {
    const goal = s && deep(s, 'primaryObjective')[0];
    if (goal && attr(goal, 'satisfiedByMeasure') === 'true') {
      out.mastery = (share(words(named(goal, 'minNormalizedMeasure')[0])) ?? 1) * 100;
      break;
    }
  }
  return out;
}
