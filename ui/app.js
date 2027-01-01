const $ = (id) => document.getElementById(id);
const el = (tag, props = {}, ...children) => {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...children); // strings become plain text, so a service name can never act as HTML
  return node;
};
const drawn = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));

const ICONS = {
  all: '<path d="M4 6h16M4 12h16M4 18h16"/>', running: '<path d="M8 5.5v13l10.5-6.5z"/>', stopped: '<rect x="6" y="6" width="12" height="12" rx="2"/>',
  idle: '<path d="M12 4 3 19.5h18zM12 10v4.5m0 2.3v.1"/>', auto: '<path d="M13 3 5 13.5h6L10 21l9-11h-6.5z"/>',
  manual: '<circle cx="12" cy="12" r="8.5"/><path d="M12 8v8m-4-4h8"/>', disabled: '<circle cx="12" cy="12" r="8.5"/><path d="m6 6 12 12"/>',
  restart: '<path d="M19.5 12a7.5 7.5 0 1 1-2.2-5.300L20 9.300M20 4.500v4.800h-4.800"/>', save: '<path d="M12 4v11m-5-5 5 5 5-5M4 20h16"/>',
  search: '<circle cx="11" cy="11" r="6.5"/><path d="m16 16 4 4"/>', minus: '<path d="M5 12h14"/>', x: '<path d="m6 6 12 12M18 6 6 18"/>', square: '<rect x="5" y="5" width="14" height="14" rx="1.5"/>',
  down: '<path d="m6 9 6 6 6-6"/>', settings: '<circle cx="8" cy="7" r="2.5"/><circle cx="16" cy="17" r="2.5"/><path d="M10.5 7H20M4 7h1.5M4 17h9.5m5 0H20"/>',
};
const paint = (svg, name) => { svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('aria-hidden', 'true'); svg.innerHTML = ICONS[name]; return svg; };
const icon = (name) => paint(document.createElementNS('http://www.w3.org/2000/svg', 'svg'), name);
for (const svg of document.querySelectorAll('svg[data-icon]')) paint(svg, svg.dataset.icon);

const VIEW_NAMES = { all: 'All services', running: 'Running', stopped: 'Stopped', idle: 'Automatic, not running', auto: 'Automatic', manual: 'Manual', disabled: 'Disabled' };
const CHIP_NAMES = { other: 'Not from Microsoft', trigger: 'Trigger start', delayed: 'Delayed start' };
let all = [], byId = new Map(), chosen = null, gone = false, shown = [], view = 'all', detailed = false, serial = 0, failure = '';
const chips = new Set(), sort = { by: 'name', down: false };
const find = (id) => byId.get(id.toLowerCase());

// ---- Left column, filters, column heads ----
/** The moving highlight from Tinderust's left column. */
const drop = el('div', { className: 'flow still' });
document.querySelector('aside nav').prepend(drop);
let at = null;
function glide(row) {
  const end = drop.parentNode.lastElementChild, tall = end.offsetTop + end.offsetHeight, top = row.offsetTop;
  drop.classList.toggle('still', at === null || at === top);
  drop.classList.toggle('up', top < at);
  drop.style.setProperty('--tall', `${tall}px`);
  drop.style.setProperty('--from', `${top}px`);
  drop.style.setProperty('--to', `${tall - top - row.offsetHeight}px`);
  drop.classList.add('on');
  at = top;
}
for (const [key, label] of Object.entries(VIEW_NAMES)) {
  const button = el('button', { onclick: () => { view = key; draw(true); } }, icon(key), el('b', { textContent: label }), el('i'));
  button.dataset.view = key;
  $(['auto', 'manual', 'disabled'].includes(key) ? 'starts' : 'views').append(el('div', { className: 'folder' }, button));
}
for (const [key, label] of Object.entries(CHIP_NAMES)) {
  const chip = el('button', { className: 'chip', disabled: true, onclick: () => { if (!chips.delete(key)) chips.add(key); draw(true); } }, label, el('i'));
  chip.dataset.chip = key;
  $('smart').append(chip);
}
for (const [by, label] of [['name', 'Name'], ['state', 'Status'], ['start', 'Startup type'], ['pid', 'PID']]) {
  const head = el('button', { onclick: () => { sort.down = sort.by === by && !sort.down; sort.by = by; draw(true); } }, label, icon('down'));
  head.dataset.by = by;
  $('columns').append(head);
}

