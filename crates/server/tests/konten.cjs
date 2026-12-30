// Zwei Menschen an einem frischen Server: Die erste Person richtet ihn ein und
// lädt die zweite ein, die davon nichts verstehen muss.
// Aufruf: node konten.cjs ADRESSE KENNWORT [ORDNER FÜR BILDER]
const { chromium } = require(process.env.PLAYWRIGHT || 'playwright');
const assert = require('node:assert');
const [, , at, server, shots] = process.argv;
const [ADA, FREYA, NEU] = ['Kiesel Laterne Sprotte Umweg', 'Moos Trompete Gabel Winter', 'Ziegel Harfe Pfeffer Nebel'];

(async () => {
  const browser = await chromium.launch({ executablePath: process.env.CHROME || undefined });
  const errors = [], sent = [], pages = [];
  async function device(options = {}) {
    const c = await browser.newContext({ locale: 'de-DE', viewport: { width: 1280, height: 860 }, permissions: ['clipboard-read', 'clipboard-write'], ...options });
    const p = await c.newPage();
    p.setDefaultTimeout(12000);
    pages.push(p);
    p.on('pageerror', e => errors.push(String(e)));
    p.on('console', m => m.type() === 'error' && !/status of 4/.test(m.text()) && errors.push(m.text()));
    p.on('dialog', d => d.accept());
    p.on('request', r => sent.push(`${r.url()} ${JSON.stringify(r.headers())} ${r.postData() ?? ''}`));
    return p;
  }
  const picture = async (p, name) => shots && p.screenshot({ path: `${shots}/${name}.png` });
  const signin = async (p, name, word) => {
    await p.fill('#name', name);
    await p.fill('#word', word);
    await p.click('button.main');
  };
  const inside = p => p.waitForSelector('#vault', { timeout: 12000 });
  const bad = (p, text) => p.waitForSelector(`.bad:has-text("${text}")`, { timeout: 12000 });
  const choose = async (p, word) => { await p.fill('#new', word); await p.fill('#again', word); };
  const add = async (p, title, word) => {
    await p.click('button[title=Neu]');
    await p.fill('input[name=title]', title);
    await p.fill('input[name=password]', word);
    await p.click('form button.main');
    await p.waitForSelector(`#lines b:text-is("${title}")`, { state: 'attached' });
    await p.waitForFunction(() => document.querySelector('#state')?.textContent === 'Auf dem Server', null, { timeout: 12000 });
  };

  // Was zu sehen war, als es nicht weiterging.
  process.once('unhandledRejection', async e => {
    console.error(e.message, errors);
    for (const [i, p] of pages.entries()) await picture(p, `fehler-${i}`).catch(() => {});
    process.exit(1);
  });

  // Einrichten.
  const a = await device();
  await a.goto(at);
  await a.waitForSelector('h2:text("WyrmVault einrichten")');
  await a.fill('#name', 'Ada');
  await a.fill('#server', 'falsch');
  await choose(a, 'passwort1');
  await a.click('button.main');
  await bad(a, 'zu leicht zu erraten');
  await choose(a, ADA);
  await picture(a, 'einrichten');
  await a.click('button.main');
  await bad(a, 'Kennwort des Servers stimmt nicht');
  await a.fill('#server', server);
  await a.click('button.main');
  await inside(a);
  await add(a, 'Router', 'von Ada');

  // Einladen.
  await a.click('button:has-text("Konto und Personen")');
  await a.fill('#whom', 'Freya');
  await a.click('#people button.main');
  const link = await a.textContent('#link');
  assert(link.startsWith(`${at}/#e.`));
  await picture(a, 'personen');

  // Fremde kommen nicht weiter als bis zur Anmeldung.
  const x = await device();
  await x.goto(at);
  await x.waitForSelector('h2:text("Anmelden")');
  await signin(x, 'ada', FREYA);
  await bad(x, 'Benutzername oder Masterpasswort');
  await x.goto('about:blank');
  await x.goto(`${at}/#e.falsch`);
  await bad(x, 'Einladung gilt nicht mehr');

  // Freya am Telefon: Link öffnen, Passwort wählen, fertig.
  const f = await device({ viewport: { width: 390, height: 780 } });
  await f.goto(link);
  await f.waitForSelector('h2:text("Willkommen")');
  assert(!f.url().includes('#'));
  assert.equal(await f.inputValue('#name'), 'freya');
  await f.click('button:has-text("Vorschlag")');
  await f.waitForFunction(() => document.querySelector('#new').value.split('-').length === 5);
  await choose(f, FREYA);
  await f.waitForSelector('.hint:text-is("Stark")');
  await picture(f, 'willkommen');
  await f.click('button.main');
  await inside(f);
  assert.equal(await f.locator('#lines b').count(), 0, 'Ihr Tresor ist leer');
  await add(f, 'Bäckerei', 'von Freya');
  assert(await f.evaluate(() => document.documentElement.scrollWidth <= innerWidth));
  await x.goto('about:blank');
  await x.goto(link);
  await bad(x, 'Einladung gilt nicht mehr');

  // Neues Gerät: nur Name und Passwort. Gemerkt wird nur der Name.
  await signin(x, ' FREYA ', FREYA);
  await inside(x);
  await x.waitForSelector('#lines b:text-is("Bäckerei")');
  assert.equal(await x.locator('#lines b').count(), 1);
  const kept = await x.evaluate(() => JSON.stringify(localStorage));
  assert(!kept.includes(FREYA) && !/#1\.|[0-9a-f]{40}/.test(kept));
  await x.click('footer button:has-text("Konto")');
  await x.waitForSelector('.field:has-text("Angemeldet als")');
  assert.equal(await x.textContent('#people'), '', 'Personen sieht nur, wer verwaltet');

  // Ada teilt einen Eintrag. Freya öffnet den Link und nimmt an.
  await a.click('#lines button:has-text("Router")');
  await a.click('#one button[title=Teilen]');
  assert.equal(await a.inputValue('#folder'), 'Gemeinsam');
  await a.fill('#folder', 'Einkauf');
  await a.click('#one button.main');
  const way = await a.waitForSelector('#link', { timeout: 12000 }).then(e => e.textContent());
  assert(way.startsWith(`${at}/#t.`));
  await picture(a, 'teilen');
  await f.goto('about:blank');
  await f.goto(way);
  assert(!f.url().includes('#'));
  await signin(f, 'freya', FREYA);
  await f.waitForSelector('#one:has-text("Einkauf")', { timeout: 12000 });
  await picture(f, 'annehmen');
  await f.click('button:has-text("Annehmen")');
  await f.waitForSelector('#lines b:text-is("Router")', { timeout: 12000 });
  await picture(f, 'ordner');
  // Freya ändert etwas, bei Ada kommt es an. Privates bleibt privat.
  await f.click('#lines button:has-text("Router")');
  await f.click('button[title=Bearbeiten]');
  await f.fill('input[name=user]', 'beide');
  await f.click('form button.main');
  await f.waitForFunction(() => document.querySelector('#state')?.textContent === 'Auf dem Server', null, { timeout: 12000 });
  await a.click('footer button:has-text("Abgleichen")');
  await a.waitForSelector('#lines small:text-is("beide")', { timeout: 12000 });
  assert.equal(await a.locator('#lines b').count(), 1);
  await a.click('#lines button:has-text("Router")');
  await a.waitForSelector('.shared:has-text("Einkauf")');
  await picture(a, 'geteilt');
  // Den Link gibt es nur einmal.
  const y = await device();
  await y.goto(way);
  await signin(y, 'ada', ADA);
  await y.waitForSelector('#note:has-text("gilt nicht mehr")', { timeout: 12000 });
  await y.click('footer button:has-text("Teilen")');
  await y.click('#one button[title="Teilen beenden"]');
  await y.click('button:has-text("Für alle beenden")');
  await y.waitForSelector('#note:has-text("Nicht mehr geteilt")', { timeout: 12000 });
  await f.click('button[title=Zurück]');
  await f.click('button[title=Gruppe]');
  await f.click('footer button:has-text("Abgleichen")');
  await f.waitForSelector('#note:has-text("Deine Kopie bleibt")', { timeout: 12000 });
  await x.click('footer button:has-text("Abgleichen")');
  await x.waitForSelector('#lines b:text-is("Router")', { timeout: 12000 });
  await x.click('footer button:has-text("Konto")');

  // Freya ändert ihr Passwort. Das alte gilt nirgends mehr.
  await x.click('summary');
  await x.fill('#old', 'falsch');
  await choose(x, NEU);
  await x.click('details button.main');
  await bad(x, 'Das Masterpasswort oder');
  await x.fill('#old', FREYA);
  await x.click('details button.main');
  await x.waitForSelector('#note:has-text("Masterpasswort geändert")', { timeout: 12000 });
  await add(x, 'Danach', 'noch da');
  await x.click('footer button:has-text("Sperren")');
  await x.waitForSelector('#word');
  assert.equal(await x.inputValue('#name'), 'FREYA');
  await x.reload();
  await x.waitForSelector('#word');
  await signin(x, 'freya', FREYA);
  await bad(x, 'Benutzername oder Masterpasswort');
  await signin(x, 'freya', NEU);
  await inside(x);
  await x.waitForSelector('#lines b:text-is("Danach")');

  // Ada sieht Freya in der Liste, aber nichts aus ihrem Tresor.
  await a.click('footer button:has-text("Konto und Personen")');
  await a.waitForSelector('#people .field:has-text("freya") button[title="Konto löschen"]');
  await a.click('footer button:has-text("Abgleichen")');
  await a.waitForSelector('#note:has-text("Abgeglichen"), #note:has-text("Nicht mehr")', { timeout: 12000 });
  assert.equal(await a.locator('#lines b').count(), 1);
  await a.click('#people .field:has-text("freya") button[title="Konto löschen"]');
  await a.waitForSelector('#people .field:has-text("freya")', { state: 'detached' });
  await x.click('footer button:has-text("Sperren")');
  await signin(x, 'freya', NEU);
  await bad(x, 'Benutzername oder Masterpasswort');

  // Umziehen aus einem anderen Programm.
  const old = await device();
  await old.goto(at);
  await signin(old, 'Ada', ADA);
  await inside(old);
  const bring = async (name, text) => {
    await old.click('footer button:has-text("Konto")');
    await old.click('button:has-text("anderen Programm")');
    await old.setInputFiles('#export', { name, mimeType: 'application/octet-stream', buffer: Buffer.from(text) });
  };
  await bring('zu.json', '{"encrypted":true,"passwordProtected":true,"data":"2.x"}');
  await old.waitForSelector('#note:has-text("ist verschlüsselt")');
  await bring('bitwarden.json', JSON.stringify({ encrypted: false, folders: [{ id: 'f', name: 'Läden' }], items: [
    { type: 1, name: 'Mitgebracht', folderId: 'f', favorite: false, notes: null, fields: [{ name: 'Kundennummer', value: '77', type: 0 }], login: { uris: [{ match: null, uri: 'https://laden.example' }], username: 'ada', password: 'umgezogen', totp: null } },
    { type: 2, name: 'Zettel', notes: 'Text', folderId: null, secureNote: { type: 0 } }] }));
  await old.waitForSelector('text=Bitwarden: 2 Einträge');
  await picture(old, 'import');
  await old.click('form button:has-text("Importieren")');
  await old.waitForSelector('#note:has-text("Importiert")');
  await old.waitForFunction(() => document.querySelector('#state')?.textContent === 'Auf dem Server');
  await old.click('nav button:has-text("Läden")');
  await old.click('#lines button:has(b:text-is("Mitgebracht"))');
  await old.waitForSelector('.field:has-text("77")');

  for (const s of sent) for (const w of [ADA, FREYA, NEU, 'von Ada', 'Bäckerei', 'umgezogen', 'Mitgebracht']) for (const v of [w, encodeURIComponent(w), Buffer.from(w).toString('hex'), Buffer.from(w).toString('base64')]) assert(!s.includes(v), `${w} ging hinaus`);
  assert.deepEqual(errors, []);
  await browser.close();
  console.log('Konten: alles gut');
})();
