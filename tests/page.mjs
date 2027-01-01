// Runs the real page in a hidden Edge with made-up services. Shows no window and needs no Windows service.
//   node tests/page.mjs [folder for screenshots]
import { spawn } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const shots = process.argv[2];
const ui = (f) => fs.readFileSync(new URL(`../ui/${f}`, import.meta.url), 'utf8');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const exe = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].find((f) => fs.existsSync(f));
if (!exe) { console.log('page checks skipped: Edge is not installed'); process.exit(0); }

// ---- The page, put together as src/page.rs does ----
const S = (id, more) => ({ id, name: id, state: 'Stopped', pid: 0, start: 'Manual', delayed: false, path: `C:\\${id}.exe`, account: 'LocalSystem', needs: [], problem: null, can_stop: false, can_pause: false, per_user: false, ...more });
const on = { state: 'Running', pid: 5, can_stop: true };
const D = (more) => ({ about: 'Does things.', file: '', maker: 'Acme', triggers: 0, recovery: { reset: 0, steps: [], program: '', message: '', on_errors: false }, ...more });
const LIST = [S('Base', on), S('User', { ...on, needs: ['Base'] }), S('Far', { ...on, needs: ['User'] }), S('Idle'), S('Off', { start: 'Disabled' }), S('Nerve', on), S('Mine', { per_user: true }), S('Evil', { ...on, name: '</script><img src=x onerror=alert(1)>' })];
const html = (list) => {
  const parts = { STYLE: ui('base.css') + ui('app.css'), THEME: ui('theme.js'), APP: ui('model.js') + ui('actions.js') + ui('settings.js') + ui('app.js') + ui('update.js'), VERSION: '9.8.7', GUARD: JSON.stringify({ nerve: 'The network may stop working.' }), LIST: JSON.stringify(list).replaceAll('<', '\\u003c') };
  let out = ui('index.html').replaceAll(' nonce="%%NONCE%%"', '');
  for (const [name, text] of Object.entries(parts)) out = out.replaceAll(`%%${name}%%`, () => text);
  return out;
};
const setup = (what) => {
  let out = ui('setup.html').replaceAll(' nonce="%%NONCE%%"', '');
  for (const [name, text] of Object.entries({ STYLE: ui('base.css') + ui('app.css') + ui('setup.css'), THEME: ui('theme.js'), APP: ui('setup.js'), SETUP: JSON.stringify(what) })) out = out.replace(`%%${name}%%`, () => text);
  return out;
};
const server = http.createServer((q, r) => { r.setHeader('Content-Type', 'text/html; charset=utf-8'); r.end(q.url === '/' ? html(LIST) : q.url.startsWith('/setup?') ? setup(JSON.parse(decodeURIComponent(q.url.slice(7)))) : q.url === '/broken' ? html({ error: 'Access is denied.' }) : ''); });
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const home = `http://127.0.0.1:${server.address().port}`;

