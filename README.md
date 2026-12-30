<img src="docs/symbol.png" alt="" width="88" align="right">

# WyrmVault

Ein Passworttresor, der dir gehört: eine verschlüsselte Datei auf deinem Gerät, ohne fremde Cloud. Auf Wunsch gleicht dein eigener Server sie zwischen Geräten und Browser ab, ohne sie lesen zu können, und du teilst einzelne Zugänge mit deiner Familie. Mit Passkeys, Browser-Erweiterung, zweitem Faktor, Authenticator-Codes und Passwortgenerator. Die Datei ist im offenen KDBX-Format, KeePass und KeePassXC öffnen sie auch. Gebaut in Rust für Windows, macOS und Linux.

![Ein Eintrag mit Benutzername, Passwort, Authenticator-Code und früheren Passwörtern](docs/main.png)

> **Frühe Version, noch nicht für echte Passwörter.** Die App läuft auf Linux und ist gegen KeePassXC geprüft. Es fehlen Tests auf Windows und macOS und eine unabhängige Sicherheitsprüfung. Was geprüft ist, steht in [docs/STATUS.md](docs/STATUS.md).

[Browser-Erweiterung einrichten](browser/README.md) · [Passwortcheck, Sicherungen, Import und Anhänge](docs/STATUS.md#lokaler-ausbau)

## Installieren

| System | Datei | So geht es |
| --- | --- | --- |
| Windows | [Setup](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Windows-Setup.exe) | Öffnen und installieren. Beim ersten Mal „Weitere Informationen“ und „Trotzdem ausführen“ wählen |
| macOS | [Apple-Chip](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-macOS-Apple.dmg) · [Intel](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-macOS-Intel.dmg) | Öffnen und die App auf „Programme“ ziehen. Beim ersten Mal unter Systemeinstellungen → Datenschutz & Sicherheit erlauben |
| Linux | [Ubuntu, Debian](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Linux.deb) · [Fedora](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Linux.rpm) | Doppelklicken und installieren. Ab Ubuntu 24.04 |

**Updates** meldet die App selbst. Ein Klick auf „Jetzt aktualisieren“ lädt die neue Version, prüft ihre Signatur und installiert sie.

Windows und macOS fragen beim ersten Mal nach, weil die Pakete dort nicht angemeldet sind. Die Prüfsummen stehen beim [Release](https://github.com/patimweb-labs/wyrmvault/releases/latest). Dafür fragt die App beim Start und alle sechs Stunden bei GitHub nach einer neuen Version. Das lässt sich in den Einstellungen abschalten. Sonst spricht sie nur mit deinem eigenen Server, falls du einen einträgst. Ohne ihn verlässt der Tresor dein Gerät nie.

**Echtheit prüfen.** Jedes Release ab dieser Version hat signierte Prüfsummen und einen Herkunftsnachweis. Er zeigt, dass GitHub die Datei aus dem öffentlichen Quelltext gebaut hat:

```bash
gh attestation verify WyrmVault-Linux.deb --repo patimweb-labs/wyrmvault
```

`SHA256SUMS.sig` ist die Ed25519-Unterschrift unter `SHA256SUMS`, unser öffentlicher Schlüssel ist `79d715adcb5e1c21a83e7eb38d9ff7fa452ef640e3af6c2553772e4fc7d19d0b`.

## So geht es

1. **Tresor anlegen:** Masterpasswort wählen. Die App sagt dir, ob es stark genug ist.
2. **Zweiten Faktor sichern:** Die Schlüsseldatei auf einen USB-Stick kopieren. Dein Gerät merkt sich, wo sie liegt, im Alltag tippst du nur das Passwort.
3. **Zugänge eintragen:** Das Passwort würfelt die App. Für Authenticator-Codes kopierst du ein Bildschirmfoto vom QR-Code der Seite.
4. **Benutzen:** Suchen, `Strg+C` kopiert das Passwort. Nach 20 Sekunden ist es aus der Zwischenablage verschwunden.

| Öffnen | Generator |
| --- | --- |
| ![Der gesperrte Tresor zeigt nur seinen Namen und ein Passwortfeld](docs/start.png) | ![Generator für Zeichen oder Wörter mit Angabe der Stärke](docs/generator.png) |

## Umziehen

Im bisherigen Programm exportieren, dann in der App unter **Tresor → Importieren** oder auf der Webseite unter **Konto → Aus einem anderen Programm importieren** die Datei wählen. Es gehen Bitwarden, 1Password, Proton Pass, Enpass und die CSV-Dateien von LastPass, Dashlane, NordPass, KeePassXC und den Browsern. Den Export ohne Verschlüsselung anlegen und danach löschen, darin steht alles offen lesbar.

## Mehrere Geräte, Browser und Familie

Ohne Server bleibt alles, wie es ist. Mit eigenem Server meldest du dich überall mit Benutzername und Masterpasswort an. Jedes Gerät hat weiter seine vollständige Datei und arbeitet auch ohne Netz.

1. **Server starten:** siehe [Eigener Server](#eigener-server).
2. **Einmal registrieren:** Adresse im Browser öffnen, Serverkennwort, Benutzername und Masterpasswort eintragen. Danach ist die Registrierung geschlossen.
3. **Andere einladen:** auf der Webseite „Konto und Personen“ → „Einladen“, Link verschicken. Die Person öffnet ihn, wählt ihr Masterpasswort und hat ihren eigenen Tresor.
4. **In der App:** „Anmelden“ mit derselben Adresse, demselben Namen und demselben Passwort. Hast du schon einen Tresor in der App, legst du dort unter „Tresor“ → „Konto anlegen“ das Konto dafür an.

**Gemeinsame Zugänge.** Mit „Teilen“ legst du einen Eintrag oder einen ganzen Ordner für mehrere Personen frei. Du verschickst einen Link, die andere Person nimmt an, und Änderungen kommen bei beiden an. Alles andere bleibt privat. Der Link gilt sieben Tage und nur einmal.

![Teilen im Browser: links der Link zum Verschicken, rechts die Einladung auf dem Telefon](docs/teilen.png)

Ändern zwei Geräte oder zwei Personen denselben Eintrag, bleiben beide Fassungen erhalten. **Gerät verloren?** Ändere das Masterpasswort. Wer die Datei auf dem Gerät öffnen will, braucht das alte. Bei Verdacht, dass es jemand kennt, „Abgleich beenden“, das Konto neu anlegen und wichtige Passwörter ändern.

![Der Tresor im Browser](docs/web.png)

## Sicher

- **Starke Verschlüsselung:** AES-256, der Schlüssel entsteht mit Argon2id. Jeder Rateversuch kostet 256 MiB Speicher und auf deinem Gerät etwa eine Sekunde.
- **Echter zweiter Faktor:** Die Schlüsseldatei ist Teil der Verschlüsselung. Wer nur dein Passwort und den Tresor hat, kommt nicht hinein.
- **Sperrt sich selbst:** nach fünf Minuten ohne Eingabe und sofort bei Bildschirmsperre, Ruhezustand und Benutzerwechsel. Freigegebener Arbeitsspeicher wird überschrieben, im Test des Kerns blieb keine Spur eines Passworts.
- **Kein Zuschauer:** Andere Programme dürfen den Speicher der App nicht lesen. Auf Windows und macOS bleibt das Fenster in Bildschirmaufnahmen unsichtbar.
- **Der Server liest nicht mit:** Dort liegt der Tresor ein zweites Mal verschlüsselt, und dein Masterpasswort bekommt er nie. Wer den Server stiehlt, kann nur raten, und jeder Versuch kostet viel Speicher und Rechenzeit. Deshalb lehnt WyrmVault schwache Masterpasswörter ab.
- **Verliert nichts:** Jede neue Fassung wird geschrieben, wieder geöffnet und verglichen, bevor sie die alte ersetzt. Die letzten 20 bleiben. Enthält ein fremder Tresor etwas, das beim Speichern verloren ginge, öffnet WyrmVault ihn nur zum Lesen.

**Browser oder App?** Die Webseite kommt bei jedem Besuch vom Server. Wer ihn übernimmt, könnte sie austauschen und beim nächsten Öffnen mitlesen. Das gilt für die Webseite jedes Passwortmanagers. Die App hat diese Schwäche nicht. Wer die Seite nicht braucht, schaltet sie mit `WYRMVAULT_WEBSEITE=0` ab.

Unknackbar ist kein Programm. Wovor WyrmVault nicht schützt, steht offen in der [Architektur](ARCHITEKTUR.md#wogegen-wyrmvault-nicht-schützt). Und wer Masterpasswort oder Schlüsseldatei verliert, kommt nicht mehr hinein, auch nicht mit unserer Hilfe.

![Schutz, zweiter Faktor, Sicherung und frühere Fassungen in einem Dialog](docs/tresor.png)

## Wie die anderen Wyrm-Apps

Zwölf Sprachen, vier Designs, Tray und Autostart wie bei [Wyrmchime](https://github.com/patimweb-labs/wyrmchime):

![WyrmVault in den Designs Königreich und Ödland](docs/designs.png)

## Eigener Server

Ein kleiner Container, ohne Datenbank. Davor gehört ein Proxy mit HTTPS.

```bash
cp .env.example .env    # WYRMVAULT_KENNWORT setzen: openssl rand -base64 18
docker compose up -d --build
```

Beispiel für nginx. Ohne die Größe lehnt nginx Tresore ab 1 MB ab:

```nginx
location / {
    proxy_pass http://127.0.0.1:8097;
    client_max_body_size 32m;
}
```

Das Serverkennwort brauchst du nur für das erste Konto. Es öffnet keinen Tresor. Registriere dich gleich nach dem Start.

**Sichern:** Das Volume `wyrmvault_daten` enthält alles, die letzten 30 Fassungen je Tresor eingeschlossen.

```bash
docker run --rm -v wyrmvault_daten:/daten:ro -v "$PWD":/ziel debian:trixie-slim tar czf /ziel/wyrmvault.tgz -C /daten .
```

Zum Zurückspielen den Server anhalten, das Archiv in ein leeres Volume entpacken (`tar xzpf`) und wieder starten. Auch nach einer alten Sicherung bekommt der Server beim nächsten Abgleich den neueren Stand von den Geräten.

## Selbst bauen

Rust 1.100 (wird über `rust-toolchain.toml` gewählt).

```bash
cargo build --release -p wyrmvault
cargo test --workspace --locked
```

## Was noch kommt

1. **Unabhängige Sicherheitsprüfung**, bevor echte Passwörter hinein sollen.

## Mehr

[Stand und Prüfungen](docs/STATUS.md) · [Technik und Sicherheitsgrenzen](ARCHITEKTUR.md)

Lizenz: GPL-3.0-only. Wortliste des Generators: [EFF](https://www.eff.org/dice), CC BY 3.0 US.
