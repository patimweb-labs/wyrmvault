# WyrmVault · Architektur und Sicherheitsgrenzen

## Lokaler Tresor zuerst

Rust-Workspace mit desktop (eframe), vault (Formatadapter und gesperrter Zustand), platform (Sperrereignisse, Zwischenablage, Schlüsselablage), sync und optionalem server. Der Server benötigt keine Bibliothek zum Entsperren des Tresors. Lokale Nutzung muss auch bei komplett abgeschaltetem Netzwerk funktionieren.

**Formatentscheidung** [KDBX 4.1](https://keepass.info/help/kb/kdbx.html) mit gepflegter, interoperabler Bibliothek. Für neue Datenbanken Argon2id und eine vom Format und den Referenzclients unterstützte etablierte Verschlüsselungsoption verwenden. Bibliotheksversion, Pflegezustand, Sicherheitsmeldungen, Schreibunterstützung und Lizenz vor Auswahl dokumentieren. Keine eigene Implementierung der Kryptografie. Wenn verlustfreies Schreiben nicht nachgewiesen ist, nur Lesemodus ausliefern.

- Neue KDF-Einstellungen auf den Zielgeräten messen, insbesondere auf dem langsamsten unterstützten Gerät. Aktuelle Empfehlungen der gewählten Bibliothek berücksichtigen. Eingehende Dateien vor aufwendiger Verarbeitung auf Größe, Ressourcenbedarf, Dekompression und Struktur begrenzen. Niemals still auf schwächere Einstellungen wechseln.
- Fremde Tresore nur bearbeiten, wenn Gruppen, UUIDs, Historie, Anhänge, benutzerdefinierte Felder und Metadaten nachweislich erhalten bleiben. Sonst schreibgeschützt öffnen und Grund nennen. Keine externen Aktionen aus Einträgen starten. Im Pilot keine Klartextimporte oder -exporte.
- Generator verwendet eine gepflegte Bibliothek mit Zufall aus dem Betriebssystem. Masterpasswort oder abgeleitete Schlüssel niemals an den Server übertragen. Masterpasswort nicht als Serverpasswort verwenden. Keine Speicherung im Klartext, keine Wiederherstellung durch den Betreiber. Eine Sicherung hilft bei Dateiverlust, ein vergessenes Masterpasswort bleibt ein Risiko.
- Speichern unter exklusiver Dateisperre, Ausgangsversion erneut prüfen, verschlüsselte temporäre Datei mit restriktiven Rechten schreiben, synchronisieren, erneut öffnen und erst dann atomar ersetzen. Bei Fehler Original behalten. Vor Migration oder Ersetzen verschlüsselte Vorgängerversion aufbewahren. Gleichzeitige externe Änderung löst Konflikt aus.

## Gesperrt und entsperrt

Start im Zustand Gesperrt. Nach fünf Minuten Inaktivität als Vorgabe, bei Systemsperre, Benutzerwechsel, Standby oder manuell sperren. Beim Aufwachen vor dem ersten sichtbaren Frame prüfen. Entschlüsselte Daten einschließlich Suchindex und UI-Zustand verwerfen. Geheimnisse möglichst kurz halten und unterstützte Speicherbereiche gezielt löschen. Keine Garantie gegen kompromittierte Endgeräte, Speicherabbilder oder fremde Zwischenablageprogramme.

Kopieren nur auf Aktion. Nach 20 Sekunden und beim Sperren nur den eigenen unveränderten Inhalt entfernen, soweit die Plattform eine sichere Zuordnung ermöglicht. Verlauf und Cloud-Zwischenablage können Kopien behalten. Grenzen je Plattform anzeigen. Keine Geheimnisse in URLs, Logs, Panic-Berichten, Benachrichtigungen oder Telemetrie. Server-Anmeldetokens ausschließlich über die Systemschlüsselablage oder nur für die Sitzung halten.

## Optionaler Abgleich

Die Datei auf dem Gerät bleibt die Grundlage. Der Server bewahrt nur verschlüsselte Fassungen auf und vergleicht, ob jemand schneller war. Jede Person hat einen eigenen Tresor, dazu kommen geteilte Ordner.

**Konto.** Aus Name und Masterpasswort entsteht mit Argon2id (128 MiB, 4 Runden) ein Schlüssel, daraus mit HKDF-SHA256 ein Anmeldewert und ein Hüllschlüssel. Der Server kennt den Hash des Anmeldewerts und das Geheimnis des Tresors, verpackt mit dem Hüllschlüssel. Masterpasswort und Hüllschlüssel verlassen das Gerät nie. Das Salz hängt vom Namen ab, damit die Anmeldung keine zweite Anfrage braucht. Wer die Daten des Servers stiehlt, kann damit am Masterpasswort raten. Eine Schlüsseldatei schützt den Inhalt auch dann.

**Personen.** Das erste Konto braucht das Serverkennwort und verwaltet den Server. Danach geht es nur mit Einladung, einmal gültig, sieben Tage. Je Name sind zehn falsche Versuche in der Minute erlaubt, zusammen hundert. Verwalter sehen Namen und Daten der Konten, nie den Inhalt. Ein neues Masterpasswort erreicht Konto und Tresor in einem Schritt.

**Geheimnis des Tresors.** 32 Byte Zufall, als Adresse `https://server/#1.…` mit Prüfsumme geschrieben. Daraus entstehen mit HKDF-SHA256 drei getrennte Werte: die Kennung des Tresors, das Zugangswort und der Schlüssel der zweiten Hülle (XChaCha20-Poly1305). Der Server kennt nur die Kennung und den Hash des Zugangsworts. Den Teil hinter `#` schicken Browser nicht mit. Der Code liegt verschlüsselt im Tresor selbst.

**Hülle.** Sie bindet Kennung und Versionsnummer ein und füllt auf 16 KiB auf. Ein gefälschter, vertauschter oder umnummerierter Stand fällt auf. Der Betreiber sieht ungefähre Größe, Zeitpunkte und IP-Adressen.

**Ablauf.** `GET`, `PUT` und `DELETE` auf `/v1/tresor/{id}`. Schreiben geht nur mit `If-Match` auf die letzte bekannte Fassung, sonst kommt 412 und die App führt zuerst zusammen. Das Anlegen braucht zusätzlich das Serverkennwort. Fremder Zugang und unbekannter Tresor sehen gleich aus (404).

**Zusammenführen.** Nur auf dem Gerät, bei offenem Tresor, gegen den letzten gemeinsamen Stand und nicht nach der Uhr. Nur eine Seite geändert: Diese gilt. Beide geändert: Die zweite Fassung wird ein eigener Eintrag „(andere Fassung)“. Änderung gegen Löschung: Die Änderung bleibt. Geht die Prüfung danach nicht auf, bleibt der eigene Stand als Datei daneben liegen.

**Reihenfolge.** Erst wird lokal gespeichert, dann gesendet. Der gemeinsame Stand wird erst vermerkt, wenn er hier auf der Platte ist. Liefert der Server etwas Älteres als bekannt, gewinnt nichts still: Die App bringt den neueren Stand zurück. Ein neues Gerät kann das Alter nicht erkennen.

**Neues Masterpasswort oder neue Schlüsseldatei.** Andere Geräte fragen einmal danach. Frühere Fassungen auf dem Server öffnen noch mit dem alten, bis sie verdrängt sind. Bei Verdacht „Abgleich beenden“ und neu verbinden.

**Geteilte Ordner.** Jeder ist ein kleiner Tresor mit eigenem Geheimnis auf dem Server. Im Tresor jeder Person liegt der Ordner vollständig, auch ohne Netz und für andere KeePass-Programme. An jedem Eintrag steht eine Prüfsumme des letzten gemeinsamen Stands. Daran erkennt die App, wer etwas geändert hat. Haben es beide, bleiben beide Fassungen. Was eine Person herausnimmt, liegt bei den anderen im Papierkorb. Favoriten und Notizen fremder Programme bleiben privat, frühere Fassungen reisen ohne ihre Anhänge.

**Einladung zum Ordner.** `https://server/#t.…` enthält 32 Byte Zufall. Der Server bewahrt dafür höchstens sieben Tage ein versiegeltes Päckchen mit dem Geheimnis des Ordners auf und löscht es beim Annehmen. Es gibt keine öffentlichen Schlüssel, die er austauschen könnte. Wer den Link vorher abfängt, kann ihn einlösen, die eigentliche Person merkt es, weil er dann nicht mehr gilt.

**Passkeys.** Die Erweiterung ersetzt `navigator.credentials.create` und `get` und reicht die Anfrage an ihr eigenes Fenster oder, ohne Server, per Native Messaging an die App. Die Herkunft kommt aus `sender.url` des Browsers. WyrmVault prüft sie gegen die Liste öffentlicher Endungen, setzt `clientDataJSON` und `authenticatorData` selbst zusammen und signiert mit P-256. Das Skript in der Seite sieht nie einen privaten Schlüssel. Ein neuer Passkey geht erst an die Seite, wenn er auf dem Server liegt.

**Erweiterung.** Derselbe Kern und Worker wie auf der Webseite, aber fest im Paket: Ein übernommener Server kann ihn nicht austauschen. Der offene Tresor liegt in einem unsichtbaren Dokument der Erweiterung, das nur Nachrichten ihrer eigenen Seiten annimmt. Sperren schließt dieses Dokument.

**Webseite.** Derselbe Kern als WebAssembly in einem eigenen Worker, ohne fremde Quellen, mit strenger Inhaltsrichtlinie. Im Browser bleibt auf Wunsch nur der Benutzername. Wer den Server übernimmt, kann die Seite selbst austauschen.

**Anders als geplant:** kein OIDC und keine SQLite. Eine Datei je Fassung ersetzt die Datenbank. Geräte sind nicht einzeln angemeldet und lassen sich deshalb nur alle zusammen aussperren.

Weitere Referenz für das Schutzmodell ist die [KeePass-Sicherheitsdokumentation](https://keepass.info/help/base/security.html).

## Was die Umsetzung anders macht

- **Bibliothek:** `keepass` 0.18 (Rust, MIT). Sie schreibt nur KDBX 4.1 und nennt das selbst erprobend. Deshalb vergleicht WyrmVault beim Öffnen den gesamten Inhalt der Datei mit dem, was nach dem Speichern darin stünde, und öffnet bei jedem Unterschied nur lesend. KDBX 4.0 wird beim Speichern zu 4.1, ältere Formate bleiben lesbar, aber schreibgeschützt.
- **Zweiter Faktor:** eine Schlüsseldatei im Format von KeePass 2 mit 32 Byte Zufall. Sie geht in die Schlüsselableitung ein, anders als ein abgefragter Code, den ein Angreifer mit der Datei einfach übergehen würde. Das Abschalten verlangt das Masterpasswort.
- **Authenticator-Codes** (RFC 6238) für andere Konten sind entgegen dem ersten Plan enthalten, im selben Feld wie bei KeePassXC. Passwort und Code liegen dann im selben Tresor. Wer beides trennen will, nimmt für die wichtigsten Konten ein anderes Gerät.
- **Speicher:** Ein eigener Speicherverwalter überschreibt alles, was irgendein Teil des Programms freigibt. Auf Linux und macOS verbietet der Prozess das Auslesen durch andere Programme desselben Benutzers und Speicherabbilder. Dateidialoge laufen deshalb in einem eigenen Prozess ohne Zugriff auf den Tresor.
- **Sperren** hängt nicht am Fenster: Ein eigener Thread nimmt den Tresor weg, auch wenn hinter dem Sperrbildschirm nichts mehr gezeichnet wird.
- **Masterpasswort öffnen per Authenticator-App** gibt es nicht. Es wäre nur sinnvoll, wenn der Server einen Teil des Schlüssels zurückhält, und dann ginge ohne ihn nichts.

## Wogegen WyrmVault nicht schützt

- Schadprogramme mit Rechten des Systems, und auf Linux unter X11 auch jedes andere Programm: Es kann Tastatur und Bildschirm mitlesen.
- Ein erratbares oder anderswo benutztes Masterpasswort ohne zweiten Faktor.
- Auslagerungsdatei und Ruhezustand auf Platten ohne Verschlüsselung.
- Kopien in Verlauf oder Cloud der Zwischenablage, wenn ein fremdes Programm die Bitte um Ausschluss übergeht.
- Einen übernommenen Server, wenn der Tresor im Browser geöffnet wird.
- Einen gestohlenen Server zusammen mit einem erratbaren Masterpasswort.
- Personen, denen du einen Ordner geteilt hast: Sie können den Inhalt kopieren, ändern und das Teilen für alle beenden. Auch ein gelöschtes Konto behält den Zugang zu geteilten Ordnern. Willst du jemanden ausschließen, beende das Teilen für alle, teile neu und ändere die Passwörter darin.
- Frühere Fassungen und Sicherungen, die noch mit einem alten, bekannten Schlüssel öffnen.
