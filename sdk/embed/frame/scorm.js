// The LMS's part of SCORM: the API object a package looks for, for SCORM 1.2
// (RTE 3.4) and SCORM 2004 4th edition (RTE 4.2). It does no input or output,
// so it runs in a test as it does in a page.
//
// Where the standards and common packages differ it is on the package's side:
// texts may be longer than SCORM 1.2 allows, and a number may be given for a
// string. What it can't make sense of is refused with the standard's code.

import { cost, costOf, MAX_NAME, MAX_TOTAL, MAX_VALUE, MAX_VALUES } from './record.js';

const word = (...all) => (v) => all.includes(v);
const number = (min = -Infinity, max = Infinity) => (v) => v.length <= 64 && /^[-+]?(\d+(\.\d*)?|\.\d+)$/.test(v) && Number(v) >= min && Number(v) <= max;
const text = (v) => v.length <= MAX_VALUE;
const clock = (v) => v.length <= 64 && /^\d{1,4}:\d{1,2}:\d{1,2}(\.\d+)?$/.test(v);
const span = (v) => v.length <= 64 && /^P(?=.)(\d+Y)?(\d+M)?(\d+D)?(T(?=.)(\d+H)?(\d+M)?(\d+(\.\d+)?S)?)?$/.test(v);
const empty = (ok) => (v) => v === '' || ok(v);

// Each element: r may be read, w may be written, and what may be written. In a
// name, n is a place in a list.
const R = { r: true };
const rw = (ok) => ({ r: true, w: true, ok });
const w = (ok) => ({ w: true, ok });

const STATUS_12 = ['passed', 'completed', 'failed', 'incomplete', 'browsed'];
const RESULT = (v) => ['correct', 'incorrect', 'wrong', 'unanticipated', 'neutral'].includes(v) || number()(v);
const score = (base, ok) => ({ [`${base}.raw`]: rw(ok), [`${base}.min`]: rw(ok), [`${base}.max`]: rw(ok) });

const MODEL_12 = {
  'cmi.core.student_id': R, 'cmi.core.student_name': R, 'cmi.core.credit': R, 'cmi.core.entry': R, 'cmi.core.total_time': R, 'cmi.core.lesson_mode': R,
  'cmi.core.lesson_location': rw(text), 'cmi.core.lesson_status': rw(word(...STATUS_12)), ...score('cmi.core.score', empty(number())),
  'cmi.core.exit': w(word('time-out', 'suspend', 'logout', '')), 'cmi.core.session_time': w(clock),
  'cmi.suspend_data': rw(text), 'cmi.launch_data': R, 'cmi.comments': rw(text), 'cmi.comments_from_lms': R,
  'cmi.objectives.n.id': rw(text), ...score('cmi.objectives.n.score', empty(number())), 'cmi.objectives.n.status': rw(word(...STATUS_12, 'not attempted')),
  'cmi.student_data.mastery_score': R, 'cmi.student_data.max_time_allowed': R, 'cmi.student_data.time_limit_action': R,
  'cmi.student_preference.audio': rw(number(-1, 100)), 'cmi.student_preference.language': rw(text), 'cmi.student_preference.speed': rw(number(-100, 100)), 'cmi.student_preference.text': rw(number(-1, 1)),
  'cmi.interactions.n.id': w(text), 'cmi.interactions.n.objectives.n.id': w(text), 'cmi.interactions.n.time': w(text), 'cmi.interactions.n.type': w(text),
  'cmi.interactions.n.correct_responses.n.pattern': w(text), 'cmi.interactions.n.weighting': w(number()), 'cmi.interactions.n.student_response': w(text),
  'cmi.interactions.n.result': w(RESULT), 'cmi.interactions.n.latency': w(clock),
};

const COMPLETION = word('completed', 'incomplete', 'not attempted', 'unknown');
const SUCCESS = word('passed', 'failed', 'unknown');
const KINDS = word('true-false', 'choice', 'fill-in', 'long-fill-in', 'likert', 'matching', 'performance', 'sequencing', 'numeric', 'other');

