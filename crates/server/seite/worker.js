// Hier liegt der offene Tresor, sonst nirgends. Sperren beendet diesen Worker.
import init, { Web, code, letters, phrase, otp_code } from './vault.js';

const ready = init();
let web, where;

class Trouble extends Error {}
const SAYS = {
  404: 'Dieser Tresor liegt nicht auf dem Server',
  413: 'Der Tresor ist dem Server zu groß',
};
async function ask(method, headers = {}, body) {
  let r;
  try {
    r = await fetch(`v1/tresor/${where.id}`, {
      method, body, cache: 'no-store', credentials: 'omit', redirect: 'error',
      headers: { authorization: `Bearer ${where.token}`, ...headers },
      signal: AbortSignal.timeout(60000),
    });
  } catch { throw new Trouble('Der Server ist nicht erreichbar'); }
  if (r.ok || r.status === 304 || r.status === 412) return r;
  throw new Trouble(SAYS[r.status] ?? 'Der Server antwortet nicht richtig');
}
const bytes = async r => new Uint8Array(await r.arrayBuffer());
/// Holt, was andere Geräte geändert haben. Gibt zurück, was doppelt wurde.
async function pull() {
  const r = await ask('GET', { 'if-none-match': web.etag() });
  if (r.status === 304) return { news: false, twice: 0 };
  return { news: true, twice: web.receive(await bytes(r), r.headers.get('etag')) };
}
async function sync() {
  let { news, twice } = await pull();
  for (let i = 0; JSON.parse(web.all()).pending; i++) {
    if (i === 5) throw new Trouble('Der Server antwortet nicht richtig');
    const r = await ask('PUT', { 'if-match': web.etag(), 'content-type': 'application/octet-stream' }, web.cover());
    if (r.ok) { web.stored(r.headers.get('etag')); break; }
    const p = await pull();
    news ||= p.news;
    twice += p.twice;
  }
  return { news, twice };
}
const DO = {
  async open({ link, password, key }) {
    where = JSON.parse(code(link));
    const r = await ask('GET');
    web = new Web(link, password, key, await bytes(r), r.headers.get('etag'));
  },
  check: ({ link }) => { code(link); },
  all: () => JSON.parse(web.all()),
  one: ({ id }) => JSON.parse(web.one(id)),
  file: ({ id, name }) => web.file(id, name),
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
