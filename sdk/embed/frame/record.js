// What is kept of a learner in a course, and what it comes to. The app's side
// (../index.js) and the frame share it; crates/embed reads the same in Rust.
//
// It comes from the learner's browser, so nothing in it is taken on trust: what
// isn't as it should be is left out.

export const FORMAT = 1;
/** Most values one part of a course may keep, and most characters of a value. */
export const MAX_VALUES = 20_000;
export const MAX_VALUE = 64_000;
/** Most characters a record's values come to. */
export const MAX_TOTAL = 4_000_000;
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
  const fits = (v) => typeof v === 'string' && v.length <= MAX_VALUE && (room -= v.length) >= 0;
  for (const [id, raw] of Object.entries(object(from.parts)).slice(0, MAX_PARTS)) {
    if (id === '__proto__') continue;
    const p = object(raw);
    const values = Object.entries(object(p.values)).filter(([k, v]) => k !== '__proto__' && fits(v)).slice(0, MAX_VALUES);
    parts[id] = {
      values: Object.fromEntries(values), completed: p.completed === true, passed: yes(p.passed), score: share(p.score), seconds: time(p.seconds),
      suspended: p.suspended === true, firstTry: yes(p.firstTry),
    };
  }
  return {
    format: FORMAT,
    attempt: Number.isInteger(from.attempt) && from.attempt > 0 ? from.attempt : 1,
    all: Number.isInteger(from.all) && from.all > 0 ? Math.min(from.all, MAX_PARTS) : 1,
    at: typeof from.at === 'string' ? from.at : null,
    parts,
  };
}

/**
 * What a record comes to. A course of several parts is completed when all of
 * them are, passed when none is failed, and scored by their average.
 */
export function resultOf(saved) {
  const r = clean(saved) ?? { attempt: 1, all: 1, parts: {} };
  const parts = Object.values(r.parts);
  const completed = parts.length >= r.all && parts.every((p) => p.completed);
  const judged = parts.map((p) => p.passed).filter((p) => p !== null);
  const scores = parts.map((p) => p.score).filter((s) => s !== null);
  const tries = parts.map((p) => p.firstTry).filter((t) => t !== null);
  return {
    completed,
    passed: judged.includes(false) ? false : judged.length && (completed || r.all === 1) ? true : null,
    score: scores.length ? Math.round((scores.reduce((a, b) => a + b, 0) / scores.length) * 100) / 100 : null,
    seconds: Math.round(parts.reduce((a, p) => a + p.seconds, 0)),
    attempt: r.attempt,
    retake: r.attempt > 1,
    firstTry: tries.length ? r.attempt === 1 && !tries.includes(false) : null,
  };
}
