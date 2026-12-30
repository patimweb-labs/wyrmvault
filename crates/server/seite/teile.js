// Bausteine für die Webseite und die Browser-Erweiterung.
import { t } from './texte.js';

export const I = {
  LOCK: '\u{e10b}',
  KEY_ROUND: '\u{e4a3}',
  STAR: '\u{e176}',
  TRASH_2: '\u{e18e}',
  FOLDER: '\u{e0d7}',
  PLUS: '\u{e13d}',
  COPY: '\u{e09e}',
  EYE: '\u{e0ba}',
  EYE_OFF: '\u{e0bb}',
  PENCIL: '\u{e1f9}',
  DICES: '\u{e2c5}',
  REFRESH_CW: '\u{e145}',
  X: '\u{e1b2}',
  CHECK: '\u{e06c}',
  ARROW_LEFT: '\u{e048}',
  PAPERCLIP: '\u{e12d}',
  USERS: '\u{e1a4}',
  USER: '\u{e19f}',
  LOG_OUT: '\u{e10e}',
};
export const $ = id => document.getElementById(id);

/// Baut Elemente. Text bleibt Text, nie wird daraus HTML.
export function h(tag, props = {}, ...kids) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(props)) {
    if (k.startsWith('on')) e.addEventListener(k.slice(2), v);
    else if (k === 'data') Object.assign(e.dataset, v);
    else if (k in e && typeof v !== 'string') e[k] = v;
    else if (v !== undefined) e.setAttribute(k, v);
  }
  e.append(...kids.flat().filter(k => k !== null && k !== undefined && k !== false));
  return e;
}
export const icon = n => h('span', { class: 'i', 'aria-hidden': 'true' }, I[n]);
export function button(name, text, onclick, kind = '') {
  return h('button', { type: 'button', class: kind, onclick }, icon(name), text && t(text));
}
export function small(name, text, onclick, kind = 'ghost') {
  return h('button', { type: 'button', class: `${kind} small`, title: t(text), 'aria-label': t(text), onclick }, icon(name));
}
let noteEnd;
export function say(text) {
  const n = $('note');
  n.textContent = t(text);
  n.classList.add('on');
  clearTimeout(noteEnd);
  noteEnd = setTimeout(() => n.classList.remove('on'), 5000);
}