const MODEL_2004 = {
  'cmi._version': R, 'cmi.learner_id': R, 'cmi.learner_name': R, 'cmi.credit': R, 'cmi.entry': R, 'cmi.total_time': R, 'cmi.mode': R, 'cmi.launch_data': R,
  'cmi.completion_threshold': R, 'cmi.scaled_passing_score': R, 'cmi.max_time_allowed': R, 'cmi.time_limit_action': R,
  'cmi.location': rw(text), 'cmi.completion_status': rw(COMPLETION), 'cmi.success_status': rw(SUCCESS), 'cmi.progress_measure': rw(number(0, 1)),
  'cmi.score.scaled': rw(number(-1, 1)), ...score('cmi.score', number()),
  'cmi.exit': w(word('time-out', 'suspend', 'logout', 'normal', '')), 'cmi.session_time': w(span), 'cmi.suspend_data': rw(text),
  'cmi.comments_from_learner.n.comment': rw(text), 'cmi.comments_from_learner.n.location': rw(text), 'cmi.comments_from_learner.n.timestamp': rw(text),
  'cmi.comments_from_lms.n.comment': R, 'cmi.comments_from_lms.n.location': R, 'cmi.comments_from_lms.n.timestamp': R,
  'cmi.learner_preference.audio_level': rw(number(0)), 'cmi.learner_preference.language': rw(text), 'cmi.learner_preference.delivery_speed': rw(number(0)), 'cmi.learner_preference.audio_captioning': rw(word('-1', '0', '1')),
  'cmi.objectives.n.id': rw(text), 'cmi.objectives.n.score.scaled': rw(number(-1, 1)), ...score('cmi.objectives.n.score', number()),
  'cmi.objectives.n.success_status': rw(SUCCESS), 'cmi.objectives.n.completion_status': rw(COMPLETION), 'cmi.objectives.n.progress_measure': rw(number(0, 1)), 'cmi.objectives.n.description': rw(text),
  'cmi.interactions.n.id': rw(text), 'cmi.interactions.n.type': rw(KINDS), 'cmi.interactions.n.objectives.n.id': rw(text), 'cmi.interactions.n.timestamp': rw(text),
  'cmi.interactions.n.correct_responses.n.pattern': rw(text), 'cmi.interactions.n.weighting': rw(number()), 'cmi.interactions.n.learner_response': rw(text),
  'cmi.interactions.n.result': rw(RESULT), 'cmi.interactions.n.latency': rw(span), 'cmi.interactions.n.description': rw(text),
  'adl.nav.request': rw((v) => /^(\{target=[^{}]{1,4000}\}(choice|jump)|continue|previous|exit|exitAll|abandon|abandonAll|suspendAll|_none_)$/.test(v)),
  'adl.nav.request_valid.continue': R, 'adl.nav.request_valid.previous': R,
};

const CODES = {
  '1.2': { init: '301', again: '101', ended: '301', argument: '201', unknown: '401', child: '202', count: '203', readOnly: '403', writeOnly: '404', value: '405', full: '101', unset: '0', order: '201', keyword: '402' },
  2004: { init: '122', again: '103', ended: '123', argument: '201', unknown: '401', child: '301', count: '301', readOnly: '404', writeOnly: '405', value: '406', full: '351', unset: '403', order: '351', keyword: '404' },
};
const SAID = {
  0: 'No error', 101: 'General exception', 103: 'Already initialized', 104: 'Content instance terminated', 112: 'Termination before initialization', 113: 'Termination after termination',
  122: 'Retrieve data before initialization', 123: 'Retrieve data after termination', 132: 'Store data before initialization', 133: 'Store data after termination',
  142: 'Commit before initialization', 143: 'Commit after termination', 201: 'Invalid argument', 202: 'Element cannot have children', 203: 'Element not an array', 301: 'General get failure',
  351: 'General set failure', 401: 'Undefined data model element', 402: 'Invalid set value, element is a keyword', 403: 'Data model element value not initialized', 404: 'Data model element is read only', 405: 'Data model element is write only', 406: 'Data model element type mismatch',
};
const SAID_12 = { 301: 'Not initialized', 401: 'Not implemented', 403: 'Element is read only', 404: 'Element is write only', 405: 'Incorrect data type' };

