import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import test from 'node:test';

import { clean, MAX_TOTAL, resultOf, startOf } from '../frame/record.js';
import { newPart, secondsOf, Session } from '../frame/scorm.js';

function launch(old, part = newPart(), more = {}) {
  const seen = { saves: 0, ended: null };
  let time = 0;
  const s = new Session({ old, part, learner: { id: 'tess-7', name: 'Tester, Tess' }, changed: (now) => { seen.saves += now ? 1 : 0; }, ended: (nav) => { seen.ended = nav; }, now: () => time, ...more });
  return { s, api: s.api(), part, seen, wait: (ms) => { time += ms; } };
}

test('a 1.2 package keeps its place, passes, and stays passed', () => {
  const { api, part, seen } = launch(true);
  assert.equal(api.LMSGetValue('cmi.core.entry'), '');
  assert.equal(api.LMSGetLastError(), '301');
  assert.equal(api.LMSInitialize(''), 'true');
  assert.equal(api.LMSInitialize(''), 'false');
  assert.equal(api.LMSGetValue('cmi.core.entry'), 'ab-initio');
  assert.equal(api.LMSGetValue('cmi.core.lesson_status'), 'not attempted');
  assert.equal(api.LMSGetValue('cmi.core.student_name'), 'Tester, Tess');
  assert.equal(api.LMSSetValue('cmi.core.lesson_status', 'incomplete'), 'true');
  assert.equal(api.LMSSetValue('cmi.core.lesson_location', 4), 'true', 'a number is taken as its text');
  assert.equal(api.LMSSetValue('cmi.suspend_data', 'x'.repeat(9000)), 'true', 'longer than 1.2 allows');
  assert.equal(api.LMSSetValue('cmi.core.session_time', '0000:01:30.5'), 'true');
  assert.equal(api.LMSSetValue('cmi.core.exit', 'suspend'), 'true');
  assert.equal(api.LMSCommit(''), 'true');
  assert.equal(seen.saves, 1);
  assert.equal(api.LMSFinish(''), 'true');
  assert.equal(api.LMSSetValue('cmi.core.lesson_location', '5'), 'false');
  assert.deepEqual([part.completed, part.passed, part.seconds, part.suspended], [false, null, 90.5, true]);

  const two = launch(true, JSON.parse(JSON.stringify(part)));
  two.api.LMSInitialize('');
  assert.equal(two.api.LMSGetValue('cmi.core.entry'), 'resume');
  assert.equal(two.api.LMSGetValue('cmi.core.lesson_location'), '4');
  assert.equal(two.api.LMSGetValue('cmi.core.total_time'), '0000:01:30.50');
  two.api.LMSSetValue('cmi.core.score.raw', '86');
  two.api.LMSSetValue('cmi.core.lesson_status', 'passed');
  two.api.LMSSetValue('cmi.core.session_time', '00:00:10');
  two.api.LMSFinish('');
  assert.deepEqual([two.part.completed, two.part.passed, two.part.score, two.part.seconds], [true, true, 86, 100.5]);

  // Opened once more: a package that starts over doesn't take it back.
  const three = launch(true, two.part);
  three.api.LMSInitialize('');
  three.api.LMSSetValue('cmi.core.lesson_status', 'failed');
  three.api.LMSSetValue('cmi.core.score.raw', '10');
  three.api.LMSFinish('');
  assert.deepEqual([three.part.completed, three.part.passed, three.part.score], [true, true, 86]);
});

test('the mastery score decides in 1.2, and a silent package is completed', () => {
  const low = launch(true, newPart(), { about: { mastery: 80 } });
  low.api.LMSInitialize('');
  assert.equal(low.api.LMSGetValue('cmi.student_data.mastery_score'), '80');
  low.api.LMSSetValue('cmi.core.lesson_status', 'completed');
  low.api.LMSSetValue('cmi.core.score.raw', '70');
  low.api.LMSFinish('');
  assert.equal(low.part.passed, false);
  const silent = launch(true);
  silent.api.LMSInitialize('');
  silent.wait(5000);
  silent.api.LMSFinish('');
  assert.deepEqual([silent.part.completed, silent.part.passed, silent.part.seconds], [true, null, 5]);
});

