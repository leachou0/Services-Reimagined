'use strict';
/** Searching, sorting and grouping services. Knows nothing about the page, so it can be tested alone. */
const Model = (() => {
  // Ignores case and accents. All four Turkish i letters count as one. One output letter per input letter, so matches can be marked.
  const base = (c) => { const parts = c.normalize('NFD'); return /^\p{M}+$/u.test(parts.slice(1)) ? parts[0] : c; }; // only accents go: Korean syllables also come apart, but into letters
  const fold = (text) => Array.from(text ?? '', (c) => (c === 'ı' ? 'i' : base(c).toLowerCase()[0] ?? c)).join('');
  const collator = new Intl.Collator(undefined, { sensitivity: 'base', numeric: true });
  const live = (s) => s.state !== 'Stopped';
  const startText = (s) => (s.start ? s.start + (s.delayed ? ' (delayed)' : s.triggers && s.start !== 'Disabled' ? ' (trigger)' : '') : 'Unavailable');

  const UNSIGNED = {
    unsigned: 'Nobody. The file has no signature', broken: 'The file was changed after it was signed', unproven: 'Signed, but Windows cannot confirm by whom', missing: 'The file is missing',
    hidden: 'Not known. It runs in svchost.exe, and Windows does not say from which file', unknown: 'Could not be checked',
    runner: 'Microsoft Windows, but this program only runs another file',
  };
  /** Who signed the file, or why that is not known. Null while it is being checked. */
  const signText = (signed) => (!signed ? 'Checking…' : signed.state === 'valid' ? signed.signer : UNSIGNED[signed.state] ?? UNSIGNED.unknown);

  const VIEWS = {
    all: () => true,
    running: live,
    stopped: (s) => !live(s),
    idle: (s) => s.start === 'Automatic' && !live(s),
    auto: (s) => s.start === 'Automatic',
    manual: (s) => s.start === 'Manual',
    disabled: (s) => s.start === 'Disabled',
  };
  const CHIPS = { other: (s) => !s.signed?.microsoft, trigger: (s) => s.triggers > 0, delayed: (s) => Boolean(s.delayed) };
  const ORDERS = {
    name: () => 0,
    state: (a, b) => collator.compare(a.state, b.state),
    start: (a, b) => collator.compare(startText(a), startText(b)),
    pid: (a, b) => a.pid - b.pid,
  };

  /** Adds the folded text that search looks through. Call again when a service's text changes. */
  function prepare(s) {
    s.f = { name: fold(s.name), id: fold(s.id), rest: fold([s.about, s.path, s.file, s.maker].filter(Boolean).join('\n')) };
    return s;
  }
  const split = (query) => fold(query).split(/\s+/).filter(Boolean);
  /** Lower is better, -1 is no match. Every word must be found somewhere. */
  function rank(s, words) {
    let worst = 0;
    for (const w of words) {
      const at = s.f.name.indexOf(w);
      const r = at === 0 ? 0 : at > 0 ? 1 : s.f.id.includes(w) || (s.pid && String(s.pid) === w) ? 2 : s.f.rest.includes(w) ? 3 : -1;
      if (r < 0) return -1;
      worst = Math.max(worst, r);
    }
    return worst;
  }
  function find(services, { query, view, chips, sort }) {
    const words = split(query), found = [];
    for (const s of services) {
      if (!VIEWS[view](s) || !chips.every((c) => CHIPS[c](s))) continue;
      const r = rank(s, words);
      if (r >= 0) found.push([r, s]);
    }
    const way = sort.down ? -1 : 1, order = ORDERS[sort.by];
    return found.sort(([ra, a], [rb, b]) => ra - rb || (order(a, b) || collator.compare(a.name, b.name)) * way).map(([, s]) => s);
  }
  /** Where the words are in a folded name: [start, length], in order and never overlapping. */
  function hits(name, words) {
    let end = 0;
    return words.map((w) => [name.indexOf(w), w.length]).filter(([at]) => at >= 0).sort((a, b) => a[0] - b[0] || b[1] - a[1])
      .filter(([at, length]) => { if (at < end) return false; end = at + length; return true; });
  }
  /** Everything that needs this service, including what needs those. */
  function dependents(services, id) {
    const users = new Map();
    for (const s of services) for (const need of s.needs ?? []) { const k = need.toLowerCase(); if (!users.has(k)) users.set(k, []); users.get(k).push(s.id); }
    const first = id.toLowerCase(), seen = new Set([first]), out = [], open = [first];
    while (open.length) for (const user of users.get(open.pop()) ?? []) {
      const k = user.toLowerCase();
      if (!seen.has(k)) { seen.add(k); out.push(user); open.push(k); }
    }
    return out;
  }
  /** What a snapshot says against now. Copies for each user have another name at each sign-in, so they are left out. */
  function compare(saved, services) {
    const was = new Map(Object.entries(saved).map(([id, v]) => [id.toLowerCase(), v])), out = { different: [], same: 0, gone: [], added: [], unread: [] };
    const here = new Set(services.map((s) => s.id.toLowerCase()));
    for (const s of services) {
      const old = was.get(s.id.toLowerCase());
      if (s.per_user) continue;
      if (!old) out.added.push(s);
      else if (!s.start) out.unread.push(s);
      else if (old.start === s.start && Boolean(old.delayed) === Boolean(s.delayed)) out.same++;
      else out.different.push({ s, was: old });
    }
    out.gone = Object.keys(saved).filter((id) => !here.has(id.toLowerCase()) && !/_[0-9a-f]{4,}$/i.test(id));
    return out;
  }
  return { compare, fold, prepare, split, find, hits, dependents, live, startText, signText, VIEWS, CHIPS };
})();
if (typeof module !== 'undefined') module.exports = Model;
