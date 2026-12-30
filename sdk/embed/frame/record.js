// What is kept of a learner in a course, and what it comes to. The app's side
// (../index.js) and the frame share it; crates/embed reads the same in Rust.
//
// It comes from the learner's browser, so nothing in it is taken on trust: what
// isn't as it should be is left out.

export const FORMAT = 1;
/** Most values one part of a course may keep, and most characters of a value. */
export const MAX_VALUES = 20_000;
export const MAX_VALUE = 64_000;
/** Most characters of a value's name, and of a part's id. */
export const MAX_NAME = 200;
/**
 * Most characters a record's values come to, by `cost`. As JSON it then always
 * stays under the 8 MB that crates/embed takes.
 */
export const MAX_TOTAL = 1_000_000;
/** What a value takes of that, with its name and the JSON around it. */
export const cost = (name, value) => name.length + value.length + 6;
export const costOf = (values) => Object.entries(values).reduce((n, [k, v]) => n + cost(k, v), 0);
/** Most parts (SCOs) a course may have. */
export const MAX_PARTS = 500;

const object = (v) => (v !== null && typeof v === 'object' && !Array.isArray(v) ? v : {});
const share = (v) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(100, Math.max(0, v)) : null);
const time = (v) => (typeof v === 'number' && Number.isFinite(v) && v > 0 ? v : 0);
const yes = (v) => (typeof v === 'boolean' ? v : null);

/** A record with only what one can hold. `null` when `saved` isn't one. */
export function clean(saved) {
  const from = object(saved);
  if (from.format !== FORMAT) return null;
  const parts = {};
  let room = MAX_TOTAL;
  const fits = (k, v) => typeof v === 'string' && v.length <= MAX_VALUE && k.length <= MAX_NAME && (room -= cost(k, v)) >= 0;
  for (const [id, raw] of Object.entries(object(from.parts)).slice(0, MAX_PARTS)) {
    if (id === '__proto__' || id.length > MAX_NAME) continue;
    const p = object(raw);
    const values = Object.entries(object(p.values)).slice(0, MAX_VALUES).filter(([k, v]) => k !== '__proto__' && fits(k, v));
    parts[id] = {
      values: Object.fromEntries(values), completed: p.completed === true, passed: yes(p.passed), score: share(p.score), seconds: time(p.seconds),
      suspended: p.suspended === true, firstTry: yes(p.firstTry),
    };
  }
  return {
    format: FORMAT,
    attempt: count(from.attempt),
    all: Number.isInteger(from.all) && from.all > 0 ? Math.min(from.all, MAX_PARTS) : 1,
    at: typeof from.at === 'string' && from.at.length <= MAX_NAME ? from.at : null,
    best: attemptOf(from.best),
    parts,
  };
}

const count = (v) => (Number.isInteger(v) && v > 0 ? v : 1);

/** How an attempt went, in short. */
function attemptOf(raw) {
  if (raw === null || typeof raw !== 'object') return null;
  return { attempt: count(raw.attempt), completed: raw.completed === true, passed: yes(raw.passed), score: share(raw.score) };
}

/** The better of two attempts: passed, else completed, else by score. The earlier one if they are alike. */
function better(a, b) {
  if (!a) return b;
  const rank = (t) => [t.passed === true ? 1 : 0, t.completed ? 1 : 0, t.score ?? -1];
  const [x, y] = [rank(a), rank(b)];
  const at = x.findIndex((n, i) => n !== y[i]);
  return at >= 0 && y[at] > x[at] ? b : a;
}

/** A record to start with: of the first attempt, or of the one after `had`, which keeps how the best went. */
export const startOf = (had) => ({ format: FORMAT, attempt: had ? had.attempt + 1 : 1, all: 1, at: null, best: had ? resultOf(had).best : null, parts: {} });

/**
 * What a record comes to. A course of several parts is completed when all of
 * them are, passed when none is failed, and scored by their average.
 */
export function resultOf(saved) {
  const r = clean(saved) ?? { attempt: 1, all: 1, best: null, parts: {} };
  const parts = Object.values(r.parts);
  const completed = parts.length >= r.all && parts.every((p) => p.completed);
  const judged = parts.map((p) => p.passed).filter((p) => p !== null);
  const scores = parts.map((p) => p.score).filter((s) => s !== null);
  const tries = parts.map((p) => p.firstTry).filter((t) => t !== null);
  const passed = judged.includes(false) ? false : judged.length && (completed || r.all === 1) ? true : null;
  const score = scores.length ? Math.round((scores.reduce((a, b) => a + b, 0) / scores.length) * 100) / 100 : null;
  return {
    completed,
    passed,
    score,
    seconds: Math.round(parts.reduce((a, p) => a + p.seconds, 0)),
    attempt: r.attempt,
    retake: r.attempt > 1,
    firstTry: tries.length ? r.attempt === 1 && !tries.includes(false) : null,
    best: better(r.best, { attempt: r.attempt, completed, passed, score }),
  };
}
