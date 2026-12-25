// The SCORM API an LMS gives a course, kept strictly to the standards: SCORM
// 1.2 RTE 3.4 and SCORM 2004 4th edition RTE 4.2, for what a single-SCO
// course uses. Whatever breaks a rule is refused with the standard's error
// code, and written down, where many LMSes would let it pass or lose it.
(function () {
  const LMS = window.LMS; // { version, url, data, entry }
  const old = LMS.version === '1.2';
  const number = (min, max) => (v) => /^-?\d+(\.\d{1,7})?$/.test(v) && Number(v) >= min && Number(v) <= max;
  const word = (...all) => (v) => all.includes(v);
  const text = (most) => (v) => v.length <= most;

  // r: may be read, w: may be written, ok: what may be written.
  const MODEL = old ? {
    'cmi.core.student_id': { r: 1 }, 'cmi.core.student_name': { r: 1 }, 'cmi.core.credit': { r: 1 },
    'cmi.core.entry': { r: 1 }, 'cmi.core.total_time': { r: 1 }, 'cmi.core.lesson_mode': { r: 1 }, 'cmi.launch_data': { r: 1 },
    'cmi.core.lesson_location': { r: 1, w: 1, ok: text(255) },
    'cmi.core.lesson_status': { r: 1, w: 1, ok: word('passed', 'completed', 'failed', 'incomplete', 'browsed') },
    'cmi.core.score.raw': { r: 1, w: 1, ok: (v) => v === '' || number(0, 100)(v) },
    'cmi.core.score.min': { r: 1, w: 1, ok: (v) => v === '' || number(0, 100)(v) },
    'cmi.core.score.max': { r: 1, w: 1, ok: (v) => v === '' || number(0, 100)(v) },
    'cmi.core.exit': { w: 1, ok: word('time-out', 'suspend', 'logout', '') },
    'cmi.core.session_time': { w: 1, ok: (v) => /^\d{2,4}:[0-5]\d:[0-5]\d(\.\d{1,2})?$/.test(v) },
    'cmi.suspend_data': { r: 1, w: 1, ok: text(4096) },
    'cmi.comments': { r: 1, w: 1, ok: text(4096) },
  } : {
    'cmi.learner_id': { r: 1 }, 'cmi.learner_name': { r: 1 }, 'cmi.credit': { r: 1 }, 'cmi.entry': { r: 1 }, 'cmi.total_time': { r: 1 },
    'cmi.mode': { r: 1 }, 'cmi.launch_data': { r: 1 }, 'cmi.completion_threshold': { r: 1 }, 'cmi.scaled_passing_score': { r: 1 },
    'cmi.location': { r: 1, w: 1, ok: text(1000) },
    'cmi.completion_status': { r: 1, w: 1, ok: word('completed', 'incomplete', 'not attempted', 'unknown') },
    'cmi.success_status': { r: 1, w: 1, ok: word('passed', 'failed', 'unknown') },
    'cmi.score.scaled': { r: 1, w: 1, ok: number(-1, 1) },
    'cmi.score.raw': { r: 1, w: 1, ok: number(-Infinity, Infinity) },
    'cmi.score.min': { r: 1, w: 1, ok: number(-Infinity, Infinity) },
    'cmi.score.max': { r: 1, w: 1, ok: number(-Infinity, Infinity) },
    'cmi.progress_measure': { r: 1, w: 1, ok: number(0, 1) },
    'cmi.exit': { w: 1, ok: word('time-out', 'suspend', 'logout', 'normal', '') },
    'cmi.session_time': { w: 1, ok: (v) => /^P(?=.)(\d+Y)?(\d+M)?(\d+D)?(T(?=\d)(\d+H)?(\d+M)?(\d+(\.\d{1,2})?S)?)?$/.test(v) },
    'cmi.suspend_data': { r: 1, w: 1, ok: text(64000) },
  };
  const E = old
    ? { none: '0', init: '301', again: '101', ended: '101', argument: '201', unknown: '201', readOnly: '403', writeOnly: '404', value: '405', commit: '101', unset: '0' }
    : { none: '0', init: '132', again: '103', ended: '133', argument: '201', unknown: '401', readOnly: '404', writeOnly: '405', value: '406', commit: '391', unset: '403' };

  let state = 'new';
  let error = E.none;
  const data = { ...LMS.data };
  const calls = [];
  const wrong = [];

  // Straight to the server, and only then an answer, as the API promises.
  // While a window closes a browser refuses to wait for one: then it is left
  // with the browser to deliver, as LMSes do.
  function send(ended) {
    const news = JSON.stringify({ data, calls, wrong, ended });
    let sent = false;
    try {
      const x = new XMLHttpRequest();
      x.open('POST', LMS.url, false);
      x.setRequestHeader('content-type', 'application/json');
      x.send(news);
      sent = x.status === 200;
    } catch {
      sent = navigator.sendBeacon(LMS.url, new Blob([news], { type: 'application/json' }));
    }
    if (sent) {
      calls.length = 0;
      wrong.length = 0;
    }
    return sent;
  }
  function refuse(code, call, why) {
    error = code;
    wrong.push(`${call}: ${why}`);
    // Told at once: after the end there is no later commit to go with.
    send(false);
    return false;
  }
  function running(call) {
    if (state === 'running') return true;
    return refuse(state === 'new' ? E.init : E.ended, call, state === 'new' ? 'before the start' : 'after the end');
  }
  const flag = (v) => (v ? 'true' : 'false');

  function start(arg) {
    if (arg !== '') return flag(refuse(E.argument, 'Initialize', 'needs an empty string'));
    if (state !== 'new') return flag(refuse(E.again, 'Initialize', 'called twice'));
    state = 'running';
    error = E.none;
    calls.push('initialize');
    return 'true';
  }
  function end(arg) {
    if (arg !== '') return flag(refuse(E.argument, 'Terminate', 'needs an empty string'));
    if (!running('Terminate')) return 'false';
    calls.push('terminate');
    state = 'ended';
    error = E.none;
    return flag(send(true));
  }
  function get(name) {
    if (!running(`GetValue ${name}`)) return '';
    const m = MODEL[name];
    if (!m) { refuse(E.unknown, `GetValue ${name}`, 'no such element here'); return ''; }
    if (!m.r) { refuse(E.writeOnly, `GetValue ${name}`, 'write only'); return ''; }
    // Asking for what was never set is allowed; 2004 says so with a code.
    error = name in data ? E.none : E.unset;
    return data[name] ?? '';
  }
  function set(name, value) {
    if (!running(`SetValue ${name}`)) return 'false';
    const m = MODEL[name];
    if (typeof value !== 'string') return flag(refuse(E.value, `SetValue ${name}`, `a ${typeof value}, not a string`));
    if (!m) return flag(refuse(E.unknown, `SetValue ${name}`, 'no such element here'));
    if (!m.w) return flag(refuse(E.readOnly, `SetValue ${name}`, 'read only'));
    if (!m.ok(value)) return flag(refuse(E.value, `SetValue ${name}`, `not allowed: ${value.slice(0, 80)}`));
    data[name] = value;
    error = E.none;
    return 'true';
  }
  function commit(arg) {
    if (arg !== '') return flag(refuse(E.argument, 'Commit', 'needs an empty string'));
    if (!running('Commit')) return 'false';
    calls.push('commit');
    const saved = send(false);
    error = saved ? E.none : E.commit;
    return flag(saved);
  }
  const code = () => error;
  const say = (c) => (c === '0' ? 'No error' : `SCORM error ${c}`);

  if (old) window.API = { LMSInitialize: start, LMSFinish: end, LMSGetValue: get, LMSSetValue: set, LMSCommit: commit, LMSGetLastError: code, LMSGetErrorString: say, LMSGetDiagnostic: say };
  else window.API_1484_11 = { Initialize: start, Terminate: end, GetValue: get, SetValue: set, Commit: commit, GetLastError: code, GetErrorString: say, GetDiagnostic: say };
})();
