# WyrmVault für den Browser

Testversion für Loginformulare und Passkeys. Verwende einen Testtresor. Für jede Anfrage öffnet der Browser ein eigenes WyrmVault-Fenster. Darin entsperrst du die Datei mit dem Masterpasswort und gibst einen einzelnen Eintrag frei. Auch bei einer bereits offenen Desktop-App ist eine neue Freigabe nötig.

## Chrome einrichten

1. Im Projektordner mit `cargo build --locked --workspace` bauen. Den Pfad zur ausführbaren Datei ermittelst du mit `cargo build --locked -p wyrmvault --message-format=json` im Feld `executable`. Starte die App und öffne einmal deinen Testtresor.
2. In der App unter **Einstellungen → Browser** auf **Mit Browsern verbinden** klicken. Das gilt für alle gefundenen Browser (Chrome, Chromium, Edge, Brave, Firefox) und muss wiederholt werden, wenn die App an einen anderen Ort kommt. Ohne Fenster geht es mit `python3 browser/register.py chrome --app /absoluter/Pfad/zu/wyrmvault`.
3. Unter `chrome://extensions` den Entwicklermodus aktivieren, „Entpackte Erweiterung laden“ wählen und den Ordner **browser/chrome** auswählen. Die ID muss `jciniokbphmjgglbogfmnmdldajhjekn` sein. „key“ im Manifest ist ein öffentlicher Schlüssel zur Stabilisierung dieser lokalen ID.
4. Eine HTTPS-Anmeldeseite öffnen, das Symbol anklicken oder Alt+Umschalt+V drücken und „Login auswählen“ anklicken. Die Adresse im nativen Fenster prüfen. Nach dem Entsperren „Ausfüllen“ beim gewünschten Zugang wählen. Abbrechen geht mit Esc. Das Fenster läuft nach 90 Sekunden ab.
5. „?“ meldet ein ungeeignetes Formular. Bei „!“ den Tab und die Registrierung prüfen. Browser aus Flatpak oder Snap dürfen die App nicht starten, dort funktioniert die Erweiterung nicht.

Zum Entfernen die Erweiterung im Browser löschen und `python3 browser/register.py chrome --remove` für den gewählten Browser ausführen. Die Tresore bleiben erhalten.

## Passkeys

Im Fenster der Erweiterung den Haken bei „Passkeys“ setzen. Der Browser fragt dann, ob sie auf allen HTTPS-Seiten laufen darf. Danach öffnet WyrmVault sein Fenster, sobald eine Seite nach einem Klick einen Passkey anlegen oder benutzen will. Bei Abbruch fragt der Browser selbst wie gewohnt.

- Schlüssel und Signaturen entstehen in der App. Der Browser bekommt nur das Ergebnis. Welche Seite fragt, meldet der Browser und nicht die Seite. Ein Passkey gilt nur für seine Domain, nie für ganze Endungen wie `co.uk`.
- Gespeichert wird im Format von KeePassXC (`KPEX_PASSKEY_…`) in einem neuen oder vorhandenen Eintrag. Damit werden Passkeys abgeglichen und mit Ordnern geteilt.
- Nur ES256 (P-256). Nicht unterstützt: Vorschläge im Eingabefeld, eingebettete Seiten, Sicherheitsschlüssel am USB-Anschluss. Dafür bleibt der Browser zuständig.

## Firefox und Pakete

`python3 browser/package.py` erzeugt zwei ZIPs unter `dist/`. Für Firefox ab Version 140 mit `firefox` registrieren und das Firefox-ZIP über `about:debugging` temporär laden. Firefox und die Registrierungen auf macOS und Windows sind noch nicht praktisch geprüft. Beide Pakete sind unsignierte Entwicklungsstände.

## Grenzen und Tests

- Die Freigabe gilt für dieselbe HTTPS-Origin einschließlich Port. Pfade innerhalb der Origin werden bei der Eintragssuche gleich behandelt. Die Seite erhält die ausgefüllten Werte und kann sie auslesen. Prüfe deshalb immer die Adresse.
- Nur das Hauptdokument mit genau einem geeigneten Passwortfeld wird unterstützt. Keine automatische Übermittlung, Erfassung, Zwischenablage oder Speicherung im Browser durch WyrmVault. Keine separaten Benutzernamenschritte oder eingebetteten Anmeldeformulare.
- Die Erweiterung nutzt [activeTab](https://developer.chrome.com/docs/extensions/develop/concepts/activeTab), [Scripting](https://developer.chrome.com/docs/extensions/reference/api/scripting) und Native Messaging für [Chrome](https://developer.chrome.com/docs/extensions/develop/concepts/native-messaging) und [Firefox](https://developer.mozilla.org/en-US/docs/Mozilla/Add-ons/WebExtensions/Native_messaging). Sie benötigt keinen lokalen Netzwerkdienst.
- `node browser/worker.test.cjs` prüft die Formularregeln mit simulierten Seiten. Für einen Systemtest ein separates Browserprofil verwenden, eine Testseite unter HTTPS und einen passenden synthetischen Eintrag anlegen. Erfolgreiches Ausfüllen sowie Abbruch nach Tab- und Seitenwechsel prüfen. Bei einem eigenen Chrome-Profilverzeichnis gehört die Hostdatei unter Linux in dessen Unterordner NativeMessagingHosts.
