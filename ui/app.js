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
  again: '<path d="M4.500 12a7.500 7.500 0 0 1 13-5.100L19.500 9M19.500 4.500V9H15M19.500 12a7.500 7.500 0 0 1-13 5.100L4.500 15M4.500 19.500V15H9"/>', more: '<path d="M5.500 12h.1M12 12h.1M18.500 12h.1" stroke-width="3"/>', changes: '<path d="M4 12a8 8 0 1 0 2.400-5.700L4 8.500M4 4v4.500h4.500M12 8v4.500l3 1.800"/>',
  gear: '<path d="M12.2 2h-.4a2 2 0 0 0-2 2v.2a2 2 0 0 1-1 1.7l-.4.3a2 2 0 0 1-2 0l-.2-.1a2 2 0 0 0-2.7.7l-.2.4a2 2 0 0 0 .7 2.7l.2.1a2 2 0 0 1 1 1.7v.5a2 2 0 0 1-1 1.8l-.2.1a2 2 0 0 0-.7 2.7l.2.4a2 2 0 0 0 2.7.7l.2-.1a2 2 0 0 1 2 0l.4.3a2 2 0 0 1 1 1.7v.2a2 2 0 0 0 2 2h.4a2 2 0 0 0 2-2v-.2a2 2 0 0 1 1-1.7l.4-.3a2 2 0 0 1 2 0l.2.1a2 2 0 0 0 2.7-.7l.2-.4a2 2 0 0 0-.7-2.7l-.2-.1a2 2 0 0 1-1-1.8v-.5a2 2 0 0 1 1-1.7l.2-.1a2 2 0 0 0 .7-2.7l-.2-.4a2 2 0 0 0-2.7-.7l-.2.1a2 2 0 0 1-2 0l-.4-.3a2 2 0 0 1-1-1.7V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>', check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  sun: '<circle cx="12" cy="12" r="4"/><path d="M12 3v1.5m0 15V21m9-9h-1.5m-15 0H3m15.4-6.4-1.1 1.1M6.7 17.3l-1.1 1.1m12.8 0-1.1-1.1M6.7 6.7 5.6 5.6"/>', keyboard: '<rect x="2.5" y="6" width="19" height="12" rx="2.5"/><path d="M6.5 10h.01m3.65 0h.01m3.65 0h.01m3.65 0h.01M8 14h8"/>',
  info: '<circle cx="12" cy="12" r="9"/><path d="M12 11v5m0-8.2v.1"/>', apps: '<rect x="4" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="4" width="6.5" height="6.5" rx="1.5"/><rect x="4" y="13.5" width="6.5" height="6.5" rx="1.5"/><rect x="13.5" y="13.5" width="6.5" height="6.5" rx="1.5"/>',
  cards: '<rect x="8" y="3" width="12" height="15" rx="2"/><path d="m5 7-1.3.4a2 2 0 0 0-1.3 2.5l3 9.3a2 2 0 0 0 2.5 1.3L14 18.6"/>',
  'down-line': '<path d="M12 4v11m-5-5 5 5 5-5M5 20h14"/>', command: '<path d="m7 9 3 3-3 3m6 0h4"/><rect x="3" y="4" width="18" height="16" rx="3"/>', down: '<path d="m6 9 6 6 6-6"/>', back: '<path d="M19 12H5m6-6-6 6 6 6"/>', camera: '<path d="M4 8.500h3.500L9 6h6l1.500 2.500H20v10H4z"/><circle cx="12" cy="13" r="3"/>', settings: '<circle cx="8" cy="7" r="2.5"/><circle cx="16" cy="17" r="2.5"/><path d="M10.5 7H20M4 7h1.5M4 17h9.5m5 0H20"/>',
};
const paint = (svg, name) => { svg.setAttribute('viewBox', '0 0 24 24'); svg.setAttribute('aria-hidden', 'true'); svg.innerHTML = ICONS[name]; return svg; };
const icon = (name) => paint(document.createElementNS('http://www.w3.org/2000/svg', 'svg'), name);
for (const svg of document.querySelectorAll('svg[data-icon]')) paint(svg, svg.dataset.icon);

const VIEW_NAMES = { all: 'All services', running: 'Running', stopped: 'Stopped', idle: 'Automatic, not running', auto: 'Automatic', manual: 'Manual', disabled: 'Disabled' };
const CHIP_NAMES = { other: 'Not from Microsoft', trigger: 'Trigger start', delayed: 'Delayed start' };
/** Who signed each file, by its path. Null until the first answer. */
let signatures = null;
const signOf = (s) => (signatures && Object.hasOwn(signatures, s.file ?? '') ? signatures[s.file] : null);
let all = [], byId = new Map(), chosen = null, gone = false, shown = [], view = 'all', detailed = false, serial = 0, failure = '';
/** Services with an action under way, and the startup types chosen but not applied. Both by name in small letters. */
const work = new Map(), edits = new Map();
const GUARD = JSON.parse($('guard').textContent);
/** Every selected service. `chosen` is the one the keys move from. `anchor` is where a selection with Shift begins. */
let picked = new Set(), anchor = null;
const chips = new Set(), sort = { by: 'name', down: false };
const find = (id) => byId.get(id.toLowerCase());

// ---- Left column, filters, column heads ----
/** The moving highlight from Tinderust. Gives a function that moves it to a row, at once if `jump`. */
function makeFlow(list) {
  const drop = el('div', { className: 'flow still' });
  list.prepend(drop);
  let at = null;
  return (row, jump) => {
    const end = list.lastElementChild, tall = end.offsetTop + end.offsetHeight, top = row.offsetTop;
    drop.classList.toggle('still', jump || at === null || at === top);
    drop.classList.toggle('up', top < at);
    drop.style.setProperty('--tall', `${tall}px`);
    drop.style.setProperty('--from', `${top}px`);
    drop.style.setProperty('--to', `${tall - top - row.offsetHeight}px`);
    drop.classList.add('on');
    at = top;
  };
}
const glide = makeFlow(document.querySelector('aside nav'));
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
  s.row.classList.toggle('busy', work.has(s.id.toLowerCase()));
  s.row.ariaLabel = `${s.name}, ${s.state}, ${Model.startText(s)}`; // rows outside the view are not drawn, so their text alone would not be read
}
function addService(data) {
  const s = Model.prepare({ ...data, signed: null });
  s.signed = signOf(s);
  s.label = el('b'); s.stateCell = el('span'); s.startCell = el('span'); s.pidCell = el('span', { className: 'pid' });
  s.row = el('div', { className: 'row', id: `row-${serial++}`, role: 'option', ariaSelected: 'false', onclick: (e) => choose(s, false, e.ctrlKey ? 'toggle' : e.shiftKey ? 'range' : '') }, s.label, ' ', s.stateCell, ' ', s.startCell, ' ', s.pidCell);
  s.row.service = s;
  fillRow(s);
  all.push(s);
  byId.set(s.id.toLowerCase(), s);
  return s;
}
function updateService(s, data) {
  Object.assign(s, data);
  s.signed = signOf(s);
  Model.prepare(s);
  s.marks = null;
  fillRow(s);
}
function removeService(s) {
  all.splice(all.indexOf(s), 1);
  byId.delete(s.id.toLowerCase());
  edits.delete(s.id.toLowerCase());
  if (setup?.s === s) { const { kind } = setup; setup = null; $(kind).close(); notify(`${s.name} was removed.`); }
  if (asking === s && onYes) { $('ask').close(); notify(`${s.name} was removed.`); }
  if (picked.size > 1 && picked.delete(s)) { s.row.ariaSelected = 'false'; if (chosen === s) lead([...picked].at(-1)); if (picked.size === 1) readErrors(); }
  if (chosen === s) { gone = true; $('rows').removeAttribute('aria-activedescendant'); $('search').removeAttribute('aria-activedescendant'); }
}
function draw(top) {
  const words = Model.split($('search').value), key = words.join(' ');
  shown = Model.find(all, { query: $('search').value, view, chips: [...chips], sort });
  for (const s of shown) if (s.marks !== key) { s.marks = key; s.label.replaceChildren(...marked(s, words)); }
  // Nothing that is out of sight may be acted on.
  if (picked.size > 1) { const seen = shown.filter((s) => picked.has(s)); if (seen.length < picked.size) { if (!seen.length) chosen = null; select(seen); drawDetails(true); drawActions(); readErrors(); } }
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
  if (detailed) for (const c of $('smart').children) { if (c.dataset.chip === 'other' && !signatures) continue; c.disabled = false; c.lastChild.textContent = all.filter(Model.CHIPS[c.dataset.chip]).length; }
  const on = all.filter(Model.live).length;
  $('running').textContent = on;
  $('running-bar').style.transform = `scaleX(${all.length ? on / all.length : 0})`;
  $('running-text').textContent = `of ${all.length} services`;
  $('stopped-text').textContent = `${all.length - on} stopped`;
}

