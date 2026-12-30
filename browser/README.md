# WyrmVault im Browser

Die Erweiterung füllt Logins aus, legt neue mit starkem Passwort an und speichert Passkeys. Sie meldet sich mit Name und Masterpasswort an deinem Server an. Die App braucht es dafür nicht, deshalb geht sie auch in Browsern aus Flatpak und Snap.

## Einrichten (Chrome, Edge, Brave, Chromium)

1. `WyrmVault-Browser-chrome.zip` vom [Release](https://github.com/patimweb-labs/wyrmvault/releases/latest) laden und an einen Ort entpacken, an dem der Ordner bleiben kann. Aus dem Quelltext entsteht er mit `python3 browser/package.py` unter `dist/`.
2. `chrome://extensions` öffnen, rechts oben den Entwicklermodus einschalten, **Entpackte Erweiterung laden** und den Ordner wählen.
3. Es öffnet sich ein Tab: Adresse des Servers, Benutzername und Masterpasswort eingeben. Der Browser fragt einmal, ob WyrmVault auf allen Webseiten arbeiten darf.
4. Auf einer Anmeldeseite das Symbol anklicken oder Alt+Umschalt+V drücken.

In den Stores der Browser ist sie noch nicht, daher der Umweg über den Entwicklermodus. Updates kommen so nicht von selbst.

Gesperrt wird nach 15 Minuten ohne Benutzung, mit der Bildschirmsperre, beim Beenden des Browsers und mit dem Schloss. Das Masterpasswort wird nie gespeichert.

## Ohne Server, mit der App

1. In der App unter **Einstellungen → Browser** auf **Mit Browsern verbinden** klicken.
2. Im Fenster der Erweiterung **Ohne Server: WyrmVault-App fragen** wählen. Für jede Anfrage öffnet die App ein eigenes Fenster, darin entsperrst du den Tresor und gibst einen Eintrag frei. Es läuft nach 90 Sekunden ab, Esc bricht ab.

In Browsern aus Flatpak oder Snap geht dieser Weg nicht, weil sie keine Programme starten dürfen. In Firefox ab 140 geht bisher nur dieser Weg, praktisch geprüft ist er dort noch nicht.

## Passkeys

Will eine Seite nach einem Klick einen Passkey anlegen oder benutzen, fragt WyrmVault in einem eigenen Fenster. Mit „Nicht mit WyrmVault“ übernimmt der Browser wie gewohnt. Abschalten lässt sich das im Fenster der Erweiterung.

- Schlüssel und Signaturen entstehen in WyrmVault, die Seite bekommt nur das Ergebnis. Welche Seite fragt, meldet der Browser und nicht die Seite. Ein Passkey gilt nur für seine Domain, nie für ganze Endungen wie `co.uk`.
- Gespeichert wird im Format von KeePassXC (`KPEX_PASSKEY_…`) in einem neuen oder vorhandenen Eintrag. Damit werden Passkeys abgeglichen und mit Ordnern geteilt.
- Nur ES256 (P-256). Nicht unterstützt: Vorschläge im Eingabefeld, eingebettete Seiten, Sicherheitsschlüssel am USB-Anschluss. Dafür bleibt der Browser zuständig.

## Grenzen

- Vorgeschlagen werden Einträge derselben Domain, auch von Unterseiten wie `login.` und `www.`. Bei gemeinsam genutzten Endungen wie `github.io` zählt jede Adresse für sich. Ausgefüllt wird nur nach deinem Klick, nur auf HTTPS und nur im Hauptdokument. Abgeschickt wird nie.
- Die Seite kann lesen, was ausgefüllt wurde. Achte auf die Adresse oben im Fenster.
- Der offene Tresor liegt im Speicher des Browsers, getrennt von allen Seiten. Wer den Browser oder das Benutzerkonto übernommen hat, kommt trotzdem heran.
- Sie bietet nicht von selbst an, ein eingetipptes Passwort zu speichern.

## Tests

- `node --test browser/worker.test.cjs`: Regeln für Formulare auf dem Weg über die App.
- `node browser/server.test.cjs ORDNER SERVER KENNWORT ZERTIFIKATE [BILDER]`: echtes Chromium auf eigenem Bildschirm (Xvfb, 1000x860) an einem frischen Testserver. Braucht `xdotool`, `import`, ein selbst signiertes Zertifikat (`k.pem`, `c.pem`) und die Pfade in `CHROMIUM` und `PLAYWRIGHT`. `ALLOW=[605,271]` klickt die Nachfrage des Browsers an.
