# Stand · 29.12.2026, Version 0.2.0

Alles mit erfundenen Daten auf einem Linux-Rechner geprüft (Fedora 45, Rust 1.100). Referenz ist KeePassXC 2.8.0 in einem Container ohne Netz.

| Etappe | Stand |
| --- | --- |
| V0 Format | fertig |
| V1 Offline-Tresor | fertig |
| V2 Vertraulichkeit | Linux geprüft, Windows und macOS offen |
| V3 Wiederherstellung | fertig, frisches Gerät offen |
| V4 Sync | nicht begonnen |
| V5 Freigabe | unabhängige Prüfung offen |

## Pakete und Updates in 0.2.0

- Setup, DMG, DEB und RPM. Die Updateliste und die Prüfsummen sind mit Ed25519 signiert, dazu kommt ein Herkunftsnachweis von GitHub.
- Die Suche nach Updates ist die einzige Netzverbindung der App: eine Anfrage an GitHub, ohne Angaben zum Tresor, abschaltbar. Hinweise auf Updates erscheinen nur bei gesperrtem Tresor, damit ein Neustart nichts unterbricht.
- Am Format und an der Verschlüsselung hat sich nichts geändert. KDBX 4.1 nutzt AES-256 und Argon2id ohne Schlüsseltausch, ein Quantencomputer hilft dagegen nach heutigem Stand nicht entscheidend.

## Prüfen

```bash
cargo fmt --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace
# Referenzclient, {} ist der Ordner mit den Dateien
WYRMVAULT_REFERENZ='podman run --rm -i --network none -v {}:{}:Z kpxc:pruefung keepassxc-cli' \
  cargo test -p wyrmvault-core --test tresor keepassxc -- --ignored
# Ordner auf einem Laufwerk mit 60 kB
WYRMVAULT_VOLL=/pfad cargo test -p wyrmvault-core --test tresor a_full_disk -- --ignored
cargo test -p wyrmvault-core --test tresor -- --ignored --exact locking_clears_the_memory --nocapture
cargo test --release -p wyrmvault-core --test tresor measured -- --ignored --nocapture
```

## V0 · Format

Gewählt: `keepass` 0.18.14. Begründete Einzelwahl: Rust, MIT-Lizenz, schreibt KDBX 4.1. Ein Vergleich mit weiteren Bibliotheken fand nicht statt. Schwächen, um die WyrmVault herum baut: Grenzen für Speicher und Rechenzeit fehlen, die Vorgabe für neue Tresore ist unbrauchbar langsam (1 GiB, 50 Runden), Codes ohne Angabe der Stellen hätten acht statt sechs.

- Tresor aus KeePassXC mit Feldern, geschützten Feldern, Historie, Anhang, eigenem Symbol, Auto-Type, Zusatzdaten und gelöschten Objekten: gelesen, gespeichert, von KeePassXC wieder ausgegeben. UUIDs, Gruppen, Schlagworte, alle Felder und die Historie gleich, der Anhang Byte für Byte.
- Danach geändert: Der alte Stand steht in der Historie, KeePassXC zeigt das neue Passwort.
- Gegenrichtung: Tresor aus WyrmVault mit Schlüsseldatei in KeePassXC geöffnet, dort ergänzt, hier wieder gelesen. Beide zeigen denselben Authenticator-Code.
- Die Verlustprüfung meldet erfundene unbekannte Elemente, geänderte Reihenfolgen der Historie und fehlenden Schutz.

## V1 · Offline-Tresor

- Falsches Passwort, falsche oder fehlende Schlüsseldatei, Text statt Tresor, abgeschnittene Dateien und rund 60 Dateien mit je einem gekippten Bit: alle abgelehnt.
- Volle Platte: Fehlermeldung, Original unverändert, keine Reste.
- 25-mal während des Speicherns hart beendet: jedes Mal ein vollständiger Tresor, kein bestätigter Eintrag fehlt.
- Zwölf gleichzeitige Speicherungen aus Threads, fremde Änderung der Datei, Verknüpfung als Pfad: geprüft.
- Dateien, die 1 TiB Speicher verlangen, werden in unter 0,2 s abgelehnt, ohne zu rechnen.

## V2 · Vertraulichkeit

