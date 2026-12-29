<img src="docs/symbol.png" alt="" width="88" align="right">

# WyrmVault

Ein Passworttresor, der dir gehört: eine verschlüsselte Datei auf deinem Gerät, ohne Konto und ohne Cloud. Mit zweitem Faktor, Authenticator-Codes und Passwortgenerator. Die Datei ist im offenen KDBX-Format, KeePass und KeePassXC öffnen sie auch. Gebaut in Rust für Windows, macOS und Linux.

![Ein Eintrag mit Benutzername, Passwort, Authenticator-Code und früheren Passwörtern](docs/main.png)

> **In Arbeit, noch nicht für echte Passwörter.** Die App läuft auf Linux und ist gegen KeePassXC geprüft. Es fehlen fertige Downloads, Tests auf Windows und macOS und eine unabhängige Sicherheitsprüfung. Was geprüft ist, steht in [docs/STATUS.md](docs/STATUS.md).

[Chrome-Erweiterung einrichten](browser/README.md) · [Passwortcheck, Sicherungen, CSV-Import und Anhänge](docs/STATUS.md#lokaler-ausbau)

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

1. **Fertige Downloads** für Windows, macOS und Linux.
2. **Mehrere Geräte** über einen eigenen Server, der den Tresor nie lesen kann, und Öffnen mit einer Authenticator-App.
3. **Unabhängige Sicherheitsprüfung** vor der ersten Freigabe.

## Mehr

[Stand und Prüfungen](docs/STATUS.md) · [Technik und Sicherheitsgrenzen](ARCHITEKTUR.md)

Lizenz: GPL-3.0-only. Wortliste des Generators: [EFF](https://www.eff.org/dice), CC BY 3.0 US.
