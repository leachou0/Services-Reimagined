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
  const parts = { STYLE: ui('base.css') + ui('app.css'), THEME: ui('theme.js'), APP: ui('model.js') + ui('actions.js') + ui('settings.js') + ui('app.js'), VERSION: '9.8.7', GUARD: JSON.stringify({ nerve: 'The network may stop working.' }), LIST: JSON.stringify(list).replaceAll('<', '\\u003c') };
  let out = ui('index.html').replaceAll(' nonce="%%NONCE%%"', '');
  for (const [name, text] of Object.entries(parts)) out = out.replace(`%%${name}%%`, () => text);
  return out;
};
const server = http.createServer((q, r) => { r.setHeader('Content-Type', 'text/html; charset=utf-8'); r.end(q.url === '/' ? html(LIST) : q.url === '/broken' ? html({ error: 'Access is denied.' }) : ''); });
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
const fresh = async () => { await visit('/'); await call('onDetails', Object.fromEntries(LIST.map((s) => [s.id, D()]))); };
const shot = async (name) => { if (!shots) return; fs.mkdirSync(shots, { recursive: true }); await sleep(300); fs.writeFileSync(path.join(shots, `${name}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
await cdp('Runtime.enable'); await cdp('Page.enable');
await cdp('Page.addScriptToEvaluateOnNewDocument', { source: 'window.sent = []; window.ipc = { postMessage: (m) => sent.push(JSON.parse(m)) };' });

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
await visit('/broken');
check('a failed read says why', await js('$("shown").textContent'), 'Windows did not return the services. Access is denied.');

// ---- Actions ----
/** What was sent to the app since the last look, without the small talk. */
const sent = async () => js('(() => { const out = sent.filter((m) => !["mark", "ready", "frame", "measure"].includes(m.do)); sent.length = 0; return out; })()');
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
await js('$("ask-no").click()'); await sleep(50);
check('its own question follows, with the focus on Cancel', [(await asked())?.[0], await js('document.activeElement.id')], ['Stop User?', 'ask-no']);
await call('onAnswer', { id: 'Nerve', do: 'restart', answer: { kind: 'failed', text: 'No.', stopped: ['Nerve'] } });
await call('onChange', { changed: [], removed: ['User', 'Nerve'] }); await sleep(50);
check('a list of stopped services is kept, even if one is removed', (await asked())?.slice(0, 2), ['Some services are still stopped', ['Nerve']]);
await js('$("ask-yes").click()'); await sleep(50);
check('then nothing is left', [await asked(), await sent()], [null, []]);
await fresh(); await sent(); await pick('Base'); await js('$("act-stop").focus()');
for (const autoRepeat of [false, true, true]) { await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r', autoRepeat }); await sleep(30); }
await cdp('Input.dispatchKeyEvent', { type: 'keyUp', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 });
check('holding Enter does not answer the question', [Boolean(await asked()), await sent()], [true, []]);
await press('Enter');
check('pressing it again does', (await sent()).length, 1);
await fresh(); await sent();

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

// ---- Settings ----
await fresh(); await sent();
const page = () => js('[...document.querySelectorAll("#settings .page:not([hidden])")].map((p) => p.id).join()');
const go = (name) => js(`document.querySelector('#settings [data-page=${name}]').click()`);
await js('$("rows").focus()'); await cdp('Input.dispatchKeyEvent', { type: 'keyDown', key: ',', code: 'Comma', windowsVirtualKeyCode: 188, modifiers: 2 }); await sleep(50);
check('Ctrl+comma opens Settings at Appearance', [await js('$("settings").open'), await page()], [true, 'page-appearance']);
check('the pages are in order, About last', await js('[...document.querySelectorAll("#settings nav b")].map((b) => b.textContent)'), ['Appearance', 'Keyboard', 'Other apps', 'About']);
check('About sits at the bottom', await js('(() => { const n = $("settings").querySelector("nav").getBoundingClientRect(), b = document.querySelector("[data-page=about]").getBoundingClientRect(); return n.bottom - b.bottom < 12; })()'));
await js('document.querySelectorAll("#modes input")[0].click()'); const clicked = Date.now(); // the fade begins with a later frame
while (await js('document.documentElement.dataset.theme') !== 'light' && Date.now() - clicked < 2000) await sleep(10);
console.log(`theme changed after ${Date.now() - clicked} ms`);
check('a theme applies at once and is kept', await js('[document.documentElement.dataset.theme, JSON.parse(localStorage.getItem("look")).mode]'), ['light', 'light']);
await sleep(300); await shot('settings-light'); await js('document.querySelectorAll("#modes input")[1].click()');
await js('(() => { const p = document.querySelector("#accents input[type=color]"); p.value = "#12ab34"; p.dispatchEvent(new Event("input")); })()');
check('a custom color applies', await js('[getComputedStyle(document.documentElement).getPropertyValue("--pick").trim(), document.documentElement.dataset.accent, document.querySelector("#accents .custom input").checked]'), ['#12ab34', 'custom', true]);
await visit('/'); check('and survives a restart', await js('getComputedStyle(document.documentElement).getPropertyValue("--pick").trim()'), '#12ab34');
await js('openSettings(); document.querySelector("#accents input").click()'); await sleep(300); await shot('settings');
await go('keyboard'); check('one page at a time', await page(), 'page-keyboard'); await sleep(300); await shot('settings-keyboard');
await go('apps'); await sleep(300); await shot('settings-apps'); await sent();
check('Tinderust is listed', await js('$("apps").innerText.includes("Tinderust")'));
await js('$("apps").querySelector("button").click()');
check('its button opens its page, by name only', await sent(), [{ do: 'open', what: 'tinderust' }]);
await go('about'); check('About names the author and the version', await js('$("page-about").innerText.replace(/\\s+/g, " ").trim()'), 'by Mei https://guns.lol/leachou0 Services 9.8.7');
await sleep(300); await shot('settings-about');
await js('$("author").click()');
check('the link opens outside', [await sent(), await js('location.pathname')], [[{ do: 'open', what: 'author' }], '/']);
await js('$("close-settings").click()'); await js('openSettings()');
check('it opens again where it was', await page(), 'page-about');
await js('$("close-settings").click(); localStorage.clear()');

check('no errors in the page', errors, []);
console.log(bad ? `${bad} page checks failed` : 'page checks passed');
clearTimeout(giveUp);
const ended = new Promise((r) => edge.on('exit', r));
cdp('Browser.close'); await Promise.race([ended, sleep(4000)]);
server.close();
try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch {}
process.exit(bad ? 1 : 0);
