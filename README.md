<img src="docs/symbol.png" alt="" width="88" align="right">

# WyrmVault

Ein Passworttresor, der dir gehört: eine verschlüsselte Datei auf deinem Gerät, ohne Konto und ohne Cloud. Mit zweitem Faktor, Authenticator-Codes und Passwortgenerator. Die Datei ist im offenen KDBX-Format, KeePass und KeePassXC öffnen sie auch. Gebaut in Rust für Windows, macOS und Linux.

![Ein Eintrag mit Benutzername, Passwort, Authenticator-Code und früheren Passwörtern](docs/main.png)

> **Frühe Version, noch nicht für echte Passwörter.** Die App läuft auf Linux und ist gegen KeePassXC geprüft. Es fehlen Tests auf Windows und macOS und eine unabhängige Sicherheitsprüfung. Was geprüft ist, steht in [docs/STATUS.md](docs/STATUS.md).

[Chrome-Erweiterung einrichten](browser/README.md) · [Passwortcheck, Sicherungen, CSV-Import und Anhänge](docs/STATUS.md#lokaler-ausbau)

## Installieren

| System | Datei | So geht es |
| --- | --- | --- |
| Windows | [Setup](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Windows-Setup.exe) | Öffnen und installieren. Beim ersten Mal „Weitere Informationen“ und „Trotzdem ausführen“ wählen |
| macOS | [Apple-Chip](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-macOS-Apple.dmg) · [Intel](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-macOS-Intel.dmg) | Öffnen und die App auf „Programme“ ziehen. Beim ersten Mal unter Systemeinstellungen → Datenschutz & Sicherheit erlauben |
| Linux | [Ubuntu, Debian](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Linux.deb) · [Fedora](https://github.com/patimweb-labs/wyrmvault/releases/latest/download/WyrmVault-Linux.rpm) | Doppelklicken und installieren. Ab Ubuntu 24.04 |

**Updates** meldet die App selbst. Ein Klick auf „Jetzt aktualisieren“ lädt die neue Version, prüft ihre Signatur und installiert sie.

Windows und macOS fragen beim ersten Mal nach, weil die Pakete dort nicht angemeldet sind. Die Prüfsummen stehen beim [Release](https://github.com/patimweb-labs/wyrmvault/releases/latest). Mit dem Netz spricht die App nur dafür: Sie fragt beim Start und alle sechs Stunden bei GitHub nach einer neuen Version. Das lässt sich in den Einstellungen abschalten. Der Tresor verlässt dein Gerät nie.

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

## Sicher

- **Starke Verschlüsselung:** AES-256, der Schlüssel entsteht mit Argon2id. Jeder Rateversuch kostet 256 MiB Speicher und auf deinem Gerät etwa eine Sekunde.
- **Echter zweiter Faktor:** Die Schlüsseldatei ist Teil der Verschlüsselung. Wer nur dein Passwort und den Tresor hat, kommt nicht hinein.
- **Sperrt sich selbst:** nach fünf Minuten ohne Eingabe und sofort bei Bildschirmsperre, Ruhezustand und Benutzerwechsel. Freigegebener Arbeitsspeicher wird überschrieben, im Test des Kerns blieb keine Spur eines Passworts.
- **Kein Zuschauer:** Andere Programme dürfen den Speicher der App nicht lesen. Auf Windows und macOS bleibt das Fenster in Bildschirmaufnahmen unsichtbar.
- **Verliert nichts:** Jede neue Fassung wird geschrieben, wieder geöffnet und verglichen, bevor sie die alte ersetzt. Die letzten 20 bleiben. Enthält ein fremder Tresor etwas, das beim Speichern verloren ginge, öffnet WyrmVault ihn nur zum Lesen.

Unknackbar ist kein Programm. Wovor WyrmVault nicht schützt, steht offen in der [Architektur](ARCHITEKTUR.md#wogegen-wyrmvault-nicht-schützt). Und wer Masterpasswort oder Schlüsseldatei verliert, kommt nicht mehr hinein, auch nicht mit unserer Hilfe.

![Schutz, zweiter Faktor, Sicherung und frühere Fassungen in einem Dialog](docs/tresor.png)

## Wie die anderen Wyrm-Apps

Zwölf Sprachen, vier Designs, Tray und Autostart wie bei [Wyrmchime](https://github.com/patimweb-labs/wyrmchime):

![WyrmVault in den Designs Königreich und Ödland](docs/designs.png)

## Selbst bauen

Rust 1.100 (wird über `rust-toolchain.toml` gewählt).

```bash
cargo build --release -p wyrmvault
cargo test --workspace --locked
```

## Was noch kommt

1. **Mehrere Geräte** über einen eigenen Server, der den Tresor nie lesen kann, und Öffnen mit einer Authenticator-App.
2. **Unabhängige Sicherheitsprüfung**, bevor echte Passwörter hinein sollen.

## Mehr

[Stand und Prüfungen](docs/STATUS.md) · [Technik und Sicherheitsgrenzen](ARCHITEKTUR.md)

Lizenz: GPL-3.0-only. Wortliste des Generators: [EFF](https://www.eff.org/dice), CC BY 3.0 US.
