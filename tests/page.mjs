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
const D = (more) => ({ about: 'Does things.', file: '', maker: 'Acme', triggers: 0, recovery: { reset: 0, actions: [] }, ...more });
const LIST = [S('Base', on), S('User', { ...on, needs: ['Base'] }), S('Far', { ...on, needs: ['User'] }), S('Idle'), S('Off', { start: 'Disabled' }), S('Evil', { ...on, name: '</script><img src=x onerror=alert(1)>' })];
const html = (list) => {
  const parts = { STYLE: ui('base.css') + ui('app.css'), THEME: ui('theme.js'), APP: ui('model.js') + ui('app.js'), LIST: JSON.stringify(list).replaceAll('<', '\\u003c') };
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
const shot = async (name) => { if (!shots) return; fs.mkdirSync(shots, { recursive: true }); fs.writeFileSync(path.join(shots, `${name}.png`), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); };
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

check('no errors in the page', errors, []);
console.log(bad ? `${bad} page checks failed` : 'page checks passed');
clearTimeout(giveUp);
const ended = new Promise((r) => edge.on('exit', r));
cdp('Browser.close'); await Promise.race([ended, sleep(4000)]);
server.close();
try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 }); } catch {}
process.exit(bad ? 1 : 0);
