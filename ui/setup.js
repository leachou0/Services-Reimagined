// The small window that installs or removes the app. SETUP says which of them, and what is there already.
const $ = (id) => document.getElementById(id);
const { remove, installed, version } = SETUP;
const button = remove ? 'Remove' : installed ? 'Update' : 'Install';
const first = remove ? 'Your services stay as they are, and so does every change you made to them.' : installed ? 'Your settings, changes and snapshots are kept.' : 'For everyone who uses this PC. Windows asks for permission.';
function say(text, bad = false) { $('text').textContent = text; $('text').classList.toggle('bad', bad); }
function busy(on) { $('go').disabled = $('data').disabled = $('close').disabled = on; $('go').textContent = on ? (remove ? 'Removing' : 'Installing') : button; }
$('title').textContent = remove ? 'Remove Services Reimagined?' : installed ? `Update to Services Reimagined ${version}` : `Install Services Reimagined ${version}`;
$('choice').hidden = !remove;
say(first);
busy(false);
$('go').onclick = () => { busy(true); say('Choose Yes when Windows asks.'); tell('go', { data: remove && $('data').checked }); };
$('close').onclick = () => tell('close');
addEventListener('keydown', (e) => { if (e.key === 'Escape' && !$('close').disabled) tell('close'); });
addEventListener('contextmenu', (e) => e.preventDefault());
/** What became of it: { done }, { declined } or { problem }. `closed`: the app was not opened. */
function onSetup({ done, closed, declined, problem }) {
  busy(false);
  if (declined) return say('Windows got no permission, so nothing was changed.');
  if (problem) return say(problem, true);
  if (!done) return;
  document.body.classList.add('finished');
  $('title').textContent = remove ? 'Services Reimagined was removed' : 'Services Reimagined is installed';
  say(remove ? 'This window closes by itself.' : closed ? 'Find it in the Start menu.' : 'It opens now. From then on, find it in the Start menu.');
}
tell('ready');
