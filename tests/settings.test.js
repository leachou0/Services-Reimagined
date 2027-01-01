const test = require('node:test'), assert = require('node:assert');
const U = require('../ui/settings.js');
const S = (more) => ({ id: 'x', name: 'X', state: 'Stopped', account: 'LocalSystem', desktop: false, ...more });
const R = (steps, more) => ({ reset: 86400, steps, program: '', message: '', on_errors: false, ...more });
const login = (account, desktop = false) => ({ account, desktop });
const plain = { guard: {} };

test('kinds of accounts, as in setting.rs', () => {
  for (const a of ['LocalSystem', '', '.\\LocalSystem', 'NT AUTHORITY\\SYSTEM']) assert.equal(U.accountKind(a), 'system', a);
  for (const a of ['NT AUTHORITY\\LocalService', 'nt authority\\networkservice', 'NT AUTHORITY\\Local Service']) assert.equal(U.accountKind(a), 'builtin', a);
  assert.equal(U.accountKind('NT SERVICE\\x'), 'virtual');
  assert.equal(U.accountKind('DOMAIN\\x$'), 'managed');
  for (const a of ['.\\Ann', 'ann@example.com', 'DOMAIN\\Ann']) assert.equal(U.accountKind(a), 'normal', a);
});
test('names people know', () => {
  assert.deepEqual(['LocalSystem', 'NT AUTHORITY\\LocalService', 'nt authority\\network service', '.\\Ann'].map(U.accountLabel), ['Local System', 'Local Service', 'Network Service', '.\\Ann']);
});
test('steps have at least three rows', () => {
  const labels = (r) => U.steps(r).map((s) => s.label);
  for (const r of [R([]), R([[1, 5]]), R([[1, 5], [2, 5], [0, 0]])]) assert.deepEqual(labels(r), ['First failure', 'Second failure', 'After that']);
  assert.deepEqual(labels(R([[1, 1], [1, 2], [1, 3], [1, 4], [1, 5], [0, 0]])), ['First failure', 'Second failure', 'Third failure', 'Fourth failure', 'Fifth failure', 'After that']);
  assert.deepEqual(U.steps(R([[1, 5]])).map((s) => [s.step, s.ms]), [[1, 5], [1, 5], [1, 5]], 'Windows repeats the last');
});
test('every millisecond comes back', () => {
  const r = R([[1, 1], [2, 1500], [3, 90000], [4, 120000]], { program: 'p', message: 'm', on_errors: true });
  assert.deepEqual(U.collect(U.steps(r), r), r);
  for (const ms of [0, 1, 1500, 90000, 120000, 86400000, 4294967294]) { const d = U.delay(ms); assert.equal(U.toMs(String(d.amount), d.unit).ms, ms); }
});
test('delays in the unit that fits', () => {
  assert.deepEqual([120000, 90000, 1500].map(U.delay), [{ amount: 2, unit: 'min' }, { amount: 90, unit: 's' }, { amount: 1.5, unit: 's' }]);
});
test('bad numbers are refused with a reason', () => {
  for (const t of ['', ' ', '-1', 'abc', '1e3x', '4294968']) { const r = U.toMs(t, 's'); assert.ok(r.why?.length > 5 && r.ms === undefined, t); }
  assert.equal(U.toMs('1,5', 's').ms, 1500, 'many write a comma');
});
test('the time until counting starts again', () => {
  for (const [s, amount, unit] of [[86400, 1, 'd'], [3600, 1, 'h'], [90, 90, 's'], [0, 0, 'd'], [0xffffffff, '', 'never']]) {
    assert.deepEqual(U.period(s), { amount, unit });
    assert.equal(U.toSeconds(String(amount), unit).seconds, s);
  }
  assert.ok(U.toSeconds('99999999', 'd').why);
});
test('an old password cannot come back', () => {
  const q = U.accountQuestion(S({ account: '.\\Ann' }), login('LocalSystem'), plain);
  assert.ok(q.text.includes('The app cannot bring back the old password. To undo this you need to type it again.'));
  assert.ok(!U.accountQuestion(S(), login('.\\Ann'), plain).text.includes('password'));
});
test('a running service keeps its account for now', () => {
  const text = (state) => U.accountQuestion(S({ state }), login('NT AUTHORITY\\LocalService'), plain).text;
  assert.ok(text('Running').includes('It keeps its old account until it restarts.') && !text('Stopped').includes('restarts'));
});
test('needed services get their consequence', () => {
  const q = U.accountQuestion(S(), login('.\\Ann'), { guard: { x: 'The network may stop working.' } });
  assert.ok(q.strong && q.text.includes('The network may stop working.'));
  assert.ok(!U.accountQuestion(S(), login('.\\Ann'), plain).strong);
});
test('the title says what changes', () => {
  const title = (s, to) => U.accountQuestion(s, to, plain).title;
  assert.equal(title(S(), login('.\\Ann')), 'Change the account of X?');
  assert.equal(title(S({ account: '.\\Ann' }), login('.\\ann')), 'Change the password for X?');
  assert.equal(title(S(), login('LocalSystem', true)), 'Let X show windows on the desktop?');
});
test('harmless recovery asks nothing', () => assert.equal(U.recoveryQuestion(S(), R([[1, 5], [4, 5], [0, 0]])), null));
test('a program is shown whole, with the account it runs as', () => {
  const program = '"C:\\a b\\c.exe" /x';
  const q = U.recoveryQuestion(S({ account: 'NT AUTHORITY\\LocalService' }), R([[3, 0]], { program }));
  assert.ok(q.strong && q.text.includes('Local Service'));
  assert.deepEqual(q.list, [program]);
});
test('a restart of the computer is said', () => {
  const q = U.recoveryQuestion(S(), R([[2, 0]]));
  assert.ok(q.strong && q.text.includes('Windows will restart this PC without asking when the service fails.'));
  assert.deepEqual(q.list, []);
});
test('changes in words', () => {
  assert.equal(U.describe('startup', { start: 'Automatic', delayed: true }, { start: 'Manual', delayed: false }), 'Automatic (delayed) to Manual');
  assert.equal(U.describe('account', login('LocalSystem'), login('.\\Ann')), 'Local System to .\\Ann');
  assert.equal(U.describe('account', login('.\\Ann'), login('.\\Ann')), 'Password changed');
  assert.equal(U.describe('account', login('LocalSystem'), login('LocalSystem', true)), 'May show windows on the desktop');
  assert.equal(U.describe('recovery', R([]), R([[1, 60000], [0, 0]])), 'First failure: Do nothing to Restart the service after 1 min');
  assert.equal(U.describe('recovery', R([[1, 1000]]), R([[1, 1000], [1, 1000], [1, 1500]])), 'After that: Restart the service after 1 s to Restart the service after 1.5 s');
  assert.equal(U.describe('recovery', R([[1, 1]]), R([[1, 1]], { reset: 0xffffffff, program: 'p', message: 'm', on_errors: true })), 'Start counting again: after 1 day to never; Program: none to p; Message: none to m; Also when it stops with an error: no to yes');
  assert.equal(U.describe('recovery', R([[1, 5]]), R([[1, 5], [1, 5], [1, 5]])), '', 'the same to Windows');
  assert.equal(U.describe('recovery', R([]), R([[0, 7], [0, 0], [0, 0]])), '', 'a delay before nothing');
});
