// Makes the pictures in docs for the README, with made-up data, in a hidden Edge. Nothing of this PC is in them.
//   node tools/pictures.mjs        the pictures
//   node tools/pictures.mjs icon   only assets/icon.ico
import { spawn } from 'node:child_process';
import http from 'node:http';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const root = new URL('../', import.meta.url), file = (f) => fs.readFileSync(new URL(f, root)), docs = new URL('docs/', root);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const exe = ['C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe', 'C:/Program Files/Microsoft/Edge/Application/msedge.exe'].find((f) => fs.existsSync(f));

// ---- Made-up PC ----
const HOST = '"C:\\Windows\\System32\\svchost.exe" -k netsvcs -p', SYS = 'C:\\Windows\\System32\\';
let pid = 1040;
/** name, id, state, startup type, file, about, and what differs */
const S = (name, id, state, start, where, about, more = {}) => ({
  service: { id, name, state, pid: state === 'Running' ? (pid += 212) : 0, start, delayed: false, path: where.endsWith('.dll') ? HOST : `"${where}"`, account: 'LocalSystem', needs: [], problem: null, can_stop: state === 'Running', can_pause: false, per_user: false, ...more.service },
  detail: { about, file: where, maker: 'Microsoft Corporation', triggers: 0, recovery: { reset: 86400, steps: [[1, 60000], [1, 120000], [0, 0]], program: '', message: '', on_errors: false }, ...more.detail },
  signer: more.signer ?? 'Microsoft Windows',
});
const R = 'Running', O = 'Stopped', A = 'Automatic', M = 'Manual', acme = (maker) => ({ detail: { maker }, signer: maker });
const PC = [
  S('Acme Backup Agent', 'AcmeBackup', O, A, 'C:\\Program Files\\Acme\\Backup\\agent.exe', 'Backs up your folders every night and keeps the last 30 copies.', acme('Acme Software Ltd.')),
  S('Acme Update Service', 'AcmeUpdate', R, A, 'C:\\Program Files\\Acme\\Update\\update.exe', 'Keeps Acme programs up to date.', { ...acme('Acme Software Ltd.'), service: { delayed: true } }),
  S('Application Information', 'Appinfo', R, M, `${SYS}appinfo.dll`, 'Lets programs run with admin rights.', { detail: { triggers: 1 } }),
  S('Base Filtering Engine', 'BFE', R, A, `${SYS}bfe.dll`, 'Manages firewall and IPsec rules.'),
  S('Bluetooth Support Service', 'bthserv', R, M, `${SYS}bthserv.dll`, 'Finds and pairs Bluetooth devices.', { detail: { triggers: 1 } }),
  S('DHCP Client', 'Dhcp', R, A, `${SYS}dhcpcore.dll`, 'Gets the network address of this computer.'),
  S('DNS Client', 'Dnscache', R, A, `${SYS}dnsrslvr.dll`, 'Remembers the addresses of computers on the network.', { detail: { triggers: 1 } }),
  S('Fax', 'Fax', O, M, `${SYS}fxssvc.exe`, 'Sends and receives faxes.'),
  S('Game Overlay Helper', 'GameOverlay', R, M, 'C:\\Program Files\\Overlay\\helper.exe', 'Shows the frame rate in games.', acme('Overlay Labs')),
  S('Microsoft Defender Antivirus Service', 'WinDefend', R, A, 'C:\\ProgramData\\Microsoft\\Windows Defender\\MsMpEng.exe', 'Helps protect users from malware.', { service: { can_stop: false } }),
  S('Print Spooler', 'Spooler', R, A, `${SYS}spoolsv.exe`, 'Holds print jobs and talks to the printer. If you turn it off, you cannot print or see your printers.', { service: { needs: ['RpcSs'] } }),
  S('Printer Extensions and Notifications', 'PrintNotify', R, M, `${SYS}spool\\notify.dll`, 'Shows messages of the printer.', { service: { needs: ['Spooler'] } }),
  S('Remote Procedure Call (RPC)', 'RpcSs', R, A, `${SYS}rpcss.dll`, 'Lets programs start and talk to each other.', { service: { can_stop: false } }),
  S('Remote Registry', 'RemoteRegistry', O, 'Disabled', `${SYS}regsvc.dll`, 'Lets others change the registry of this computer.', { detail: { triggers: 1 } }),
  S('Secondary Logon', 'seclogon', O, M, `${SYS}seclogon.dll`, 'Starts programs as another user.'),
  S('Server', 'LanmanServer', R, A, `${SYS}srvsvc.dll`, 'Shares files and printers on the network.', { detail: { triggers: 1 } }),
  S('Themes', 'Themes', R, A, `${SYS}themeservice.dll`, 'Manages themes.'),
  S('Windows Audio', 'Audiosrv', R, A, `${SYS}audiosrv.dll`, 'Manages sound for Windows programs.'),
  S('Windows Search', 'WSearch', R, A, `${SYS}SearchIndexer.exe`, 'Makes files, mail and other content quick to find.', { service: { delayed: true } }),
  S('Windows Time', 'W32Time', O, M, `${SYS}w32time.dll`, 'Keeps the clock right.', { detail: { triggers: 1 } }),
  S('Windows Update', 'wuauserv', O, M, `${SYS}wuaueng.dll`, 'Finds, downloads and installs updates.', { detail: { triggers: 1 } }),
  S('Xbox Live Auth Manager', 'XblAuthManager', O, M, `${SYS}XblAuthManager.dll`, 'Signs you in to Xbox Live.'),
];
const page = () => {
  const text = (f) => file(`ui/${f}`).toString('utf8');
  const parts = { STYLE: text('base.css') + text('app.css'), THEME: text('theme.js'), APP: text('model.js') + text('actions.js') + text('settings.js') + text('app.js') + text('update.js'), VERSION: file('Cargo.toml').toString().match(/^version = "(.+?)"/m)[1], GUARD: '{}', LIST: JSON.stringify(PC.map((s) => s.service)) };
  let out = text('index.html').replaceAll(' nonce="%%NONCE%%"', '');
  for (const [name, value] of Object.entries(parts)) out = out.replaceAll(`%%${name}%%`, () => value);
  return out;
};

