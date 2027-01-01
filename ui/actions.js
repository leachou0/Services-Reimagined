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
  return { fits, question };
})();
if (typeof module !== 'undefined') module.exports = Actions;
