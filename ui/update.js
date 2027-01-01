// ---- Updates ----
const SIX_HOURS = 6 * 3600000;
/** `state`: '' (nothing to show), 'offer', 'working' or 'failed'. `installed`: this copy can update itself. */
const news = { state: '', version: '', installed: false, asked: false };
const stored = (key) => { try { return JSON.parse(localStorage.getItem(key)); } catch { return null; } };
const store = (key, value) => { try { localStorage.setItem(key, JSON.stringify(value)); } catch {} };
const automatic = () => stored('updates') !== false;
const putOff = (version) => { const later = stored('later'); return later?.version === version && Date.now() < later.until; };
function showUpdate(state, text = '') {
  news.state = state;
  $('update').hidden = !state;
  $('update').dataset.state = state;
  $('update-title').textContent = { offer: 'Update available', working: 'Updating', failed: 'Update failed' }[state] ?? '';
  $('update-text').textContent = text;
  $('update-now').textContent = !news.installed ? 'Download' : state === 'failed' ? 'Try again' : 'Update now';
}
function checkUpdate(asked = false) {
  if (news.state === 'working') return;
  news.asked ||= asked;
  if (asked) { $('check-update').disabled = true; $('check-text').textContent = 'Checking'; }
  tell('check_update');
}
/** What GitHub said: { version, installed }, with version null if this is the latest one, or { problem }. */
function onUpdate({ version, installed, problem }) {
  const { asked } = news;
  news.asked = false; $('check-update').disabled = false;
  if (asked) $('check-text').textContent = problem ?? (version ? `Version ${version} is ready. See the left column of the main window.` : 'You have the latest version.');
  // Without being asked, a failed look is not worth a word.
  if (problem || news.state === 'working') return;
  news.version = version; news.installed = installed;
  if (version && (asked || !putOff(version))) showUpdate('offer', `Version ${version} is ready.`); else if (!version) showUpdate('');
}
$('update-now').onclick = () => {
  if (!news.installed) return tell('open', { what: 'release' });
  if (all.some(isBusy)) return notify('A change is still under way. Try again when it is done.');
  showUpdate('working', 'Choose Yes when Windows asks. The app then downloads the update and opens again.');
  tell('update');
};
/** What became of it: { done }, { declined } or { problem }. */
function onUpdated({ done, declined, problem }) {
  if (declined) return showUpdate('offer', 'Windows got no permission, so nothing was changed.');
  if (!done) return showUpdate('failed', problem);
  // A change that began meanwhile is finished and written down first.
  const wait = setInterval(() => { if (!all.some(isBusy)) { clearInterval(wait); tell('reopen'); } }, 100);
}
$('update-later').onclick = () => { store('later', { version: news.version, until: Date.now() + 4 * SIX_HOURS }); showUpdate(''); };
$('update-news').onclick = () => tell('open', { what: 'release' });
$('check-update').onclick = () => checkUpdate(true);
$('auto-updates').checked = automatic();
$('auto-updates').onchange = (e) => { store('updates', e.target.checked); if (e.target.checked) checkUpdate(); };
setTimeout(() => { if (automatic()) checkUpdate(); }, 3000);
setInterval(() => { if (automatic()) checkUpdate(); }, SIX_HOURS);