const model = (old) => (old ? MODEL_12 : MODEL_2004);
/** `cmi.objectives.0.id` as the model has it: `cmi.objectives.n.id`. */
const shape = (name) => (name.length > MAX_NAME ? '' : name.replace(/\.\d{1,5}(?=\.|$)/g, '.n'));

/** The names right under `parent`, as `_children` lists them. */
function children(all, parent) {
  const under = new Set(Object.keys(all).filter((k) => k.startsWith(`${parent}.`)).map((k) => k.slice(parent.length + 1).split('.')[0]));
  // A list's are those of what is in it.
  if (under.has('n')) return children(all, `${parent}.n`);
  return under.size ? [...under].filter((k) => k !== '_version').join(',') : null;
}

export function secondsOf(t) {
  if (!t) return 0;
  if (!t.startsWith('P')) {
    const [h, m, s] = t.split(':').map(Number);
    return h * 3600 + m * 60 + s;
  }
  const [, y, mo, d, h, m, s] = /^P(?:(\d+)Y)?(?:(\d+)M)?(?:(\d+)D)?(?:T(?:(\d+)H)?(?:(\d+)M)?(?:([\d.]+)S)?)?$/.exec(t) ?? [];
  return Number(y ?? 0) * 31_536_000 + Number(mo ?? 0) * 2_592_000 + Number(d ?? 0) * 86_400 + Number(h ?? 0) * 3600 + Number(m ?? 0) * 60 + Number(s ?? 0);
}

function timeOf(seconds, old) {
  const cs = Math.round(Math.min(Math.max(seconds, 0), 35_999_999) * 100);
  const [h, m, s] = [Math.floor(cs / 360_000), Math.floor(cs / 6000) % 60, (cs % 6000) / 100];
  if (!old) return `PT${h}H${m}M${s.toFixed(2)}S`;
  return `${String(Math.min(h, 9999)).padStart(4, '0')}:${String(m).padStart(2, '0')}:${s.toFixed(2).padStart(5, '0')}`;
}

/**
 * One launch of one part of a course.
 *
 * `part` is what is kept of it (see record.js), and is changed as the package
 * reports. `about` is what the manifest says of it: `mastery` (0 to 100),
 * `launchData`, `threshold` (how much is complete, 0 to 1), and whether there
 * is a `next` and a `previous` part. `room` is how much it may keep. `changed(now)` is called after each
 * change, with `now` when the package asked for it to be saved: `flush` then puts
 * the package's data in the part. `ended(nav)` is called once, when the package
 * ends its session, with where it wants to go.
 */