- Treffer im beschreibbaren Speicher nach dem Sperren: Masterpasswort 0, Passwort 0, Notiz 0. Vorher blieben 26 Kopien der Notiz, bis der Speicherverwalter alles Freigegebene überschrieb. Gemessen am Kern, nicht am Fenster.
- Laufende App: `mem`, `maps` und `environ` in `/proc` sind für andere Programme desselben Benutzers gesperrt.
- Leerlauf bei Grenze 1 min: nach 63 s gesperrt. Signal der Bildschirmsperre auf einem Testbus: nach 0,6 s gesperrt, der angefangene Eintrag war danach gespeichert.
- Zwischenablage nach 10 s leer, ein inzwischen kopierter fremder Text blieb.
- Dateien neben dem Tresor enthalten weder Marken noch lesbare Namen, Rechte 0600.
- **Nicht geprüft:** echter Ruhezustand und Benutzerwechsel, Windows und macOS insgesamt, das Ausblenden in Bildschirmaufnahmen, Wayland-Zwischenablage, Verlaufsprogramme.

## V3 · Wiederherstellung

- Frühere Fassungen öffnen mit ihrem damaligen Masterpasswort, lassen sich prüfen, unter neuem Namen wiederherstellen und löschen. Höchstens 20.
- Kopie des Tresors und der Schlüsseldatei an einen zweiten Ort.

## Zweiter Faktor in der App

Mit nachgebautem Dateidialog auf einem Testbus: eingerichtet, gesperrt, ohne Datei nicht zu öffnen („Steckt der Stick?“), mit Datei wieder offen. QR-Code aus der Zwischenablage gelesen. Codes entsprechen den Testwerten aus RFC 6238 (SHA-1, SHA-256, SHA-512).

## Messwerte

Argon2id, Release, dieser Rechner: 64 MiB × 10 Runden 0,07 s · 256 MiB × 3 Runden 0,13 s · 1 GiB × 2 Runden 0,40 s. Neue Tresore bekommen 256 MiB und so viele Runden, wie in eine Sekunde passen, mindestens vier. Auf langsameren Geräten dauert das Öffnen desselben Tresors entsprechend länger.

## Offen

- Windows übersetzt, lief aber noch nie. macOS läuft erst in der Prüfung auf GitHub.
- Entpacken nach dem Entschlüsseln ist nicht begrenzt. Dazu müsste der Angreifer den Schlüssel des Tresors kennen.
- Ist beim Sperren die Platte voll und schlug das Speichern schon vorher fehl, geht die letzte Änderung verloren. Die App meldet das.
- YubiKey als zweiter Faktor: möglich, braucht ein Gerät zum Testen.
- Anzeige, wann zuletzt eine Sicherung gemacht wurde.
- Unabhängige Sicherheitsprüfung, Apple- und Microsoft-Signatur.

## Lokaler Ausbau

- Der Passwortcheck bewertet Stärke und Wiederverwendung lokal. Der Jahreshinweis bezieht sich auf den letzten Änderungszeitpunkt des gesamten Eintrags. Die Liste enthält nur auffällige Einträge.
- Der Tresorwechsel sperrt die aktuelle Datei. Bis zu 20 zuletzt geöffnete Pfade werden im lokalen Profil geführt. Die Sicherungserinnerung berücksichtigt nur Kopien, die in dieser App auf diesem Gerät erstellt wurden. Die Prüfung versucht, die gewählte KDBX-Datei mit den aktuellen Schlüsseln zu öffnen.
- Bei Fehlern während des Sperrens versucht die App eine verschlüsselte Rettungskopie neben dem Tresor und danach im Profil unter `recovery/`. Ohne beschreibbaren Speicherplatz können Änderungen verloren gehen.
- UTF-8-CSV mit Komma, Kopfzeile und maximal 5.000 Datensätzen bzw. 4 MiB. Getestet mit synthetischen Bitwarden- und 1Password-Spalten. Titel, Benutzername, Passwort, URL, Notiz, Favorit und kompatible TOTP-Angaben werden je nach vorhandenen Spalten übernommen. Zusatzfelder, Ordner, Karten und Anhänge werden nicht migriert. Der Import erstellt nach Bestätigung eine neue Gruppe CSV, auch bei erneutem Import. Die unverschlüsselte Quelldatei bleibt bestehen.
- Anhänge bis 8 MiB je neuer Datei. Der Export schreibt eine unverschlüsselte Datei an einen selbst gewählten Ort und überschreibt keine vorhandene Datei.
- [Browser-Einrichtung](../browser/README.md). Linux mit Chrome for Testing, separatem Profil, Xvfb und synthetischer HTTPS-Seite bis einschließlich Formularausfüllung geprüft. Firefox, Windows und macOS sowie externe Sicherheitsprüfung stehen aus.
