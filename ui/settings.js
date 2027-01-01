'use strict';
/** Rules and texts for the account, the recovery steps and the list of changes. Knows nothing about the page, so it can be tested alone. */
const Setup = (() => {
  // ---- Accounts ----
  /** One way of writing each account, as in setting.rs. */
  const plain = (account) => {
    const a = account.trim().toLowerCase();
    if (['', 'localsystem', '.\\localsystem', 'nt authority\\system'].includes(a)) return 'localsystem';
    if (a === 'nt authority\\local service') return 'nt authority\\localservice';
    if (a === 'nt authority\\network service') return 'nt authority\\networkservice';
    return /[\\@]/.test(a) ? a : `.\\${a}`;
  };
  const KNOWN = { localsystem: 'Local System', 'nt authority\\localservice': 'Local Service', 'nt authority\\networkservice': 'Network Service' };
  function accountKind(account) {
    const a = plain(account);
    return a === 'localsystem' ? 'system' : KNOWN[a] ? 'builtin' : a.startsWith('nt service\\') ? 'virtual' : a.endsWith('$') ? 'managed' : 'normal';
  }
  const accountLabel = (account) => KNOWN[plain(account)] ?? account;
  const sameAccount = (a, b) => plain(a) === plain(b);
  /** What to ask before the account changes. `guard` holds consequences by name in small letters. */
  function accountQuestion(s, to, { guard, undo }) {
    const live = s.state !== 'Stopped', moved = !sameAccount(s.account, to.account), windows = moved || to.desktop === Boolean(s.desktop) ? '' : to.desktop ? `Let ${s.name} show windows on the desktop?` : `Stop ${s.name} from showing windows?`;
    const risk = guard[s.id.toLowerCase()];
    const text = [
      moved ? `It will run as ${accountLabel(to.account)} instead of ${accountLabel(s.account)}.` : windows ? '' : 'Windows uses the new password from the next start of the service.',
      live && moved ? 'It keeps its old account until it restarts.' : live && windows ? 'This works after it restarts.' : '',
      moved && accountKind(s.account) === 'normal' ? 'The app cannot bring back the old password. To undo this you need to type it again.' : '',
      risk ? `If it cannot start with this account: ${risk}` : '',
    ].filter(Boolean).join(' ');
    return { title: moved ? `Change the account of ${s.name}?` : windows || `Change the password for ${s.name}?`, text, list: [], yes: undo ? 'Undo' : 'Change', strong: Boolean(risk) };
  }

  // ---- Recovery ----
  const STEPS = ['Do nothing', 'Restart the service', 'Restart the computer', 'Run a program', 'Restart the service in its own process'];
  const SIZES = { s: 1000, min: 60000, h: 3600000, d: 86400000 }, NEVER = 0xffffffff, MOST = 0xfffffffe;
  const ORDER = ['First', 'Second', 'Third', 'Fourth', 'Fifth', 'Sixth', 'Seventh', 'Eighth', 'Ninth', 'Tenth'];
  /** The steps as rows to show. Windows repeats the last step, so missing ones repeat it too. */
  function steps(recovery, least = 3) {
    const given = recovery.steps, count = Math.max(given.length, least), last = given.at(-1) ?? [0, 0];
    return Array.from({ length: count }, (_, i) => {
      const [step, ms] = given[i] ?? last;
      return { label: i === count - 1 ? 'After that' : ORDER[i] ? `${ORDER[i]} failure` : `Failure ${i + 1}`, step, ms };
    });
  }
  const collect = (rows, rest) => ({ ...rest, steps: rows.map((r) => [r.step, r.ms]) });
  const has = (recovery, step) => recovery.steps.some(([s]) => s === step);
  const fit = (ms, units) => units.find((u) => ms % SIZES[u] === 0) ?? 's';
  /** Milliseconds as a number and a unit, never rounded. */
  const delay = (ms) => { const unit = ms ? fit(ms, ['min']) : 's'; return { amount: ms / SIZES[unit], unit }; };
  const period = (seconds) => { if (seconds === NEVER) return { amount: '', unit: 'never' }; const unit = fit(seconds * 1000, ['d', 'h', 'min']); return { amount: seconds * 1000 / SIZES[unit], unit }; };
  function number(text, size) {
    const t = text.trim().replace(',', '.');
    if (!/^\d+(\.\d+)?$/.test(t)) return { why: 'Type a number, zero or more.' };
    const value = Math.round(Number(t) * size);
    return value > MOST ? { why: 'This time is too long for Windows.' } : { value };
  }
  const toMs = (text, unit) => { const { value, why } = number(text, SIZES[unit]); return why ? { why } : { ms: value }; };
  function toSeconds(text, unit) {
    if (unit === 'never') return { seconds: NEVER };
    const { value, why } = number(text, SIZES[unit] / 1000);
    return why ? { why } : { seconds: value };
  }
  const WORDS = { s: 's', min: 'min', h: 'h' };
  /** A time in words, such as "1.5 s", "2 min" or "3 days". */
  function span(ms) {
    const unit = ms ? fit(ms, ['d', 'h', 'min']) : 's', n = ms / SIZES[unit];
    return `${n} ${WORDS[unit] ?? (n === 1 ? 'day' : 'days')}`;
  }
  const stepText = ({ step, ms }) => (step && ms ? `${STEPS[step]} after ${span(ms)}` : STEPS[step]);
  /** What to ask before recovery changes, or null if it can do no harm. */
  function recoveryQuestion(s, to) {
    const program = has(to, 3), reboot = has(to, 2);
    if (!program && !reboot) return null;
    return {
      title: `Change what happens when ${s.name} fails?`,
      text: [reboot ? 'Windows will restart this PC without asking when the service fails.' : '', program ? `When the service fails, Windows runs this command as ${accountLabel(s.account)}:` : ''].filter(Boolean).join(' '),
      list: program ? [to.program] : [], yes: 'Change', strong: true,
    };
  }

  // ---- Changes in words ----
  const startLabel = ({ start, delayed }) => start + (delayed ? ' (delayed)' : '');
  const resetText = (r) => (r.reset === NEVER ? 'never' : `after ${span(r.reset * 1000)}`);
  /** What is different, in words. For recovery empty if it is the same to Windows. */
  function describe(kind, old, now) {
    if (kind === 'startup') return `${startLabel(old)} to ${startLabel(now)}`;
    if (kind === 'account') {
      if (!sameAccount(old.account, now.account)) return `${accountLabel(old.account)} to ${accountLabel(now.account)}`;
      return old.desktop === now.desktop ? 'Password changed' : now.desktop ? 'May show windows on the desktop' : 'No longer shows windows on the desktop';
    }
    const most = Math.max(old.steps.length, now.steps.length, 3), [a, b] = [steps(old, most), steps(now, most)];
    const differ = b.map((row, i) => [row.label, stepText(a[i]), stepText(row)]).filter(([, x, y]) => x !== y);
    const counts = (r) => r.steps.some(([step]) => step);
    if ((counts(old) || counts(now)) && old.reset !== now.reset) differ.push(['Start counting again', resetText(old), resetText(now)]);
    for (const [label, key] of [['Program', 'program'], ['Message', 'message']]) if (old[key] !== now[key]) differ.push([label, old[key] || 'none', now[key] || 'none']);
    if (old.on_errors !== now.on_errors) differ.push(['Also when it stops with an error', old.on_errors ? 'yes' : 'no', now.on_errors ? 'yes' : 'no']);
    return differ.map(([label, x, y]) => `${label}: ${x} to ${y}`).join('; ');
  }
  return { STEPS, accountKind, accountLabel, accountQuestion, collect, delay, describe, has, period, recoveryQuestion, sameAccount, span, startLabel, stepText, steps, toMs, toSeconds };
})();
if (typeof module !== 'undefined') module.exports = Setup;