export class Session {
  constructor({ old, part, about = {}, room = MAX_TOTAL, learner = {}, changed = () => {}, ended = () => {}, now = () => Date.now() }) {
    Object.assign(this, { old, part, about, room, changed, ended, now });
    this.all = model(old);
    this.codes = CODES[old ? '1.2' : '2004'];
    this.state = 'new';
    this.error = '0';
    this.before = part.seconds;
    this.began = null;
    const again = Object.keys(part.values).length > 0;
    // A 2004 package that didn't ask to be suspended is done with what it kept.
    // What the learner had achieved stays in the part. SCORM 1.2 says nothing
    // of it, and packages count on finding their data.
    const values = !old && !part.suspended ? {} : part.values;
    this.values = new Map(Object.entries(values).filter(([k]) => Object.hasOwn(this.all, shape(k)) && this.all[shape(k)].w));
    this.values.delete('adl.nav.request');
    for (const gone of ['cmi.core.exit', 'cmi.exit', 'cmi.core.session_time', 'cmi.session_time']) this.values.delete(gone);
    this.size = costOf(Object.fromEntries(this.values));
    this.counts = new Map();
    for (const k of this.values.keys()) this.count(k);
    const entry = part.suspended ? 'resume' : again && old ? '' : 'ab-initio';
    const id = String(learner.id ?? 'learner');
    const name = String(learner.name ?? '');
    const mastery = about.mastery ?? null;
    this.given = new Map(Object.entries(old ? {
      'cmi.core.student_id': id, 'cmi.core.student_name': name, 'cmi.core.credit': 'credit', 'cmi.core.lesson_mode': 'normal', 'cmi.core.entry': entry, 'cmi.core.total_time': timeOf(part.seconds, true),
      'cmi.core.lesson_status': 'not attempted', 'cmi.launch_data': about.launchData ?? '', 'cmi.comments_from_lms': '', 'cmi.student_data.mastery_score': mastery === null ? '' : String(mastery),
      'cmi.student_data.max_time_allowed': '', 'cmi.student_data.time_limit_action': '', 'cmi.student_preference.audio': '0', 'cmi.student_preference.language': '', 'cmi.student_preference.speed': '0', 'cmi.student_preference.text': '0',
    } : {
      'cmi._version': '1.0', 'cmi.learner_id': id, 'cmi.learner_name': name, 'cmi.credit': 'credit', 'cmi.mode': 'normal', 'cmi.entry': entry, 'cmi.total_time': timeOf(part.seconds, false),
      'cmi.completion_status': 'unknown', 'cmi.success_status': 'unknown', 'adl.nav.request': '_none_', 'cmi.time_limit_action': 'continue,no message',
      'adl.nav.request_valid.continue': String(!!about.next), 'adl.nav.request_valid.previous': String(!!about.previous),
      'cmi.learner_preference.audio_level': '1', 'cmi.learner_preference.language': '', 'cmi.learner_preference.delivery_speed': '1', 'cmi.learner_preference.audio_captioning': '0',
      ...(about.launchData ? { 'cmi.launch_data': about.launchData } : {}),
      ...(mastery === null ? {} : { 'cmi.scaled_passing_score': String(mastery / 100) }),
      ...(about.threshold === undefined ? {} : { 'cmi.completion_threshold': String(about.threshold) }),
    }));
  }

  /** The object the package looks for on this window or one above it. */
  api() {
    const f = {
      start: (a) => this.start(a), end: (a) => this.end(a), get: (n) => this.get(String(n)), set: (n, v) => this.set(String(n), String(v)), commit: (a) => this.commit(a),
      last: () => this.error, said: (c) => this.said(c), more: (c) => this.said(c === '' || c === undefined ? this.error : c),
    };
    const api = this.old
      ? { LMSInitialize: f.start, LMSFinish: f.end, LMSGetValue: f.get, LMSSetValue: f.set, LMSCommit: f.commit, LMSGetLastError: f.last, LMSGetErrorString: f.said, LMSGetDiagnostic: f.more }
      : { version: '1.0', Initialize: f.start, Terminate: f.end, GetValue: f.get, SetValue: f.set, Commit: f.commit, GetLastError: f.last, GetErrorString: f.said, GetDiagnostic: f.more };
    // A SCORMCraft course also says how its questions went.
    return Object.freeze({ ...api, ScormcraftQuestions: (json) => this.questions(json) });
  }

  said(code) {
    return (this.old && SAID_12[code]) || SAID[code] || '';
  }

  fail(code, back = 'false') {
    this.error = code;
    return back;
  }

  start(arg) {
    if (arg !== '' && arg !== undefined && arg !== null) return this.fail(this.codes.argument);
    if (this.state !== 'new') return this.fail(this.state === 'running' ? this.codes.again : this.old ? '101' : '104');
    this.state = 'running';
    this.began = this.now();
    this.error = '0';
    return 'true';
  }