test('a 2004 package is scored by its scaled score and the manifest’s limits', () => {
  const { api, part, seen } = launch(false, newPart(), { about: { mastery: 80, threshold: 0.5, next: true } });
  api.Initialize('');
  assert.equal(api.GetValue('cmi.success_status'), 'unknown');
  assert.equal(api.GetValue('cmi.location'), '');
  assert.equal(api.GetLastError(), '403');
  assert.equal(api.SetValue('cmi.score.scaled', '1.5'), 'false');
  assert.equal(api.GetLastError(), '406');
  api.SetValue('cmi.score.scaled', '0.85');
  api.SetValue('cmi.progress_measure', '0.6');
  assert.equal(api.GetValue('cmi.success_status'), 'passed');
  assert.equal(api.GetValue('cmi.completion_status'), 'completed');
  assert.equal(api.GetValue('adl.nav.request_valid.continue'), 'true');
  api.SetValue('adl.nav.request', 'continue');
  api.SetValue('cmi.session_time', 'PT1H2M3.5S');
  assert.equal(api.Terminate(''), 'true');
  assert.equal(seen.ended, 'continue');
  assert.deepEqual([part.completed, part.passed, part.score, part.seconds], [true, true, 85, 3723.5]);
});

test('a 2004 package that didn’t suspend starts anew, and one that was cut off does not', () => {
  const ended = launch(false);
  ended.api.Initialize('');
  ended.api.SetValue('cmi.location', '7');
  ended.api.SetValue('cmi.completion_status', 'completed');
  ended.api.SetValue('cmi.exit', 'normal');
  ended.api.Terminate('');
  const anew = launch(false, ended.part);
  anew.api.Initialize('');
  assert.deepEqual([anew.api.GetValue('cmi.entry'), anew.api.GetValue('cmi.location'), anew.part.completed], ['ab-initio', '', true]);

  const cut = launch(false);
  cut.api.Initialize('');
  cut.api.SetValue('cmi.location', '7');
  cut.s.close();
  const on = launch(false, cut.part);
  on.api.Initialize('');
  assert.deepEqual([on.api.GetValue('cmi.entry'), on.api.GetValue('cmi.location')], ['resume', '7']);
});

test('lists count what is in them, and are filled in order', () => {
  for (const [old, get, set, last, start] of [[true, 'LMSGetValue', 'LMSSetValue', 'LMSGetLastError', 'LMSInitialize'], [false, 'GetValue', 'SetValue', 'GetLastError', 'Initialize']]) {
    const { api, part, s } = launch(old);
    api[start]('');
    assert.equal(api[get]('cmi.interactions._count'), '0');
    assert.equal(api[set]('cmi.interactions.1.id', 'q2'), 'false', 'a gap');
    assert.equal(api[set]('cmi.interactions.0.id', 'q1'), 'true');
    assert.equal(api[set]('cmi.interactions.0.correct_responses.0.pattern', 'a'), 'true');
    assert.equal(api[set]('cmi.interactions.1.id', 'q2'), 'true');
    assert.equal(api[get]('cmi.interactions._count'), '2');
    assert.equal(api[get]('cmi.interactions.0.correct_responses._count'), '1');
    assert.match(api[get]('cmi.interactions._children'), /id,.*type/);
    assert.equal(api[get](old ? 'cmi.core.score._children' : 'cmi.score._children').split(',').includes('raw'), true);
    s.close();
    const again = launch(old, { ...part, suspended: true });
    again.api[start]('');
    assert.equal(again.api[get]('cmi.interactions._count'), '2');
    for (const name of ['cmi.nothing', '__proto__', 'constructor', 'toString', 'cmi.interactions.x.id']) {
      assert.equal(again.api[set](name, 'x'), 'false', name);
      assert.equal(again.api[last](), '401', name);
    }
  }
});

test('a package can’t fill the record without end', () => {
  const { api, s } = launch(false);
  api.Initialize('');
  let i = 0;
  while (api.SetValue(`cmi.comments_from_learner.${i}.comment`, 'x'.repeat(64_000)) === 'true') i += 1;
  assert.equal(api.GetLastError(), '351');
  s.flush();
  assert.ok(JSON.stringify(s.part).length < MAX_TOTAL * 1.1);
  assert.equal(api.SetValue('cmi.suspend_data', 'x'.repeat(64_001)), 'false');
});

