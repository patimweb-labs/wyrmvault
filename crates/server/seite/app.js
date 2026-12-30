// Zeigt den Tresor. Entschlüsselt wird im Worker, hier liegt nur, was zu sehen ist.
import { t } from './texte.js';
import { I, $, h, icon, button, small, say } from './teile.js';

const KEPT = 'wyrmvault';
const IDLE = 5 * 60e3;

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
/// Für jedes Formular vor der Tür: abschicken, warten, sagen was nicht ging.
function gate(kids, text, act, trouble) {
  const bad = h('p', { class: 'bad', role: 'alert', hidden: !trouble }, trouble ? t(trouble) : '');
  const go = h('button', { class: 'main' }, t(text));
  return h('form', { class: 'stack', oninput: () => { bad.hidden = true; }, onsubmit: async e => {
    e.preventDefault();
    if (go.disabled) return;
    [go.disabled, bad.hidden, go.textContent] = [true, true, t('Einen Moment')];
    try { await act(); }
    catch (x) {
      bad.textContent = t(x.message);
      [go.disabled, bad.hidden, go.textContent] = [false, false, t(text)];
    }
  } }, ...kids, bad, go);
}
/// Eine Schlüsseldatei brauchen nur wenige. Der Knopf erscheint, wenn sie fehlt.
function keyfile(old) {
  const k = { bytes: old && unpack(old) };
  const file = h('input', { type: 'file', hidden: true, onchange: async () => {
    const f = file.files[0];
    if (!f || f.size > 1 << 20) return;
    k.bytes = new Uint8Array(await f.arrayBuffer());
    b.lastChild.textContent = t('Schlüsseldatei ist da');
  } });
  const b = button('KEY_ROUND', old ? 'Schlüsseldatei ist da' : 'Schlüsseldatei wählen', () => file.click());
  k.box = h('div', { hidden: !old }, b, file);
  return k;
}
function signin(trouble) {
  const old = kept();
  const name = h('input', { id: 'name', autocomplete: 'username', autocapitalize: 'none', spellcheck: 'false', required: true, value: old?.name ?? '' });
  const word = h('input', { id: 'word', type: 'password', autocomplete: 'current-password', required: true });
  const keep = h('input', { type: 'checkbox', checked: true });
  const key = keyfile(old?.key);
  door(h('h2', {}, t('Anmelden')), gate([
    h('label', {}, t('Benutzername'), name), h('label', {}, t('Masterpasswort'), word), key.box,
    h('label', { class: 'check' }, keep, t('Benutzernamen merken')),
  ], 'Anmelden', async () => {
    try {
      const { admin } = await ask('signin', { name: name.value, password: word.value, key: key.bytes });
      const mine = name.value.trim();
      if (keep.checked) localStorage.setItem(KEPT, JSON.stringify({ name: mine, key: key.bytes && pack(key.bytes) }));
      else localStorage.removeItem(KEPT);
      await enter(() => signin(), { name: mine, admin });
    } catch (e) {
      begin();
      if (e.message.includes('braucht noch die Schlüsseldatei')) key.box.hidden = false;
      word.select();
      throw e;
    }
  }, trouble), h('p', { class: 'hint' }, t('Noch kein Konto? Lass dir von der Person, die den Server betreibt, eine Einladung schicken.')));
  (name.value ? word : name).focus();
}
/// Zweimal eingeben, und schwache werden abgelehnt.
function choice() {
  const input = () => h('input', { type: 'password', autocomplete: 'new-password', required: true });
  const [a, b] = [input(), input()];
  const says = h('p', { class: 'hint', 'aria-live': 'polite' }, t('Gut sind mehrere Wörter, die nichts miteinander zu tun haben.'));
  const bar = h('meter', { min: 0, max: 4, value: 0 });
  let last = 0;
  const judge = async () => {
    const mine = ++last;
    const n = await ask('score', { password: a.value });
    if (mine !== last) return n;
    bar.value = a.value ? Math.max(n, 0.4) : 0;
    says.textContent = t(!a.value ? 'Gut sind mehrere Wörter, die nichts miteinander zu tun haben.' : n < 2 ? 'Leicht zu erraten' : n < 3 ? 'Noch zu schwach' : !b.value ? 'Stark. Gib es noch einmal ein.' : a.value !== b.value ? 'Die beiden Eingaben sind verschieden.' : 'Stark');
    return n;
  };
  a.oninput = b.oninput = judge;
  a.id = 'new';
  b.id = 'again';
  return {
    kids: [h('div', {}, h('label', {}, t('Masterpasswort wählen'), a),
      h('div', { class: 'row' }, small('EYE', 'Zeigen', () => { a.type = b.type = a.type === 'password' ? 'text' : 'password'; }),
        button('DICES', 'Vorschlag', async () => { a.value = await ask('phrase', { words: 5 }); a.type = 'text'; b.value = ''; judge(); }, 'ghost'))),
    h('label', {}, t('Noch einmal eingeben'), b), bar, says],
    async read() {
      const n = await judge();
      if (n < 3) throw new Error('Dieses Masterpasswort ist zu leicht zu erraten');
      if (a.value !== b.value) throw new Error('Die beiden Eingaben sind verschieden.');
      return a.value;
    },
  };
}
/// Das erste Konto braucht das Kennwort des Servers, alle anderen eine Einladung.
function register(token, wanted = '') {
  const name = h('input', { id: 'name', autocomplete: 'username', autocapitalize: 'none', spellcheck: 'false', required: true, value: wanted });
  const word = h('input', { id: 'server', type: 'password', autocomplete: 'off', required: true });
  const pass = choice();
  door(h('h2', {}, t(token ? 'Willkommen' : 'WyrmVault einrichten')),
    h('p', { class: 'hint' }, t(token ? 'Du bekommst deinen eigenen Tresor. Niemand außer dir kann hineinsehen.' : 'Das erste Konto verwaltet den Server. Danach ist die Registrierung geschlossen, weitere Personen lädst du ein.')),
    gate([!token && h('label', {}, t('Kennwort des Servers'), word, h('p', { class: 'hint' }, t('Es steht auf dem Server in der Datei .env. Du brauchst es nur dieses eine Mal.'))),
      h('label', {}, t('Benutzername'), name), ...pass.kids,
      h('p', { class: 'warn' }, t('Schreib dir das Masterpasswort auf und bewahre es sicher auf. Vergisst du es, kommt niemand mehr an deine Einträge, auch nicht wer den Server betreibt.')),
    ].filter(Boolean), 'Konto anlegen', async () => {
      const password = await pass.read();
      const mine = name.value.trim();
      const { admin } = await ask('register', { name: mine, password, token, word: word.value });
      localStorage.setItem(KEPT, JSON.stringify({ name: mine }));
      await enter(() => signin(), { name: mine, admin });
      say('Dein Konto ist fertig');
    }));
  (token || wanted ? name : word).focus();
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
      await enter(() => login(link));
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
    button('LOG_OUT', 'Mit Benutzernamen anmelden', () => { localStorage.removeItem(KEPT); signin(); }, 'ghost'),
    h('p', { class: 'hint' }, t('Entschlüsselt wird nur in deinem Browser. Auf einem Gerät mit der App ist sie die sicherere Wahl.')));
  word.focus();
}

