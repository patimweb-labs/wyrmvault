// Zeigt den Tresor. Entschlüsselt wird im Worker, hier liegt nur, was zu sehen ist.
import { t } from './texte.js';

const I = {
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
  LOG_OUT: '\u{e10e}',
};
const KEPT = 'wyrmvault';
const IDLE = 5 * 60e3;
const $ = id => document.getElementById(id);

/// Baut Elemente. Text bleibt Text, nie wird daraus HTML.
function h(tag, props = {}, ...kids) {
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
const icon = n => h('span', { class: 'i', 'aria-hidden': 'true' }, I[n]);
function button(name, text, onclick, kind = '') {
  return h('button', { type: 'button', class: kind, onclick }, icon(name), text && t(text));
}
function small(name, text, onclick, kind = 'ghost') {
  return h('button', { type: 'button', class: `${kind} small`, title: t(text), 'aria-label': t(text), onclick }, icon(name));
}
let noteEnd;
function say(text) {
  const n = $('note');
  n.textContent = t(text);
  n.classList.add('on');
  clearTimeout(noteEnd);
  noteEnd = setTimeout(() => n.classList.remove('on'), 5000);
}

// Der Worker und was er antwortet.
let worker, waiting = new Map(), count = 0;
function begin() {
  worker?.terminate();
  waiting = new Map();
  worker = new Worker('worker.js', { type: 'module' });
  const mine = waiting;
  worker.onmessage = ({ data }) => {
    const w = mine.get(data.n);
    mine.delete(data.n);
    data.error === undefined ? w.yes(data.ok) : w.no(new Error(data.error));
  };
  worker.onerror = () => {
    for (const w of mine.values()) w.no(new Error('Der Browser hat zu wenig Speicher'));
    mine.clear();
  };
}
const ask = (what, args) => new Promise((yes, no) => {
  waiting.set(++count, { yes, no });
  worker.postMessage({ n: count, what, args });
});

// Was dieser Browser sich merken darf: nie das Masterpasswort.
function kept() {
  try { return JSON.parse(localStorage.getItem(KEPT)); } catch { return null; }
}
const pack = b => btoa(Array.from(b, c => String.fromCharCode(c)).join(''));
const unpack = s => Uint8Array.from(atob(s), c => c.charCodeAt(0));

function door(...kids) {
  $('app').replaceChildren(h('main', { class: 'door' }, h('div', { class: 'stack' },
    h('div', { class: 'brand' }, h('img', { src: 'symbol.png', alt: '' }),
      h('div', {}, h('h1', {}, 'WyrmVault'), h('p', { class: 'hint' }, t('Deine Passwörter auf deinem Server')))),
    ...kids)));
}
function connect(trouble) {
  const link = h('input', { type: 'password', autocomplete: 'off', spellcheck: 'false', required: true });
  const bad = h('p', { class: 'bad', role: 'alert', hidden: !trouble }, trouble ? t(trouble) : '');
  door(h('h2', {}, t('Tresor verbinden')),
    h('p', { class: 'hint' }, t('Öffne in der App „Tresor“ und dann „Verbindungscode kopieren“. Füge ihn hier ein oder rufe ihn direkt als Adresse auf.')),
    h('form', { class: 'stack', onsubmit: async e => {
      e.preventDefault();
      try { login(await proven(link.value)); }
      catch (x) { bad.textContent = t(x.message); bad.hidden = false; }
    } }, h('label', {}, t('Verbindungscode'), link), bad,
      h('button', { class: 'main' }, t('Weiter'))));
  link.focus();
}
async function proven(link) {
  link = link.replace(/\s/g, '');
  await ask('check', { link });
  if (new URL(link).origin !== location.origin) throw new Error('Dieser Code gehört zu einem anderen Server');
  return link;
}
function login(link, trouble) {
  const old = kept();
  const same = old?.link === link;
  let key = same && old.key ? unpack(old.key) : undefined;
  const word = h('input', { type: 'password', autocomplete: 'current-password', id: 'word' });
  const keep = h('input', { type: 'checkbox', checked: same || !old });
  const bad = h('p', { class: 'bad', role: 'alert', hidden: !trouble }, trouble ? t(trouble) : '');
  const go = h('button', { class: 'main' }, t('Öffnen'));
  const file = h('input', { type: 'file', hidden: true, onchange: async () => {
    const f = file.files[0];
    if (!f || f.size > 1 << 20) return;
    key = new Uint8Array(await f.arrayBuffer());
    label.lastChild.textContent = t('Schlüsseldatei ist da');
    label.parentNode.querySelector('.hint')?.remove();
  } });
  const label = button('KEY_ROUND', key ? 'Schlüsseldatei ist da' : 'Schlüsseldatei wählen', () => file.click());
  const form = h('form', { class: 'stack', onsubmit: async e => {
    e.preventDefault();
    go.disabled = true;
    go.textContent = t('Schlüssel wird berechnet');
    bad.hidden = true;
    try {
      await ask('open', { link, password: word.value, key });
      word.value = '';
      if (keep.checked) localStorage.setItem(KEPT, JSON.stringify({ link, key: key && pack(key) }));
      else if (same) localStorage.removeItem(KEPT);
      await enter(link);
    } catch (x) {
      begin();
      bad.textContent = t(x.message);
      bad.hidden = false;
      go.disabled = false;
      go.textContent = t('Öffnen');
      word.select();
    }
  } }, h('label', {}, t('Masterpasswort'), word),
    h('div', { class: 'stack' }, label, file, !key && h('p', { class: 'hint' }, t('Nur nötig, wenn dein Tresor einen zweiten Faktor hat.'))),
    h('div', {}, h('label', { class: 'check' }, keep, t('Diesen Browser merken')),
      h('p', { class: 'hint' }, t('Speichert Verbindungscode und Schlüsseldatei hier. Dein Masterpasswort wird nie gespeichert. An fremden Geräten ausschalten.'))),
    bad, go);
  door(h('h2', {}, t('Tresor öffnen')), form,
    button('LOG_OUT', 'Diesen Browser vergessen', () => { localStorage.removeItem(KEPT); connect(); }, 'ghost'),
    h('p', { class: 'hint' }, t('Entschlüsselt wird nur in deinem Browser. Auf einem Gerät mit der App ist sie die sicherere Wahl.')));
  word.focus();
}

// Der offene Tresor.
let S = null;
async function enter(link) {
  S = { link, all: await ask('all'), filter: 'all', search: '', id: null, one: null, edit: null, busy: false, last: Date.now() };
  frame();
}
async function lock(asked) {
  if (!S) return;
  const { link } = S;
  if (!asked && S.edit) await store(true).catch(() => {});
  if (S?.all.pending) {
    if (asked && !confirm(t('Änderungen sind noch nicht auf dem Server. Trotzdem sperren? Sie gehen verloren.'))) return;
    if (!asked) await Promise.race([sync(true), new Promise(r => setTimeout(r, 15000))]);
  }
  S = null;
  begin();
  wipe();
  login(link);
}
async function sync(quiet) {
  const s = S;
  if (!s || s.busy) return;
  s.busy = true;
  state();
  try {
    const { news, twice } = await ask('sync');
    s.trouble = null;
    if (S !== s) return;
    s.all = await ask('all');
    if (news) {
      if (!s.all.items.some(i => i.id === s.id)) s.id = null;
      if (!s.edit) await choose(s.id, true);
      lists();
    }
    if (twice) say('Auch ein anderes Gerät hat etwas geändert. Beide Fassungen sind erhalten.');
    else if (!quiet) say('Abgeglichen');
  } catch (e) {
    s.trouble = e.message;
    if (!quiet) say(e.message);
  } finally {
    s.busy = false;
    if (S === s) state();
  }
}
/// Nach einer Änderung: neu zeichnen und auf den Server bringen.
async function changed(text) {
  S.all = await ask('all');
  lists();
  await sync(true);
  if (S) say(S.trouble ?? text);
}
function state() {
  const e = $('state');
  if (!e) return;
  const late = S.trouble || S.all.pending;
  e.textContent = t(S.busy ? 'Wird abgeglichen' : S.trouble ?? (S.all.pending ? 'Noch nicht auf dem Server' : 'Auf dem Server'));
  e.classList.toggle('late', !!late && !S.busy);
}
function frame() {
  const search = h('input', { type: 'search', placeholder: t('Suchen'), 'aria-label': t('Suchen'), autocomplete: 'off', oninput: () => { S.search = search.value; lines(); } });
  const side = h('aside', { class: 'side' },
    h('header', {}, h('img', { src: 'symbol.png', alt: '' }),
      h('div', { class: 'grow' }, h('b', {}, S.all.name), h('span', { class: 'state', id: 'state' })),
      small('FOLDER', 'Gruppe', () => side.classList.toggle('open'), 'ghost tools'),
      small('LOCK', 'Sperren', () => lock(true), 'ghost tools')),
    h('nav', { id: 'groups' }),
    h('footer', { class: 'stack' }, button('REFRESH_CW', 'Abgleichen', () => sync(), 'ghost'), button('LOCK', 'Sperren', () => lock(true))));
  $('app').replaceChildren(h('div', { class: 'vault', id: 'vault' }, side,
    h('section', { class: 'list' }, h('div', { class: 'top' }, search, small('PLUS', 'Neu', () => leave() && form(null), 'main')), h('div', { class: 'lines', id: 'lines' })),
    h('main', { class: 'one', id: 'one' })));
  lists();
  detail();
  state();
}
const shown = f => i => f === 'bin' ? i.binned : !i.binned && (f === 'all' || (f === 'fav' ? i.favourite : i.group === f));
function lists() {
  const row = (f, name, text, depth = 0) => h('button', { type: 'button', 'aria-current': String(S.filter === f), data: { depth: Math.min(depth, 3) }, onclick: () => {
    S.filter = f;
    document.querySelector('.side').classList.remove('open');
    lists();
  } }, icon(name), h('span', {}, text), h('small', {}, String(S.all.items.filter(shown(f)).length)));
  $('groups').replaceChildren(row('all', 'KEY_ROUND', t('Alle')), row('fav', 'STAR', t('Favoriten')),
    ...S.all.groups.filter(g => !g.bin && g.id !== S.all.root).map(g => row(g.id, 'FOLDER', g.name, g.depth)),
    row('bin', 'TRASH_2', t('Papierkorb')));
  lines();
}
function lines() {
  const words = S.search.toLowerCase().split(/\s+/).filter(Boolean);
  const hit = i => words.every(w => `${i.title} ${i.user} ${i.url}`.toLowerCase().includes(w));
  const all = S.all.items.filter(shown(S.filter)).filter(hit);
  $('lines').replaceChildren(...all.map(i => h('button', { type: 'button', 'aria-current': String(S.id === i.id), onclick: () => leave() && choose(i.id) },
    h('span', { class: 'badge', 'aria-hidden': 'true' }, ([...i.title.trim()][0] ?? '?').toUpperCase()),
    h('span', { class: 'grow' }, h('b', {}, i.title || t('Ohne Titel')), h('small', {}, i.user || i.url)),
    i.favourite && h('span', { class: 'i gold' }, I.STAR))),
    all.length ? '' : h('p', { class: 'empty' }, t(S.all.items.length ? 'Nichts gefunden' : 'Noch keine Einträge')));
}
/// Ob man die offene Eingabe verlassen darf.
function leave() {
  if (!S.edit) return true;
  if (S.edit.touched && !confirm(t('Änderung verwerfen?'))) return false;
  S.edit = null;
  return true;
}
async function choose(id, stay) {
  const s = S;
  const one = id ? await ask('one', { id }).catch(() => null) : null;
  if (S !== s || s.edit) return;
  [s.id, s.one] = [one && id, one];
  if (!stay || !one) $('vault').classList.toggle('detail', !!one);
  lines();
  detail();
}
let ticking;
function wipe() {
  clearInterval(ticking);
  if (copied) empty();
}
let copied;
async function empty() {
  clearTimeout(copied);
  try { await navigator.clipboard.writeText(''); copied = 0; } catch { /* erst wieder, wenn das Fenster vorn ist */ }
}
async function copy(text) {
  try {
    await navigator.clipboard.writeText(text);
    clearTimeout(copied);
    copied = setTimeout(empty, 20000);
    say('Kopiert. Wird nach 20 s gelöscht.');
  } catch { say('Kopieren hat der Browser nicht erlaubt'); }
}
function field(name, value, { hidden, mono, link } = {}) {
  if (!value) return null;
  const v = h('div', { class: `value ${hidden || mono ? 'mono' : ''}` });
  let open = !hidden;
  const draw = () => v.replaceChildren(open ? (link ? h('a', { href: link, target: '_blank', rel: 'noopener noreferrer' }, value) : value) : '••••••••••');
  const eye = hidden && small('EYE', 'Zeigen', () => {
    open = !open;
    eye.firstChild.textContent = open ? I.EYE_OFF : I.EYE;
    eye.title = t(open ? 'Verbergen' : 'Zeigen');
    eye.setAttribute('aria-label', eye.title);
    draw();
  });
  draw();
  return h('div', { class: 'field' }, h('div', { class: 'grow' }, h('small', {}, name), v), eye, small('COPY', 'Kopieren', () => copy(value)));
}
/// Nur echte Webadressen werden zu Links.
function web(url) {
  try {
    const u = new URL(/^[a-z][a-z0-9+.-]*:/i.test(url) ? url : `https://${url}`);
    return ['https:', 'http:'].includes(u.protocol) ? u.href : null;
  } catch { return null; }
}
function detail() {
  clearInterval(ticking);
  const { one: o, id } = S;
  if (!o) return $('one').replaceChildren(h('p', { class: 'empty' }, t('Wähle links einen Eintrag')));
  const item = S.all.items.find(i => i.id === id);
  const code = o.otp && h('div', { class: 'value mono big gold' });
  const left = o.otp && h('small', {});
  if (o.otp) {
    const tick = async () => {
      const c = await ask('otp', { link: o.otp }).catch(() => null);
      if (!c) return;
      code.dataset.code = c[0];
      code.textContent = c[0].replace(/^(\d{3})(?=\d{3}$)/, '$1 ');
      left.textContent = `${t('Code')} · ${c[1]} s`;
    };
    tick();
    ticking = setInterval(tick, 1000);
  }
  $('one').replaceChildren(h('div', { class: 'stack' },
    h('div', { class: 'head' }, small('ARROW_LEFT', 'Zurück', () => { $('vault').classList.remove('detail'); }, 'ghost back'),
      h('h2', { class: 'grow' }, o.title || t('Ohne Titel')),
      small('PENCIL', 'Bearbeiten', () => form(id, o), ''),
      small('TRASH_2', item?.binned ? 'Endgültig löschen' : 'Löschen', () => remove(id, item?.binned))),
    field(t('Benutzername'), o.user), field(t('Passwort'), o.password, { hidden: true }),
    o.otp && h('div', { class: 'field' }, h('div', { class: 'grow' }, left, code), small('COPY', 'Kopieren', () => copy(code.dataset.code))),
    field(t('Adresse'), o.url, { link: web(o.url) }), field(t('Notizen'), o.notes),
    ...o.fields.map(f => field(f.name, f.value, { hidden: f.hidden })),
    o.files.length > 0 && h('p', { class: 'hint' }, t('Anhänge')),
    ...o.files.map(([name, size]) => button('PAPERCLIP', `${name} · ${Math.ceil(size / 1024)} KB`, () => download(id, name))),
    o.earlier.length > 0 && h('p', { class: 'hint' }, t('Frühere Passwörter')),
    ...o.earlier.map(([when, p]) => field(when, p, { hidden: true }))));
}
async function download(id, name) {
  try {
    const url = URL.createObjectURL(new Blob([await ask('file', { id, name })], { type: 'application/octet-stream' }));
    h('a', { href: url, download: name }).click();
    setTimeout(() => URL.revokeObjectURL(url), 10000);
  } catch (e) { say(e.message); }
}
async function remove(id, binned) {
  if (binned && !confirm(t('Der Eintrag wird mit allen früheren Passwörtern entfernt.'))) return;
  try {
    const gone = await ask('delete', { id });
    await choose(null);
    await changed(gone ? 'Endgültig gelöscht' : 'In den Papierkorb gelegt');
  } catch (e) { say(e.message); }
}
const EMPTY = { title: '', user: '', password: '', url: '', notes: '', otp: '', favourite: false };
function form(id, o = EMPTY) {
  clearInterval(ticking);
  const group = o.group ?? (S.all.groups.some(g => g.id === S.filter) ? S.filter : S.all.root);
  const text = (name, props = {}) => h(props.tag ?? 'input', { name, value: o[name], autocomplete: 'off', spellcheck: 'false', ...props });
  const inputs = {
    title: text('title'), user: text('user'), url: text('url'),
    password: text('password', { type: 'password', autocomplete: 'new-password', class: 'mono' }),
    otp: text('otp', { type: 'password' }), notes: h('textarea', { name: 'notes' }, o.notes),
    favourite: h('input', { type: 'checkbox', checked: o.favourite }),
    group: h('select', {}, S.all.groups.map(g => h('option', { value: g.id, selected: g.id === group }, '\u00a0\u00a0'.repeat(g.depth) + g.name))),
  };
  const p = inputs.password;
  const see = on => { p.type = on ? 'text' : 'password'; };
  const make = async (what, args) => { p.value = await ask(what, args); see(true); S.edit.touched = true; };
  S.edit = { id, touched: false, read: () => Object.fromEntries(Object.entries(inputs).map(([k, e]) => [k, e.type === 'checkbox' ? e.checked : e.value])) };
  $('vault').classList.add('detail');
  $('one').replaceChildren(h('div', {}, h('form', { class: 'stack', oninput: () => { S.edit.touched = true; }, onsubmit: e => { e.preventDefault(); store().catch(x => say(x.message)); } },
    h('h2', {}, t(id ? 'Bearbeiten' : 'Neu')),
    h('label', {}, t('Titel'), inputs.title), h('label', {}, t('Benutzername'), inputs.user),
    h('div', {}, h('label', {}, t('Passwort'), p),
      h('div', { class: 'row' }, small('EYE', 'Zeigen', () => see(p.type === 'password')),
        button('DICES', 'Zeichen', () => make('letters', { length: 20, signs: true }), 'ghost'),
        button('DICES', 'Wörter', () => make('phrase', { words: 6 }), 'ghost'))),
    h('label', {}, t('Adresse'), inputs.url), h('label', {}, t('Schlüssel für Authenticator-Codes'), inputs.otp),
    h('label', {}, t('Notizen'), inputs.notes), h('label', {}, t('Gruppe'), inputs.group),
    h('label', { class: 'check' }, inputs.favourite, t('Favorit')),
    h('div', { class: 'row' }, h('button', { class: 'main' }, icon('CHECK'), t('Speichern')),
      button('X', 'Abbrechen', () => leave() && choose(S.id), 'ghost')))));
  inputs.title.focus();
}
async function store(quiet) {
  const { edit } = S;
  const f = edit.read();
  if (quiet && !edit.touched) return;
  f.title = f.title.trim() || t('Ohne Titel');
  const id = await ask('save', { id: edit.id ?? undefined, form: f });
  if (S?.edit !== edit) return;
  S.edit = null;
  S.all = await ask('all');
  if (quiet) return;
  state();
  await choose(id);
  await changed('Gespeichert');
}

for (const e of ['pointerdown', 'keydown', 'pointermove']) addEventListener(e, () => { if (S) S.last = Date.now(); }, { passive: true });
setInterval(() => { if (S && Date.now() - S.last > IDLE) lock(false); }, 1000);
setInterval(() => { if (S && !document.hidden && !S.edit) sync(true); }, 20000);
addEventListener('focus', () => {
  if (copied && !document.hidden && S === null) empty();
  if (S && !S.edit) sync(true);
});
addEventListener('beforeunload', e => { if (S && (S.all.pending || S.edit?.touched)) e.preventDefault(); });

async function start() {
  begin();
  const { hash } = location;
  if (hash.length > 1) {
    // Aus Adresszeile und Verlauf, bevor sie jemand sieht.
    history.replaceState(null, '', location.pathname);
    try { return login(await proven(`${location.origin}/${hash}`)); }
    catch (e) { return connect(e.message); }
  }
  const k = kept();
  k ? login(k.link) : connect();
}
addEventListener('hashchange', () => { if (location.hash.length > 1 && !S) start(); });
start();