  get(name) {
    if (this.state !== 'running') return this.fail(this.state === 'new' ? this.codes.init : this.codes.ended, '');
    this.error = '0';
    const list = /^(.+)\.(_children|_count)$/.exec(name);
    if (list) {
      const parent = shape(list[1]);
      const isList = Object.keys(this.all).some((k) => k.startsWith(`${parent}.n.`));
      if (list[2] === '_count') return isList ? String(this.counts.get(list[1]) ?? 0) : this.fail(this.codes.count, '');
      return children(this.all, parent) ?? this.fail(Object.hasOwn(this.all, parent) ? this.codes.child : this.codes.unknown, '');
    }
    const target = /^adl\.nav\.request_valid\.(choice|jump)\./.test(name);
    if (target && !this.old) return 'unknown';
    const m = Object.hasOwn(this.all, shape(name)) ? this.all[shape(name)] : null;
    if (!m) return this.fail(this.codes.unknown, '');
    if (!m.r) return this.fail(this.codes.writeOnly, '');
    const judged = this.judged(name);
    if (judged) return judged;
    const value = this.values.get(name) ?? this.given.get(name);
    if (value === undefined) return this.fail(this.codes.unset, '');
    return value;
  }

  /** The statuses 2004 has the LMS work out, when the manifest says how. */
  judged(name) {
    if (this.old) return null;
    const { mastery, threshold } = this.about;
    if (name === 'cmi.success_status' && mastery !== undefined && mastery !== null) {
      const scaled = this.values.get('cmi.score.scaled');
      return scaled === undefined ? 'unknown' : Number(scaled) * 100 >= mastery ? 'passed' : 'failed';
    }
    if (name === 'cmi.completion_status' && threshold !== undefined) {
      const done = this.values.get('cmi.progress_measure');
      return done === undefined ? 'unknown' : Number(done) >= threshold ? 'completed' : 'incomplete';
    }
    return null;
  }

  count(name) {
    for (const m of name.matchAll(/\.(\d+)(?=\.)/g)) {
      const list = name.slice(0, m.index);
      this.counts.set(list, Math.max(this.counts.get(list) ?? 0, Number(m[1]) + 1));
    }
  }

  set(name, value) {
    if (this.state !== 'running') return this.fail(this.old ? '301' : this.state === 'new' ? '132' : '133');
    if (/\.(_children|_count)$/.test(name)) return this.fail(this.codes.keyword);
    const m = Object.hasOwn(this.all, shape(name)) ? this.all[shape(name)] : null;
    if (!m) return this.fail(this.codes.unknown);
    if (!m.w) return this.fail(this.codes.readOnly);
    if (!m.ok(value)) return this.fail(this.codes.value);
    // A list is filled from the start, without gaps.
    for (const i of name.matchAll(/\.(\d+)(?=\.)/g)) {
      if (Number(i[1]) > (this.counts.get(name.slice(0, i.index)) ?? 0)) return this.fail(this.codes.order);
    }
    const had = this.values.get(name);
    const size = this.size + cost(name, value) - (had === undefined ? 0 : cost(name, had));
    if (size > this.room || (!this.values.has(name) && this.values.size >= MAX_VALUES)) return this.fail(this.codes.full);
    this.size = size;
    this.values.set(name, value);
    this.count(name);
    this.error = '0';
    this.keep();
    this.changed(false);
    return 'true';
  }

  commit(arg) {
    if (arg !== '' && arg !== undefined && arg !== null) return this.fail(this.codes.argument);
    if (this.state !== 'running') return this.fail(this.old ? '301' : this.state === 'new' ? '142' : '143');
    this.error = '0';
    this.keep();
    this.changed(true);
    return 'true';
  }