// ---- Frames ----
const FRAME = '<!doctype html><style>body { margin: 0; } iframe { position: absolute; left: 50px; top: 50px; width: 1180px; height: 760px; border: 0; border-radius: 10px; box-shadow: 0 14px 36px rgb(0 0 0 / .42); }</style><iframe src="/app"></iframe>';
const FONT = '@font-face { font-family: Inter; font-weight: 100 900; src: url(/inter.woff2); } body { margin: 0; }';
const BANNER = `<!doctype html><style>body { margin: 0; width: 2400px; height: 500px; display: grid; place-items: center; }
  span { font: 700 218px/1.3 Arial, sans-serif; letter-spacing: -.035em; white-space: nowrap; color: transparent; background: linear-gradient(97deg, rgb(150 92 204) 0 38%, rgb(96 150 158) 72%) text; filter: drop-shadow(0 0 34px rgb(214 136 189 / .38)); position: relative; }
  span::after { content: "Services Reimagined"; position: absolute; inset: 0; background: linear-gradient(#efbcdc 20%, #d688bd 48%, transparent 78%) text; }</style><span>Services Reimagined</span>`;
const button = (text) => `<!doctype html><style>${FONT}
  b { display: inline-block; margin: 26px 46px 24px; padding: 0 78px; height: 134px; font: 600 54px/132px Inter; letter-spacing: -.01em; white-space: nowrap; color: #2a0f22; border-radius: 67px; background: linear-gradient(#f3cbe3, #e3a2cd 46%, #dc93c3 52%, #e3a5d0); box-shadow: inset 0 3px 2px rgb(255 255 255 / .55), inset 0 -8px 14px rgb(170 80 140 / .35), 0 6px 14px rgb(0 0 0 / .28); }</style><b>${text}</b>`;
