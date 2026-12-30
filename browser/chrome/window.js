// Das Fenster der Erweiterung: am Symbol im Browser, beim Einrichten in einem
// Tab und als Nachfrage, wenn eine Seite einen Passkey will.
import { t } from './texte.js';
import { $, h, icon, button, small, say } from './teile.js';

const api = globalThis.browser ?? chrome;
const MODE = location.hash.slice(1);
const EVERYWHERE = { origins: ['https://*/*'] };
const kept = async () => (await api.storage.local.get('me')).me;
if (MODE) document.body.classList.add('wide');

/// Der offene Tresor liegt in safe.html. Ohne dieses Dokument ist er zu.
async function begin() {
  const there = await api.runtime.getContexts({ contextTypes: ['OFFSCREEN_DOCUMENT'] });
  if (!there.length) await api.offscreen.createDocument({ url: 'safe.html', reasons: ['WORKERS'], justification: 'WyrmVault' });
}
async function ask(what, args) {
  const r = await api.runtime.sendMessage({ safe: { what, args } });
  if (!r) throw new Error('Der Tresor ist gesperrt');
  if (r.error !== undefined) throw new Error(r.error);
  return r.ok;
}
async function lock() {
  await api.offscreen.closeDocument().catch(() => {});
  MODE ? close() : start();
}
const head = (...kids) => h('header', {}, h('img', { src: 'icon.png', alt: '' }), h('b', {}, 'WyrmVault'), ...kids);
const show = (...kids) => $('app').replaceChildren(h('div', { class: 'stack' }, ...kids.filter(Boolean)));
/// Zeigt, was schiefging, und lässt es noch einmal versuchen.
const doing = act => async e => {
  const b = e?.currentTarget;
  if (b) b.disabled = true;
  try { await act(); } catch (x) { say(x.message); }
  if (b) b.disabled = false;
};

function signin(me, done) {
  const input = (id, props) => h('input', { id, required: true, autocapitalize: 'none', spellcheck: 'false', ...props });
  const server = input('server', { inputmode: 'url', placeholder: 'https://', value: me?.server ?? '' });
  const name = input('name', { autocomplete: 'username', value: me?.name ?? '' });
  const word = input('word', { type: 'password', autocomplete: 'current-password' });
  let key = me?.key && Array.from(atob(me.key), c => c.charCodeAt(0));
  const file = h('input', { type: 'file', hidden: true, onchange: async () => {
    const f = file.files[0];
    if (!f || f.size > 1 << 20) return;
    key = [...new Uint8Array(await f.arrayBuffer())];
    more.firstChild.lastChild.textContent = t('Schlüsseldatei ist da');
  } });
  const more = h('div', { hidden: !key }, button('KEY_ROUND', key ? 'Schlüsseldatei ist da' : 'Schlüsseldatei wählen', () => file.click()), file);
  const bad = h('p', { class: 'bad', role: 'alert', hidden: true });
  const text = me ? 'Öffnen' : 'Anmelden';
  const go = h('button', { class: 'main' }, t(text));
  const form = h('form', { class: 'stack', onsubmit: async e => {
    e.preventDefault();
    if (go.disabled) return;
    [go.disabled, bad.hidden, go.textContent] = [true, true, t('Einen Moment')];
    try {
      const typed = server.value.trim();
      const url = URL.parse(typed.includes('://') ? typed : `https://${typed}`);
      if (url?.protocol !== 'https:') throw new Error('Die Adresse muss mit https:// beginnen');
      // Der Browser fragt nur beim ersten Mal nach.
      if (!await api.permissions.request(EVERYWHERE)) throw new Error('Ohne diese Erlaubnis kann WyrmVault nichts ausfüllen');
      await begin();
      const who = name.value.trim();
      await ask('signin', { server: url.origin, name: who, password: word.value, key });
      word.value = '';
      await api.storage.local.set({ me: { server: url.origin, name: who, key: key && btoa(String.fromCharCode(...key)) } });
      if (!me) await api.runtime.sendMessage({ passkeys: true });
      await done();
    } catch (x) {
      if (x.message.includes('braucht noch die Schlüsseldatei')) more.hidden = false;
      bad.textContent = t(x.message);
      [go.disabled, bad.hidden, go.textContent] = [false, false, t(text)];
      word.select();
    }
  } }, !me && h('label', {}, t('Adresse deines Servers'), server), h('label', {}, t('Benutzername'), name),
    h('label', {}, t('Masterpasswort'), word), more,
    !me && h('p', { class: 'hint' }, t('Der Browser fragt gleich, ob WyrmVault auf allen Webseiten arbeiten darf. Das braucht es, um Logins auszufüllen und Passkeys zu speichern.')), bad, go);
  if (me) form.append(button('LOG_OUT', 'Anderes Konto', async () => { await api.storage.local.remove('me'); MODE ? signin(null, done) : start(); }, 'ghost'));
  show(head(), form);
  (me ? word : server).focus();
}

