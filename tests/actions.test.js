const test = require('node:test'), assert = require('node:assert');
const A = require('../ui/actions.js');
const S = (more) => ({ id: 'x', name: 'X', state: 'Stopped', start: 'Manual', can_stop: false, can_pause: false, ...more });
const on = { state: 'Running', can_stop: true };
/** The actions that are possible. */
const can = (s, busy = false) => Object.entries(A.fits(s, busy)).filter(([, why]) => !why).map(([act]) => act).sort().join(' ');
const plain = { users: [], guard: {} };
const Y = { id: 'y', name: 'Y', start: 'Manual' }, Z = { id: 'z', name: 'Z', start: 'Disabled' };

test('a stopped service can only start', () => assert.equal(can(S()), 'start'));
test('a disabled one cannot, and says why', () => { assert.equal(can(S({ start: 'Disabled' })), ''); assert.equal(A.fits(S({ start: 'Disabled' })).start, 'Disabled. Change the startup type first.'); });
test('Windows may not allow stopping', () => { const f = A.fits(S({ state: 'Running' })); assert.equal(f.stop, 'Windows does not allow stopping this service.'); assert.equal(f.restart, f.stop); });
test('a disabled one that runs can stop but not restart', () => { assert.equal(can(S({ ...on, start: 'Disabled' })), 'stop'); assert.equal(A.fits(S({ ...on, start: 'Disabled' })).restart, 'Disabled, so it could not start again.'); });
test('pause and resume', () => { assert.equal(can(S({ ...on, can_pause: true })), 'pause restart stop'); assert.equal(can(S({ ...on, can_pause: true, state: 'Paused' })), 'restart resume stop'); });
test('nothing while it changes or works', () => {
  for (const state of ['Starting', 'Stopping', 'Pausing', 'Resuming']) assert.equal(can(S({ ...on, state })), '');
  assert.equal(can(S(on), true), '');
  for (const why of Object.values(A.fits(S(on), true))) assert.ok(why.length > 5);
});
test('a harmless action asks nothing', () => { for (const act of ['start', 'stop', 'pause', 'resume', 'restart', 'disable']) assert.equal(A.question(act, S(on), plain), null); });
test('stopping names everything that stops too', () => {
  const q = A.question('stop', S(on), { ...plain, users: [Y, Z] });
  assert.deepEqual([q.title, q.list, q.yes, q.strong], ['Stop X?', ['Y', 'Z'], 'Stop all 3', false]);
});
test('restarting says what will not come back', () => {
  const q = A.question('restart', S(on), { ...plain, users: [Y, Z] });
  assert.equal(q.yes, 'Restart all 3');
  assert.deepEqual(q.list, ['Y', 'Z (disabled, will not start again)']);
});
test('needed services get their consequence', () => {
  const guard = { x: 'The network may stop working.', y: 'Updates may fail.' };
  for (const act of ['stop', 'restart', 'disable']) { const q = A.question(act, S(on), { users: [], guard }); assert.ok(q.strong && q.text.includes('The network may stop working.')); }
  const q = A.question('stop', S({ ...on, id: 'q' }), { users: [Y], guard });
  assert.ok(q.strong && q.text.includes('Updates may fail.'), 'also if only a user is needed');
  assert.equal(A.question('start', S(), { users: [], guard }), null);
});
test('names find their consequence whatever the case', () => assert.ok(A.question('stop', S({ ...on, id: 'X' }), { users: [], guard: { x: 'Bad.' } }).strong));
test('disabling names what will not start', () => {
  const q = A.question('disable', S(on), { ...plain, users: [Y, Z] });
  assert.deepEqual([q.title, q.list, q.yes], ['Disable X?', ['Y'], 'Disable']);
  assert.equal(A.question('disable', S(on), { ...plain, users: [Z] }), null, 'already disabled ones do not start anyway');
});