const ICON = `<!doctype html><style>body { margin: 0; } svg { display: block; width: 100vw; height: 100vh; }</style><svg viewBox="0 0 32 32" fill="none" stroke="#d688bd" stroke-width="2.3" stroke-linecap="round"><rect x="1" y="1" width="30" height="30" rx="7.5" fill="#17181f" stroke="#3a3b45" stroke-width=".8"/><g transform="translate(4 4)"><circle cx="8" cy="7" r="2.6"/><circle cx="16" cy="17" r="2.6"/><path d="M10.6 7H20M4 7h1.4M4 17h9.4m5.200 0H20"/></g></svg>`;
const server = http.createServer((q, r) => {
  if (q.url.endsWith('.woff2')) { r.setHeader('Content-Type', 'font/woff2'); r.end(file(`assets${q.url}`)); return; }
  r.setHeader('Content-Type', 'text/html; charset=utf-8');
  r.end(q.url === '/app' ? page() : q.url === '/banner' ? BANNER : q.url === '/icon' ? ICON : q.url.startsWith('/button?') ? button(decodeURIComponent(q.url.slice(8))) : FRAME);
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const home = `http://127.0.0.1:${server.address().port}`;

// ---- Edge ----
const profile = fs.mkdtempSync(path.join(os.tmpdir(), 'services-pictures-'));
const edge = spawn(exe, ['--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--no-first-run', 'about:blank']);
const port = await new Promise((r) => { let text = ''; edge.stderr.on('data', (d) => { text += d; const m = text.match(/DevTools listening on ws:\/\/127\.0\.0\.1:(\d+)/); if (m) r(m[1]); }); });
const target = (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find((t) => t.type === 'page');
const ws = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((r) => { ws.onopen = r; });
let n = 0; const open = new Map();
ws.onmessage = ({ data }) => { const m = JSON.parse(data); if (m.id) { open.get(m.id)(m.result ?? m); open.delete(m.id); } };
const cdp = (method, params = {}) => new Promise((r) => { open.set(++n, r); ws.send(JSON.stringify({ id: n, method, params })); });
const js = async (expression) => { const r = await cdp('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description); return r.result?.value; };
const app = (code) => js(`document.querySelector("iframe").contentWindow.eval(${JSON.stringify(code)})`);
const call = (name, value) => app(`${name}(${JSON.stringify(value)}); 0`);
await cdp('Page.enable');
await cdp('Page.addScriptToEvaluateOnNewDocument', { source: 'window.sent = []; window.ipc = { postMessage: (m) => sent.push(JSON.parse(m)) };' });
await cdp('Emulation.setDefaultBackgroundColorOverride', { color: { r: 0, g: 0, b: 0, a: 0 } });
const size = (width, height, scale) => cdp('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: scale, mobile: false });
fs.mkdirSync(docs, { recursive: true });
const save = async (name) => { await sleep(450); fs.writeFileSync(new URL(`${name}.png`, docs), Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); console.log(name); };
const go = async (where) => { await cdp('Page.navigate', { url: home + where }); await sleep(350); await js('document.fonts.ready.then(() => 0)'); };

if (process.argv[2] === 'icon') {
  const sizes = [16, 20, 24, 32, 40, 48, 64, 256], pictures = [];
  for (const px of sizes) { await size(px, px, 1); await go('/icon'); pictures.push(Buffer.from((await cdp('Page.captureScreenshot')).data, 'base64')); }
  const head = Buffer.alloc(6 + 16 * sizes.length); head.writeUInt16LE(1, 2); head.writeUInt16LE(sizes.length, 4);
  let at = head.length;
  sizes.forEach((px, i) => { const e = 6 + 16 * i; head[e] = head[e + 1] = px % 256; head.writeUInt16LE(1, e + 4); head.writeUInt16LE(32, e + 6); head.writeUInt32LE(pictures[i].length, e + 8); head.writeUInt32LE(at, e + 12); at += pictures[i].length; });
  fs.writeFileSync(new URL('assets/icon.ico', root), Buffer.concat([head, ...pictures])); console.log('icon');
  edge.kill(); process.exit(0);
}
await size(2400, 500, 1); await go('/banner'); await save('banner');
for (const [name, text] of [['download', 'Download'], ['usage', 'How to use'], ['safety', 'Safety'], ['license', 'License']]) {
  await size(1200, 184, 1); await go(`/button?${encodeURIComponent(text)}`);
  await size(await js('Math.round(document.querySelector("b").getBoundingClientRect().width) + 92'), 184, 1); await save(`btn-${name}`);
}
await size(1280, 860, 1.5);
const fresh = async () => {
  await go('/'); for (let i = 0; i < 40 && !await app('typeof sent !== "undefined" && sent.some((m) => m.do === "ready")'); i++) await sleep(50);
  await call('onDetails', Object.fromEntries(PC.map((s) => [s.service.id, s.detail])));
  await call('onSignatures', Object.fromEntries(PC.map((s) => [s.detail.file, { state: 'valid', signer: s.signer, microsoft: s.signer === 'Microsoft Windows' }])));
};
const pick = (id) => app(`choose(find("${id}"), true); 0`), errors = (id, list) => call('onErrors', { id, errors: list });
const day = Date.UTC(2026, 11, 30, 7, 15), start = (type, delayed = false) => ({ start: type, delayed });
await fresh(); await pick('Spooler'); await errors('Spooler', []); await save('shot-main');
await app('$("search").focus(); $("search").value = "print"; $("search").oninput(); 0'); await save('shot-search');
await fresh(); await pick('AcmeBackup'); await errors('AcmeBackup', [
  { time: day, text: 'The Acme Backup Agent service terminated unexpectedly. It has done this 2 time(s).' },
  { time: day - 86400000, text: 'A timeout was reached (30000 milliseconds) while waiting for the Acme Backup Agent service to connect.' }]); await save('shot-errors');
await fresh(); await app('for (const id of ["Spooler", "Themes", "WSearch"]) choose(find(id), true, picked.size ? "toggle" : undefined); $("act-stop").click(); 0'); await save('shot-several');
await fresh(); await app('$("open-snapshots").click(); 0'); await call('onSnapshots', []);
await app('snap.waiting = "x"; 0'); await call('onSnapshot', { key: 'x', name: 'Before the update', services: { ...Object.fromEntries(PC.map(({ service: s }) => [s.id, start(s.start, s.delayed)])), AcmeUpdate: start('Manual'), WSearch: start('Disabled'), Fax: start('Disabled') } });
await app('$("snap-rows").querySelector("input").click(); 0'); await save('shot-snapshots');
await fresh(); await app('$("open-changes").click(); 0'); await call('onChanges', [['Windows Search', 'WSearch', start('Disabled'), start('Automatic', true)], ['Remote Registry', 'RemoteRegistry', start('Manual'), start('Disabled')], ['Fax', 'Fax', start('Automatic'), start('Manual')]].map(([name, id, old, now], i) => ({ key: String(i), time: day / 1000 - i * 5400, id, name, old, new: now, undoes: null, certain: true, undone: false }))); await save('shot-changes');
await fresh(); await pick('Spooler'); await app('openSettings(); 0'); await save('shot-settings');
await app('document.querySelector("#settings [data-page=run]").click(); 0'); await call('onCommands', { on: true, taken: [] }); await save('shot-run');
await fresh(); await app('Object.assign(look, { mode: "light", accent: "blue" }); applyLook(); 0'); await pick('Spooler'); await errors('Spooler', []); await save('shot-light');

ws.close(); server.close(); edge.kill(); await sleep(500);
try { fs.rmSync(profile, { recursive: true, force: true, maxRetries: 5, retryDelay: 300 }); } catch {}
process.exit(0);