// ---- The list ----
function marked(s, words) {
  const letters = Array.from(s.name), out = [];
  let from = 0;
  for (const [start, length] of Model.hits(s.f.name, words)) {
    out.push(letters.slice(from, start).join(''), el('mark', { textContent: letters.slice(start, start + length).join('') }));
    from = start + length;
  }
  out.push(letters.slice(from).join(''));
  if (words.some((w) => !s.f.name.includes(w) && s.f.id.includes(w))) out.push(el('small', { textContent: s.id }));
  return out;
}
const stateClass = (s) => `state${s.state === 'Running' ? ' on' : s.state === 'Stopped' ? '' : ' mid'}`;
function fillRow(s) {
  s.stateCell.className = stateClass(s); s.stateCell.textContent = s.state;
  s.startCell.textContent = Model.startText(s);
  s.pidCell.textContent = s.pid || '';
  s.row.ariaLabel = `${s.name}, ${s.state}, ${Model.startText(s)}`; // rows outside the view are not drawn, so their text alone would not be read
}
function addService(data) {
  const s = Model.prepare({ ...data });
  s.label = el('b'); s.stateCell = el('span'); s.startCell = el('span'); s.pidCell = el('span', { className: 'pid' });
  s.row = el('div', { className: 'row', id: `row-${serial++}`, role: 'option', ariaSelected: 'false', onclick: () => choose(s) }, s.label, ' ', s.stateCell, ' ', s.startCell, ' ', s.pidCell);
  s.row.service = s;
  fillRow(s);
  all.push(s);
  byId.set(s.id.toLowerCase(), s);
  return s;
}
function updateService(s, data) {
  Object.assign(s, data);
  Model.prepare(s);
  s.marks = null;
  fillRow(s);
}
function removeService(s) {
  all.splice(all.indexOf(s), 1);
  byId.delete(s.id.toLowerCase());
  if (chosen === s) { gone = true; $('rows').removeAttribute('aria-activedescendant'); $('search').removeAttribute('aria-activedescendant'); }
}
function draw(top) {
  const words = Model.split($('search').value), key = words.join(' ');
  shown = Model.find(all, { query: $('search').value, view, chips: [...chips], sort });
  for (const s of shown) if (s.marks !== key) { s.marks = key; s.label.replaceChildren(...marked(s, words)); }
  const scroll = top ? 0 : $('rows').scrollTop;
  $('rows').replaceChildren(...shown.map((s) => s.row));
  $('rows').scrollTop = scroll;
  $('nothing').hidden = shown.length > 0 || !all.length;
  $('widen').hidden = view === 'all' && !chips.size;
  $('clear-search').hidden = !$('search').value;
  $('title').textContent = VIEW_NAMES[view];
  setText($('shown'), failure && !all.length ? failure : shown.length === all.length ? `${all.length} services` : `${shown.length} of ${all.length} services`);
  for (const head of $('columns').children) { head.setAttribute('aria-pressed', head.dataset.by === sort.by); head.classList.toggle('up', sort.down); }
  for (const chip of $('smart').children) chip.setAttribute('aria-pressed', chips.has(chip.dataset.chip));
  for (const b of document.querySelectorAll('[data-view]')) b.setAttribute('aria-current', b.dataset.view === view);
  glide(document.querySelector(`[data-view=${view}]`).parentNode);
}
const setText = (node, text) => { if (node.textContent !== text) node.textContent = text; }; // so screen readers hear only real changes
function count() {
  for (const b of document.querySelectorAll('[data-view]')) b.lastChild.textContent = all.filter(Model.VIEWS[b.dataset.view]).length;
  if (detailed) for (const c of $('smart').children) { c.disabled = false; c.lastChild.textContent = all.filter(Model.CHIPS[c.dataset.chip]).length; }
  const on = all.filter(Model.live).length;
  $('running').textContent = on;
  $('running-bar').style.transform = `scaleX(${all.length ? on / all.length : 0})`;
  $('running-text').textContent = `of ${all.length} services`;
  $('stopped-text').textContent = `${all.length - on} stopped`;
}

