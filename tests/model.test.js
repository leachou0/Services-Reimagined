const test = require('node:test'), assert = require('node:assert');
const M = require('../ui/model.js');
const S = (id, name, more = {}) => M.prepare({ id, name, state: 'Stopped', pid: 0, start: 'Manual', needs: [], ...more });
const all = [S('Spooler', 'Print Spooler', { state: 'Running', pid: 47, needs: ['RPCSS'] }), S('RpcSs', 'Remote Procedure Call (RPC)', { state: 'Running', pid: 18 }),
  S('Fax', 'Fax', { about: 'Lets you print faxes', needs: ['Spooler'] }), S('Isi', 'ISI Işık', { start: 'Automatic' })];
const ids = (o) => M.find(all, { query: '', view: 'all', chips: [], sort: { by: 'name', down: false }, ...o }).map((s) => s.id);

test('Turkish letters and accents fold, and length stays', () => { assert.equal(M.fold('İIıiÉ'), 'iiiie'); assert.equal(M.fold('😀x').length, 2); });
test('name matches come before description matches', () => assert.deepEqual(ids({ query: 'print' }), ['Spooler', 'Fax']));
test('every word must match', () => assert.deepEqual(ids({ query: 'print fax' }), ['Fax']));
test('PID matches only as a whole', () => { assert.deepEqual(ids({ query: '47' }), ['Spooler']); assert.deepEqual(ids({ query: '4' }), []); });
test('search characters are plain text', () => assert.deepEqual(ids({ query: '(rpc)' }), ['RpcSs']));
test('automatic but not running', () => assert.deepEqual(ids({ view: 'idle' }), ['Isi']));
test('only a proven signature of Microsoft counts as from Microsoft', () => {
  const signed = { a: { state: 'valid', signer: 'Microsoft Windows', microsoft: true }, b: { state: 'valid', signer: 'Acme', microsoft: false }, c: { state: 'hidden', microsoft: false }, d: null };
  const four = Object.entries(signed).map(([id, s]) => S(id, id, { maker: 'Microsoft Corporation', signed: s }));
  assert.deepEqual(M.find(four, { query: '', view: 'all', chips: ['other'], sort: { by: 'name' } }).map((s) => s.id), ['b', 'c', 'd']);
});
test('every signature is explained', () => {
  const texts = [null, ...['unsigned', 'broken', 'unproven', 'missing', 'hidden', 'unknown'].map((state) => ({ state }))].map(M.signText);
  assert.equal(new Set(texts).size, 7); assert.ok(texts.every((t) => t.length > 5));
  assert.equal(M.signText({ state: 'valid', signer: 'Acme' }), 'Acme');
});
test('dependents include indirect ones, whatever the case', () => assert.deepEqual(M.dependents(all, 'RpcSs').sort(), ['Fax', 'Spooler']));
test('a dependency circle ends', () => assert.deepEqual(M.dependents([S('a', 'a', { needs: ['b'] }), S('b', 'b', { needs: ['a'] })], 'a'), ['b']));
test('a disabled service never claims to start by trigger', () => { assert.equal(M.startText({ start: 'Disabled', triggers: 2 }), 'Disabled'); assert.equal(M.startText({ start: 'Manual', triggers: 2 }), 'Manual (trigger)'); });
test('Korean syllables stay whole', () => { assert.notEqual(M.fold('한'), M.fold('호')); assert.equal(M.fold('한글').length, 2); });
test('overlapping words are marked once', () => assert.deepEqual(M.hits('print spooler', ['print', 'rint']), [[0, 5]]));
