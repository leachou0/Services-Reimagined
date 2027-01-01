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