test('a course’s questions tell a first try', () => {
  for (const [q, want] of [[{ answered: 3, rightFirst: 3, retries: 0 }, true], [{ answered: 3, rightFirst: 2, retries: 0 }, false], [{ answered: 3, rightFirst: 3, retries: 1 }, false], [{ answered: 0, rightFirst: 0, retries: 0 }, null]]) {
    const { api, part } = launch(false);
    api.Initialize('');
    assert.equal(api.ScormcraftQuestions(JSON.stringify(q)), 'true');
    assert.equal(part.firstTry, want, JSON.stringify(q));
    assert.equal(api.ScormcraftQuestions('{'), 'false');
  }
});

test('times are read', () => {
  assert.deepEqual(['', '0001:02:03.5', 'PT0H0M5.25S', 'P1DT1H', 'PT90S', 'nonsense'].map(secondsOf).map((n) => (Number.isNaN(n) ? 'NaN' : n)), [0, 3723.5, 5.25, 90_000, 90, 'NaN']);
});

test('results, as crates/embed has them too', () => {
  for (const { why, saved, result } of JSON.parse(readFileSync(new URL('results.json', import.meta.url)))) assert.deepEqual(resultOf(saved), result, why);
  assert.equal(clean({ format: 1, parts: { a: { values: { 'cmi.location': 5 } } } }).parts.a.values['cmi.location'], undefined);
  assert.equal(clean('{}'), null);
});

test('names count toward what a package may keep, and can’t be endless', () => {
  const { api, s, part } = launch(true);
  api.LMSInitialize('');
  assert.equal(api.LMSSetValue(`cmi.objectives.${'0'.repeat(1_000_000)}.id`, 'y'), 'false');
  assert.equal(api.LMSSetValue('cmi.objectives.000000.id', 'y'), 'false');
  let n = 0;
  while (api.LMSSetValue(`cmi.interactions.${n}.id`, 'x'.repeat(60)) === 'true') n += 1;
  assert.ok(n > 5000 && n < MAX_TOTAL / 60, `${n}`);
  s.flush();
  const record = { format: 1, attempt: 1, all: 1, at: 'a', best: null, parts: { a: part } };
  assert.deepEqual(clean(record).parts.a.values, part.values, 'all of it is kept');
  const long = clean({ format: 1, parts: { ['p'.repeat(201)]: {}, a: { values: { ['k'.repeat(201)]: 'v', ok: 'v' } } } });
  assert.deepEqual([Object.keys(long.parts), long.parts.a.values], [['a'], { ok: 'v' }]);

  // What the other parts of the course keep is taken off.
  const small = launch(true, newPart(), { room: 100 });
  small.api.LMSInitialize('');
  assert.equal(small.api.LMSSetValue('cmi.suspend_data', 'x'.repeat(100)), 'false');
});

test('a long number that isn’t one is refused at once', () => {
  const { api } = launch(true);
  api.LMSInitialize('');
  const began = Date.now();
  assert.equal(api.LMSSetValue('cmi.core.score.raw', `${'1'.repeat(63_000)}x`), 'false');
  assert.ok(Date.now() - began < 500);
  for (const ok of ['7', '7.', '-.5', '+7.25']) assert.equal(api.LMSSetValue('cmi.core.score.raw', ok), 'true', ok);
});

test('a retake keeps that the learner had passed', () => {
  const had = clean({ format: 1, attempt: 1, all: 1, at: 'a', parts: { a: { completed: true, passed: true, score: 80 } } });
  const next = startOf(had);
  assert.deepEqual(resultOf(next), { completed: false, passed: null, score: null, seconds: 0, attempt: 2, retake: true, firstTry: null, best: { attempt: 1, completed: true, passed: true, score: 80 } });
  next.parts.a = { ...newPart(), completed: true, passed: true, score: 95 };
  assert.equal(resultOf(next).best.attempt, 2);
  assert.equal(startOf(clean(startOf(next))).best.score, 95);
});