// In die Seite. Läuft dort abgetrennt von deren Skripten und schickt nie etwas ab.
function fill(origin, login, fresh) {
  if (top !== self || location.origin !== origin || location.protocol !== 'https:') return false;
  const seen = e => !e.matches(':disabled, [readonly]') && !e.closest('[inert]') && e.getClientRects().length &&
    getComputedStyle(e).visibility === 'visible' && getComputedStyle(e).opacity !== '0';
  const all = [...document.querySelectorAll('input')].filter(e => seen(e) && !/one-time-code|cc-/.test(e.autocomplete));
  const words = all.filter(e => e.type === 'password' && (fresh || !e.autocomplete.includes('new-password')));
  if (words.length > (fresh ? 2 : 1) || words.some(e => e.form !== words[0].form)) return false;
  const form = words[0]?.form;
  const sends = [form?.getAttribute('action'), ...[...form?.querySelectorAll('[formaction]') ?? []].map(b => b.getAttribute('formaction'))];
  if (sends.some(a => a && new URL(a, document.baseURI).origin !== origin)) return false;
  let names = all.filter(e => ['text', 'email', 'tel'].includes(e.type));
  // Manche fragen erst nach dem Namen und auf der nächsten Seite nach dem Passwort.
  names = words.length ? names.filter(e => e.form === form && all.indexOf(e) < all.indexOf(words[0]))
    : names.filter(e => e.type === 'email' || e.autocomplete.includes('username') || /user|mail|login|name/i.test(e.name + e.id));
  const user = names.find(e => e.autocomplete.includes('username')) ?? (words.length ? names.at(-1) : names.length === 1 ? names[0] : undefined);
  if (!words.length && !user) return false;
  if (user) user.value = login.user;
  for (const e of words) e.value = login.password;
  for (const e of [user, ...words]) for (const name of ['input', 'change']) e?.dispatchEvent(new Event(name, { bubbles: true }));
  return true;
}
async function here() {
  const [tab] = await api.tabs.query({ active: true, currentWindow: true });
  const url = tab?.url && URL.parse(tab.url);
  return url?.protocol === 'https:' ? { id: tab.id, origin: url.origin, host: url.host } : null;
}
async function into(tab, login, fresh) {
  const [r] = await api.scripting.executeScript({ target: { tabId: tab.id }, func: fill, args: [tab.origin, login, fresh] });
  if (!r?.result) throw new Error('Hier ist kein passendes Anmeldefeld. Du kannst Namen und Passwort kopieren.');
}
async function copy(text) {
  await navigator.clipboard.writeText(text);
  say('Kopiert');
}
const secret = async id => (await ask('one', { id })).password;
function line(i, ...kids) {
  return h('div', { class: 'line' }, h('div', { class: 'grow' }, h('b', {}, i.title || t('Ohne Titel')), h('span', {}, i.user)), ...kids);
}
const copies = i => [small('USER', 'Benutzername kopieren', doing(() => copy(i.user))), small('COPY', 'Passwort kopieren', doing(async () => copy(await secret(i.id))))];

async function main() {
  const tab = await here();
  const all = (await ask('all')).items.filter(i => !i.binned);
  const ids = tab ? await ask('logins', { origin: tab.origin }) : [];
  const mine = ids.map(id => all.find(i => i.id === id)).filter(Boolean);
  const lines = h('div', { class: 'lines' });
  const draw = () => {
    const s = search.value.trim().toLowerCase();
    const found = s ? all.filter(i => `${i.title} ${i.user} ${i.url}`.toLowerCase().includes(s)).slice(0, 30) : mine;
    lines.replaceChildren(...found.map(i => line(i, ...copies(i), ids.includes(i.id) && h('button', { type: 'button', class: 'main', onclick: doing(async () => {
      await into(tab, await ask('login', { id: i.id, origin: tab.origin }), false);
      close();
    }) }, t('Ausfüllen')))), ...found.length ? [] : [h('p', { class: 'hint' }, t(s ? 'Nichts gefunden' : tab ? 'Für diese Seite ist noch nichts gespeichert.' : 'Öffne eine Webseite oder suche hier.'))]);
  };
  const search = h('input', { type: 'search', placeholder: t('Suchen'), 'aria-label': t('Suchen'), autocomplete: 'off', oninput: draw });
  const { server } = await kept();
  const on = (await api.scripting.getRegisteredContentScripts({ ids: ['passkey-page'] })).length > 0;
  const box = h('input', { type: 'checkbox', checked: on, id: 'passkeys', onchange: async () => { box.checked = await api.runtime.sendMessage({ passkeys: box.checked }) && box.checked; } });
  draw();
  show(head(small('LOCK', 'Sperren', lock)), tab && h('p', { class: 'site' }, tab.host), search, lines,
    tab && button('PLUS', 'Neuer Zugang für diese Seite', () => fresh(tab)),
    h('label', { class: 'check' }, box, t('Passkeys in WyrmVault speichern')),
    button('FOLDER', 'Ganzen Tresor öffnen', () => { api.tabs.create({ url: server }); close(); }, 'ghost'));
  search.focus();
}
/// Ein neuer Zugang bekommt gleich ein starkes Passwort.
async function fresh(tab) {
  const all = await ask('all');
  const folders = await ask('folders');
  const user = h('input', { id: 'user', autocomplete: 'off', spellcheck: 'false' });
  const word = h('input', { id: 'pass', class: 'mono', autocomplete: 'off', spellcheck: 'false', required: true });
  const dice = async () => { word.value = await ask('letters', { length: 20, signs: true }); };
  const where = h('select', {}, h('option', { value: all.root }, t('Nur für mich')), folders.map(f => h('option', { value: f.group }, `${t('Geteilt')}: ${f.name}`)));
  await dice();
  const go = h('button', { class: 'main' }, t('Speichern und ausfüllen'));
  let id;
  show(head(small('X', 'Zurück', main)), h('p', { class: 'site' }, tab.host), h('form', { class: 'stack', onsubmit: async e => {
    e.preventDefault();
    go.disabled = true;
    try {
      id = await ask('save', { id, form: { title: tab.host.replace(/^www\./, ''), user: user.value.trim(), password: word.value, url: tab.origin, notes: '', otp: '', favourite: false, group: where.value } });
      await ask('sync');
      await into(tab, { user: user.value.trim(), password: word.value }, true);
      close();
    } catch (x) { say(x.message); }
    go.disabled = false;
  } }, h('label', {}, t('Benutzername oder E-Mail'), user), h('label', {}, t('Passwort'), word),
    h('div', { class: 'row' }, button('DICES', 'Neu würfeln', dice, 'ghost'), button('COPY', 'Kopieren', doing(() => copy(word.value)), 'ghost')),
    folders.length > 0 && h('label', {}, t('Für wen'), where), go));
  user.focus();
}

