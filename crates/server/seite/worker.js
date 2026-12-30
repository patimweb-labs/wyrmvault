// Hier liegt der offene Tresor, sonst nirgends. Sperren beendet diesen Worker.
import init, { Login, Web, code, letters, offer, phrase, score, otp_code, ticket } from './vault.js';

const ready = init();
let web, where, pass, made;
/// Die Erweiterung sagt, welcher Server es ist. Für die Webseite ist es ihrer.
let HERE = self.location.origin;

class Trouble extends Error {}
const SAYS = {
  404: 'Dieser Tresor liegt nicht auf dem Server',
  409: 'Diesen Benutzernamen gibt es schon',
  410: 'Die Einladung gilt nicht mehr. Lass dir eine neue schicken',
  413: 'Der Tresor ist dem Server zu groß',
  429: 'Zu viele Versuche. Probiere es in einer Minute noch einmal',
};
async function call(path, method, headers, body, says = {}) {
  let r;
  try {
    r = await fetch(`${HERE}/v1/${path}`, { method, headers, body, cache: 'no-store', credentials: 'omit', redirect: 'error', signal: AbortSignal.timeout(60000) });
  } catch { throw new Trouble('Der Server ist nicht erreichbar'); }
  if (r.ok || r.status === 304 || r.status === 412) return r;
  throw new Trouble(says[r.status] ?? SAYS[r.status] ?? 'Der Server antwortet nicht richtig');
}
const ask = (method, headers = {}, body, says) => call(`tresor/${where.id}`, method, { authorization: `Bearer ${where.token}`, ...headers }, body, says);
const hex = s => Array.from(new TextEncoder().encode(s), b => b.toString(16).padStart(2, '0')).join('');
/// Was nur Verwalter dürfen.
const rule = (path, method, headers = {}, says) => call(path, method, { authorization: pass, ...headers }, undefined, says);
const about = name => ({ 'x-wyrmvault-name': hex(name.trim().toLowerCase()) });
const bytes = async r => new Uint8Array(await r.arrayBuffer());
/// Holt, was andere Geräte geändert haben. Gibt zurück, was doppelt wurde.
async function pull() {
  const r = await ask('GET', { 'if-none-match': web.etag() });
  if (r.status === 304) return { news: false, twice: 0 };
  return { news: true, twice: web.receive(await bytes(r), r.headers.get('etag')) };
}
/// Das Konto geht mit, damit ein neues Passwort beides zugleich erreicht.
function sealed() {
  const konto = web.record();
  return { 'content-type': 'application/octet-stream', ...konto && { 'x-wyrmvault-konto': konto } };
}
const at = (path, token, method, headers = {}, body, says) => call(path, method, { authorization: `Bearer ${token}`, ...headers }, body, says);
const FILE = { 'content-type': 'application/octet-stream' };
/// Gleicht die geteilten Ordner ab. Gibt die zurück, die es nicht mehr gibt.
async function trade() {
  const ended = [];
  for (const f of JSON.parse(web.folders())) {
    let { etag } = f;
    for (let i = 0; ; i++) {
      if (i === 5) throw new Trouble('Der Server antwortet nicht richtig');
      let r;
      try { r = await at(`tresor/${f.id}`, f.token, 'GET', etag && { 'if-none-match': etag }); }
      catch (e) {
        if (e.message !== SAYS[404]) throw e;
        web.unshare(f.id, false);
        ended.push(f.name);
        break;
      }
      if (r.status !== 304) web.folder_state(f.id, await bytes(r), etag = r.headers.get('etag'));
      const cover = web.trade(f.id);
      if (!cover) break;
      const p = await at(`tresor/${f.id}`, f.token, 'PUT', { 'if-match': etag, ...FILE }, cover);
      if (p.ok) { web.traded(p.headers.get('etag')); break; }
    }
  }
  return ended;
}
async function sync() {
  let { news, twice } = await pull();
  const before = web.all();
  const ended = await trade();
  news ||= before !== web.all();
  for (let i = 0; JSON.parse(web.all()).pending; i++) {
    if (i === 5) throw new Trouble('Der Server antwortet nicht richtig');
    const r = await ask('PUT', { 'if-match': web.etag(), ...sealed() }, web.cover());
    if (r.ok) { web.stored(r.headers.get('etag')); break; }
    const p = await pull();
    news ||= p.news;
    twice += p.twice;
  }
  return { news, twice, ended };
}
const DO = {
  stand: async () => (await call('stand', 'GET')).json(),
  invitation: async ({ token }) => (await call('einladung', 'GET', { 'x-wyrmvault-einladung': token })).json(),
  async signin({ server, name, password, key }) {
    if (server) HERE = server;
    if (key) key = new Uint8Array(key);
    const l = new Login(name, password);
    const r = await call('anmelden', 'POST', { authorization: l.pass() }, undefined, { 401: 'Benutzername oder Masterpasswort stimmt nicht' });
    const link = l.code(HERE, await r.text());
    try { await DO.open({ link, password, key }); }
    catch (e) {
      // Das Passwort war richtig, sonst wären wir nicht hier.
      if (e.message.startsWith('Das Masterpasswort oder')) throw new Trouble('Dein Tresor braucht noch die Schlüsseldatei');
      throw e;
    }
    pass = l.pass();
    return { admin: r.headers.get('x-wyrmvault-verwalter') === '1' };
  },
  async register({ name, password, token, word }) {
    const l = new Login(name, password);
    web = Web.fresh(HERE, l, name, password);
    where = JSON.parse(code(web.code()));
    const right = token ? { 'x-wyrmvault-einladung': token } : { 'x-wyrmvault-kennwort': hex(word) };
    const r = await ask('PUT', { 'if-none-match': '*', ...right, ...sealed() }, web.cover(), {
      401: 'Das Kennwort des Servers stimmt nicht', 403: 'Die Registrierung ist geschlossen. Du brauchst eine Einladung',
    });
    if (!r.ok) throw new Trouble('Der Server antwortet nicht richtig');
    web.stored(r.headers.get('etag'));
    pass = l.pass();
    return { admin: !token };
  },
  async passwd({ old, fresh }) {
    const l = web.set_password(old, fresh);
    await sync();
    pass = l.pass();
  },
  people: async () => (await rule('konten', 'GET')).json(),
  invite: async ({ name }) => `${HERE}/#e.${await (await rule('einladung', 'POST', about(name), { 400: 'Der Benutzername braucht mindestens zwei Zeichen, nur Buchstaben, Ziffern und . _ - @ +' })).text()}`,
  uninvite: async ({ id }) => { await rule('einladung', 'DELETE', { 'x-wyrmvault-einladung': id }); },
  dismiss: async ({ name }) => { await rule('konten', 'DELETE', about(name)); },
  logins: ({ origin }) => JSON.parse(web.logins(origin)),
  login({ id, origin }) {
    if (!DO.logins({ origin }).includes(id)) throw new Trouble('Dieser Eintrag gehört zu einer anderen Seite');
    const { user, password } = DO.one({ id });
    return { user, password };
  },
  passkeys: ({ wish, origin }) => JSON.parse(web.passkeys(JSON.stringify(wish), origin)),
  /// Die Seite erfährt erst davon, wenn er auf dem Server liegt. Klappt das nicht
  /// gleich, bleibt es beim nächsten Versuch derselbe.
  async make({ wish, origin, entry }) {
    if (made?.for !== wish.challenge) made = { for: wish.challenge, proof: web.make_passkey(JSON.stringify(wish), origin, entry) };
    await sync();
    return JSON.parse(made.proof);
  },
  use: ({ wish, origin, entry }) => JSON.parse(web.use_passkey(JSON.stringify(wish), origin, entry)),
  folders: () => JSON.parse(web.folders()),
  async share({ group, name }) {
    const id = web.share(group, name);
    try {
      const { token } = JSON.parse(web.folders()).find(f => f.id === id);
      const r = await at(`tresor/${id}`, token, 'PUT', { 'if-none-match': '*', 'x-wyrmvault-mitglied': pass, ...FILE }, web.trade(id));
      if (!r.ok) throw new Trouble('Der Server antwortet nicht richtig');
      web.traded(r.headers.get('etag'));
    } catch (e) { web.unshare(id, !group); throw e; }
    await sync();
    return id;
  },
  async ticket({ id }) {
    const t = JSON.parse(web.ticket(id));
    await at(`teilen/${t.id}`, t.token, 'PUT', { 'x-wyrmvault-mitglied': pass, ...FILE }, new Uint8Array(t.cover));
    return t.url;
  },
  async offer({ url }) {
    const t = JSON.parse(ticket(url));
    const r = await at(`teilen/${t.id}`, t.token, 'GET', {}, undefined, { 404: SAYS[410] });
    return JSON.parse(offer(url, await bytes(r)));
  },
  async join({ url, name, code }) {
    const id = web.join(name, code);
    const r = await sync();
    const t = JSON.parse(ticket(url));
    if (!r.ended.length) await at(`teilen/${t.id}`, t.token, 'DELETE').catch(() => {});
    return JSON.parse(web.folders()).find(f => f.id === id)?.group;
  },
  async leave({ id, all }) {
    if (all) {
      const { token } = JSON.parse(web.folders()).find(f => f.id === id);
      await at(`tresor/${id}`, token, 'DELETE');
    }
    web.unshare(id, false);
    await sync();
  },
  score: ({ password }) => score(password),
  async open({ link, password, key }) {
    where = JSON.parse(code(link));
    const r = await ask('GET');
    web = new Web(link, password, key, await bytes(r), r.headers.get('etag'));
  },
  check: ({ link }) => { code(link); },
  all: () => JSON.parse(web.all()),
  one: ({ id }) => JSON.parse(web.one(id)),
  file: ({ id, name }) => web.file(id, name),
  look: ({ data }) => JSON.parse(web.look(data)),
  import: ({ data }) => web.take_in(data),
  save: ({ id, form }) => web.save(id, JSON.stringify(form)),
  delete: ({ id }) => web.delete(id),
  sync,
  letters: ({ length, signs }) => letters(length, signs),
  phrase: ({ words }) => phrase(words),
  otp: ({ link }) => JSON.parse(otp_code(link, Date.now() / 1000)),
};
// Eins nach dem anderen: Zwischen Versiegeln und Bestätigen ändert niemand etwas.
let before = Promise.resolve();
onmessage = ({ data: { n, what, args } }) => {
  before = before.then(async () => {
    try {
      await ready;
      postMessage({ n, ok: await DO[what](args ?? {}) });
    } catch (e) {
      postMessage({ n, error: e instanceof WebAssembly.RuntimeError ? 'Der Browser hat zu wenig Speicher' : e.message });
    }
  });
};