// ---- Details ----
const facts = (pairs) => el('dl', {}, ...pairs.filter(([, v]) => v).flatMap(([k, v]) => [el('dt', { textContent: k }), el('dd', { textContent: v })]));
const wait = (ms) => (ms < 60000 ? `${Math.round(ms / 1000)} s` : ms < 3600000 ? `${Math.round(ms / 60000)} min` : `${Math.round(ms / 3600000)} h`);
const none = (text) => el('p', { className: 'none', textContent: text });
function links(names) {
  return names.map((name) => {
    if (name.startsWith('+')) return none(`Any service of the group ${name.slice(1)}`);
    const s = find(name);
    return s ? el('button', { className: 'link', textContent: s.name, onclick: () => { const now = find(name); if (now) jump(now); else notify('This service was removed.'); } }) : none(`${name} (driver, or not installed)`);
  });
}
/** Chooses a service that may be hidden by the search or a filter. */
function jump(s) {
  if (!shown.includes(s)) { view = 'all'; chips.clear(); $('search').value = ''; draw(true); }
  choose(s, true);
  $('details').focus({ focusVisible: false });
}
function choose(s, reveal) {
  chosen?.row.setAttribute('aria-selected', 'false');
  chosen = s; gone = false;
  s.row.setAttribute('aria-selected', 'true');
  for (const id of ['rows', 'search']) $(id).setAttribute('aria-activedescendant', s.row.id);
  if (reveal) s.row.scrollIntoView({ block: 'nearest' });
  drawDetails(true);
}
function recoverySteps(recovery) {
  if (!recovery) return [['Steps', 'Could not be read']];
  const { actions, reset } = recovery;
  const step = (i) => {
    const [what, delay] = actions[Math.min(i, actions.length - 1)] ?? ['Do nothing', 0];
    return what === 'Do nothing' ? what : delay ? `${what} after ${wait(delay)}` : what;
  };
  const days = Math.round(reset / 86400);
  return [['First', step(0)], ['Second', step(1)], ['After that', step(2)], ['Start over', !actions.length || reset === 0xffffffff || !reset ? '' : reset < 86400 ? `After ${wait(reset * 1000)} without a failure` : `After ${days} day${days === 1 ? '' : 's'} without a failure`]];
}
function drawDetails(top) {
  const s = chosen, box = $('details');
  if (!s || gone) { box.replaceChildren(el('div', { className: 'blank' }, el('p', { textContent: gone ? 'This service was removed.' : 'Choose a service to see its details.' }))); return; }
  // Redrawing would drop the focus and any selected text. Leave the panel alone if nothing in it changed.
  const stops = Model.dependents(all, s.id).filter((id) => Model.live(find(id)));
  const key = JSON.stringify([s.id, s.name, s.state, s.pid, s.start, s.delayed, s.path, s.account, s.needs, s.problem, s.about, s.file, s.maker, s.triggers, s.recovery, stops, s.needs.map((n) => Boolean(find(n))), detailed]);
  if (!top && box.key === key) return;
  box.key = key;
  const section = (title, ...content) => [el('h2', { textContent: title }), ...content];
  const focused = box.contains(document.activeElement);
  box.replaceChildren(
    el('h1', { textContent: s.name }), el('p', { className: 'id', textContent: s.id }),
    el('span', { className: stateClass(s), textContent: s.state }),
    el('p', { className: 'story', textContent: s.about || (!detailed ? '' : s.about === '' ? 'No description.' : 'The description could not be read.') }),
    ...(s.problem ? [el('p', { className: 'story', textContent: `Windows could not describe this service: ${s.problem}` })] : []),
    ...section('General', facts([['Startup', Model.startText(s)], ['PID', s.pid], ['Made by', detailed ? s.maker ?? 'Not stated' : ''], ['Command', s.path], ['File', s.file && !s.path.replaceAll('"', '').toLowerCase().startsWith(s.file.toLowerCase()) ? s.file : '']])),
    ...section('Log on', facts([['Account', s.account || 'Not stated']])),
    ...section('If it fails', ...(detailed ? [facts(recoverySteps(s.recovery))] : [])),
    ...section('Stopping it also stops', ...(stops.length ? links(stops) : [none('Nothing that is running.')])),
    ...section('Needs', ...(s.needs.length ? links(s.needs) : [none('No other service.')])),
  );
  if (focused) box.focus({ focusVisible: false });
  if (top) box.scrollTop = 0;
}

