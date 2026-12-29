// Die Webseite in einem echten Browser, mit zwei Geräten am selben Tresor.
// Aufruf: node seite.cjs ADRESSE CODE SCHLÜSSELDATEI [ORDNER FÜR BILDER]
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright');
const assert = require('node:assert');
const [, , at, code, key, shots] = process.argv;
const WORD = 'nur zum Testen gedacht';

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME || undefined });
  const errors = [];
  async function device(options = {}) {
    const c = await browser.newContext({ locale: 'de-DE', viewport: { width: 1280, height: 800 }, permissions: ['clipboard-read', 'clipboard-write'], ...options });
    const p = await c.newPage();
    p.on('pageerror', e => errors.push(String(e)));
    p.on('console', m => m.type() === 'error' && !/40[0-9]|412|ERR_INTERNET/.test(m.text()) && errors.push(m.text()));
    p.on('dialog', d => d.accept());
    return p;
  }
  const picture = async (p, name) => shots && p.screenshot({ path: `${shots}/${name}.png` });
  const open = async (p, word = WORD) => {
    await p.fill('#word', word);
    await p.click('button.main');
  };
  const inside = p => p.waitForSelector('#vault', { timeout: 60000 });
  const synced = p => p.waitForFunction(() => document.querySelector('#state')?.textContent === 'Auf dem Server', null, { timeout: 60000 });
  const edit = async (p, title, word) => {
    await p.click(`#lines button:has(b:text-is("${title}"))`);
    await p.click('button[title=Bearbeiten]');
    await p.fill('input[name=password]', word);
    await p.click('form button.main');
    await p.waitForSelector('form', { state: 'detached' });
  };

  const a = await device();
  const sent = [];
  a.on('request', r => sent.push(`${r.url()} ${JSON.stringify(r.headers())} ${r.postData() ?? ''}`));
  await a.goto(at);
  await a.waitForSelector('h2:text("Tresor verbinden")');
  await a.fill('input[type=password]', code.slice(0, -2) + 'xx');
  await a.click('button.main');
  await a.waitForSelector('.bad:text("Verbindungscode stimmt nicht")');
  await a.goto('about:blank');
  await a.goto(code);
  await a.waitForSelector('#word');
  assert(!a.url().includes('#'), 'Der Code verschwindet aus der Adresszeile');
  await a.setInputFiles('input[type=file]', key);
  await picture(a, 'anmelden');
  await open(a, 'falsch');
  await a.waitForSelector('.bad:text("Das Masterpasswort oder")', { timeout: 60000 });
  let began = Date.now();
  await open(a);
  await inside(a);
  console.log(`Öffnen: ${Date.now() - began} ms`);

  // Lesen, kopieren, kein HTML aus Notizen.
  await a.click('#lines button:has(b:text-is("Beispielbank"))');
  await a.waitForSelector('.big:not(:empty)');
  assert.match(await a.textContent('.big'), /^\d{3} \d{3}$/);
  assert.equal(await a.locator('.field b').count(), 0);
  assert(!(await a.textContent('#one')).includes('erfunden-Beispielbank'), 'Das Passwort ist verdeckt');
  await a.click('.field:has(small:text-is("Passwort")) button[title=Kopieren]');
  assert.equal(await a.evaluate(() => navigator.clipboard.readText()), 'erfunden-Beispielbank');
  await picture(a, 'tresor');

  // Ein zweites Gerät merkt sich nichts.
  const b = await device();
  await b.goto(code);
  await b.setInputFiles('input[type=file]', key);
  await b.uncheck('input[type=checkbox]');
  await open(b);
  await inside(b);
  assert.equal(await b.evaluate(() => localStorage.length), 0);

  // A ändert, B bekommt es.
  began = Date.now();
  await edit(a, 'Webpost', 'von A');
  await synced(a);
  console.log(`Speichern: ${Date.now() - began} ms`);
  await b.click('button:has-text("Abgleichen")');
  await b.waitForSelector('#note.on:has-text("Abgeglichen")', { timeout: 60000 });
  await b.click('#lines button:has(b:text-is("Webpost"))');
  await b.click('.field:has(small:text-is("Passwort")) button[title=Zeigen]');
  await b.waitForSelector('.value:text-is("von A")');

  // Beide ändern denselben Eintrag, B ohne Netz.
  await b.context().setOffline(true);
  await edit(b, 'Forum', 'von B');
  await b.waitForSelector('#state.late', { timeout: 60000 });
  await edit(a, 'Forum', 'auch von A');
  await synced(a);
  await b.context().setOffline(false);
  await b.click('button:has-text("Abgleichen")');
  await synced(b);
  assert.equal(await b.locator('#lines b', { hasText: 'Forum' }).count(), 2);
  await a.click('button:has-text("Abgleichen")');
  await a.waitForSelector('#lines b:text-is("Forum (andere Fassung)")', { timeout: 60000 });
  const found = [];
  for (const title of ['Forum', 'Forum (andere Fassung)']) {
    await a.click(`#lines button:has(b:text-is("${title}"))`);
    await a.waitForSelector(`h2:text-is("${title}")`);
    await a.click('.field:has(small:text-is("Passwort")) button[title=Kopieren]');
    found.push(await a.evaluate(() => navigator.clipboard.readText()));
  }
  assert.deepEqual(found.sort(), ['auch von A', 'von B']);

  // Anlegen mit Generator, löschen, endgültig löschen.
  await a.click('button[title=Neu]');
  await a.fill('input[name=title]', 'Neues Konto');
  await a.click('button:has-text("Wörter")');
  await a.waitForFunction(() => document.querySelector('input[name=password]').value.split('-').length >= 6);
  await picture(a, 'bearbeiten');
  await a.click('form button.main');
  await synced(a);
  await a.click('button[title=Löschen]');
  await a.waitForSelector('#note:has-text("Papierkorb")');
  await a.click('nav button:has-text("Papierkorb")');
  await a.click('#lines button:has(b:text-is("Neues Konto"))');
  await a.click('button[title="Endgültig löschen"]');
  await a.waitForSelector('.lines .empty');
  await synced(a);

  // Sperren nimmt alles weg, das Masterpasswort reicht danach.
  await a.click('footer button:has-text("Sperren")');
  await a.waitForSelector('#word');
  assert(!(await a.content()).includes('Beispielbank'));
  const kept = await a.evaluate(() => JSON.stringify(localStorage));
  assert(!kept.includes(WORD) && !kept.includes('Beispielbank'));
  await a.reload();
  await a.waitForSelector('#word');
  await open(a);
  await inside(a);

  // Am Telefon.
  const m = await device({ viewport: { width: 390, height: 780 }, locale: 'en-US' });
  await m.goto(code);
  await m.setInputFiles('input[type=file]', key);
  await open(m);
  await inside(m);
  await m.click('#lines button:has(b:text-is("Beispielbank"))');
  await m.waitForSelector('h2:text-is("Beispielbank")');
  assert(await m.evaluate(() => document.documentElement.scrollWidth <= innerWidth), 'passt in die Breite');
  await picture(m, 'telefon');

  // Nichts davon ging je zum Server.
  const secret = code.split('#')[1];
  for (const s of sent) for (const w of [WORD, encodeURIComponent(WORD), secret, 'Beispielbank', 'von A']) assert(!s.includes(w), `${w} ging hinaus`);
  assert.deepEqual(errors, []);
  await browser.close();
  console.log('Alles gut');
})().catch(e => { console.error(e); process.exit(1); });
