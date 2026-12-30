// Hier ist der Tresor offen, in einem eigenen Worker und ohne Fenster. Sperren
// heißt: Dieses Dokument schließen. Webseiten kommen hier nicht heran.
const IDLE = 15 * 60e3;
const worker = new Worker('worker.js', { type: 'module' });
const waiting = new Map();
let count = 0, name = '', open = false, end;
worker.onmessage = ({ data }) => {
  waiting.get(data.n)?.(data);
  waiting.delete(data.n);
};
worker.onerror = () => {
  for (const w of waiting.values()) w({ error: 'Der Browser hat zu wenig Speicher' });
  waiting.clear();
};
const ask = (what, args) => new Promise(yes => {
  waiting.set(++count, yes);
  worker.postMessage({ n: count, what, args });
});
function rest() {
  clearTimeout(end);
  end = setTimeout(() => close(), IDLE);
}
rest();
async function answer({ what, args }) {
  if (what === 'state') return { ok: { open, name } };
  if (what !== 'signin' && !open) return { error: 'Der Tresor ist gesperrt' };
  const r = await ask(what, args);
  if (what === 'signin' && r.error === undefined) [open, name] = [true, args.name];
  return r;
}
chrome.runtime.onMessage.addListener((msg, sender, respond) => {
  // Auch Skripte in Webseiten können Nachrichten schicken. Deren Adresse ist aber die der Seite.
  if (!msg?.safe || sender.id !== chrome.runtime.id || !sender.url?.startsWith(chrome.runtime.getURL(''))) return;
  rest();
  answer(msg.safe).then(respond);
  return true;
});