/// Eine Seite will einen Passkey. Ohne Klick hier bekommt sie nichts.
function passkey() {
  const port = api.runtime.connect({ name: 'ask' });
  // Sonst legt der Browser den Hintergrund schlafen.
  setInterval(() => port.postMessage({}), 20000);
  port.onDisconnect.addListener(() => close());
  const give = answer => { port.postMessage({ answer }); };
  port.onMessage.addListener(async ({ origin, wish }) => {
    const choose = async () => {
      const [site, known, ids] = await ask('passkeys', { origin, wish });
      const all = (await ask('all')).items.filter(i => ids.includes(i.id));
      const yes = (text, entry) => h('button', { type: 'button', class: 'main', onclick: doing(async () => give(await ask(wish.user ? 'make' : 'use', { origin, wish, entry }))) }, t(text));
      show(head(), h('p', { class: 'site' }, new URL(origin).host), h('h2', {}, t(wish.user ? 'Passkey speichern?' : 'Mit Passkey anmelden?')),
        known && h('p', { class: 'warn' }, t('Für dieses Konto ist hier schon ein Passkey gespeichert.')),
        wish.user && !known && line({ title: t('Neuer Eintrag'), user: wish.user.name }, yes('Speichern')),
        h('div', { class: 'lines' }, all.map(i => line(i, yes(wish.user ? 'Hier dazu' : 'Anmelden', i.id)))),
        !wish.user && !all.length && h('p', { class: 'hint' }, `${t('Kein Passkey gespeichert für')} ${site}`),
        button('X', 'Nicht mit WyrmVault', () => give(null), 'ghost'));
    };
    const open = async () => {
      await ask('sync').catch(() => {});
      await choose();
    };
    try { (await state()).open ? await open() : signin(await kept(), open); }
    catch (e) { say(e.message); }
  });
}
async function state() {
  await begin();
  return ask('state');
}
async function start() {
  const me = await kept();
  if (MODE === 'start') {
    return signin(null, () => show(head(), h('h2', {}, t('Fertig')),
      h('p', {}, t('Klicke auf einer Anmeldeseite oben im Browser auf das WyrmVault-Symbol. Findest du es nicht, klicke zuerst auf das Puzzleteil und dann auf die Stecknadel neben WyrmVault.'))));
  }
  if (!me) {
    return show(head(), h('p', { class: 'hint' }, t('Melde dich einmal an, danach reicht dein Masterpasswort.')),
      api.offscreen && button('USER', 'Einrichten', () => { api.tabs.create({ url: 'popup.html#start' }); close(); }, 'main'),
      button('KEY_ROUND', 'Ohne Server: WyrmVault-App fragen', doing(async () => {
        const [tab] = await api.tabs.query({ active: true, currentWindow: true });
        if (await api.runtime.sendMessage({ id: tab.id })) close();
        else throw new Error('Die App antwortet nicht. Verbinde sie in ihren Einstellungen mit dem Browser.');
      }), 'ghost'));
  }
  if (!(await state()).open) return signin(me, main);
  await main();
  // Was andere geändert haben, kommt nach.
  const r = await ask('sync').catch(e => say(e.message));
  if (r?.news && document.querySelector('.lines') && !document.querySelector('input[type=search]')?.value) await main();
}
MODE === 'ask' ? passkey() : start().catch(e => say(e.message));
