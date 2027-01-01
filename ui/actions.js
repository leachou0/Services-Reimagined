'use strict';
/** Which actions fit a service, and what to ask before them. Knows nothing about the page, so it can be tested alone. */
const Actions = (() => {
  const MOVING = ['Starting', 'Stopping', 'Pausing', 'Resuming'];
  /** For each action '' if it is possible, or the reason if not. */
  function fits(s, busy) {
    const wait = busy ? 'The last action is still running.' : MOVING.includes(s.state) ? `The service is ${s.state.toLowerCase()} right now.` : '';
    if (wait) return { start: wait, stop: wait, pause: wait, resume: wait, restart: wait };
    const stopped = s.state === 'Stopped', off = s.start === 'Disabled';
    const stop = stopped ? 'The service is not running.' : s.can_stop ? '' : 'Windows does not allow stopping this service.';
    return {
      start: !stopped ? 'The service is already running.' : off ? 'Disabled. Change the startup type first.' : '',
      stop,
      pause: s.state === 'Paused' ? 'The service is already paused.' : stopped ? 'The service is not running.' : s.can_pause ? '' : 'This service cannot be paused.',
      resume: s.state === 'Paused' ? '' : 'The service is not paused.',
      restart: stop || (off ? 'Disabled, so it could not start again.' : ''),
    };
  }
  /** What to ask first, or null. `users` are the services that need this one. `guard` holds consequences by name in small letters. */
  function question(act, s, { users, guard }) {
    if (!['stop', 'restart', 'disable'].includes(act)) return null;
    const hit = act === 'disable' ? [s] : [s, ...users];
    const bad = [...new Set(hit.map((h) => guard[h.id.toLowerCase()]).filter(Boolean))];
    const listed = act === 'disable' ? users.filter((u) => u.start !== 'Disabled') : users;
    if (!bad.length && !listed.length) return null;
    const verb = { stop: 'Stop', restart: 'Restart', disable: 'Disable' }[act];
    const about = !listed.length ? '' : { stop: 'These running services need it and stop too:', restart: 'These running services need it. They stop and start with it:', disable: 'These services need it and will not start any more:' }[act];
    return {
      title: `${verb} ${s.name}?`,
      text: [...bad, about].filter(Boolean).join(' '),
      list: listed.map((u) => (act === 'restart' && u.start === 'Disabled' ? `${u.name} (disabled, will not start again)` : u.name)),
      yes: listed.length && act !== 'disable' ? `${verb} all ${listed.length + 1}` : verb,
      strong: bad.length > 0,
    };
  }
  const VERBS = { start: 'Start', stop: 'Stop', restart: 'Restart', pause: 'Pause', resume: 'Resume' };
  const many = (n, word = 'service') => `${n} ${word}${n === 1 ? '' : 's'}`;
  /** One action for several services: the steps in a safe order, who is left out, and the one question before it all.
   *  `users` gives everyone that needs a service, also indirectly. */
  function plan(act, picked, { users, busy, guard }) {
    const ends = ['stop', 'restart'].includes(act), left = [], fit = [];
    for (const s of picked) { const why = fits(s, busy(s))[act]; if (why) left.push({ s, why }); else fit.push({ s, all: users(s) }); }
    // Whoever is needed by a service is needed by everyone that needs it, so the one with fewer users comes later in the chain.
    fit.sort((a, b) => (['stop', 'pause'].includes(act) ? 1 : -1) * (a.all.length - b.all.length));
    const steps = [];
    for (const { s, all } of fit) {
      const first = act === 'restart' && steps.find((x) => x.also.includes(s.id));
      if (first) first.covers.push(s); else steps.push({ s, covers: [s], also: ends ? all.filter((u) => u.state !== 'Stopped').map((u) => u.id) : [] });
    }
    if (!fit.length) return { steps, left, question: null };
    const mine = picked.filter((s) => fit.some((x) => x.s === s)), others = ends ? [...new Set(fit.flatMap((x) => x.all))].filter((u) => u.state !== 'Stopped' && !mine.includes(u)) : [];
    const bad = ends ? [...new Set([...mine, ...others].map((h) => guard[h.id.toLowerCase()]).filter(Boolean))] : [];
    const out = left.filter(({ s }) => !others.includes(s)), stuck = others.map((u) => [u, fits(u, busy(u)).stop]).filter(([u, why]) => why && left.some((x) => x.s === u)).map(([u]) => u.name);
    const one = others.length === 1, verb = VERBS[act], low = verb.toLowerCase();
    return { steps, left, question: {
      title: `${verb} ${many(mine.length)}?`,
      text: [...bad, others.length && `${others.length} other running ${one ? 'service needs' : 'services need'} them and ${low}${one ? 's' : ''} too.`,
        stuck.length && `Windows does not allow stopping ${stuck.join(', ')}, so this may fail.`,
        out.length && `${many(out.length, 'selected service')} ${out.length === 1 ? 'is' : 'are'} left out, because this is not possible there.`].filter(Boolean).join(' '),
      list: [...mine.map((s) => s.name), ...others.map((u) => `${u.name} (${act === 'restart' && u.start === 'Disabled' ? 'disabled, will not start again' : 'needs one of them'})`)],
      yes: others.length ? `${verb} all ${mine.length + others.length}` : `${verb} ${mine.length}`, strong: bad.length > 0,
    } };
  }
  /** What to ask before startup types go back to what a snapshot says: [{ s, was }]. */
  function restoreQuestion(changes, { users, guard, label }) {
    const off = changes.filter(({ was }) => was.start === 'Disabled').map(({ s }) => s);
    const bad = [...new Set(off.map((s) => guard[s.id.toLowerCase()]).filter(Boolean))];
    const hit = [...new Set(off.flatMap(users))].filter((u) => u.start !== 'Disabled' && !off.some((s) => s.id === u.id));
    return {
      title: `Restore ${many(changes.length, 'startup type')}?`,
      text: [...bad, hit.length && `${many(hit.length, 'other service')} ${hit.length === 1 ? 'needs' : 'need'} them and will not start any more.`].filter(Boolean).join(' '),
      list: changes.map(({ s, was }) => `${s.name}: ${label(s)} to ${label(was)}`).concat(hit.map((u) => `${u.name} (will not start any more)`)), yes: `Restore ${changes.length}`, strong: bad.length > 0,
    };
  }
  return { fits, question, plan, restoreQuestion, many };
})();
if (typeof module !== 'undefined') module.exports = Actions;
