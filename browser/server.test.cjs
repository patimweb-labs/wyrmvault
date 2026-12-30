// Die Erweiterung in einem echten Chromium, angemeldet an einem echten Server.
// Alles erfunden. Aufruf unter Linux mit eigenem Bildschirm, siehe README.md:
// node server.test.cjs ORDNER-DER-ERWEITERUNG SERVERADRESSE SERVERKENNWORT ZERTIFIKATE [BILDER]
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright');
const https = require('https'), http = require('http'), fs = require('fs'), os = require('os'), path = require('path');
const crypto = require('crypto'), assert = require('assert');
const { execFileSync } = require('child_process');
const [ext, server, word, certs, pictures] = process.argv.slice(2);
const PASS = 'laterne kompass moosgruen teller';
const wait = ms => new Promise(r => setTimeout(r, ms));
const xdo = (...a) => execFileSync('xdotool', a).toString().trim();
const page = `<!doctype html><meta charset=utf-8><title>Buchladen</title><h1>Buchladen</h1>
<form><input id=user autocomplete=username><input id=pass type=password></form>
<button id=neu>Passkey anlegen</button><button id=an>Anmelden</button><script>
const b=s=>Uint8Array.from(s,x=>x.charCodeAt(0));let last;out="";
const show=r=>{out=JSON.stringify(r.toJSON())},no=e=>{out="E "+e.name};
neu.onclick=()=>navigator.credentials.create({publicKey:{rp:{id:"buecher.example",name:"Buchladen"},user:{id:b("nutzer-7"),name:"mia@example.org",displayName:"Mia"},challenge:crypto.getRandomValues(new Uint8Array(32)),pubKeyCredParams:[{type:"public-key",alg:-7}],excludeCredentials:last?[{type:"public-key",id:last.rawId}]:[]}}).then(r=>{last=r;show(r)},no);
an.onclick=()=>navigator.credentials.get({publicKey:{rpId:"buecher.example",challenge:b("frage-zwei-1234567")}}).then(show,no);
</script>`;
(async () => {
  const tls = { key: fs.readFileSync(path.join(certs, 'k.pem')), cert: fs.readFileSync(path.join(certs, 'c.pem')) };
  // Ein kleiner Proxy macht HTTPS vor dem Server, wie im Betrieb.
  const { port } = new URL(server);
  const seen = [];
  const web = https.createServer(tls, (q, r) => {
    if (!q.headers.host.startsWith('tresor.')) return r.setHeader('content-type', 'text/html'), r.end(page);
    let sent = Buffer.alloc(0);
    q.on('data', d => { sent = Buffer.concat([sent, d]); }).on('end', () => {
      seen.push(q.url + JSON.stringify(q.headers) + sent.toString('latin1'));
      http.request({ port, method: q.method, path: q.url, headers: q.headers }, a => { r.writeHead(a.statusCode, a.headers); a.pipe(r); }).end(sent);
    });
  }).listen(8443);
  const prof = fs.mkdtempSync(path.join(os.tmpdir(), 'wyrm-'));
  const ctx = await chromium.launchPersistentContext(prof, {
    headless: false, executablePath: process.env.CHROMIUM, viewport: null, ignoreDefaultArgs: ['--disable-extensions'],
    args: [`--disable-extensions-except=${ext}`, `--load-extension=${ext}`, '--ignore-certificate-errors', '--host-resolver-rules=MAP *.example 127.0.0.1:8443', '--window-size=900,840', '--window-position=0,0', '--lang=de'],
  });
  const shot = n => pictures && execFileSync('import', ['-window', 'root', path.join(pictures, `erw-${n}.png`)]);
  const click = async ([x, y]) => { xdo('mousemove', x, y); await wait(150); xdo('click', '1'); await wait(900); };
  try {
    const bg = ctx.serviceWorkers()[0] ?? await ctx.waitForEvent('serviceworker', { timeout: 9000 });
    const base = `chrome-extension://${new URL(bg.url()).host}/`;
    const w = await ctx.newPage();
    await w.goto('https://tresor.example/');
    await w.fill('#server', word); await w.fill('#name', 'mia'); await w.fill('#new', PASS); await w.fill('#again', PASS);
    await w.click('button.main'); await w.waitForSelector('#vault', { timeout: 20000 });
    await w.close();
    // Einrichten, wie es nach dem Installieren aufgeht.
    const s = ctx.pages().find(p => p.url().endsWith('#start')) ?? await ctx.newPage();
    await s.goto(`${base}popup.html#start`); await s.reload();
    await s.fill('#server', 'tresor.example'); await s.fill('#name', 'mia'); await s.fill('#word', 'falsch');
    await s.click('button.main');
    // Erlaubt, was der Browser selbst fragt.
    if (process.env.ALLOW) { await wait(1500); shot('frage'); await click(JSON.parse(process.env.ALLOW)); }
    await s.waitForFunction(() => document.querySelector('.bad:not([hidden])')?.textContent.includes('Masterpasswort'), null, { timeout: 15000 });
    await s.fill('#word', PASS); await s.click('button.main');
    await s.waitForSelector('text=Fertig', { timeout: 20000 });
    shot(1);
    await s.close();
    assert(!JSON.stringify(await bg.evaluate(() => chrome.storage.local.get())).includes('laterne'));
    // Ein neuer Zugang über das Symbol im Browser.
    const p = await ctx.newPage();
    await p.goto('https://login.buecher.example/'); await p.bringToFront(); await wait(400);
    const symbol = async () => { xdo('key', 'alt+shift+v'); await wait(1800); };
    await symbol(); shot(2);
    // Das Fenster am Symbol sieht Playwright nicht. Bei 1000x860 sind die Knöpfe hier.
    const at = { fresh: [582, 300], fill: [700, 268] };
    await click(at.fresh); shot(3);
    xdo('type', 'mia@example.org'); await wait(200); xdo('key', 'Return'); await wait(2500); shot(4);
    const got = await p.evaluate(() => [user.value, pass.value]);
    assert.equal(got[0], 'mia@example.org'); assert.equal(got[1].length, 20);
    await p.reload(); await symbol(); shot(5); await click(at.fill);
    assert.deepEqual(await p.evaluate(() => [user.value, pass.value]), got);
    // Passkeys
    const go = async (button, text) => {
      await p.evaluate(() => { out = ''; });
      const next = ctx.waitForEvent('page', { timeout: 8000 });
      await p.click(button);
      const q = await next;
      await q.waitForSelector('h2, #word', { timeout: 8000 });
      if (await q.$('#word')) { await q.fill('#word', PASS); await q.click('button.main'); await q.waitForSelector('h2', { timeout: 15000 }); }
      await wait(300); shot(button.slice(1) + text.replace(/\W/g, ''));
      return { q, async press() { const end = q.waitForEvent('close', { timeout: 9000 }).catch(() => {}); await q.click(`button:has-text("${text}")`); await end; await p.waitForFunction(() => out, null, { timeout: 9000 }); return JSON.parse(await p.evaluate(() => out)); } };
    };
    const made = await (await go('#neu', 'Hier dazu')).press();
    const key = crypto.createPublicKey({ key: Buffer.from(made.response.publicKey, 'base64url'), format: 'der', type: 'spki' });
    const check = r => {
      const c = Buffer.from(r.response.clientDataJSON, 'base64url');
      assert.equal(r.id, made.id); assert.equal(JSON.parse(c).origin, 'https://login.buecher.example');
      assert(crypto.verify('sha256', Buffer.concat([Buffer.from(r.response.authenticatorData, 'base64url'), crypto.createHash('sha256').update(c).digest()]), key, Buffer.from(r.response.signature, 'base64url')));
    };
    check(await (await go('#an', 'Anmelden')).press());
    // Gesperrt fragt das Fenster erst nach dem Passwort. Der Passkey kam vom Server.
    await bg.evaluate(() => chrome.offscreen.closeDocument());
    check(await (await go('#an', 'Anmelden')).press());
    const twice = await go('#neu', 'Nicht mit WyrmVault');
    assert(await twice.q.$('text=schon ein Passkey')); assert(!await twice.q.$('button:has-text("Speichern")'));
    await twice.q.close();
    // Eine Seite kommt an nichts heran, auch nicht über das eigene Skript der Erweiterung.
    assert(!await p.evaluate(() => typeof chrome.runtime?.sendMessage === 'function'));
    const tab = await bg.evaluate(async () => (await chrome.tabs.query({ url: 'https://login.buecher.example/*' }))[0].id);
    const spied = await bg.evaluate(async id => (await chrome.scripting.executeScript({ target: { tabId: id }, func: () => Promise.race([chrome.runtime.sendMessage({ safe: { what: 'all' } }).catch(() => 'nein'), new Promise(r => setTimeout(() => r('still'), 1500))]) }))[0].result, tab);
    assert(['nein', 'still', null, undefined].includes(spied), JSON.stringify(spied));
    const all = seen.join('\n');
    for (const secret of [PASS, got[1], 'nutzer-7', 'buecher.example']) assert(!all.includes(secret), secret);
    console.log('Erweiterung: alles gut');
  } catch (e) { shot('fehler'); throw e; }
  finally { await ctx.close(); web.close(); fs.rmSync(prof, { recursive: true, force: true }); }
})().catch(e => { console.log('FEHLER', e.message.slice(0, 600)); process.exitCode = 1; }).finally(() => setTimeout(() => process.exit(), 500));