// ---- Details ----
/** Values are text or a part of the page. */
const facts = (pairs) => el('dl', {}, ...pairs.filter(([, v]) => v).flatMap(([k, v]) => [el('dt', { textContent: k }), el('dd', {}, v.nodeType ? v : String(v))]));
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
/** Selects exactly these. */
function select(list) {
  for (const s of picked) s.row.setAttribute('aria-selected', 'false');
  picked = new Set(list);
  for (const s of picked) s.row.setAttribute('aria-selected', 'true');
  if (!list.length) for (const id of ['rows', 'search']) $(id).removeAttribute('aria-activedescendant');
  else if (!picked.has(chosen)) lead(list.at(-1));
}
function lead(s) {
  chosen = s; gone = false;
  for (const id of ['rows', 'search']) $(id).setAttribute('aria-activedescendant', s.row.id);
}
/** The selected services in the order of the list, if there are several. */
const group = () => (picked.size > 1 ? shown.filter((s) => picked.has(s)) : null);
/** `how`: 'toggle' adds or takes away this one, 'range' takes everything from the anchor to it. */
function choose(s, reveal, how) {
  const from = shown.indexOf(anchor), to = shown.indexOf(s);
  if (how === 'toggle' && chosen && !gone) {
    const list = picked.has(s) && picked.size > 1 ? [...picked].filter((p) => p !== s) : [...[...picked].filter((p) => shown.includes(p)), s];
    if (list.includes(s)) lead(s);
    select(list);
    anchor = s;
  } else if (how === 'range' && from >= 0 && to >= 0) {
    lead(s);
    select(shown.slice(Math.min(from, to), Math.max(from, to) + 1));
  } else { lead(s); select([s]); anchor = s; }
  if (reveal) s.row.scrollIntoView({ block: 'nearest' });
  drawDetails(true);
  drawActions();
  readErrors();
}
function recoverySteps(recovery) {
  if (!recovery) return [['Steps', 'Could not be read']];
  const { steps, reset } = recovery, acts = steps.some(([step]) => step);
  return [...Setup.steps(recovery).map((row) => [row.label.replace(' failure', ''), Setup.stepText(row)]),
    ['Start over', !acts || reset === 0xffffffff || !reset ? '' : `After ${Setup.span(reset * 1000)} without a failure`],
    ['Program', Setup.has(recovery, 3) && recovery.program], ['Also', acts && recovery.on_errors ? 'When it stops with an error' : '']];
}
/** A signature is proof. "Made by" is only what the file says about itself. */
function signer(s) {
  const text = Model.signText(s.signed);
  if (s.signed?.state === 'broken') return el('span', { className: 'bad', textContent: text });
  return text === 'Microsoft Windows Hardware Compatibility Publisher' ? el('span', {}, text, none('Microsoft signs drivers of other companies with this name.')) : text;
}
/** Asks for the errors of the chosen service. Waits a moment, so passing by with an arrow key asks nothing, and a new error is in the log. */
function readErrors() {
  clearTimeout(readErrors.timer);
  readErrors.timer = setTimeout(() => { const s = target(); if (s && !group()) tell('errors', { id: s.id }); }, 200);
}
function onErrors({ id, errors, problem }) {
  const s = find(id);
  if (!s) return;
  s.errors = errors ?? `The event log of Windows could not be read. ${problem}`;
  if (s === chosen) drawDetails();
}
function errorList({ errors }) {
  if (!Array.isArray(errors)) return none(errors ?? 'Reading…');
  if (!errors.length) return none('None in the event log of Windows.');
  return el('ul', { className: 'errors' }, ...errors.map((e) => el('li', {}, el('small', { textContent: new Date(e.time).toLocaleString() }), e.text)));
}
function drawGroup(list, top) {
  const box = $('details'), key = JSON.stringify(list.map((s) => [s.id, s.name, s.state]));
  if (!top && box.key === key) return;
  box.key = key;
  const on = list.filter(Model.live).length, focused = box.contains(document.activeElement);
  box.replaceChildren(
    el('h1', { textContent: `${list.length} services` }), el('p', { className: 'id', textContent: `${on} running, ${list.length - on} stopped` }),
    el('ul', { className: 'group-list' }, ...list.map((s) => el('li', {}, el('button', { className: 'link', textContent: s.name, onclick: () => { if (find(s.id)) jump(s); } }), el('span', { className: stateClass(s), textContent: s.state })))),
  );
  if (focused) box.focus({ focusVisible: false });
  if (top) box.scrollTop = 0;
}
function drawDetails(top) {
  const s = chosen, box = $('details'), several = group();
  if (several) { drawGroup(several, top); return; }
  if (!s || gone) { box.replaceChildren(el('div', { className: 'blank' }, el('p', { textContent: gone ? 'This service was removed.' : 'Choose a service to see its details.' }))); return; }
  // Redrawing would drop the focus and any selected text. Leave the panel alone if nothing in it changed.
  const stops = Model.dependents(all, s.id).filter((id) => Model.live(find(id)));
  const key = JSON.stringify([s.id, s.name, s.state, s.pid, s.start, s.delayed, s.path, s.account, s.desktop, s.needs, s.problem, s.about, s.file, s.maker, s.signed, s.triggers, s.recovery, s.errors, stops, s.needs.map((n) => Boolean(find(n))), detailed, edits.get(s.id.toLowerCase()), work.has(s.id.toLowerCase())]);
  if (!top && box.key === key) return;
  box.key = key;
  const section = (title, ...content) => [el('h2', { textContent: title }), ...content];
  const focused = box.contains(document.activeElement), part = document.activeElement?.id;
  box.replaceChildren(
    el('h1', { textContent: s.name }), el('p', { className: 'id', textContent: s.id }),
    el('span', { className: stateClass(s), textContent: s.state }),
    el('p', { className: 'story', textContent: s.about || (!detailed ? '' : s.about === '' ? 'No description.' : 'The description could not be read.') }),
    ...(s.problem ? [el('p', { className: 'story', textContent: `Windows could not describe this service: ${s.problem}` })] : []),
    ...section('General', facts([['Startup', startupEditor(s)], ['PID', s.pid], ['Made by', detailed ? s.maker ?? 'Not stated' : ''], ['Signed by', detailed && signer(s)], ['Command', s.path], ['File', s.file && !s.path.replaceAll('"', '').toLowerCase().startsWith(s.file.toLowerCase()) ? s.file : '']])),
    ...section('Recent errors', errorList(s)),
    ...section('Log on', facts([['Account', s.account ? Setup.accountLabel(s.account) : 'Not stated'], ['Desktop', s.desktop && 'May show windows']]), changer('account', s, s.account)),
    ...section('If it fails', ...(detailed ? [facts(recoverySteps(s.recovery)), changer('recovery', s, s.recovery)] : [])),
    ...section('Stopping it also stops', ...(stops.length ? links(stops) : [none('Nothing that is running.')])),
    ...section('Needs', ...(s.needs.length ? links(s.needs) : [none('No other service.')])),
  );
  if (focused) (box.contains($(part)) ? $(part) : box).focus({ focusVisible: false });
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
function redraw() { count(); draw(); drawDetails(); drawActions(); drawCompare(); }
function onDetails(details) {
  detailed = true;
  for (const s of all) if (Object.hasOwn(details, s.id)) updateService(s, details[s.id]);
  redraw();
  drawn().then(() => { tell('mark', { name: 'details ready' }); tell('measure'); });
}
function onSignatures(answers) {
  signatures = answers;
  for (const s of all) s.signed = signOf(s);
  redraw();
}
function onChange({ changed, removed }) {
  for (const c of changed) { const s = find(c.id); if (s) { Object.assign(s, c); fillRow(s); if (s === chosen) readErrors(); } }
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
  if (fully) { notify('List is up to date'); readErrors(); }
}

// ---- Actions ----
const ACTS = { start: 'Start', stop: 'Stop', restart: 'Restart', pause: 'Pause', resume: 'Resume' };
const { startLabel } = Setup;
const same = (a, b) => a.start === b.start && a.delayed === b.delayed;
const startOf = (s) => ({ start: s.start, delayed: Boolean(s.delayed) });
const isBusy = (s) => work.has(s.id.toLowerCase());
const usersOf = (s) => Model.dependents(all, s.id).map(find).filter(Boolean).sort((a, b) => a.name.localeCompare(b.name));
/** The service the open question is about, and what a yes does. */
let asking = null, onYes = null;
/** Questions that came while another one was open. */
const later = [];
/** `late`: an answer brought this question, not a click. The person may be typing, so Enter must not say yes. */
function ask(s, q, yes, late) {
  if (!q) { yes(); return; }
  if ($('ask').open) { later.push([s, q, yes]); return; }
  asking = s; onYes = yes;
  $('ask-title').textContent = q.title;
  $('ask-text').textContent = q.text;
  $('ask-list').replaceChildren(...q.list.map((name) => el('li', { textContent: name })));
  $('ask-list').hidden = !q.list.length;
  $('ask-yes').textContent = q.yes;
  $('ask-no').hidden = Boolean(q.only);
  $('ask').classList.toggle('strong', Boolean(q.strong));
  $('ask').showModal();
  // A result comes by itself. The next key the person types must not close it unread.
  $(q.only ? 'ask-title' : q.strong || late ? 'ask-no' : 'ask-yes').focus();
}
// Arrives a moment late, when the next question may already be open.
$('ask').onclose = () => {
  if ($('ask').open) return;
  asking = onYes = null;
  // Questions about a removed service are dropped. A list of stopped services is always shown.
  while (later.length && !$('ask').open) { const [s, q, yes] = later.shift(); if (q.only || find(s.id)) ask(s, q, yes, true); }
};
// Holding Enter on a button opens a question and must not answer it too.
$('ask').addEventListener('keydown', (e) => { if (e.repeat && (e.key === 'Enter' || e.key === ' ')) e.preventDefault(); });
// A question that opened by itself would close together with the window below it.
$('ask').addEventListener('keydown', (e) => { if (e.key === 'Escape') { e.preventDefault(); $('ask').close(); } });
$('ask-no').onclick = () => $('ask').close();
$('ask-yes').onclick = () => { const yes = onYes; $('ask').close(); asking = onYes = null; yes?.(); };
/** `secret` goes to the app but is not remembered here. */
function send(s, message, secret) {
  if (isBusy(s)) { notify('The last action is still running.'); return; }
  work.set(s.id.toLowerCase(), message);
  const { do: what, ...more } = message;
  tell(what, { ...more, ...secret });
  fillRow(s); drawDetails(); drawActions();
}
/** Starts, stops and so on, after asking if something else is affected. */
function perform(act, s, args) {
  const why = Actions.fits(s, isBusy(s))[act];
  if (why) { notify(why); return; }
  const users = ['stop', 'restart'].includes(act) ? usersOf(s).filter(Model.live) : [];
  askAndSend(act, s, users, args);
}
function askAndSend(act, s, users, args, late) {
  const q = Actions.question(act, s, { users, guard: GUARD });
  ask(s, q, () => send(s, { do: act, id: s.id, ...(args ? { args } : {}), also: users.map((u) => u.id), sure: Boolean(q?.strong) }), late);
}
function changeStartup(s, to, seen, undoes) {
  const q = to.start === 'Disabled' ? Actions.question('disable', s, { users: usersOf(s), guard: GUARD }) : null;
  ask(s, q, () => send(s, { do: 'startup', id: s.id, to, seen, ...(undoes ? { undoes } : {}), sure: Boolean(q?.strong) }));
}
/** The startup type in the details: a menu, then Apply and Cancel. Nothing is sent before Apply. */
function startupEditor(s) {
  if (!s.start) return Model.startText(s);
  if (s.per_user) return el('span', {}, Model.startText(s), none('Windows makes this service for each user. Its startup type cannot be changed here.'));
  const key = s.id.toLowerCase(), edit = edits.get(key), now = startOf(s);
  const set = (to) => { if (same(to, now)) edits.delete(key); else edits.set(key, { to, seen: edit?.seen ?? now }); drawDetails(); $('startup')?.focus({ focusVisible: false }); };
  const button = el('button', { id: 'startup', className: 'chip', ariaHasPopup: 'menu', onclick: () => {
    const box = button.getBoundingClientRect();
    openMenu($('menu'), [{ start: 'Automatic', delayed: false }, { start: 'Automatic', delayed: true }, { start: 'Manual', delayed: false }, { start: 'Disabled', delayed: false }].map((to) => [startLabel(to), () => set(to)]), box.left, box.bottom + 4, () => $('startup'));
  } }, startLabel(edit?.to ?? now), icon('down'));
  button.setAttribute('aria-label', `Startup type: ${startLabel(edit?.to ?? now)}`);
  if (!edit) return el('span', {}, button, ...(s.triggers && s.start !== 'Disabled' ? [none('Windows also starts it when something needs it.')] : []));
  return el('span', {}, button, el('div', { className: 'choice' },
    el('button', { id: 'apply', className: 'chip main', textContent: 'Apply', disabled: isBusy(s), onclick: () => changeStartup(s, edit.to, edit.seen) }),
    el('button', { id: 'cancel', className: 'chip', textContent: 'Cancel', disabled: isBusy(s), onclick: () => { edits.delete(key); drawDetails(); $('startup')?.focus({ focusVisible: false }); } })));
}
const target = () => (chosen && !gone ? chosen : null);

// ---- Several services at once ----
const GROUP = { id: '', name: '' }; // stands for all of them where a question is about one service
const planFor = (act, list) => Actions.plan(act, list, { users: usersOf, busy: isBusy, guard: GUARD });
const DOING = { start: ['Starting', 'started'], stop: ['Stopping', 'stopped'], restart: ['Restarting', 'restarted'], pause: ['Pausing', 'paused'], resume: ['Resuming', 'resumed'] };
function performAll(act, list) {
  if (batch) { notify('The app is still working on the last group.'); return; }
  const { steps, left, question } = planFor(act, list);
  if (!steps.length) { notify(`None of them: ${left[0].why}`); return; }
  ask(GROUP, question, () => startBatch(steps.map(({ s, covers, also }) => ({
    s, covers,
    // Another step or program may have done it by now.
    ready: (now) => (act === 'stop' ? now.state === 'Stopped' : act === 'start' && now.state === 'Running') || Actions.fits(now, isBusy(now))[act],
    message: { do: act, id: s.id, also, sure: question.strong },
  })), ...DOING[act]));
}
const ENDED = 'started and ended again by itself. Some services do that when there is nothing to do.';
/** What runs now. Its parts go to the app one after the other, because the same service can be part of two of them. */
let batch = null;
function startBatch(parts, doing, did) {
  batch = { parts, doing, did, at: -1, now: '', done: 0, total: parts.reduce((n, p) => n + p.covers.length, 0), bad: [], off: false };
  nextPart();
}
/** Everyone in a part that did not work. A restart of one service can cover others. */
const failed = ({ s, covers }, why, rest = 'Not restarted') => [`${s.name}: ${why}`, ...covers.filter((c) => c !== s).map((c) => `${c.name}: ${rest}, because it goes with ${s.name}.`)];
function nextPart() {
  const b = batch;
  for (;;) {
    b.now = '';
    const part = b.parts[++b.at];
    if (!part || b.off) { endBatch(); return; }
    const s = find(part.s.id), why = s ? part.ready(s) : 'It was removed.';
    if (why === true) { b.done += part.covers.length; continue; }
    if (why) { b.bad.push(...failed(part, why)); continue; }
    b.now = part.s.id.toLowerCase();
    $('batch').hidden = false; $('batch-end').disabled = false;
    setText($('batch-text'), `${b.doing} ${b.at + 1} of ${b.parts.length}`);
    send(s, part.message);
    return;
  }
}
function partAnswered({ do: what, to, answer: a }, sent) {
  const b = batch, { s, covers } = b.parts[b.at], count = covers.length, alone = `${ACTS[what] ?? 'Change'} it on its own to decide.`;
  const bad = (text, rest) => b.bad.push(...failed(b.parts[b.at], text, rest));
  const names = (ids) => ids.map((id) => find(id)?.name ?? id).join(', ');
  switch (a.kind) {
    case 'done': b.done += count; if (a.exit === 0) { b.done--; b.bad.push(`${s.name}: It ${ENDED}`); } break;
    case 'declined': b.off = true; if (b.done || b.bad.length) bad('Windows needs your permission for this.'); else b.no = true; break;
    case 'lost': b.off = true; bad('The connection to the part with admin rights ended. Check whether the action was carried out.'); break;
    // Nobody was asked about these, and the person may be elsewhere by now.
    case 'also': { const fresh = a.users.filter((u) => !(sent.also ?? []).includes(u)); bad(`${names(fresh)} ${fresh.length === 1 ? 'needs' : 'need'} it now. ${alone}`); break; }
    case 'sure': bad(`Windows needs it, or a service that stops with it. ${alone}`); break;
    case 'changed': if (to && same(a.now, to)) b.done += count; else bad(`Another program changed it to ${startLabel(a.now)}.`); break;
    case 'busy': bad('It is still busy with something else.'); break;
    default: {
      if (a.no_helper) b.off = true;
      const still = a.stopped ?? [], why = a.text || 'This did not work.', hit = covers.filter((c) => still.includes(c.name));
      // If the one that failed is among the stopped, it did not start, and the others did. If not, it did not even stop.
      if (what !== 'restart' || a.kind !== 'failed' || !still.includes(find(a.at)?.name ?? a.at)) { bad([why, still.length ? `Still stopped: ${still.join(', ')}.` : ''].filter(Boolean).join(' '), a.kind === 'late' ? 'Check whether it runs' : undefined); break; }
      const others = still.filter((name) => !hit.some((c) => c.name === name));
      b.done += count - hit.length;
      b.bad.push(...hit.map((c) => `${c.name}: ${why}`), ...others.map((name) => `${name}: ${why} It was not selected, but stopped with ${s.name}.`));
    }
  }
  nextPart();
}
function endBatch() {
  const b = batch, list = [...b.bad, ...b.parts.slice(b.at).flatMap((p) => p.covers.map((s) => `${s.name}: Not tried any more.`))];
  batch = null;
  $('batch').hidden = true;
  redraw();
  if (b.no) notify('Nothing was changed. Windows needs your permission for this.');
  else if (list.length) ask(GROUP, { title: `${b.done} of ${Actions.many(b.total)} ${b.did}`, text: 'These need a look:', list, yes: 'OK', only: true }, null);
  else notify(`${Actions.many(b.total)} ${b.did}.`);
}
$('batch-end').onclick = () => { if (batch) { batch.off = true; $('batch-end').disabled = true; } };

function drawActions() {
  const several = group();
  if (several) {
    for (const b of document.querySelectorAll('[data-act]')) {
      const n = several.filter((s) => !Actions.fits(s, isBusy(s))[b.dataset.act]).length;
      b.ariaDisabled = n ? null : 'true';
      b.title = n ? `${ACTS[b.dataset.act]} ${n} of ${several.length} selected services` : `${ACTS[b.dataset.act]} is not possible for any of them.`;
    }
    drawSetup();
    return;
  }
  const s = target(), why = s ? Actions.fits(s, isBusy(s)) : null;
  for (const b of document.querySelectorAll('[data-act]')) {
    const no = why ? why[b.dataset.act] : 'Choose a service first.';
    b.ariaDisabled = no ? 'true' : null;
    b.title = no || `${ACTS[b.dataset.act]} ${s.name}`;
  }
  drawSetup();
}
for (const b of document.querySelectorAll('[data-act]')) b.onclick = () => { const s = target(), several = group(); if (several) performAll(b.dataset.act, several); else if (s) perform(b.dataset.act, s); else notify('Choose a service first.'); };
function actionEntries(s) {
  const several = group();
  if (several) return Object.entries(ACTS).map(([act, label]) => [label, () => performAll(act, several), several.some((one) => !Actions.fits(one, isBusy(one))[act]) ? '' : `${label} is not possible for any of them.`]);
  const why = Actions.fits(s, isBusy(s));
  return [...Object.entries(ACTS).map(([act, label]) => [label, () => perform(act, s), why[act]]), ['Start with parameters…', () => openParams(s), why.start]];
}
function openActions() {
  const s = target(), box = $('act-more').getBoundingClientRect();
  if (!s) { notify('Choose a service first.'); return; }
  openMenu($('menu'), actionEntries(s), box.left, box.bottom + 6, $('act-more'));
}
$('act-more').onclick = openActions;
$('menu').addEventListener('toggle', (e) => $('act-more').setAttribute('aria-expanded', e.newState === 'open' && $('menu').back === $('act-more')));
function openParams(s) {
  $('params-title').textContent = `Start ${s.name}`;
  $('params').service = s;
  $('params').showModal();
  $('words').focus();
}
$('params').onclose = () => { if (!$('params').open) $('words').value = ''; };
$('params-no').onclick = () => $('params').close();
$('params-yes').onclick = () => { const s = $('params').service, words = $('words').value.trim(); $('params').close(); $('words').value = ''; if (find(s.id)) perform('start', find(s.id), words); else notify(`${s.name} was removed.`); };
$('words').onkeydown = (e) => { if (e.key === 'Enter') { e.preventDefault(); $('params-yes').click(); } };

// ---- The windows for account and recovery ----
/** The open one: { kind, s, seen, undo, rows, edited, sent }. What is typed lives in the window, so live updates do not touch it. */
let setup = null;
/** The button in the details that opens one, or why there is none. */
function changer(kind, s, known) {
  if (s.per_user) return none('Windows makes this service for each user, so this cannot be changed here.');
  if (!known) return none('This could not be read, so it cannot be changed.');
  const button = el('button', { id: `change-${kind}`, className: 'chip', textContent: 'Change…', onclick: () => (kind === 'account' ? openAccount(s) : openRecovery(s)) });
  button.setAttribute('aria-label', `Change ${kind === 'account' ? 'the account' : 'what happens if it fails'}`);
  return button;
}
function openSetup(kind, s, seen, undo) {
  setup = { kind, s, seen, undo, edited: {}, sent: false };
  $(`${kind}-title`).textContent = kind === 'account' ? `Account of ${s.name}` : `If ${s.name} fails`;
  say('');
  $(kind).showModal();
}
const say = (text) => { $(`${setup.kind}-why`).textContent = text; };
const forget = () => { $('password').value = $('password2').value = ''; };
for (const kind of ['account', 'recovery']) {
  // Arrives a moment late, when the window may be open again.
  $(kind).addEventListener('close', () => { if ($(kind).open) return; forget(); if (setup?.kind === kind) setup = null; });
  for (const id of ['no', 'close']) $(`${kind}-${id}`).onclick = () => $(kind).close();
  $(kind).addEventListener('input', () => { say(''); drawSetup(); });
  $(kind).addEventListener('keydown', (e) => { if (e.key === 'Enter' && e.target.matches('input.field')) { e.preventDefault(); if (!e.repeat) $(`${kind}-yes`).click(); } });
}
// A field cannot show line breaks, so its text counts only after someone typed there.
for (const id of ['program', 'message']) $(id).addEventListener('input', () => { setup.edited[id] = true; });
/** Shows which fields matter and whether there is something to apply. */
function drawSetup() {
  if (!setup) return;
  const busy = isBusy(setup.s), yes = $(`${setup.kind}-yes`);
  let changed;
  if (setup.kind === 'account') {
    const { to, other, secret } = accountForm();
    $('other').hidden = !other;
    $('passwords').hidden = !secret;
    $('desktop-row').hidden = chosenWho() !== 'system';
    changed = !Setup.sameAccount(to.account, setup.seen.account) || (other && !to.account) || to.desktop !== setup.seen.desktop || (secret && Boolean($('password').value || $('password2').value));
  } else {
    for (const row of setup.rows) row.time.hidden = !row.step;
    $('program-row').hidden = !setup.rows.some((r) => r.step === 3);
    $('message-row').hidden = !setup.rows.some((r) => r.step === 2);
    $('reset-amount').hidden = $('reset-unit').value === 'never';
    const { to, why } = recoveryForm();
    changed = Boolean(why) || Setup.describe('recovery', setup.seen, to) !== '';
  }
  yes.disabled = busy || !changed;
  yes.textContent = busy ? 'Working…' : 'Apply';
}

const loginOf = (s) => ({ account: s.account, desktop: Boolean(s.desktop) });
const chosenWho = () => document.querySelector('#account input[name=who]:checked').value;
const fixedAccounts = (s) => ({ system: 'LocalSystem', local: 'NT AUTHORITY\\LocalService', network: 'NT AUTHORITY\\NetworkService', own: `NT SERVICE\\${s.id}` });
/** `undo`: { to, seen, key } of the change to take back. */
function openAccount(s, undo) {
  const at = undo?.to ?? loginOf(s);
  openSetup('account', s, undo?.seen ?? loginOf(s), undo);
  const who = Object.entries(fixedAccounts(s)).find(([, account]) => Setup.sameAccount(account, at.account))?.[0] ?? 'other';
  const radio = document.querySelector(`#account input[value=${who}]`);
  radio.checked = true;
  $('own-name').textContent = fixedAccounts(s).own;
  $('account-name').value = who === 'other' ? at.account : '';
  $('desktop').checked = at.desktop;
  forget(); drawSetup();
  tell('accounts');
  (undo ? $('password') : radio).focus({ focusVisible: false });
}
function onAccounts(names) { $('users').replaceChildren(...names.map((value) => el('option', { value }))); }
function accountForm() {
  const who = chosenWho(), other = who === 'other', typed = other ? $('account-name').value.trim() : fixedAccounts(setup.s)[who];
  // Written as it is stored, if it is the same one.
  const account = typed && Setup.sameAccount(typed, setup.seen.account) ? setup.seen.account : typed;
  return { to: { account, desktop: who === 'system' && $('desktop').checked }, other, secret: other && (!typed || Setup.accountKind(typed) === 'normal') };
}
$('account-yes').onclick = () => {
  const { s, seen, undo } = setup, { to, secret } = accountForm();
  if (!to.account) { say('Type the name of an account.'); $('account-name').focus(); return; }
  if (secret && $('password').value !== $('password2').value) { say('The passwords are not the same.'); $('password2').focus(); return; }
  const back = undo && Setup.sameAccount(to.account, undo.to.account) ? { undoes: undo.key } : {};
  const q = Setup.accountQuestion({ ...s, ...seen }, to, { guard: GUARD, undo: Boolean(back.undoes) });
  ask(s, q, () => {
    const typed = secret ? { password: $('password').value } : undefined;
    forget(); say('');
    if (setup) setup.sent = true;
    send(s, { do: 'account', id: s.id, to, seen, ...back, sure: q.strong }, typed);
  });
};

const RESET_UNITS = { s: 'seconds', min: 'minutes', h: 'hours', d: 'days', never: 'never' };
function openRecovery(s) {
  openSetup('recovery', s, s.recovery);
  const r = s.recovery, own = Setup.has(r, 4), { amount, unit } = Setup.period(r.reset);
  setup.rows = Setup.steps(r).map(({ label, step, ms }) => {
    const row = { label, step, ms, ...Setup.delay(ms) };
    const amount = el('input', { className: 'field', type: 'text', inputMode: 'decimal', maxLength: 12, value: row.amount, oninput: () => { row.amount = amount.value; row.edited = true; } });
    const unit = el('select', { className: 'field', oninput: () => { row.unit = unit.value; row.edited = true; } }, el('option', { value: 's', textContent: 'seconds' }), el('option', { value: 'min', textContent: 'minutes' }));
    unit.value = row.unit;
    const what = el('select', { className: 'field', oninput: () => {
      // A new step starts after a minute, as in Windows' own app.
      if (!row.step && !row.ms) { row.amount = amount.value = 1; row.unit = unit.value = 'min'; row.edited = true; }
      row.step = Number(what.value);
    } }, ...Setup.STEPS.map((text, i) => el('option', { value: i, textContent: text })).filter((o) => own || o.value !== '4'));
    what.value = step;
    what.setAttribute('aria-label', label); amount.setAttribute('aria-label', `${label}: after`); unit.setAttribute('aria-label', `${label}: unit`);
    row.time = el('span', {}, 'after', amount, unit);
    row.node = el('div', { className: 'step' }, el('b', { textContent: label }), what, row.time);
    return row;
  });
  $('steps').replaceChildren(...setup.rows.map((row) => row.node));
  $('reset-unit').replaceChildren(...Object.entries(RESET_UNITS).filter(([key]) => key !== 's' || unit === 's').map(([value, textContent]) => el('option', { value, textContent })));
  $('reset-unit').value = unit; $('reset-amount').value = unit === 'never' ? 1 : amount;
  $('program').value = r.program; $('message').value = r.message; $('on-errors').checked = r.on_errors;
  $('program-as').textContent = `It runs as ${Setup.accountLabel(s.account)}.`;
  drawSetup();
  setup.rows[0].node.querySelector('select').focus({ focusVisible: false });
}
/** What the window says now, or why that is not possible. */
function recoveryForm() {
  const rows = [];
  for (const row of setup.rows) {
    const { ms, why } = row.step && row.edited ? Setup.toMs(String(row.amount), row.unit) : row;
    if (why) return { why: `${row.label}: ${why}` };
    rows.push({ step: row.step, ms });
  }
  const { seconds, why } = Setup.toSeconds($('reset-amount').value, $('reset-unit').value);
  if (why) return { why: `Start counting again: ${why}` };
  const to = Setup.collect(rows, { ...setup.seen, reset: seconds, ...Object.fromEntries(Object.keys(setup.edited).map((id) => [id, $(id).value])), on_errors: $('on-errors').checked });
  return Setup.has(to, 3) && !to.program.trim() ? { why: 'Type the program to run.' } : { to };
}
$('recovery-yes').onclick = () => {
  const { s, seen } = setup, { to, why } = recoveryForm();
  if (why) { say(why); return; }
  sendRecovery(s, to, seen);
};
function sendRecovery(s, to, seen, undoes) {
  const q = Setup.recoveryQuestion(s, to);
  ask(s, q, () => { if (setup) setup.sent = true; send(s, { do: 'recovery', id: s.id, to, seen, ...(undoes ? { undoes } : {}), sure: Boolean(q) }); });
}
/** Takes back a change from the list. */
function undoChange(s, e) {
  const { kind = 'startup', old, new: now, key } = e;
  if (kind === 'startup') changeStartup(s, old, now, key);
  else if (kind === 'recovery') sendRecovery(s, old, now, key);
  else if (Setup.accountKind(old.account) === 'normal') openAccount(s, { to: old, seen: now, key });
  else { const q = Setup.accountQuestion({ ...s, ...now }, old, { guard: GUARD, undo: true }); ask(s, q, () => send(s, { do: 'account', id: s.id, to: old, seen: now, undoes: key, sure: q.strong })); }
}
/** What became of a change of account or recovery. Its window may be closed by now. */
function onSetup(s, { do: what, to, undoes, answer: a }, sent, before) {
  // Only the window that sent it. Another one may be open by now, with something typed in it.
  const open = setup?.sent && setup.kind === what && setup.s === s ? setup : null, account = what === 'account';
  const tellPerson = (text) => { if (open) say(text); else notify(text); };
  switch (a.kind) {
    case 'done': {
      if (open) { setup = null; $(what).close(); $(`change-${what}`)?.focus({ focusVisible: false }); }
      const moved = account && !Setup.sameAccount(before.account, to.account);
      const text = !account ? (undoes ? 'The old steps are back.' : 'The new steps are saved.') : moved ? `Now ${Setup.accountLabel(to.account)}.` : `${Setup.describe('account', before, to)}.`;
      return notify([undoes ? `${s.name}: Undone.` : `${s.name}:`, text, account && s.state !== 'Stopped' ? (moved ? 'It keeps its old account until it restarts.' : 'This works after it restarts.') : '', a.granted ? `${to.account} may now log on as a service.` : ''].filter(Boolean).join(' '));
    }
    case 'changed': {
      const now = account ? `Another program changed the account. It is ${Setup.accountLabel(a.now.account)} now.` : 'Another program changed these steps.';
      if (open) { open.seen = a.now; say(`${now} Apply again to replace that.`); drawSetup(); return; }
      return ask(s, { title: 'Changed by another program', text: `${now} Replace that?`, list: account ? [] : [Setup.describe(what, a.now, to)].filter(Boolean), yes: 'Change anyway', strong: sent.sure }, () => send(s, { ...sent, seen: a.now }), true);
    }
    case 'password':
      if (!open && setup) return notify(`${s.name} was not changed. It needs the password of ${to.account}.`);
      if (!open) openAccount(s, { to, seen: sent.seen, key: undoes });
      say('Type the password of this account.'); $('password').focus();
      return;
    case 'sure': return ask(s, { title: 'Are you sure?', text: GUARD[s.id.toLowerCase()] ?? 'This can affect the whole PC.', list: [], yes: 'Continue', strong: true }, () => send(s, { ...sent, sure: true }), true);
    case 'busy': return tellPerson(`${s.name} is still busy with something else.`);
    case 'declined': return tellPerson('Nothing was changed. Windows needs your permission for this.');
    case 'lost': return tellPerson('The connection to the part with admin rights ended. Check whether the change was made.');
    default: return tellPerson(a.text || 'This did not work.');
  }
}

function onSlow({ id }) { const s = find(id); if (s) notify(`Still working on ${s.name}.`); }
function onAnswer(message) {
  const { id, do: what, to, undoes, answer: a } = message;
  const sent = work.get(id.toLowerCase());
  work.delete(id.toLowerCase());
  const s = find(id), ofGroup = batch?.now === id.toLowerCase();
  if (!s && ofGroup) { partAnswered(message, sent); return; }
  if (!s) { notify(a.text || (a.kind === 'done' ? 'Done. The service is gone now.' : 'This service was removed.')); return; }
  const before = s.state, login = loginOf(s), setting = ['account', 'recovery'].includes(what), now = a.kind === 'done' ? to : a.kind === 'changed' ? a.now : null;
  if (a.kind === 'done' && what === 'startup') { Object.assign(s, to); edits.delete(id.toLowerCase()); }
  if (setting && now) Object.assign(s, what === 'account' ? now : { recovery: now });
  fillRow(s); redraw();
  if (s === chosen) readErrors();
  if (ofGroup) { partAnswered(message, sent); return; }
  if (setting) { onSetup(s, message, sent, login); return; }
  const again = (q, more) => ask(s, q, () => send(s, { ...sent, ...more }), true);
  switch (a.kind) {
    case 'done':
      if (what === 'startup') notify(undoes ? `${s.name} is back to ${startLabel(to)}.` : `${s.name}: ${startLabel(to)}.${to.start === 'Disabled' && before !== 'Stopped' ? ' It keeps running until it stops.' : ''}`);
      else if (a.exit === 0) notify(`${s.name} ${ENDED}`);
      else notify(`${s.name} ${{ start: 'started', stop: 'stopped', pause: 'paused', resume: 'resumed', restart: 'restarted' }[what]}.`);
      break;
    case 'also': askAndSend(what, s, a.users.map((u) => find(u) ?? { id: u, name: u }).sort((x, y) => x.name.localeCompare(y.name)), undefined, true); break;
    case 'sure': again({ title: 'Are you sure?', text: GUARD[id.toLowerCase()] ?? 'Windows needs this service, or one that stops with it.', list: [], yes: 'Continue', strong: true }, { sure: true }); break;
    case 'changed':
      if (same(a.now, sent.to)) { edits.delete(id.toLowerCase()); Object.assign(s, a.now); fillRow(s); redraw(); notify(`${s.name} is already ${startLabel(a.now)}.`); break; }
      again({ title: 'Changed by another program', text: `The startup type of ${s.name} is now ${startLabel(a.now)}. Change it to ${startLabel(sent.to)} anyway?`, list: [], yes: 'Change anyway', strong: sent.sure }, { seen: a.now });
      break;
    case 'busy': notify(`${s.name} is still busy with something else.`); break;
    case 'declined': notify('Nothing was changed. Windows needs your permission for this.'); break;
    case 'lost': notify('The connection to the part with admin rights ended. Check whether the action was carried out.'); break;
    default:
      // What is left stopped matters more than a note that goes away.
      if (a.stopped?.length) ask(s, { title: 'Some services are still stopped', text: a.text, list: a.stopped, yes: 'OK', only: true }, null);
      else notify(a.text || 'This did not work.');
  }
}

// ---- Changes ----
$('open-changes').onclick = () => { tell('changes'); $('changes').showModal(); };
$('close-changes').onclick = () => $('changes').close();
function onChanges(entries) {
  $('no-changes').hidden = entries.length > 0;
  $('change-list').replaceChildren(...entries.slice(0, 500).map((e) => {
    const s = find(e.id), kind = e.kind ?? 'startup', text = Setup.describe(kind, e.old, e.new) || 'Saved again without a difference';
    const now = !s ? 'The service is gone.' : kind === 'startup' ? `It is ${s.start ? startLabel(startOf(s)) : 'unknown'} now.` : kind === 'account' ? `It is ${s.account ? Setup.accountLabel(s.account) : 'unknown'} now.` : 'See its details.';
    const final = kind === 'account' && text === 'Password changed'; // nobody has the old one
    const undo = e.undone ? el('small', { textContent: 'Undone' }) : final ? '' : el('button', { className: 'chip', textContent: 'Undo', onclick: () => { const now = find(e.id); if (now) undoChange(now, e); else notify('This service was removed.'); } });
    if (undo.setAttribute && !e.undone) undo.setAttribute('aria-label', `Undo for ${e.name}: ${text}`);
    return el('li', {}, el('div', {}, el('b', { textContent: e.name }), el('p', { textContent: `${text}${e.certain ? '' : `. May have been changed. ${now}`}` }), el('small', { textContent: new Date(e.time * 1000).toLocaleString() + (e.undoes ? ', undo' : '') })), undo);
  }));
}

// ---- Snapshots ----
/** The snapshot that is open for comparing, and the services ticked in it, by name in small letters. `waiting` is the one asked for. */
const snap = { open: null, waiting: '', saving: '', count: 0, ticked: new Set() };
const shotName = (s) => s.name ?? 'Before changes';
function snapHome() {
  snap.open = null; snap.waiting = ''; snap.ticked.clear();
  $('snap-compare').hidden = $('snap-back').hidden = true;
  $('snap-home').hidden = false;
  $('snapshots-title').textContent = 'Snapshots';
}
$('open-snapshots').onclick = () => { snapHome(); $('snap-why').textContent = ''; tell('snapshots'); $('snapshots').showModal(); $('snap-name').focus({ focusVisible: false }); };
$('close-snapshots').onclick = () => $('snapshots').close();
$('snap-back').onclick = () => { snapHome(); $('snap-name').focus({ focusVisible: false }); };
function saveSnapshot() {
  const name = $('snap-name').value.trim();
  $('snap-why').textContent = name ? '' : 'Type a name first.';
  if (name) { snap.saving = name; tell('save_snapshot', { name }); }
}
$('snap-save').onclick = saveSnapshot;
$('snap-name').onkeydown = (e) => { if (e.key === 'Enter' && !e.repeat) saveSnapshot(); };
$('snap-name').oninput = () => { $('snap-why').textContent = ''; };
function onSnapshots(list) {
  // The list is longer only if saving worked. Otherwise the name stays.
  if (list.length > snap.count && $('snap-name').value.trim() === snap.saving) $('snap-name').value = '';
  snap.count = list.length;
  $('no-snapshots').hidden = list.length > 0;
  $('snap-list').replaceChildren(...list.map((s) => {
    const name = shotName(s), when = new Date(s.time * 1000).toLocaleString();
    const compare = el('button', { className: 'chip', textContent: 'Compare', ariaLabel: `Compare ${name}, ${when}, with now`, onclick: () => { snap.waiting = s.key; tell('open_snapshot', { key: s.key }); } });
    compare.dataset.compare = '';
    const remove = s.name === null ? '' : el('button', { className: 'tool', title: 'Delete', ariaLabel: `Delete ${name}`, onclick: () => ask(GROUP, { title: `Delete ${name}?`, text: 'This snapshot cannot be brought back. Your services do not change.', list: [], yes: 'Delete', strong: true }, () => tell('delete_snapshot', { key: s.key })) }, icon('x'));
    if (remove) remove.dataset.delete = '';
    return el('li', {}, el('div', {}, el('b', { textContent: name }), el('small', { textContent: `${when}, ${Actions.many(s.count)}` })), compare, remove);
  }));
}
function onSnapshot(s) {
  if (snap.waiting !== s.key || !$('snapshots').open) return;
  snap.waiting = ''; snap.open = s; snap.ticked.clear();
  $('snap-home').hidden = true;
  $('snap-compare').hidden = $('snap-back').hidden = false;
  $('snapshots-title').textContent = shotName(s);
  $('snap-rows').key = null;
  drawCompare();
  $('snap-back').focus({ focusVisible: false });
}
function drawCompare() {
  if (!snap.open || !$('snapshots').open) return;
  const { different, same: equal, gone, added, unread } = Model.compare(snap.open.services, all);
  different.sort((a, b) => a.s.name.localeCompare(b.s.name));
  const ids = new Set(different.map(({ s }) => s.id.toLowerCase()));
  for (const id of snap.ticked) if (!ids.has(id)) snap.ticked.delete(id);
  const key = JSON.stringify(different.map(({ s, was }) => [s.id, s.name, startOf(s), was]));
  if ($('snap-rows').key !== key) {
    $('snap-rows').key = key;
    $('snap-rows').replaceChildren(...different.map(({ s, was }) => {
      const id = s.id.toLowerCase();
      return el('li', {}, el('label', {}, el('input', { type: 'checkbox', checked: snap.ticked.has(id), onchange: (e) => { if (e.target.checked) snap.ticked.add(id); else snap.ticked.delete(id); drawTicks(different); } }),
        el('span', {}, el('b', { textContent: s.name }), ' ', el('small', { textContent: `${startLabel(startOf(s))} now, was ${startLabel(was)}` }))));
    }));
  }
  $('snap-same').textContent = different.length ? `${Actions.many(different.length)} ${different.length === 1 ? 'has' : 'have'} another startup type now. ${equal} ${equal === 1 ? 'is' : 'are'} the same.` : 'Every startup type is the same as then.';
  const named = (title, list) => (list.length ? `${title}: ${list.join(', ')}.` : '');
  $('snap-rest').textContent = [named('Not on this PC any more', gone), named('New since then', added.map((s) => s.name)), named('Cannot be read now', unread.map((s) => s.name))].filter(Boolean).join(' ');
  $('snap-all').hidden = different.length < 2;
  $('snap-restore').hidden = !different.length;
  $('snap-all').firstChild.onchange = (e) => {
    snap.ticked = new Set(e.target.checked ? ids : []);
    for (const box of $('snap-rows').querySelectorAll('input')) box.checked = e.target.checked;
    drawTicks(different);
  };
  drawTicks(different);
}
function drawTicks(different) {
  const n = snap.ticked.size, chosen = different.filter(({ s }) => snap.ticked.has(s.id.toLowerCase())), box = $('snap-all').firstChild;
  box.checked = n > 0 && n === different.length; box.indeterminate = n > 0 && n < different.length;
  $('snap-restore').textContent = n ? `Restore ${n}` : 'Restore';
  $('snap-restore').ariaDisabled = n ? null : 'true';
  $('snap-restore').onclick = () => (n ? restore(chosen) : notify('Choose what to restore first.'));
}
function restore(list) {
  if (batch) { notify('The app is still working on the last group.'); return; }
  const q = Actions.restoreQuestion(list, { users: usersOf, guard: GUARD, label: startLabel });
  // `seen` is what the person saw here. The part with admin rights refuses if it is something else by then.
  const parts = list.map(({ s, was: to }) => ({ s, covers: [s], ready: (now) => same(startOf(now), to) || (isBusy(now) ? 'It is still busy with something else.' : ''), message: { do: 'startup', id: s.id, to, seen: startOf(s), sure: q.strong } }));
  ask(GROUP, q, () => { $('snapshots').close(); startBatch(parts, 'Restoring', 'restored'); });
}

// ---- Menus ----
/** Opens a menu with these entries: [label, what to do, why it is not possible]. `back` gets the focus afterwards. */
function openMenu(menu, entries, x, y, back) {
  menu.replaceChildren(...entries.map(([label, act, why]) => el('button', { role: 'menuitem', tabIndex: -1, textContent: label, ariaDisabled: why ? 'true' : null, title: why || '', onclick: () => { menu.hidePopover(); if (why) notify(why); else act(); } })));
  menu.back = back;
  menu.showPopover();
  menu.style.left = `${Math.max(4, Math.min(x, innerWidth - menu.offsetWidth - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, innerHeight - menu.offsetHeight - 4))}px`;
  (menu.querySelector(':not([aria-disabled])') ?? menu.firstChild).focus({ focusVisible: false });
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
  menu.addEventListener('beforetoggle', (e) => { if (e.newState === 'closed' && menu.contains(document.activeElement)) (typeof menu.back === 'function' ? menu.back() : menu.back)?.focus({ focusVisible: false }); });
}
addEventListener('contextmenu', (e) => {
  if (e.target.matches?.('input:is([type=text], [type=password])') && e.button === 2) return; // Windows' own menu, for pasting
  e.preventDefault();
  if (e.target.closest?.('.menu, dialog')) return;
  const clicked = e.target.closest?.('.row')?.service, byKey = !clicked && [$('rows'), $('search')].includes(e.target) && chosen && !gone && shown.includes(chosen);
  const s = clicked ?? (byKey ? chosen : null);
  if (!s) return;
  if (gone || !picked.has(s)) choose(s);
  if (byKey) s.row.scrollIntoView({ block: 'nearest' });
  const box = s.row.getBoundingClientRect(), [x, y] = byKey ? [box.left + 24, box.bottom] : [e.clientX, e.clientY];
  const copy = (what) => () => tell('copy', { id: s.id, what });
  openMenu($('menu'), group() ? actionEntries(s) : [...actionEntries(s), ['Copy name', copy('name')], ['Copy service name', copy('id')], ['Copy path', copy('path')], ['Open file location', () => tell('folder', { id: s.id })]], x, y, byKey ? e.target : $('rows'));
});
$('export').onclick = () => {
  const save = (kind) => () => { if (shown.length) tell('export', { kind, ids: shown.map((s) => s.id) }); else notify('There is nothing in the list to export.'); };
  const box = $('export').getBoundingClientRect();
  openMenu($('exports'), [['CSV, for spreadsheets', save('csv')], ['Text', save('text')]], box.left, box.bottom + 6, $('export'));
};
$('exports').addEventListener('toggle', (e) => $('export').setAttribute('aria-expanded', e.newState === 'open'));

// ---- Settings ----
const settings = $('settings'), pageFlow = makeFlow(settings.querySelector('nav')), calm = matchMedia('(prefers-reduced-motion: reduce)');
function openSettings() {
  if (settings.open) return;
  settings.showModal();
  const current = settings.querySelector('nav [aria-current=true]');
  pageFlow(current.parentElement, true);
  current.focus({ focusVisible: false });
}
$('open-settings').onclick = openSettings;
$('close-settings').onclick = () => settings.close();
// Only a press that starts on the dimmed area closes it, so a drag that ends there does not.
settings.onpointerdown = (e) => {
  const b = settings.getBoundingClientRect();
  if (e.target === settings && (e.clientX < b.left || e.clientX > b.right || e.clientY < b.top || e.clientY > b.bottom)) settings.close();
};
function onCommands({ on, taken, problem }) {
  const box = $('run-commands');
  box.checked = on; box.disabled = false;
  $('run-why').textContent = problem ? `This did not work. ${problem}` : taken.length ? `Another program already uses ${taken.join(' and ')}.` : '';
}
$('run-commands').onchange = (e) => { e.target.disabled = true; tell('set_commands', { on: e.target.checked }); };
for (const button of settings.querySelectorAll('[data-page]')) button.onclick = () => {
  if (button.dataset.page === 'run') tell('commands');
  for (const b of settings.querySelectorAll('[data-page]')) {
    b.setAttribute('aria-current', String(b === button));
    $(`page-${b.dataset.page}`).hidden = b !== button;
  }
  pageFlow(button.parentElement);
};
/** Changes the look and remembers it. The whole window fades at once instead of each part on its own. */
function setLook(change, fade = true) {
  Object.assign(look, change);
  try { localStorage.setItem('look', JSON.stringify(look)); } catch {}
  if (fade && !calm.matches) document.startViewTransition(applyLook).ready.catch(() => {}); else applyLook();
}
const miniApp = (theme) => { const node = el('div', { className: 'mini-app' }, el('div'), el('div')); node.dataset.theme = theme; return node; };
for (const [mode, [label, ...themes]] of Object.entries(MODES)) {
  $('modes').append(el('label', {}, el('input', { type: 'radio', name: 'mode', checked: look.mode === mode, onchange: () => setLook({ mode }) }), el('div', { className: 'sample' }, ...themes.map(miniApp)), el('span', { textContent: label })));
}
for (const [accent, [label, color]] of Object.entries({ ...ACCENTS, custom: ['Custom', look.custom] })) {
  const dot = el('i', {}, icon('check'));
  dot.style.setProperty('--dot', color);
  const radio = el('input', { type: 'radio', name: 'accent', checked: look.accent === accent, onchange: () => setLook({ accent }) });
  const swatch = el('label', {}, radio, dot, label);
  if (accent === 'custom') {
    swatch.className = 'custom';
    const picker = el('input', { type: 'color', value: color, title: 'Choose a color' });
    picker.setAttribute('aria-label', 'Choose a custom accent color');
    picker.onclick = () => { if (!radio.checked) { radio.checked = true; setLook({ accent }); } };
    picker.oninput = () => { dot.style.setProperty('--dot', picker.value); radio.checked = true; setLook({ accent, custom: picker.value }, false); };
    swatch.append(picker);
  }
  $('accents').append(swatch);
}
/** Mei's other apps: icon, name, what it does. The addresses are in shell.rs, under the same key. */
const APPS = { tinderust: ['cards', 'Tinderust', 'Clean out your folders one swipe at a time. Left deletes, right keeps.'] };
for (const [what, [sign, name, about]] of Object.entries(APPS)) {
  const button = el('button', { className: 'chip', textContent: 'View on GitHub', title: 'Opens in your browser', onclick: () => tell('open', { what }) });
  button.setAttribute('aria-label', `View ${name} on GitHub`);
  $('apps').append(el('div', { className: 'box app' }, icon(sign), el('div', {}, el('b', { textContent: name }), el('small', { textContent: about })), button));
}
$('author').onclick = (e) => { e.preventDefault(); tell('open', { what: 'author' }); };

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
  if (document.querySelector('dialog[open]')) return; // nothing behind an open window reacts to keys
  if (e.ctrlKey) {
    if (key === 'f') { e.preventDefault(); $('search').focus(); $('search').select(); }
    if (key === ',') { e.preventDefault(); openSettings(); }
    if (key === 'a' && e.target === $('rows') && shown.length) { e.preventDefault(); if (!shown.includes(chosen)) lead(shown[0]); select([...shown]); drawDetails(true); drawActions(); readErrors(); }
    return;
  }
  const typing = e.target === $('search');
  if (e.key === 'Escape' && $('search').value) { $('search').value = ''; draw(true); return; }
  if (e.key === 'Escape' && group()) { choose(chosen, true); return; }
  if (!typing && e.target !== $('rows')) return;
  const last = shown.length - 1, i = gone ? -1 : shown.indexOf(chosen);
  const to = { ArrowDown: i + 1, ArrowUp: i < 0 ? 0 : i - 1, PageDown: i + 12, PageUp: i - 12, ...(typing ? {} : { Home: 0, End: last }) }[e.key];
  if (to === undefined || last < 0) return;
  e.preventDefault();
  choose(shown[Math.max(0, Math.min(last, to))], true, e.shiftKey ? 'range' : '');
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