// ---- Several at once. Far needs User, User needs Base. ----
const R = (id, more) => S({ id, name: id, ...on, ...more });
const base = R('Base'), user = R('User'), far = R('Far'), lone = R('Lone'), idle = S({ id: 'Idle', name: 'Idle' });
const needed = { Base: [far, user], User: [far] };
const around = { users: (s) => needed[s.id] ?? [], busy: () => false, guard: { nerve: 'The network may stop working.' } };
const plan = (act, ...list) => A.plan(act, list, around);
const order = (p) => p.steps.map((x) => x.s.id);
test('services stop before what they need', () => assert.deepEqual(order(plan('stop', base, far, lone, user)), ['Far', 'Lone', 'User', 'Base']));
test('services start after what they need', () => {
  const [b, u, f] = ['Base', 'User', 'Far'].map((id) => S({ id, name: id }));
  const p = A.plan('start', [f, u, b], { ...around, users: (s) => ({ Base: [f, u], User: [f] })[s.id] ?? [] });
  assert.deepEqual(order(p), ['Base', 'User', 'Far']);
  assert.deepEqual(p.steps[0].also, [], 'starting stops nothing');
});
test('one restart covers the selected services that restart with it', () => assert.deepEqual(order(plan('restart', far, user, base, lone)), ['Base', 'Lone']));
test('a circle still restarts once', () => {
  const a = R('a'), b = R('b');
  assert.equal(A.plan('restart', [a, b], { ...around, users: (s) => (s === a ? [b] : [a]) }).steps.length, 1);
});
test('services it does not fit are left out and said', () => {
  const p = plan('stop', lone, idle);
  assert.deepEqual([order(p), p.left.map((x) => [x.s.id, x.why])], [['Lone'], [['Idle', 'The service is not running.']]]);
  assert.match(p.question.text, /1 selected service is left out/);
  assert.equal(plan('stop', idle).question, null);
});
test('one that cannot stop itself but is in the way is not called left out', () => {
  const stuck = R('Stuck', { can_stop: false });
  const q = A.plan('stop', [base, stuck], { ...around, users: (s) => (s === base ? [stuck] : []) }).question;
  assert.doesNotMatch(q.text, /left out/);
  assert.match(q.text, /Windows does not allow stopping Stuck, so this may fail\./);
  assert.deepEqual([q.title, q.yes], ['Stop 1 service?', 'Stop all 2']);
});
test('each step knows whom it covers', () => assert.deepEqual(plan('restart', far, user, base, lone).steps.map((x) => x.covers.map((s) => s.id).sort()), [['Base', 'Far', 'User'], ['Lone']]));
test('the question names everyone it touches once', () => {
  const q = plan('stop', base, far).question;
  assert.equal(q.title, 'Stop 2 services?');
  assert.deepEqual(q.list, ['Base', 'Far', 'User (needs one of them)']);
  assert.match(q.text, /1 other running service needs them and stops too/);
  assert.deepEqual([q.yes, q.strong], ['Stop all 3', false]);
});
test('a service Windows needs makes it a warning, also if it only stops with another', () => {
  const nerve = R('Nerve');
  for (const p of [plan('stop', nerve, lone), A.plan('stop', [base, lone], { ...around, users: (s) => (s === base ? [nerve] : []) })]) {
    assert.ok(p.question.strong); assert.match(p.question.text, /The network may stop working/);
  }
  assert.equal(plan('start', S({ id: 'Nerve', name: 'Nerve' }), idle).question.strong, false);
});
test('what is stopped already does not stop with it', () => {
  const p = A.plan('stop', [base, lone], { ...around, users: (s) => (s === base ? [idle] : []) });
  assert.deepEqual(p.steps.find((x) => x.s === base).also, []);
});

test('restoring says what changes and warns about what gets disabled', () => {
  const to = (s, start) => ({ s: { ...s, start: 'Manual' }, was: { start, delayed: false } });
  const label = (t) => t.start;
  let q = A.restoreQuestion([to(lone, 'Automatic'), to(far, 'Disabled')], { ...around, label });
  assert.deepEqual([q.title, q.list, q.yes, q.strong, q.text], ['Restore 2 startup types?', ['Lone: Manual to Automatic', 'Far: Manual to Disabled'], 'Restore 2', false, '']);
  q = A.restoreQuestion([to(base, 'Disabled'), to(far, 'Disabled')], { ...around, label });
  assert.match(q.text, /1 other service needs them and will not start any more\.$/);
  assert.deepEqual(q.list.slice(2), ['User (will not start any more)']);
  q = A.restoreQuestion([to(R('Nerve'), 'Disabled')], { ...around, label });
  assert.ok(q.strong); assert.match(q.text, /The network may stop working/); assert.equal(q.title, 'Restore 1 startup type?');
  assert.equal(A.restoreQuestion([to(R('Nerve'), 'Automatic')], { ...around, label }).strong, false);
});