// ---- Called by the app ----
function notify(text) {
  const note = $('note');
  note.textContent = text;
  note.hidePopover(); note.showPopover();
  clearTimeout(notify.timer);
  notify.timer = setTimeout(() => note.hidePopover(), 3000 + text.length * 50);
}
function redraw() { count(); draw(); drawDetails(); }
function onDetails(details) {
  detailed = true;
  for (const s of all) if (Object.hasOwn(details, s.id)) updateService(s, details[s.id]);
  redraw();
  drawn().then(() => { tell('mark', { name: 'details ready' }); tell('measure'); });
}
function onChange({ changed, removed }) {
  for (const c of changed) { const s = find(c.id); if (s) { s.state = c.state; s.pid = c.pid; fillRow(s); } }
  for (const id of removed) { const s = find(id); if (s) removeService(s); }
  redraw();
}
function onAdded({ services, details }) {
  for (const data of services) { const s = find(data.id), full = { ...data, ...details[data.id] }; if (s) updateService(s, full); else addService(full); }
  redraw();
}
/** A fresh list. Keeps the search, the choice and the scroll position. */
function onReload({ services, details, fully }) {
  const ids = new Set(services.map((s) => s.id.toLowerCase()));
  for (const s of [...all]) if (!ids.has(s.id.toLowerCase())) removeService(s);
  onAdded({ services, details });
  if (fully) notify('List is up to date');
}