// Der offene Tresor.
let S = null;
/// Der Link zu einem geteilten Ordner, bis jemand angemeldet ist.
let offered = '';
async function enter(back, me) {
  S = { back, me, all: await ask('all'), filter: 'all', search: '', id: null, one: null, edit: null, busy: false, last: Date.now() };
  frame();
  if (offered && me) accept();
}
async function lock(asked) {
  if (!S) return;
  const { back } = S;
  if (!asked && S.edit) await store(true).catch(() => {});
  if (S?.all.pending) {
    if (asked && !confirm(t('Änderungen sind noch nicht auf dem Server. Trotzdem sperren? Sie gehen verloren.'))) return;
    if (!asked) await Promise.race([sync(true), new Promise(r => setTimeout(r, 15000))]);
  }
  S = null;
  begin();
  wipe();
  back();
}
async function sync(quiet) {
  const s = S;
  if (!s || s.busy) return;
  s.busy = true;
  state();
  try {
    const { news, twice, ended } = await ask('sync');
    s.trouble = null;
    if (S !== s) return;
    s.all = await ask('all');
    if (news) {
      if (!s.all.items.some(i => i.id === s.id)) s.id = null;
      if (!s.edit) await choose(s.id, true);
      lists();
    }
    if (ended.length) say(`${t('Nicht mehr geteilt')}: ${ended.join(', ')}. ${t('Deine Kopie bleibt.')}`);
    else if (twice) say('Auch ein anderes Gerät hat etwas geändert. Beide Fassungen sind erhalten.');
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
    h('footer', { class: 'stack' }, S.me && button('USERS', 'Teilen', () => { if (leave()) { side.classList.remove('open'); sharing(); } }, 'ghost'), S.me && button('USER', S.me.admin ? 'Konto und Personen' : 'Konto', () => { if (leave()) { side.classList.remove('open'); account(); } }, 'ghost'), button('REFRESH_CW', 'Abgleichen', () => sync(), 'ghost'), button('LOCK', 'Sperren', () => lock(true))));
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
    ...S.all.groups.filter(g => !g.bin && g.id !== S.all.root).map(g => row(g.id, g.shared ? 'USERS' : 'FOLDER', g.name, g.depth)),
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
  if (S !== s || s.edit || stay && s.account) return;
  s.account = false;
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
async function copy(text, open) {
  try {
    await navigator.clipboard.writeText(text);
    clearTimeout(copied);
    if (open) { copied = 0; return say('Kopiert'); }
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
      S.me && !item?.binned && !item?.shared && small('USERS', 'Teilen', () => sharing(id)),
      small('PENCIL', 'Bearbeiten', () => form(id, o), ''),
      small('TRASH_2', item?.binned ? 'Endgültig löschen' : 'Löschen', () => remove(id, item?.binned))),
    item?.shared && h('p', { class: 'hint shared' }, icon('USERS'), `${t('Geteilt')} · ${S.all.groups.find(g => g.id === o.group)?.name ?? ''}`),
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
  if (S.all.items.find(i => i.id === id)?.shared && !confirm(t('Dieser Eintrag ist geteilt. Er kommt bei allen in den Papierkorb.'))) return;
  try {
    const gone = await ask('delete', { id });
    await choose(null);
    await changed(gone ? 'Endgültig gelöscht' : 'In den Papierkorb gelegt');
  } catch (e) { say(e.message); }
}
const back = () => small('ARROW_LEFT', 'Zurück', () => $('vault').classList.remove('detail'), 'ghost back');
/// Das eigene Konto, und für Verwalter alle Personen.
function account() {
  clearInterval(ticking);
  [S.id, S.one, S.account] = [null, null, true];
  $('vault').classList.add('detail');
  lines();
  const old = h('input', { id: 'old', type: 'password', autocomplete: 'current-password', required: true });
  const pass = choice();
  const change = h('details', {}, h('summary', {}, t('Masterpasswort ändern')), gate([h('label', {}, t('Bisheriges Masterpasswort'), old), ...pass.kids], 'Ändern', async () => {
    await ask('passwd', { old: old.value, fresh: await pass.read() });
    S.all = await ask('all');
    account();
    say('Masterpasswort geändert. Es gilt jetzt auf allen Geräten.');
  }));
  const people = h('div', { class: 'stack', id: 'people' });
  $('one').replaceChildren(h('div', { class: 'stack' }, h('div', { class: 'head' }, back(), h('h2', { class: 'grow' }, t('Konto'))),
    h('div', { class: 'field' }, h('div', { class: 'grow' }, h('small', {}, t('Angemeldet als')), S.me.name)),
    h('p', { class: 'hint' }, t('In der App meldest du dich mit derselben Adresse, demselben Namen und demselben Masterpasswort an.')),
    h('div', { class: 'field' }, h('div', { class: 'grow' }, h('small', {}, t('Adresse')), location.origin), small('COPY', 'Kopieren', () => copy(location.origin, true))),
    button('FOLDER', 'Aus einem anderen Programm importieren', () => bring()), change, people));
  if (S.me.admin) persons(people).catch(e => say(e.message));
}
/// Erst zeigen, was in der Datei ist, dann übernehmen.
function bring() {
  const file = h('input', { id: 'export', type: 'file', accept: '.json,.csv,.1pux,.zip', hidden: true, onchange: async () => {
    const f = file.files[0];
    if (!f) return;
    try {
      if (f.size > 32 << 20) throw new Error('Die Datei ist zu groß');
      const data = new Uint8Array(await f.arrayBuffer());
      const [from, count, skipped, passkeys, lost] = await ask('look', { data });
      const line = (text, n) => n > 0 && h('p', { class: 'hint' }, `${t(text)}: ${n}`);
      panel('Importieren', h('p', {}, h('b', {}, `${from}: ${count} ${t('Einträge')}`)),
        line('Mit Passkey', passkeys), line('Nicht übertragbare Passkeys', lost), line('Übersprungen', skipped),
        h('p', { class: 'warn' }, t('Anhänge kommen nicht mit. Lösche die exportierte Datei danach, darin steht alles offen lesbar.')),
        gate([], 'Importieren', async () => {
          S.filter = await ask('import', { data });
          await choose(null);
          await changed('Importiert');
        }), button('X', 'Abbrechen', () => account(), 'ghost'));
    } catch (e) { say(e.message); }
  } });
  panel('Importieren', h('p', {}, t('Exportiere deine Passwörter im bisherigen Programm und wähle die Datei hier aus.')),
    h('p', { class: 'hint' }, t('Bitwarden: Einstellungen, Tresor exportieren, Format .json. 1Password: .1pux. Proton Pass und Enpass: .json. LastPass, Dashlane, NordPass, KeePassXC, Chrome, Firefox, Safari und andere: .csv. Immer ohne Verschlüsselung.')),
    button('PAPERCLIP', 'Datei wählen', () => file.click(), 'main'), file, button('ARROW_LEFT', 'Zurück', () => account(), 'ghost'));
}
/// Rechts etwas anderes zeigen als einen Eintrag.
function panel(title, ...kids) {
  clearInterval(ticking);
  [S.id, S.one, S.account] = [null, null, true];
  $('vault').classList.add('detail');
  lines();
  $('one').replaceChildren(h('div', { class: 'stack' }, h('div', { class: 'head' }, back(), h('h2', { class: 'grow' }, t(title))), ...kids.flat().filter(Boolean)));
}
/// Geteilte Ordner. Mit `entry` geht es darum, diesen Eintrag zu teilen.
async function sharing(entry, link) {
  const s = S;
  const all = await ask('folders');
  if (S !== s) return;
  const run = async act => { try { await act(); } catch (e) { say(e.message); } };
  const reload = async () => { S.all = await ask('all'); lists(); state(); };
  const move = id => run(async () => {
    const o = await ask('one', { id: entry });
    await ask('save', { id: entry, form: { ...o, group: id } });
    await choose(entry);
    await changed('Geteilt');
    detail();
  });
  const one = f => h('div', { class: 'field' }, icon('USERS'), h('div', { class: 'grow' }, f.name),
    entry ? button('CHECK', 'Hier hinein', () => move(f.group), 'main')
      : [button('PLUS', 'Person dazu', () => run(async () => sharing(null, { name: f.name, url: await ask('ticket', { id: f.id }) }))),
        small('X', 'Teilen beenden', () => stop(f))]);
  const stop = f => panel('Teilen beenden', h('p', {}, f.name),
    h('p', { class: 'hint' }, t('Was darin liegt, behält jeder als eigene Kopie. Neue Änderungen kommen nicht mehr an.')),
    ...[[false, 'Nur ich steige aus'], [true, 'Für alle beenden']].map(([all, text]) => button(all ? 'X' : 'LOG_OUT', text, () => run(async () => {
      await ask('leave', { id: f.id, all });
      await reload();
      await sharing();
      say('Nicht mehr geteilt');
    }))), button('ARROW_LEFT', 'Abbrechen', () => sharing(), 'ghost'));
  const name = h('input', { id: 'folder', autocomplete: 'off', required: true, value: all.length ? '' : t('Gemeinsam') });
  const from = h('select', { id: 'which', onchange: () => { name.parentNode.hidden = !!from.value; name.required = !from.value; } },
    h('option', { value: '' }, t('Neuer Ordner')), S.all.groups.filter(g => g.may_share).map(g => h('option', { value: g.id }, g.name)));
  const known = from.options.length > 1 && !entry;
  panel(entry ? 'Eintrag teilen' : 'Teilen',
    link ? h('div', { class: 'invited stack' }, h('b', {}, link.name), h('p', {}, t('Schick diesen Link an die Person. Sie meldet sich an und nimmt an, dann habt ihr den Ordner beide. Er gilt sieben Tage und nur einmal.')),
      h('div', { class: 'mono', id: 'link' }, link.url), button('COPY', 'Link kopieren', () => copy(link.url, true), 'main'))
      : h('p', { class: 'hint' }, t(entry ? 'Der Eintrag zieht in einen geteilten Ordner um. Alle, die ihn haben, sehen und ändern ihn dann.' : 'Was in einem geteilten Ordner liegt, sehen und ändern alle, die ihn haben. Alles andere in deinem Tresor bleibt privat.')),
    all.map(one),
    !link && gate([all.length > 0 && h('h2', {}, t('Noch einen Ordner teilen')), known && h('label', {}, t('Ordner'), from), h('label', {}, t('Name des Ordners'), name)].filter(Boolean), entry ? 'Ordner anlegen' : 'Ordner teilen', async () => {
      const group = known && from.value || undefined;
      const id = await ask('share', { group, name: name.value });
      await reload();
      const f = (await ask('folders')).find(f => f.id === id);
      if (entry) await move(f.group);
      await sharing(null, { name: f.name, url: await ask('ticket', { id }) });
    }));
}
/// Jemand hat einen Link zu einem Ordner geschickt.
async function accept() {
  const url = offered;
  offered = '';
  try {
    const o = await ask('offer', { url });
    panel('Geteilter Ordner', h('p', {}, h('b', {}, o.from), ` ${t('möchte einen Ordner mit dir teilen')}: `, h('b', {}, o.name)),
      h('p', { class: 'hint' }, t('Was darin liegt, seht und ändert ihr dann beide. Alles andere in deinem Tresor bleibt privat.')),
      gate([], 'Annehmen', async () => {
        const group = await ask('join', { url, ...o });
        S.all = await ask('all');
        if (group) S.filter = group;
        await choose(null);
        lists();
        state();
        say(group ? 'Der Ordner ist jetzt auch bei dir' : 'Diesen Ordner gibt es nicht mehr');
      }), button('X', 'Ablehnen', () => choose(null), 'ghost'));
  } catch (e) { say(e.message); }
}
async function persons(box, link) {
  const { konten, einladungen } = await ask('people');
  const name = h('input', { id: 'whom', autocomplete: 'off', autocapitalize: 'none', spellcheck: 'false', required: true });
  const again = async (what, args) => {
    try { await ask(what, args); await persons(box); }
    catch (e) { say(e.message); }
  };
  const day = s => new Date(s * 1000).toLocaleDateString();
  box.replaceChildren(h('h2', {}, t('Personen')),
    ...konten.map(k => h('div', { class: 'field' }, h('div', { class: 'grow' }, k.name, h('small', {}, `${t(k.verwalter ? 'Verwaltet den Server' : 'Eigener Tresor')} · ${day(k.seit)}`)),
      !k.verwalter && small('TRASH_2', 'Konto löschen', () => confirm(`${k.name}: ${t('Konto und Tresor werden vom Server gelöscht. Das lässt sich nicht rückgängig machen.')}`) && again('dismiss', { name: k.name })))),
    ...einladungen.map(e => h('div', { class: 'field' }, h('div', { class: 'grow' }, e.name, h('small', {}, `${t('Eingeladen, gültig bis')} ${day(e.bis)}`)),
      small('X', 'Einladung zurückziehen', () => again('uninvite', { id: e.id })))),
    link ? h('div', { class: 'invited stack' }, h('p', {}, t('Schick diesen Link an die Person. Sie öffnet ihn, wählt ihr eigenes Masterpasswort und ist fertig. Er gilt sieben Tage und nur einmal.')),
      h('div', { class: 'mono', id: 'link' }, link), button('COPY', 'Link kopieren', () => copy(link, true), 'main'))
      : gate([h('label', {}, t('Benutzername der neuen Person'), name)], 'Einladen', async () => { await persons(box, await ask('invite', { name: name.value })); }));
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
    group: h('select', {}, S.all.groups.map(g => h('option', { value: g.id, selected: g.id === group }, '\u00a0\u00a0'.repeat(g.depth) + g.name + (g.shared ? ` (${t('geteilt')})` : '')))),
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
    if (hash.startsWith('#t.')) {
      offered = `${location.origin}/${hash}`;
      return signin();
    }
    const token = hash.startsWith('#e.') && hash.slice(3);
    try {
      if (token) return register(token, (await ask('invitation', { token })).name);
      return login(await proven(`${location.origin}/${hash}`));
    } catch (e) { return signin(e.message); }
  }
  const k = kept();
  if (k?.link) return login(k.link);
  try { (await ask('stand')).neu ? register() : signin(); }
  catch (e) { signin(e.message); }
}
addEventListener('hashchange', () => {
  if (location.hash.length < 2) return;
  if (!S) return start();
  if (!S.me || !location.hash.startsWith('#t.') || !leave()) return;
  offered = `${location.origin}/${location.hash}`;
  history.replaceState(null, '', location.pathname);
  accept();
});
start();