  end(arg) {
    if (arg !== '' && arg !== undefined && arg !== null) return this.fail(this.codes.argument);
    if (this.state !== 'running') return this.fail(this.old ? '301' : this.state === 'new' ? '112' : '113');
    // A package that never says how far the learner is, is done when it ends.
    if (this.old && !this.values.has('cmi.core.lesson_status')) this.values.set('cmi.core.lesson_status', 'completed');
    if (!this.old && this.get('cmi.completion_status') === 'unknown') this.values.set('cmi.completion_status', 'completed');
    this.keep(true);
    this.state = 'ended';
    this.flush();
    this.error = '0';
    const nav = this.values.get('adl.nav.request') ?? '_none_';
    this.changed(true);
    this.ended(nav);
    return 'true';
  }

  /**
   * The page is gone. If the package didn't end its session its data stays, as
   * if it had asked to be suspended.
   */
  close() {
    if (this.state !== 'running') return;
    this.keep();
    this.state = 'ended';
    this.flush();
  }

  /** Put what the package keeps in the part. */
  flush() {
    if (this.state !== 'new') this.part.values = Object.fromEntries(this.values);
  }

  questions(json) {
    if (this.state !== 'running') return 'false';
    try {
      const q = JSON.parse(json);
      this.part.firstTry = Number.isInteger(q.answered) && q.answered > 0 ? q.rightFirst === q.answered && q.retries === 0 : null;
    } catch {
      return 'false';
    }
    return 'true';
  }

  /** Bring the part up to date. What was achieved in it isn't taken back. */
  keep(ending = false) {
    const v = this.values;
    const p = this.part;
    const said = (name) => (v.get(name) === undefined || v.get(name) === '' ? null : Number(v.get(name)));
    let [completed, passed, score] = [false, null, null];
    if (this.old) {
      let status = v.get('cmi.core.lesson_status');
      score = said('cmi.core.score.raw');
      const [min, max] = [said('cmi.core.score.min') ?? 0, said('cmi.core.score.max') ?? 100];
      // With a mastery score the LMS decides who passed, once the session is over.
      if (ending && score !== null && this.about.mastery !== undefined && this.about.mastery !== null) {
        status = score >= this.about.mastery ? 'passed' : 'failed';
        v.set('cmi.core.lesson_status', status);
      }
      if (score !== null && max > min) score = ((score - min) / (max - min)) * 100;
      completed = ['completed', 'passed', 'failed'].includes(status);
      passed = status === 'passed' ? true : status === 'failed' ? false : null;
    } else {
      const status = (name) => this.judged(name) ?? v.get(name);
      completed = status('cmi.completion_status') === 'completed';
      passed = { passed: true, failed: false }[status('cmi.success_status')] ?? null;
      score = said('cmi.score.scaled');
      if (score !== null) score *= 100;
      else {
        score = said('cmi.score.raw');
        const [min, max] = [said('cmi.score.min') ?? 0, said('cmi.score.max') ?? 100];
        if (score !== null && max > min) score = ((score - min) / (max - min)) * 100;
      }
    }
    if (score !== null) score = Math.min(100, Math.max(0, Math.round(score * 100) / 100));
    const had = p.passed;
    p.completed ||= completed;
    if (passed !== null && had !== true) p.passed = passed;
    // A pass keeps the best score it was made with.
    if (score !== null && !(had === true && (passed !== true || score < (p.score ?? 0)))) p.score = score;
    const spent = v.get(this.old ? 'cmi.core.session_time' : 'cmi.session_time');
    p.seconds = this.before + (spent === undefined ? Math.max(0, (this.now() - this.began) / 1000) : secondsOf(spent));
    p.suspended = v.get(this.old ? 'cmi.core.exit' : 'cmi.exit') === 'suspend' || !ending;
  }
}

/** A part nothing is known of yet. */
export const newPart = () => ({ values: {}, completed: false, passed: null, score: null, seconds: 0, suspended: false, firstTry: null });