// ---- Edge ----
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'services-page-'));
const edge = spawn(exe, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', '--window-size=1280,840', 'about:blank']);
const giveUp = setTimeout(() => { console.log('page checks took too long'); edge.kill(); process.exit(1); }, 60000);
const port = await new Promise((r) => { let text = ''; edge.stderr.on('data', (d) => { text += d; const m = text.match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/); if (m) r(m[1]); }); });
const target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page');
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => { ws.onopen = r; });
let n = 0, bad = 0;
const open = new Map(), errors = [];
ws.onmessage = ({ data }) => {
  const m = JSON.parse(data);
  if (m.id) { open.get(m.id)(m.result ?? m); open.delete(m.id); }
  if (m.method === 'Runtime.exceptionThrown') errors.push(m.params.exceptionDetails.exception?.description ?? 'error');
};
const cdp = (method, params = {}) => new Promise((r) => { open.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const js = async (expression) => { const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }); return r.exceptionDetails ? `ERROR ${r.exceptionDetails.exception?.description?.split('\n')[0]}` : r.result?.value; };
const check = (name, got, want = true) => {
  const ok = JSON.stringify(got) === JSON.stringify(want);
  if (!ok) bad++;
  console.log(`${ok ? 'ok  ' : 'FAIL'} ${name}${ok ? '' : `: got ${JSON.stringify(got)}, want ${JSON.stringify(want)}`}`);
};
const call = (name, value) => js(`${name}(${JSON.stringify(value)})`);
const visit = async (where) => { await cdp('Page.navigate', { url: home + where }); for (let i = 0; i < 40 && await js('sent.some((m) => m.do === "ready")') !== true; i++) await sleep(50); };
const fresh = async () => { await visit('/'); await call('onDetails', Object.fromEntries(LIST.map((s) => [s.id, D({ file: `C:\\${s.id}.dll` })]))); };
const shot = async (name) => { if (!shots) return; fs.mkdirSync(shots, { recursive: true }); await sleep(300); fs.writeFileSync(path.join(shots, `${name}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
await cdp('Runtime.enable'); await cdp('Page.enable');
await cdp('Page.addScriptToEvaluateOnNewDocument', { source: 'if (!sessionStorage.looks) localStorage.setItem("updates", "false"); window.sent = []; window.ipc = { postMessage: (m) => sent.push(JSON.parse(m)) };' });

// ---- List and details ----
await fresh();
check('all services are listed', await js('shown.length'), LIST.length);
check('service text stays text', await js('[document.querySelectorAll("#rows img").length, find("Evil").label.textContent]'), [0, '</script><img src=x onerror=alert(1)>']);
await js('choose(find("User"))');
await call('onChange', { changed: [], removed: ['Base'] });
check('a removed need is no longer a link', await js('$("details").textContent.includes("Base (driver, or not installed)")'));
await call('onChange', { changed: [], removed: ['User'] });
check('a removed service says so', await js('$("details").textContent'), 'This service was removed.');
await call('onAdded', { services: [S('New')], details: { New: D({ about: null, recovery: null }) } });
await js('choose(find("New"))');
check('unread facts are not called empty', await js('["The description could not be read.", "Could not be read"].every((t) => $("details").textContent.includes(t)) && !/Do nothing|No description/.test($("details").textContent)'));
await fresh();
const signature = () => js('[...$("details").querySelectorAll("dt")].find((d) => d.textContent === "Signed by")?.nextSibling.textContent');
await js('choose(find("Base"))');
check('the signature is checked in the background', [await signature(), await js('document.querySelector("[data-chip=other]").disabled')], ['Checking…', true]);
await call('onSignatures', { 'C:\\Base.dll': { state: 'valid', signer: 'Microsoft Windows', microsoft: true }, 'C:\\User.dll': { state: 'valid', signer: 'Microsoft Windows Hardware Compatibility Publisher', microsoft: false }, 'C:\\Off.dll': { state: 'broken', microsoft: false } });
check('then it is shown, and the filter goes by it', [await signature(), await js('document.querySelector("[data-chip=other]").lastChild.textContent')], ['Microsoft Windows', String(LIST.length - 1)]);
await js('choose(find("User"))'); check('a driver signed for another company says so', (await signature()).endsWith('Microsoft signs drivers of other companies with this name.'));
await js('choose(find("Off"))'); check('a changed file says so', await signature(), 'The file was changed after it was signed');
await js(`onReload({ services: ${JSON.stringify(LIST)}, details: {}, fully: false })`);
check('a reload keeps it', await signature(), 'The file was changed after it was signed');
await fresh();
const errorsPart = () => js('(() => { const out = []; for (let n = [...$("details").querySelectorAll("h2")].find((h) => h.textContent === "Recent errors")?.nextSibling; n && n.tagName !== "H2"; n = n.nextSibling) out.push(n.innerText); return out.join("|"); })()');
const askedFor = () => js('sent.filter((m) => m.do === "errors").map((m) => m.id)');
await js('choose(find("Base")); choose(find("User")); choose(find("Far"))');
check('errors are being read', await errorsPart(), 'Reading…'); await sleep(350);
check('only for the service that stays chosen', await askedFor(), ['Far']);
await call('onErrors', { id: 'Base', errors: [{ time: 1, code: 7000, warning: false, text: 'Of another service.' }] });
check('a late answer for another service is not shown', await errorsPart(), 'Reading…');
await call('onErrors', { id: 'Far', errors: [] }); check('none is said', await errorsPart(), 'None in the event log of Windows.');
await call('onErrors', { id: 'Far', problem: 'Access is denied.' }); check('unread is not called none', await errorsPart(), 'The event log of Windows could not be read. Access is denied.');
await call('onErrors', { id: 'Far', errors: [{ time: Date.UTC(2027, 0, 1), code: 7023, warning: false, text: 'It ended <img src=x>.' }, { time: 5, code: 7000, warning: false, text: 'It did not start.' }] });
check('errors are listed as text', await js('[$("details").querySelectorAll(".errors li").length, $("details").querySelectorAll("img").length, $("details").querySelector(".errors li").textContent.includes("It ended <img src=x>.")]'), [2, 0, true]);
await js('sent.length = 0'); await call('onChange', { changed: [{ id: 'Far', state: 'Stopped', pid: 0, can_stop: false, can_pause: false }], removed: [] }); await sleep(350);
check('they are read again when the service changes', await askedFor(), ['Far']);
await shot('errors');
await visit('/broken');
check('a failed read says why', await js('$("shown").textContent'), 'Windows did not return the services. Access is denied.');

// ---- Actions ----
/** What was sent to the app since the last look, without the small talk. */
const sent = async () => js('(() => { const out = sent.filter((m) => !["mark", "ready", "frame", "measure", "errors"].includes(m.do)); sent.length = 0; return out; })()');
const press = async (key, modifiers = 0) => { const code = { Enter: 13, Escape: 27, Tab: 9, ArrowDown: 40 }[key]; for (const type of ['keyDown', 'keyUp']) await cdp('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code, modifiers, ...(key === 'Enter' && type === 'keyDown' ? { text: '\r' } : {}) }); await sleep(30); };
const pick = (id) => js(`choose(find("${id}"))`);
const asked = () => js('$("ask").open ? [$("ask-title").textContent, $("ask-list").innerText.split("\\n").filter(Boolean), $("ask-yes").textContent] : null');
const note = () => js('$("note").textContent');
const answer = (id, what, a, more) => call('onAnswer', { id, do: what, answer: a, ...more });
await fresh(); await sent();
check('nothing chosen, nothing possible', await js('[...document.querySelectorAll("[data-act]")].every((b) => b.ariaDisabled === "true" && b.title)'));
await pick('Base');
await js('$("act-stop").click()');
check('stop asks and names everyone', await asked(), ['Stop Base?', ['Far', 'User'], 'Stop all 3']);
check('nothing is sent before the answer', await sent(), []);
await shot('question');
await js('$("ask-yes").click()');
check('then it sends what was shown', (await sent()).map((m) => ({ ...m, also: m.also.sort() })), [{ do: 'stop', id: 'Base', also: ['Far', 'User'], sure: false }]);
check('the row is marked and a second action waits', await js('[find("Base").row.classList.contains("busy"), $("act-stop").ariaDisabled]'), [true, 'true']);
await call('onSlow', { id: 'Base' }); check('slow is said', await note(), 'Still working on Base.');
await answer('Base', 'stop', { kind: 'also', users: ['Far', 'User', 'Idle'] });
check('more users are asked about again', await asked(), ['Stop Base?', ['Far', 'Idle', 'User'], 'Stop all 4']);
await js('$("ask-yes").click()');
check('and sent', (await sent())[0].also.length, 3);
await answer('Base', 'stop', { kind: 'done', old: null, exit: null });
check('done is said and the mark goes', [await note(), await js('find("Base").row.classList.contains("busy")')], ['Base stopped.', false]);

await pick('Nerve'); await js('$("act-stop").focus()'); await press('Enter');
check('a needed service shows its consequence', await js('[$("ask").open, $("ask-text").textContent, document.activeElement.id]'), [true, 'The network may stop working.', 'ask-no']);
await shot('question-strong');
await press('Enter');
check('Enter does not stop it', [await asked(), await sent()], [null, []]);
await js('$("act-stop").focus()'); await press('Enter'); await press('Escape'); await sleep(50);
check('Esc closes it and the focus returns', await js('[$("ask").open, document.activeElement.id]'), [false, 'act-stop']);
await js('$("act-stop").click(); $("ask-yes").click()');
check('a yes is passed on', (await sent())[0].sure, true);
await answer('Nerve', 'stop', { kind: 'failed', text: 'Windows does not allow this.', stopped: [] });
check('a refusal is said', await note(), 'Windows does not allow this.');
await pick('Base'); await js('$("act-restart").click(); $("ask-yes").click()'); await sent();
await answer('Base', 'restart', { kind: 'failed', text: 'User is disabled.', stopped: ['User', 'Far'] });
check('services left stopped are listed until read', await js('[$("ask").open, $("ask-list").innerText.split("\\n").filter(Boolean), $("ask-no").hidden]'), [true, ['User', 'Far'], true]);
await js('$("ask-yes").click()');
check('reading it sends nothing', await sent(), []);

// The browser reports a closed dialog a moment later. By then the next question may be open.
await js('$("act-stop").click(); $("ask-no").click(); $("act-stop").click()'); await sleep(100);
await js('$("ask-yes").click()');
check('a question opened right after another still works', (await sent()).length, 1);
await answer('Base', 'stop', { kind: 'declined' });
await js('$("act-stop").click()');
await call('onChange', { changed: [], removed: ['Base'] });
check('removed during the question', [await asked(), await note(), await sent()], [null, 'Base was removed.', []]);
await pick('Evil'); await call('onAdded', { services: [S('Needs', { ...on, needs: ['Evil'], name: '<img src=x>' })], details: {} });
await js('$("act-stop").click()');
check('names stay text in questions', await js('[$("ask").querySelectorAll("img, script").length, $("ask-list").textContent]'), [0, '<img src=x>']);
await js('$("ask-no").click()');
await pick('Off'); await js('$("act-start").click()');
check('a reason instead of an action', [await note(), await sent()], ['Disabled. Change the startup type first.', []]);

// ---- Several at once ----
await fresh(); await sent();
const late = (id, users) => call('onAnswer', { id, do: 'stop', answer: { kind: 'also', users } });
await pick('User'); await js('$("act-stop").click()'); // User needs Base, and nothing but that
if (await asked()) await js('$("ask-yes").click()');
await sent();
await pick('Base'); await js('$("act-stop").click()');
await late('User', ['Far']);
check('a late answer does not replace the open question', (await asked())?.[0], 'Stop Base?');
await js('$("ask-no").click()'); await sleep(250);
check('its own question follows, with the focus on Cancel', [(await asked())?.[0], await js('document.activeElement.id')], ['Stop User?', 'ask-no']);
await call('onAnswer', { id: 'Nerve', do: 'restart', answer: { kind: 'failed', text: 'No.', stopped: ['Nerve'] } });
await call('onChange', { changed: [], removed: ['User', 'Nerve'] }); await sleep(50);
check('a list of stopped services is kept, even if one is removed', (await asked())?.slice(0, 2), ['Some services are still stopped', ['Nerve']]);
await js('$("ask-yes").click()'); await sleep(250);
check('then nothing is left', [await asked(), await sent()], [null, []]);
await fresh(); await sent(); await pick('Base'); await js('$("act-stop").focus()');
for (const autoRepeat of [false, true, true]) { await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', autoRepeat }); await sleep(30); }
await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
check('holding Enter does not answer the question', [Boolean(await asked()), await sent()], [true, []]);
await press('Enter');
check('pressing it again does', (await sent()).length, 1);
await fresh(); await sent();

// ---- Selecting several ----
const click = (id, mods = {}) => js(`find("${id}").row.dispatchEvent(new MouseEvent("click", { bubbles: true, ...${JSON.stringify(mods)} }))`);
const selected = () => js('[...document.querySelectorAll("#rows [aria-selected=true]")].map((r) => r.service.id).sort()');
const summary = () => js('$("ask").open ? [$("ask-title").textContent, $("ask-list").innerText.split("\\n").filter(Boolean), $("ask-no").hidden] : null');
check('the list says that it takes several', await js('$("rows").ariaMultiSelectable'), 'true');
await click('Base'); await click('Nerve', { ctrlKey: true }); await click('Idle', { ctrlKey: true });
check('Ctrl+click adds', await selected(), ['Base', 'Idle', 'Nerve']);
check('the details say how many', await js('$("details").querySelector("h1").textContent'), '3 services');
await shot('several');
await click('Idle', { ctrlKey: true }); check('and takes away', await selected(), ['Base', 'Nerve']);
await click('Base'); await click('Idle', { shiftKey: true }); check('Shift+click takes everything between', await selected(), ['Base', 'Far', 'Idle']);
await click('Far'); check('a plain click is one again', await selected(), ['Far']);
await js('$("rows").focus()'); await press('ArrowDown', 8); await press('ArrowDown', 8); check('Shift+arrow extends', await selected(), ['Far', 'Idle', 'Mine']);
await js('document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true }))'); check('Ctrl+A takes all', (await selected()).length, LIST.length);
await press('Escape'); check('Esc goes back to one', (await selected()).length, 1);
await js('$("search").value = "base"; $("search").focus()');
check('Ctrl+A in the search is for its text', await js('$("search").dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true, cancelable: true }))'), true);
await js('$("search").value = ""; $("search").oninput()');
await click('Base'); await click('Nerve', { ctrlKey: true }); await js('$("search").value = "base"; $("search").oninput()');
check('what the search hides is not selected any more', [await selected(), await js('$("details").querySelector("h1").textContent')], [['Base'], 'Base']);
await js('$("search").value = ""; $("search").oninput()'); check('and does not come back', await selected(), ['Base']);
await click('Base'); await click('Far', { ctrlKey: true }); await js('find("Far").row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true }))');
check('a right-click on one of them keeps them', [await selected(), await js('[...$("menu").children].map((b) => b.textContent)')], [['Base', 'Far'], ['Start', 'Stop', 'Restart', 'Pause', 'Resume']]);
await js('$("menu").hidePopover(); find("Idle").row.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true })); $("menu").hidePopover()'); check('on another one it does not', await selected(), ['Idle']);

await click('Base'); await click('Far', { ctrlKey: true }); await click('Evil', { ctrlKey: true }); await sent();
await js('$("act-stop").click()'); check('one question for all', await js('[$("ask-title").textContent, $("ask-yes").textContent]'), ['Stop 3 services?', 'Stop all 4']);
await shot('several-question');
await js('$("ask-yes").click()');
check('one at a time', (await sent()).map((m) => [m.do, m.id]), [['stop', 'Evil']]);
check('the progress is shown', await js('[$("batch").hidden, $("batch-text").textContent]'), [false, 'Stopping 1 of 3']);
await answer('Evil', 'stop', { kind: 'failed', text: 'Windows does not allow this.', stopped: [] });
check('a failure does not end it', (await sent()).map((m) => m.id), ['Far']);
await answer('Far', 'stop', { kind: 'done' }); check('what was shown goes along', (await sent()).map((m) => [m.id, m.also.sort(), m.sure]), [['Base', ['Far', 'User'], false]]);
await answer('Base', 'stop', { kind: 'done' });
check('the end names what did not work', await summary(), ['2 of 3 services stopped', ['</script><img src=x onerror=alert(1)>: Windows does not allow this.'], true]);
check('and the progress goes', await js('$("batch").hidden')); await js('$("ask-yes").click()'); await sleep(50);

const batch = async (act, ...ids) => { await click(ids[0]); for (const id of ids.slice(1)) await click(id, { ctrlKey: true }); await js(`$("act-${act}").click(); $("ask-yes").click()`); return (await sent()).map((m) => m.id); };
await fresh(); await sent(); await batch('stop', 'Base', 'Far', 'Evil');
await answer('Evil', 'stop', { kind: 'declined' });
check('a no to UAC ends it all', [await sent(), await note(), await js('$("batch").hidden'), await summary()], [[], 'Nothing was changed. Windows needs your permission for this.', true, null]);
await batch('stop', 'Base', 'Far', 'Evil'); await answer('Evil', 'stop', { kind: 'none', no_helper: true, text: 'The part with admin rights could not start.' });
check('so does a helper that does not start', [await sent(), (await summary())?.[0]], [[], '0 of 3 services stopped']); await js('$("ask-yes").click()'); await sleep(50);
await batch('stop', 'Base', 'Far', 'Evil'); await answer('Evil', 'stop', { kind: 'done' }); await sent(); await answer('Far', 'stop', { kind: 'lost' });
check('so does a lost one, and the rest is named', [await sent(), (await summary())?.slice(0, 2)], [[], ['1 of 3 services stopped', ['Far: The connection to the part with admin rights ended. Check whether the action was carried out.', 'Base: Not tried any more.']]]); await js('$("ask-yes").click()'); await sleep(50);
await batch('stop', 'Base', 'Far', 'Evil'); await answer('Evil', 'stop', { kind: 'also', users: ['Idle'] });
check('a new user of a service is not stopped without asking', [(await sent()).map((m) => m.id), await asked()], [['Far'], null]);
await js('$("batch-end").click()'); await answer('Far', 'stop', { kind: 'done' });
check('the rest can be called off', [await sent(), (await summary())?.[1]], [[], ['</script><img src=x onerror=alert(1)>: Idle needs it now. Stop it on its own to decide.', 'Base: Not tried any more.']]); await js('$("ask-yes").click()'); await sleep(50);
await batch('stop', 'Base', 'Far', 'Evil'); await call('onChange', { changed: [{ id: 'Far', state: 'Stopped', pid: 0, can_stop: false, can_pause: false }], removed: ['Evil'] }); await answer('Evil', 'stop', { kind: 'none', text: 'This service no longer exists.' });
check('removed or already there', (await sent()).map((m) => m.id), ['Base']); await answer('Base', 'stop', { kind: 'done' });
check('is not a failure of the others', (await summary())?.slice(0, 2), ['2 of 3 services stopped', ['</script><img src=x onerror=alert(1)>: This service no longer exists.']]); await js('$("ask-yes").click()'); await sleep(50);
await fresh(); await sent(); await batch('restart', 'Nerve', 'Base'); await answer('Base', 'restart', { kind: 'done' }); await answer('Nerve', 'restart', { kind: 'done' });
check('if all went well, a note is enough', [await note(), await summary()], ['2 services restarted.', null]);
await fresh(); await sent(); await batch('restart', 'Base', 'User', 'Far'); await js('$("search").focus()'); await answer('Base', 'restart', { kind: 'failed', text: 'Far did not start.', at: 'Far', stopped: ['Far'] });
check('a group restart blames only who is still stopped', (await summary())?.slice(0, 2), ['2 of 3 services restarted', ['Far: Far did not start.']]);
await press(' '); await press('Enter'); check('typing does not close what came by itself', (await summary())?.[0], '2 of 3 services restarted'); await js('$("ask-yes").click()'); await sleep(50);
await fresh(); await sent(); await batch('restart', 'Base', 'User', 'Far'); await answer('Base', 'restart', { kind: 'failed', text: 'It did not stop.', at: 'Base', stopped: [] });
check('if nothing restarted, all are named', (await summary())?.slice(0, 2), ['0 of 3 services restarted', ['Base: It did not stop.', 'User: Not restarted, because it goes with Base.', 'Far: Not restarted, because it goes with Base.']]); await js('$("ask-yes").click()'); await sleep(50);
await fresh(); await sent(); await js('for (const id of ["Base", "Far"]) Object.assign(find(id), { state: "Stopped", pid: 0 })'); await batch('start', 'Base', 'Far'); await answer('Base', 'start', { kind: 'done', exit: 0 }); await answer('Far', 'start', { kind: 'done' });
const regroup = async (a) => { await fresh(); await sent(); await batch('restart', 'Base', 'User', 'Far'); await answer('Base', 'restart', a); const r = (await summary())?.slice(0, 2); await js('$("ask-yes").click()'); await sleep(50); return r; };
check('if one would not stop, nobody counts as restarted', await regroup({ kind: 'failed', text: 'User did not stop.', at: 'User', stopped: ['Far'] }), ['0 of 3 services restarted', ['Base: User did not stop. Still stopped: Far.', 'User: Not restarted, because it goes with Base.', 'Far: Not restarted, because it goes with Base.']]);
check('after giving up waiting, nothing is claimed', await regroup({ kind: 'late', text: 'Far is still working on it.', at: 'Far', stopped: [] }), ['0 of 3 services restarted', ['Base: Far is still working on it.', 'User: Check whether it runs, because it goes with Base.', 'Far: Check whether it runs, because it goes with Base.']]);
check('a restart that ended by itself is named, the others count', await regroup({ kind: 'done', exit: 0 }), ['2 of 3 services restarted', ['Base: It started and ended again by itself. Some services do that when there is nothing to do.']]);
await fresh(); await sent(); await js('for (const id of ["Base", "Far"]) Object.assign(find(id), { state: "Stopped", pid: 0 })'); await batch('start', 'Base', 'Far'); await answer('Base', 'start', { kind: 'done', exit: 0 }); await answer('Far', 'start', { kind: 'done' });
check('one that ended by itself is named', (await summary())?.slice(0, 2), ['1 of 2 services started', ['Base: It started and ended again by itself. Some services do that when there is nothing to do.']]); await js('$("ask-yes").click()'); await sleep(50);
await fresh(); await js('document.querySelector("[data-view=running]").click()'); await click('Base'); await click('Nerve', { ctrlKey: true });
await call('onChange', { changed: ['Base', 'Nerve'].map((id) => ({ id, state: 'Stopped', pid: 0, can_stop: false, can_pause: false })), removed: [] }); await sent();
await js('$("act-start").click()'); check('a group that went out of sight is not acted on', [await sent(), await js('chosen')], [[], null]);
await fresh(); await click('Base'); await js('$("search").value = "idle"; $("search").oninput()'); await click('Idle', { ctrlKey: true }); await js('$("search").value = ""; $("search").oninput()');
check('Ctrl+click adds nothing that is hidden', await selected(), ['Idle']);
await fresh(); await click('Base'); await click('Far', { ctrlKey: true }); await sleep(260); await js('sent.length = 0'); await call('onChange', { changed: [], removed: ['Far'] }); await sleep(260); check('the one that stays gets its errors', await askedFor(), ['Base']);
await js('$("search").value = "idle"; $("search").oninput(); $("rows").focus(); sent.length = 0; $("rows").dispatchEvent(new KeyboardEvent("keydown", { key: "a", ctrlKey: true, bubbles: true }))'); await sleep(260); check('so does Ctrl+A with only one', await askedFor(), ['Idle']);
await cdp('Emulation.setDeviceMetricsOverride', { width: 900, height: 560, deviceScaleFactor: 1, mobile: false });
await js('ask(GROUP, { title: "T", text: "The network may stop working. " + "x ".repeat(6000), list: Array(300).fill("y"), yes: "Yes" }, () => {})');
check('a long question stays inside the window', await js('(() => { const t = $("ask-title").getBoundingClientRect(), y = $("ask-yes").getBoundingClientRect(); return t.top >= 0 && y.bottom <= innerHeight && $("ask-text").scrollHeight > $("ask-text").clientHeight; })()'), true);
await js('$("ask").close()'); await cdp('Emulation.clearDeviceMetricsOverride');
await fresh(); await sent();

// ---- Snapshots ----
const snapText = () => js('[...$("snap-rows").querySelectorAll("label")].map((l) => l.innerText.replace(/\\s+/g, " ").trim())');
const MINE = { key: 'saved-1.json', name: '<b>Clean</b>', time: 1767225600, count: 8 }, AUTO = { key: 'auto-1.json', name: null, time: 1767225500, count: 8 };
const was = (start, delayed = false) => ({ start, delayed });
await js('$("open-snapshots").click()'); check('opening asks for the list', await sent(), [{ do: 'snapshots' }]);
await call('onSnapshots', []); check('none yet is said', await js('$("no-snapshots").hidden'), false);
await js('$("snap-name").focus()'); await press('Enter'); check('a name is needed', [await sent(), await js('$("snap-why").textContent')], [[], 'Type a name first.']);
await js('$("snap-name").value = "  Clean  "'); await press('Enter'); check('saved under a name', await sent(), [{ do: 'save_snapshot', name: 'Clean' }]);
await call('onSnapshots', [MINE, AUTO]);
check('both kinds are listed, as text', await js('[[...$("snap-list").querySelectorAll("b")].map((b) => b.textContent), $("snap-list").querySelectorAll("b b").length, $("snap-list").querySelectorAll("[data-delete]").length, $("snap-name").value]'), [['<b>Clean</b>', 'Before changes'], 0, 1, '']);
await shot('snapshots');
await js('$("snap-list").querySelector("[data-compare]").click()'); check('compare asks for its content', await sent(), [{ do: 'open_snapshot', key: 'saved-1.json' }]);
await call('onSnapshot', { key: 'saved-1.json', name: 'Clean', services: { Base: was('Automatic'), User: was('Manual'), Nerve: was('Disabled'), Off: was('Manual'), Old: was('Manual'), Far: was('Manual'), Idle: was('Manual') } });
check('what is different is listed', await snapText(), ['Base Manual now, was Automatic', 'Nerve Manual now, was Disabled', 'Off Disabled now, was Manual']);
check('others are only named', await js('$("snap-rest").innerText.replace(/\\s+/g, " ")'), 'Not on this PC any more: Old. New since then: </script><img src=x onerror=alert(1)>.');
check('nothing is chosen for the person', await js('[$("snap-restore").ariaDisabled, $("snap-restore").textContent]'), ['true', 'Restore']);
await js('$("snap-rows").querySelectorAll("input")[0].click(); $("snap-rows").querySelectorAll("input")[1].click()');
await shot('compare');
await cdp('Emulation.setDeviceMetricsOverride', { width: 900, height: 560, deviceScaleFactor: 1, mobile: false }); await shot('compare-small'); await js('$("snapshots").hidden = true'); await shot('small'); await js('$("snapshots").hidden = false'); await cdp('Emulation.clearDeviceMetricsOverride');
await call('onChange', { changed: [{ id: 'Base', state: 'Stopped', pid: 0, can_stop: false, can_pause: false }], removed: [] });
check('a live change keeps what was ticked', await js('[$("snap-restore").textContent, [...$("snap-rows").querySelectorAll("input")].map((i) => i.checked)]'), ['Restore 2', [true, true, false]]);
await js('$("snap-restore").click()');
check('one question with the warning', await js('[$("ask-title").textContent, $("ask-text").textContent, $("ask").classList.contains("strong")]'), ['Restore 2 startup types?', 'The network may stop working.', true]);
await js('$("ask-yes").click()');
check('restored one at a time, like any other change', [await sent(), await js('$("snapshots").open')], [[{ do: 'startup', id: 'Base', to: was('Automatic'), seen: was('Manual'), sure: true }], false]);
await answer('Base', 'startup', { kind: 'changed', now: was('Disabled') }, { to: was('Automatic') });
check('one that changed meanwhile is left alone', (await sent()).map((m) => m.id), ['Nerve']);
await answer('Nerve', 'startup', { kind: 'done', old: was('Manual') }, { to: was('Disabled') });
check('and the end says so', (await summary())?.slice(0, 2), ['1 of 2 services restored', ['Base: Another program changed it to Disabled.']]); await js('$("ask-yes").click()'); await sleep(50);
await js('$("open-snapshots").click()'); await call('onSnapshots', [MINE]); await sent(); await js('$("snap-list").querySelector("[data-delete]").click()');
check('deleting asks first', [(await asked())?.[0], await sent()], ['Delete <b>Clean</b>?', []]); await js('$("ask-yes").click()'); check('and then does', await sent(), [{ do: 'delete_snapshot', key: 'saved-1.json' }]);
await js('$("snap-list").querySelector("[data-compare]").click()'); await sent(); await js('$("snap-back").click()'); await call('onSnapshot', { key: 'saved-1.json', services: {} });
check('a late answer does not open it again', await js('[$("snap-compare").hidden, $("snap-home").hidden]'), [true, false]);
await js('$("snap-list").querySelector("[data-compare]").click()'); await call('onSnapshot', { key: 'saved-1.json', services: { Base: was('Manual') } });
check('no difference is said', await js('$("snap-same").textContent'), 'Every startup type is the same as then.');
await js('$("snap-back").click(); $("snap-name").value = "First"; $("snap-save").click()'); await js('$("snap-name").value = "Second"'); await call('onSnapshots', [MINE]);
check('a name typed after another save stays', await js('$("snap-name").value'), 'Second');
await js('$("close-snapshots").click()'); await fresh(); await sent();

// ---- Start with parameters ----
await pick('Idle'); await js('openActions()'); await js('[...$("menu").children].find((b) => b.textContent.startsWith("Start with")).click()');
await js('$("words").value = "-a \\"b c\\""'); await js('$("words").focus()'); await press('Enter');
check('parameters go as typed and are forgotten', [await sent(), await js('[$("params").open, $("words").value]')], [[{ do: 'start', id: 'Idle', args: '-a "b c"', also: [], sure: false }], [false, '']]);
await answer('Idle', 'start', { kind: 'done', old: null, exit: 0 });
check('ending by itself is explained', (await note()).startsWith('Idle started and ended again by itself.'));

// ---- Startup type ----
const type = (label) => js(`$("startup").click(); [...$("menu").children].find((b) => b.textContent === "${label}").click()`);
const editor = () => js('[$("startup")?.textContent, Boolean($("apply"))]');
await pick('Idle'); check('the startup type can be chosen', await editor(), ['Manual', false]);
await type('Disabled'); check('a choice waits for Apply', [await editor(), await sent()], [['Disabled', true], []]);
await shot('editor');
await call('onChange', { changed: [{ id: 'Idle', state: 'Running', pid: 9, can_stop: true, can_pause: false }], removed: [] });
check('it survives a live update', await editor(), ['Disabled', true]);
await js(`onReload({ services: ${JSON.stringify(LIST)}, details: {}, fully: true })`);
check('and a reload', await editor(), ['Disabled', true]);
await pick('Off'); check('others are not touched', await editor(), ['Disabled', false]);
await pick('Idle'); check('and choosing another service', await editor(), ['Disabled', true]);
await js('$("apply").focus(); $("apply").click()');
const ask = { do: 'startup', id: 'Idle', to: { start: 'Disabled', delayed: false }, seen: { start: 'Manual', delayed: false }, sure: false };
check('Apply sends old and new', await sent(), [ask]);
await answer('Idle', 'startup', { kind: 'declined' }, { to: ask.to });
check('a no to UAC keeps it', [await editor(), await note()], [['Disabled', true], 'Nothing was changed. Windows needs your permission for this.']);
await js('$("apply").click()'); await sent();
await answer('Idle', 'startup', { kind: 'changed', now: { start: 'Automatic', delayed: true } }, { to: ask.to });
check('a change by others is shown', await js('[$("ask").open, $("ask-text").textContent.includes("Automatic (delayed)")]'), [true, true]);
await js('$("ask-yes").click()');
check('and only then overwritten', (await sent())[0]?.seen, { start: 'Automatic', delayed: true });
await answer('Idle', 'startup', { kind: 'done', old: null, exit: null }, { to: ask.to });
check('applied', [await editor(), await js('find("Idle").start')], [['Disabled', false], 'Disabled']);
await type('Manual'); await js('$("cancel").click()'); check('Cancel takes it back', [await editor(), await sent()], [['Disabled', false], []]);
await pick('Nerve'); await type('Disabled'); await js('$("apply").click()');
check('disabling a needed service asks', await js('$("ask-text").textContent'), 'The network may stop working.');
await js('$("ask-no").click(); $("cancel").click()');
await pick('Mine'); check('per-user services say why not', await js('[Boolean($("startup")), $("details").textContent.includes("cannot be changed here")]'), [false, true]);

// ---- Changes ----
const E = (key, more) => ({ key, time: 1798800000, id: 'Idle', name: 'Idle', old: { start: 'Manual', delayed: false }, new: { start: 'Disabled', delayed: false }, undoes: null, certain: true, undone: false, ...more });
await js('$("open-changes").click()');
check('opening asks for the list', await sent(), [{ do: 'changes' }]);
await call('onChanges', [E('3', { certain: false }), E('2', { undone: true, name: '<img src=x>' }), E('1')]);
check('each change is listed', await js('[$("change-list").children.length, $("change-list").querySelectorAll("img").length, $("change-list").querySelectorAll("button").length]'), [3, 0, 2]);
check('an uncertain one says so', await js('$("change-list").children[0].textContent.includes("May have been changed")'));
await shot('changes');
await js('[...$("change-list").querySelectorAll("button")].at(-1).click()');
check('Undo sends the old value', await sent(), [{ do: 'startup', id: 'Idle', to: { start: 'Manual', delayed: false }, seen: { start: 'Disabled', delayed: false }, undoes: '1', sure: false }]);
await answer('Idle', 'startup', { kind: 'done', old: null, exit: null }, { to: { start: 'Manual', delayed: false }, undoes: '1' });
check('and says it', await note(), 'Idle is back to Manual.');
await js('$("close-changes").click()');
if (shots) {
  await js('look.mode = "light"; applyLook()'); await pick('Base2'); await js('$("rows").scrollTop = 0'); await pick('Idle'); await type('Automatic (delayed)'); await shot('light-editor');
  await pick('Nerve'); await js('$("act-stop").click()'); await shot('light-question'); await js('$("ask-no").click(); look.mode = "dark"; applyLook()');
  for (const [name, width, height, scale] of [['small', 900, 560, 1], ['large', 1280, 840, 2]]) { await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false }); await sleep(100); await shot(name); await js('openActions()'); await sleep(250); await shot(name + '-menu'); await js('$("menu").hidePopover()'); }
}

// ---- Account ----
const login = (account, desktop = false) => ({ account, desktop }), ANN = '.\\Ann', LOCAL = 'NT AUTHORITY\\LocalService';
const set = (id, value) => js(`(() => { const n = $(${JSON.stringify(id)}); n.value = ${JSON.stringify(value)}; n.dispatchEvent(new Event('input', { bubbles: true })); })()`);
const who = (kind) => js(`document.querySelector('#account input[value=${kind}]').click()`);
const form = (id) => js(`[$('${id}').open, $('${id}-yes').disabled, $('${id}-why').textContent]`);
const secrets = () => js(`[$('password').value, $('password2').value, JSON.stringify([...work]).includes('hunter2')]`);
const fill = async () => { await who('other'); await set('account-name', ANN); await set('password', 'hunter2'); await set('password2', 'hunter2'); };
await fresh(); await sent(); await pick('Base');
await js('$("change-account").click()');
check('the account window starts with what is set', [await js('document.querySelector("#account input[name=who]:checked").value'), (await form('account')).slice(0, 2), await sent()], ['system', [true, true], [{ do: 'accounts' }]]);
await call('onAccounts', [ANN, '.\\<b>x']); check('users of this PC are offered', await js('[...$("users").options].map((o) => o.value)'), [ANN, '.\\<b>x']);
await shot('account');
await who('other'); await set('account-name', ANN);
check('a normal account asks for a password', await js('[$("passwords").checkVisibility(), $("desktop").checkVisibility()]'), [true, false]);
await set('password', 'hunter2'); await set('password2', 'hunter3'); await js('$("account-yes").click()');
check('different passwords are refused', [(await form('account'))[2], await asked(), await sent()], ['The passwords are not the same.', null, []]);
await set('password2', 'hunter2'); await shot('account-other'); await js('$("account-yes").click()');
check('Apply asks first', [(await asked())?.[0], await sent()], ['Change the account of Base?', []]);
await js('$("ask-yes").click()');
const wanted = { do: 'account', id: 'Base', to: login(ANN), seen: login('LocalSystem'), sure: false, password: 'hunter2' };
check('then sends it once', await sent(), [wanted]);
check('the password is gone from the page at once', await secrets(), ['', '', false]);
check('it waits', await js('[$("account-yes").textContent, $("account-yes").disabled]'), ['Working…', true]);
for (const [kind, text] of [['declined', 'Nothing was changed. Windows needs your permission for this.'], ['failed', 'The account name or password is wrong. Nothing was changed.'], ['lost', 'The connection to the part with admin rights ended. Check whether the change was made.']]) {
  await answer('Base', 'account', { kind, text, stopped: [] }, { to: wanted.to });
  check(`${kind}: what was typed stays, without the password`, [await js('[$("account-name").value, $("account").open]'), (await form('account'))[2], await secrets()], [[ANN, true], text, ['', '', false]]);
  await set('password', 'hunter2'); await set('password2', 'hunter2'); await js('$("account-yes").click(); $("ask-yes").click()'); await sent();
}
await answer('Base', 'account', { kind: 'changed', now: login(LOCAL) }, { to: wanted.to });
check('a change by others is shown', [(await form('account'))[2].includes('Local Service'), await js('$("account-name").value'), await secrets()], [true, ANN, ['', '', false]]);
await fill(); await js('$("account-yes").click(); $("ask-yes").click()');
check('and the new value goes along next time', (await sent())[0]?.seen, login(LOCAL));
await answer('Base', 'account', { kind: 'password' }, { to: wanted.to });
check('a missing password gets the focus', await js('document.activeElement.id'), 'password');
await fill(); await js('$("account-yes").click(); $("ask-yes").click()'); await sent();
await call('onChange', { changed: [{ id: 'Base', state: 'Running', pid: 77, can_stop: true, can_pause: false }], removed: [] });
await js(`onReload({ services: ${JSON.stringify(LIST)}, details: {}, fully: false })`);
check('live updates leave the window alone', await js('[$("account").open, $("account-name").value]'), [true, ANN]);
await answer('Base', 'account', { kind: 'done', old: null, exit: null, granted: true }, { to: wanted.to });
check('done closes it and says what else changed', [await js('$("account").open'), (await note()).includes(`${ANN} may now log on as a service.`), await js('find("Base").account'), await js('document.activeElement.id')], [false, true, ANN, 'change-account']);
await js('$("change-account").click()');
check('the same account without a password is no change', [await js('$("account-name").value'), (await form('account'))[1]], [ANN, true]);
await set('password', 'new'); check('a new password is one', (await form('account'))[1], false);
await press('Escape'); await sleep(50); await js('$("change-account").click()');
check('closing forgets the password', await secrets(), ['', '', false]); await press('Escape'); await sleep(50);
await pick('Nerve'); await js('$("change-account").click()'); await who('local'); await js('$("account-yes").focus(); $("account-yes").click()');
check('a needed service shows the risk, and Enter does not accept it', await js('[$("ask-text").textContent.includes("The network may stop working."), document.activeElement.id]'), [true, 'ask-no']);
await press('Escape'); await sleep(50);
check('Esc closes only the top window', await js('[$("ask").open, $("account").open]'), [false, true]);
await call('onChange', { changed: [], removed: ['Nerve'] });
check('removed meanwhile', [await js('$("account").open'), await note()], [false, 'Nerve was removed.']);
await pick('Idle'); await js('$("change-account").click()'); await js('$("desktop").click()'); await js('$("account-yes").click()');
check('the desktop flag is a change of its own', (await asked())?.[0], 'Let Idle show windows on the desktop?');
await js('$("ask-yes").click()'); check('and goes along', (await sent()).at(-1)?.to, login('LocalSystem', true));
await pick('Mine'); check('per-user services say why not', await js('[Boolean($("change-account")), Boolean($("change-recovery"))]'), [false, false]);
await call('onAdded', { services: [S('Dark', { account: '' })], details: { Dark: D({ recovery: null }) } }); await pick('Dark');
check('and so does what could not be read', await js('[Boolean($("change-account")), Boolean($("change-recovery")), $("details").textContent.split("so it cannot be changed").length]'), [false, false, 3]);

// ---- Recovery ----
const six = { reset: 86400, steps: [[1, 1000], [1, 1500], [0, 0], [1, 90000], [4, 5], [1, 60000]], program: 'kept.exe <b>', message: '@x.dll,-5', on_errors: true };
await fresh(); await js(`onAdded({ services: [find('Idle')].map(({ id, name }) => ({ ...${JSON.stringify(S('Idle'))}, id, name })), details: { Idle: ${JSON.stringify(D({ recovery: six }))} } })`); await sent();
await pick('Idle'); await js('$("change-recovery").click()');
check('every step has its row', await js('[$("steps").children.length, $("steps").children[0].textContent.includes("First failure"), $("steps").children[5].textContent.includes("After that")]'), [6, true, true]);
check('nothing changed, nothing to apply', (await form('recovery')).slice(0, 2), [true, true]);
check('fields show only when they are used', await js('[$("program").checkVisibility(), $("message").checkVisibility()]'), [false, false]);
await shot('recovery');
await set('reset-amount', '2'); await js('$("recovery-yes").click()');
check('only what was changed is different', await sent(), [{ do: 'recovery', id: 'Idle', to: { ...six, reset: 172800 }, seen: six, sure: false }]);
await answer('Idle', 'recovery', { kind: 'declined' }, { to: { ...six, reset: 172800 } });
check('a no to UAC keeps it', [await js('$("reset-amount").value'), (await form('recovery'))[1]], ['2', false]);
const step = (i, n) => js(`(() => { const n = $('steps').children[${i}].querySelector('select'); n.value = '${n}'; for (const type of ['input', 'change']) n.dispatchEvent(new Event(type, { bubbles: true })); })()`);
await step(0, 3); check('a program step shows the program', await js('[$("program").checkVisibility(), $("program").value]'), [true, 'kept.exe <b>']);
await set('program', ' '); await js('$("recovery-yes").click()');
check('and needs one', [(await form('recovery'))[2], await sent()], ['Type the program to run.', []]);
await set('program', '"C:\\<img src=x>\\a.exe" /x'); await shot('recovery-program'); await js('$("recovery-yes").click()');
check('the whole command is shown and stays text', await js('[$("ask-list").textContent, $("ask").querySelectorAll("img").length, document.activeElement.id]'), ['"C:\\<img src=x>\\a.exe" /x', 0, 'ask-no']);
await shot('recovery-question'); await js('$("ask-no").click()');
await step(0, 2); await js('$("recovery-yes").click()');
check('a restart of the PC is said', await js('[$("ask-text").textContent, $("message").checkVisibility()]'), ['Windows will restart this PC without asking when the service fails.', true]);
await js('$("ask-yes").click()');
const sentNow = (await sent())[0]; check('hidden fields are kept, and the yes goes along', [sentNow?.to.program, sentNow?.to.message, sentNow?.to.steps[0], sentNow?.sure], ['"C:\\<img src=x>\\a.exe" /x', '@x.dll,-5', [2, 1000], true]);
await answer('Idle', 'recovery', { kind: 'done', old: null, exit: null, granted: false }, { to: sentNow.to });
check('done closes it', [await js('$("recovery").open'), await js('find("Idle").recovery.reset')], [false, 172800]);
await js('$("change-recovery").click()'); await js('(() => { const n = $("steps").children[1].querySelector("input"); n.value = "x"; n.dispatchEvent(new Event("input", { bubbles: true })); })()'); await js('$("recovery-yes").click()');
check('a wrong delay says so', [(await form('recovery'))[2], await sent()], ['Second failure: Type a number, zero or more.', []]);
await js('$("recovery-no").click()');

// ---- Undo of both ----
await sent(); await js('$("open-changes").click()');
const L = (key, old, now, more) => ({ ...E(key), kind: 'account', old, new: now, ...more });
await call('onChanges', [L('p', login(ANN), login(ANN)), L('n', login(ANN), login(LOCAL)), L('l', login(LOCAL), login(ANN)), { ...E('r'), kind: 'recovery', old: six, new: { ...six, program: '<img src=x>' } }]);
check('each kind is described', await js('[...$("change-list").children].map((li) => li.querySelector("p").textContent)'), ['Password changed', '.\\Ann to Local Service', 'Local Service to .\\Ann', 'Program: kept.exe <b> to <img src=x>']);
check('a new password cannot be undone', await js('[...$("change-list").children].map((li) => li.querySelectorAll("button").length)'), [0, 1, 1, 1]);
await shot('changes-all'); await sent();
const undo = (i) => js(`$("change-list").children[${i}].querySelector("button").click()`);
await undo(1); check('undo to a normal account asks for its password', await js('[$("account").open, $("account-name").value, document.activeElement.id]'), [true, ANN, 'password']);
await set('password', 'hunter2'); await set('password2', 'hunter2'); await js('$("account-yes").click(); $("ask-yes").click()');
check('and then sends it', (await sent()).filter((m) => m.do === 'account'), [{ do: 'account', id: 'Idle', to: login(ANN), seen: login(LOCAL), undoes: 'n', sure: false, password: 'hunter2' }]);
await answer('Idle', 'account', { kind: 'done', granted: false }, { to: login(ANN), undoes: 'n' });
await undo(2); await js('$("ask-yes").click()');
check('undo to a built-in one needs none', await sent(), [{ do: 'account', id: 'Idle', to: login(LOCAL), seen: login(ANN), undoes: 'l', sure: false }]);
await answer('Idle', 'account', { kind: 'changed', now: login('LocalSystem') }, { to: login(LOCAL), undoes: 'l' });
check('if others changed it meanwhile, it asks', await js('[$("ask").open, $("ask-text").textContent.includes("Local System")]'), [true, true]); await js('$("ask-no").click()'); await sleep(250);
await undo(3); check('undo of recovery sends the old steps', (await sent())[0], { do: 'recovery', id: 'Idle', to: six, seen: { ...six, program: '<img src=x>' }, undoes: 'r', sure: false });
await answer('Idle', 'recovery', { kind: 'done' }, { to: six, undoes: 'r' }); await js('$("close-changes").click()');
if (shots) for (const [name, width, height, scale, mode] of [['small', 900, 560, 1, 'light'], ['large', 1280, 840, 2, 'dark']]) {
  await cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false }); await js(`look.mode = "${mode}"; applyLook()`);
  await js('$("change-account").click()'); await fill(); await shot(`${name}-account`); await js('$("account-no").click()');
  await js('$("change-recovery").click()'); await step(0, 3); await step(1, 2); await shot(`${name}-recovery`); await js('$("recovery-no").click()');
  await shot(`${name}-details`);
}

// ---- Found by the review ----
const odd = { ...six, steps: [[1, 4294967295], [1, 1500]], message: 'two\r\nlines', program: 'a\nb' };
await fresh(); await js(`onAdded({ services: [${JSON.stringify(S('Idle'))}], details: { Idle: ${JSON.stringify(D({ recovery: odd }))} } })`); await sent();
await pick('Idle'); await js('$("change-recovery").click()');
check('what a field cannot show is not a change', (await form('recovery')).slice(0, 2), [true, true]);
await set('reset-amount', '2'); await js('$("recovery-yes").click(); if ($("ask").open) $("ask-yes").click()');
check('and is kept when something else changes', (await sent())[0]?.to, { ...odd, reset: 172800, steps: [[1, 4294967295], [1, 1500], [1, 1500]] });
await answer('Idle', 'recovery', { kind: 'declined' }, { to: odd }); await js('$("recovery-no").click()'); await sleep(50);
const chooseWho = (value) => js(`document.querySelector("#account input[value=${value}]").click()`), chosenNow = () => js('document.querySelector("#account input:checked").value');
await pick('Base'); await js('$("change-account").click()'); await chooseWho('local'); await js('$("account-yes").click(); $("ask-yes").click()');
const first = (await sent()).find((m) => m.do === 'account'); await js('$("account-no").click()'); await sleep(50);
await js('$("change-account").click()'); await chooseWho('network');
await answer('Base', 'account', { kind: 'done', granted: false }, { to: first?.to });
check('an old answer leaves a new window alone', [await js('$("account").open'), await chosenNow(), (await note()).startsWith('Base: ')], [true, 'network', true]);
await js('$("account-no").click()'); await sleep(50);
await js('$("change-account").click()'); await fill(); await js('$("account-yes").click(); $("ask-yes").click(); $("account-no").click()'); await sleep(50);
await pick('Idle'); await js('$("change-recovery").click()'); await set('reset-amount', '3'); await sent();
await answer('Base', 'account', { kind: 'password' }, { to: login(ANN) });
check('and so does one about another service', [await js('[$("recovery").open, $("account").open, $("reset-amount").value]'), (await note()).includes('Base')], [[true, false, '3'], true]);
await js('$("recovery-yes").click()'); check('whose Apply still works', (await sent()).map((m) => [m.id, m.to?.reset]), [['Idle', 259200]]);
await answer('Idle', 'recovery', { kind: 'declined' }, { to: odd }); await js('$("recovery-no").click()'); await sleep(50);

// ---- Settings ----
await fresh(); await sent();
const page = () => js('[...document.querySelectorAll("#settings .page:not([hidden])")].map((p) => p.id).join()');
const go = (name) => js(`document.querySelector('#settings [data-page=${name}]').click()`);
await js('$("rows").focus()'); await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: ',', code: 'Comma', windowsVirtualKeyCode: 188, modifiers: 2 }); await sleep(50);
check('Ctrl+comma opens Settings at Appearance', [await js('$("settings").open'), await page()], [true, 'page-appearance']);
check('the pages are in order, About last', await js('[...document.querySelectorAll("#settings nav b")].map((b) => b.textContent)'), ['Appearance', 'Keyboard', 'Run Command', 'Updates', 'Other apps', 'About']);
check('About sits at the bottom', await js('(() => { const n = $("settings").querySelector("nav").getBoundingClientRect(), b = document.querySelector("[data-page=about]").getBoundingClientRect(); return n.bottom - b.bottom < 12; })()'));
check('Other apps sits right above it', await js('(() => { const at = (n) => document.querySelector(`[data-page=${n}]`).getBoundingClientRect(), gap = at("about").top - at("apps").bottom; return gap >= 0 && gap < 12 && at("apps").top - at("updates").bottom > 40; })()'));
await js('document.querySelectorAll("#modes input")[0].click()'); const clicked = Date.now(); // the fade begins with a later frame
while (await js('document.documentElement.dataset.theme') !== 'light' && Date.now() - clicked < 2000) await sleep(10);
console.log(`theme changed after ${Date.now() - clicked} ms`);
check('a theme applies at once and is kept', await js('[document.documentElement.dataset.theme, JSON.parse(localStorage.getItem("look")).mode]'), ['light', 'light']);
await sleep(300); await shot('settings-light'); await js('document.querySelectorAll("#modes input")[1].click()');
await js('(() => { const p = document.querySelector("#accents input[type=color]"); p.value = "#12ab34"; p.dispatchEvent(new Event("input")); })()');
check('a custom color applies', await js('[getComputedStyle(document.documentElement).getPropertyValue("--pick").trim(), document.documentElement.dataset.accent, document.querySelector("#accents .custom input").checked]'), ['#12ab34', 'custom', true]);
await visit('/'); check('and survives a restart', await js('getComputedStyle(document.documentElement).getPropertyValue("--pick").trim()'), '#12ab34');
await js('openSettings(); document.querySelector("#accents input").click()'); await sleep(300); await shot('settings');
await go('keyboard'); check('one page at a time', await page(), 'page-keyboard'); await sent();
await go('run'); check('Run Command has its own page in the left column', [await page(), await js('document.querySelector("#settings [data-page=run]").innerText.trim()')], ['page-run', 'Run Command']);
check('the switch asks how it stands', [await sent(), await js('$("run-commands").disabled')], [[{ do: 'commands' }], true]);
await call('onCommands', { on: false, taken: [] }); check('the switch is in sight', await js('$("run-commands").getBoundingClientRect().bottom < $("page-run").getBoundingClientRect().bottom')); check('off at first', await js('[$("run-commands").checked, $("run-commands").disabled, $("run-why").textContent]'), [false, false, '']);
await js('$("run-commands").click()'); check('on', await sent(), [{ do: 'set_commands', on: true }]);
await call('onCommands', { on: true, taken: ['svc'] }); check('a taken one is said', await js('[$("run-commands").checked, $("run-why").textContent]'), [true, 'Another program already uses svc.']);
await js('$("run-commands").click()'); await sent(); await call('onCommands', { on: true, taken: [], problem: 'Access is denied.' }); check('a failure is said and the switch tells the truth', await js('[$("run-commands").checked, $("run-why").textContent]'), [true, 'This did not work. Access is denied.']);
await call('onCommands', { on: true, taken: [] }); await shot('settings-run'); await go('keyboard'); await sleep(300); await shot('settings-keyboard');
await go('apps'); await sleep(300); await shot('settings-apps'); await sent();
check('Tinderust is listed', await js('$("apps").innerText.includes("Tinderust")'));
await js('$("apps").querySelector("button").click()');
check('its button opens its page, by name only', await sent(), [{ do: 'open', what: 'tinderust' }]);
await go('about'); check('About names the author and the version', await js('$("page-about").innerText.replace(/\\s+/g, " ").trim()'), 'by Mei https://guns.lol/leachou0 Services Reimagined 9.8.7');
check('the name is in the title and beside the icon', await js('[document.title, document.querySelector(".brand strong").textContent, document.querySelector(".brand strong").scrollWidth <= document.querySelector(".brand strong").clientWidth]'), ['Services Reimagined', 'Services Reimagined', true]);
await sleep(300); await shot('settings-about');
await js('$("author").click()');
check('the link opens outside', [await sent(), await js('location.pathname')], [[{ do: 'open', what: 'author' }], '/']);
await js('$("close-settings").click()'); await js('openSettings()');
check('it opens again where it was', await page(), 'page-about');
await js('$("close-settings").click(); localStorage.clear()');

// ---- Updates ----
await fresh(); await js('localStorage.clear()');
const told = async () => (await js('sent.splice(0)')).filter((m) => ['check_update', 'update', 'reopen', 'open'].includes(m.do));
const notice = () => js('[$("update").hidden, $("update-title").textContent, $("update-text").textContent, $("update-now").textContent]');
await told(); check('there is no notice at first', (await notice())[0]);
await call('onUpdate', { problem: 'GitHub could not be reached.' }); check('a look that failed by itself says nothing', (await notice())[0]);
await call('onUpdate', { version: '9.9.0', installed: true }); check('a new version is offered', await notice(), [false, 'Update available', 'Version 9.9.0 is ready.', 'Update now']); await shot('update-offer');
await js('$("update-news").click()'); check('what is new opens by name', await told(), [{ do: 'open', what: 'release' }]);
await js('$("update-later").click()'); check('later hides it', (await notice())[0]);
await call('onUpdate', { version: '9.9.0', installed: true }); check('and it stays away for now', (await notice())[0]);
await call('onUpdate', { version: '9.9.1', installed: true }); check('but not for a still newer one', (await notice())[2], 'Version 9.9.1 is ready.');
await js('work.set("base", {}); $("update-now").click()'); check('not during a change', [await told(), (await notice())[1]], [[], 'Update available']);
await js('work.clear(); $("update-now").click()'); check('the update is asked for once', [await told(), (await notice())[1], await js('$("update-now").offsetParent === null')], [[{ do: 'update' }], 'Updating', true]); await shot('update-working');
await call('onUpdate', { version: null, installed: true }); check('a look meanwhile changes nothing', (await notice())[1], 'Updating');
await call('onUpdated', { declined: true }); check('No to Windows is said', (await notice()).slice(1), ['Update available', 'Windows got no permission, so nothing was changed.', 'Update now']);
await js('$("update-now").click()'); await told(); await call('onUpdated', { problem: '<b>It failed.</b>' }); check('a failed update can be tried again', (await notice()).slice(1), ['Update failed', '<b>It failed.</b>', 'Try again']);
await js('$("update-now").click()'); await told(); await js('work.set("base", {})'); await call('onUpdated', { done: true }); await sleep(250); check('it waits for a change to end', await told(), []);
await js('work.clear()'); await sleep(250); check('then the new version opens', await told(), [{ do: 'reopen' }]);
await fresh(); await js('openSettings(); document.querySelector("#settings [data-page=updates]").click(); sent.splice(0)');
await js('$("check-update").click()'); check('check now asks', [await told(), await js('[$("check-update").disabled, $("check-text").textContent]')], [[{ do: 'check_update' }], [true, 'Checking']]);
await call('onUpdate', { version: null, installed: true }); check('the latest version is said', await js('[$("check-update").disabled, $("check-text").textContent]'), [false, 'You have the latest version.']); await shot('settings-updates');
await js('$("check-update").click()'); await call('onUpdate', { problem: 'GitHub could not be reached.' }); check('a failure is said when asked', await js('$("check-text").textContent'), 'GitHub could not be reached.');
await js('$("check-update").click()'); await call('onUpdate', { version: '9.9.1', installed: false }); check('asking brings a put off version back, and a copy that is not installed gets the download page', await notice(), [false, 'Update available', 'Version 9.9.1 is ready.', 'Download']);
await told(); await js('$("update-now").click()'); check('which opens in the browser', await told(), [{ do: 'open', what: 'release' }]);
await js('sessionStorage.looks = 1; localStorage.clear(); $("auto-updates").checked = true; $("auto-updates").click()'); await visit('/'); await sleep(3300); check('switched off, it never looks by itself', [await told(), await js('$("auto-updates").checked')], [[], false]);
await js('localStorage.clear()'); await visit('/'); await sleep(3300); check('otherwise it looks soon after the start', await told(), [{ do: 'check_update' }]);
await js('sessionStorage.clear(); localStorage.clear()');

// ---- Setup window ----
await cdp('Emulation.setDeviceMetricsOverride', { width: 440, height: 380, deviceScaleFactor: 2, mobile: false });
const begin = (what) => visit(`/setup?${encodeURIComponent(JSON.stringify({ version: '9.8.7', ...what }))}`);
const seen = () => js('[$("title").textContent, $("go").textContent, $("go").disabled, $("close").disabled]');
const fits = () => js('[document.querySelector("main").clientWidth === innerWidth, document.querySelector("main").clientHeight === innerHeight, document.querySelector("main").scrollHeight <= innerHeight, $("go").offsetHeight === 36, $("choice").hidden || $("data").offsetWidth === 36].every(Boolean)');
const pressed = async () => (await js('sent.splice(0)')).filter((m) => m.do === 'go' || m.do === 'close');
await begin({ remove: false, installed: false });
check('setup offers to install', await seen(), ['Install Services Reimagined 9.8.7', 'Install', false, false]);
check('setup has nothing to choose when it installs', await js('$("choice").hidden')); check('setup fits', await fits()); await shot('setup-install');
await js('$("go").click()'); check('setup asks once', await pressed(), [{ do: 'go', data: false }]);
check('setup waits', await seen(), ['Install Services Reimagined 9.8.7', 'Installing', true, true]);
await js('dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" }))'); check('Esc does nothing meanwhile', await pressed(), []);
await call('onSetup', { declined: true }); check('No to Windows is said, and it can be tried again', [await js('$("text").textContent'), (await seen())[2]], ['Windows got no permission, so nothing was changed.', false]);
await call('onSetup', { problem: '<b>Services Reimagined is open.</b> Close it, then try again. The program could not be copied. There is not enough space on the disk.' });
check('a problem is said as text', [await js('$("text").className'), await js('$("text").children.length'), await fits()], ['bad', 0, true]); await shot('setup-problem');
await call('onSetup', { done: true }); check('done is said', (await seen())[0], 'Services Reimagined is installed');
await call('onSetup', { done: true, closed: true }); check('it does not promise to open when it does not', await js('$("text").textContent'), 'Find it in the Start menu.');
await begin({ remove: false, installed: true }); check('setup offers to update', (await seen()).slice(0, 2), ['Update to Services Reimagined 9.8.7', 'Update']);
await begin({ remove: true, installed: true }); check('setup offers to remove, and keeps the data unless pressed', [...(await seen()).slice(0, 2), await js('[$("choice").hidden, $("data").checked]')], ['Remove Services Reimagined?', 'Remove', [false, false]]);
check('remove fits', await fits()); await shot('setup-remove');
await js('$("data").click(); $("go").click()'); check('removing the data is passed on', await pressed(), [{ do: 'go', data: true }]);
await call('onSetup', { done: true }); check('removed is said', (await seen())[0], 'Services Reimagined was removed'); await shot('setup-removed');

check('no errors in the page', errors, []);
console.log(bad ? `${bad} page checks failed` : 'page checks passed');
clearTimeout(giveUp);
const ended = new Promise((r) => edge.on('exit', r));
cdp('Browser.close'); await Promise.race([ended, sleep(4000)]);
server.close();
try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch {}
process.exit(bad ? 1 : 0);