// ---- Menus ----
/** Opens a menu with these entries: [label, what to do]. */
function openMenu(menu, entries, x, y, back) {
  menu.replaceChildren(...entries.map(([label, act]) => el('button', { role: 'menuitem', tabIndex: -1, textContent: label, onclick: () => { menu.hidePopover(); act(); } })));
  menu.back = back;
  menu.showPopover();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4))}px`;
  menu.firstChild.focus({ focusVisible: false });
}
for (const menu of document.querySelectorAll('.menu')) {
  menu.onkeydown = (e) => {
    const items = [...menu.children], i = items.indexOf(document.activeElement);
    const to = { ArrowDown: (i + 1) % items.length, ArrowUp: (i - 1 + items.length) % items.length, Home: 0, End: items.length - 1 }[e.key];
    if (to !== undefined) { e.preventDefault(); items[to].focus(); }
    if (e.key === 'Tab') { e.preventDefault(); menu.hidePopover(); }
    e.stopPropagation();
  };
  menu.onpointermove = (e) => e.target.closest('button')?.focus({ focusVisible: false });
  menu.addEventListener('beforetoggle', (e) => { if (e.newState === 'closed' && menu.contains(document.activeElement)) menu.back?.focus({ focusVisible: false }); });
}
addEventListener('contextmenu', (e) => {
  if (e.target.matches?.('input[type=text]') && e.button === 2) return; // Windows' own menu, for pasting
  e.preventDefault();
  if (e.target.closest?.('.menu, dialog')) return;
  const clicked = e.target.closest?.('.row')?.service, byKey = !clicked && [$('rows'), $('search')].includes(e.target) && chosen && !gone && shown.includes(chosen);
  const s = clicked ?? (byKey ? chosen : null);
  if (!s) return;
  if (s !== chosen || gone) choose(s);
  if (byKey) s.row.scrollIntoView({ block: 'nearest' });
  const box = s.row.getBoundingClientRect(), [x, y] = byKey ? [box.left + 24, box.bottom] : [e.clientX, e.clientY];
  const copy = (what) => () => tell('copy', { id: s.id, what });
  openMenu($('menu'), [['Copy name', copy('name')], ['Copy service name', copy('id')], ['Copy path', copy('path')], ['Open file location', () => tell('folder', { id: s.id })]], x, y, byKey ? e.target : $('rows'));
});
$('export').onclick = () => {
  const save = (kind) => () => { if (shown.length) tell('export', { kind, ids: shown.map((s) => s.id) }); else notify('There is nothing in the list to export.'); };
  const box = $('export').getBoundingClientRect();
  openMenu($('exports'), [['CSV, for spreadsheets', save('csv')], ['Text', save('text')]], box.left, box.bottom + 6, $('export'));
};
$('exports').addEventListener('toggle', (e) => $('export').setAttribute('aria-expanded', e.newState === 'open'));

// ---- Settings ----
function options(box, name, entries, current, change) {
  box.append(...Object.entries(entries).map(([value, entry]) => {
    const [label, shade] = [entry].flat(), dot = shade ? [el('i')] : [];
    if (shade) dot[0].style.background = shade;
    return el('label', {}, el('input', { type: 'radio', name, value, checked: value === current, onchange: () => { change(value); applyLook(); try { localStorage.setItem('look', JSON.stringify(look)); } catch {} } }), ...dot, label);
  }));
}
options($('modes'), 'mode', MODES, look.mode, (v) => { look.mode = v; });
options($('accents'), 'accent', ACCENTS, look.accent, (v) => { look.accent = v; });
const openSettings = () => { if ($('settings').open) return; $('settings').showModal(); $('modes').querySelector(':checked').focus(); };
$('open-settings').onclick = openSettings;
$('close-settings').onclick = () => $('settings').close();
$('settings').onclick = (e) => { if (e.target === $('settings')) { const b = $('settings').getBoundingClientRect(); if (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom) $('settings').close(); } };

// ---- Mouse and keys ----
$('search').oninput = () => draw(true);
$('clear-search').onclick = () => { $('search').value = ''; draw(true); $('search').focus(); };
$('widen').onclick = () => { view = 'all'; chips.clear(); draw(true); $('search').focus(); };
$('reload').onclick = () => tell('reload');
for (const b of document.querySelectorAll('[data-window]')) b.onclick = () => tell(b.dataset.window);
$('edges').append(...['n', 's', 'e', 'w', 'ne', 'nw', 'se', 'sw'].map((edge) => {
  const strip = el('div', { onpointerdown: (e) => { if (!e.button) tell('resize', { edge }); } });
  strip.dataset.edge = edge;
  return strip;
}));
addEventListener('keydown', (e) => {
  if (e.altKey || e.metaKey) return;
  const key = e.key.toLowerCase();
  if (e.key === 'F5' || (e.ctrlKey && key === 'r')) { e.preventDefault(); if (!e.repeat) tell('reload'); return; }
  if ($('settings').open) return; // nothing behind an open window reacts to keys
  if (e.ctrlKey) {
    if (key === 'f') { e.preventDefault(); $('search').focus(); $('search').select(); }
    if (key === ',') { e.preventDefault(); openSettings(); }
    return;
  }
  const typing = e.target === $('search');
  if (e.key === 'Escape' && $('search').value) { $('search').value = ''; draw(true); return; }
  if (!typing && e.target !== $('rows')) return;
  const last = shown.length - 1, i = gone ? -1 : shown.indexOf(chosen);
  const to = { ArrowDown: i + 1, ArrowUp: i < 0 ? 0 : i - 1, PageDown: i + 12, PageUp: i - 12, ...(typing ? {} : { Home: 0, End: last }) }[e.key];
  if (to === undefined || last < 0) return;
  e.preventDefault();
  choose(shown[Math.max(0, Math.min(last, to))], true);
});

/** For tools/measure.ps1. Types like a person would and times each letter: the work itself, and until the next frame. */
async function timeSearch() {
  const work = [], frame = [];
  for (const word of ['windows update', 'print', 'svchost', 'zzzz', 's']) {
    for (let i = 1; i <= word.length; i++) {
      $('search').value = word.slice(0, i);
      const start = performance.now();
      $('search').dispatchEvent(new Event('input'));
      document.body.offsetHeight; // includes the layout
      work.push(performance.now() - start);
      await new Promise((done) => requestAnimationFrame(() => { const c = new MessageChannel(); c.port1.onmessage = done; c.port2.postMessage(0); }));
      frame.push(performance.now() - start);
    }
  }
  const sum = (l) => { l.sort((a, b) => a - b); return { median: +l[l.length >> 1].toFixed(1), worst: +l.at(-1).toFixed(1) }; };
  tell('result', { page: { services: all.length, search: { work: sum(work), frame: sum(frame) } } });
}

// ---- Start ----
{
  const list = JSON.parse($('list').textContent);
  if (list.error) failure = `Windows did not return the services. ${list.error}`;
  else for (const s of list) addService(s);
  redraw();
  drawn().then(() => { tell('mark', { name: 'list on screen' }); tell('ready'); });
}
