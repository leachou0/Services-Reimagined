'use strict';
// Runs before the page is drawn, so the window never flashes the wrong theme.
const ACCENTS = { pink: ['Pink', '#d688bd'], violet: ['Violet', '#8b7cf6'], blue: ['Blue', '#5b9df5'], cyan: ['Cyan', '#3fc1d9'], amber: ['Amber', '#e5a93d'], graphite: ['Graphite', '#b9bcc6'] };
const MODES = { dark: 'Dark', light: 'Light', system: 'Same as Windows' };
const look = { mode: 'dark', accent: 'pink' };
try {
  const saved = JSON.parse(localStorage.getItem('look')) || {};
  if (Object.hasOwn(MODES, saved.mode)) look.mode = saved.mode;
  if (Object.hasOwn(ACCENTS, saved.accent)) look.accent = saved.accent;
} catch {}
const systemDark = matchMedia('(prefers-color-scheme: dark)');
const tell = (what, more) => window.ipc?.postMessage(JSON.stringify({ do: what, ...more }));
function applyLook() {
  const root = document.documentElement;
  root.dataset.theme = look.mode === 'system' ? (systemDark.matches ? 'dark' : 'light') : look.mode;
  root.dataset.accent = look.accent;
  root.style.setProperty('--pick', ACCENTS[look.accent][1]);
  // The window's own edge takes the same color, so no line shows around the page.
  tell('frame', { color: getComputedStyle(root).getPropertyValue('--shell').trim() });
}
systemDark.addEventListener('change', applyLook);
applyLook();
