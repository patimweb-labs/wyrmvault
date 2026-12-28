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

Ein Benutzer mit mehreren Geräten pro Tresor. Eigener Server über HTTPS mit TLS 1.3 auf TCP 443, authentifizierte Geräte über OIDC mit PKCE und MFA. Serverseitig Besitzer und Gerätesitzung für jede Anfrage prüfen. SQLite für Versionen und verschlüsselte Dateien im Pilot mit expliziter Größenquote. Keine serverseitige Suche. Betreiber kann Größe, Zeitpunkte und Zugriffsmuster sehen.

1. GET /v1/vaults/{id} liefert verschlüsselte Datei mit starker ETag-Kennung. Client hält die zuletzt bestätigte Basisversion lokal. Erste Anlage nur mit If-None-Match: *.
2. PUT nur mit passendem If-Match. Vergleich und neue Version in einer Transaktion. Bei veralteter Basis HTTP 412 und beide Fassungen erhalten. Bei Netzwerkabbruch letzten bestätigten Stand prüfen, bevor erneut gesendet wird.
3. Konflikte lokal entsperrt nach Eintrags-ID vergleichen. Bei Änderung gegen Löschung, geänderten Masterpasswörtern oder unbekannten Feldern keine automatische Zusammenführung. Erst beide Kopien sichern, bewusst eine Fassung wählen oder Änderungen manuell übertragen. Ergebnis wieder mit Versionsprüfung hochladen.
4. Unerwartete Rücksprünge gegenüber lokal bekanntem Stand melden. Ein neuer Client kann allein aus einer gültigen Datei deren Aktualität nicht beweisen. Externe versionierte Sicherungen behalten. Geräteentzug stoppt künftige Synchronisation. Bereits heruntergeladene Kopien bleiben lesbar, wenn das zugehörige Passwort bekannt ist. Bei Verlust betroffene Zugänge wechseln.

Weitere Referenz für das Schutzmodell ist die [KeePass-Sicherheitsdokumentation](https://keepass.info/help/base/security.html).

## Was die Umsetzung anders macht

- **Bibliothek:** `keepass` 0.18 (Rust, MIT). Sie schreibt nur KDBX 4.1 und nennt das selbst erprobend. Deshalb vergleicht WyrmVault beim Öffnen den gesamten Inhalt der Datei mit dem, was nach dem Speichern darin stünde, und öffnet bei jedem Unterschied nur lesend. KDBX 4.0 wird beim Speichern zu 4.1, ältere Formate bleiben lesbar, aber schreibgeschützt.
- **Zweiter Faktor:** eine Schlüsseldatei im Format von KeePass 2 mit 32 Byte Zufall. Sie geht in die Schlüsselableitung ein, anders als ein abgefragter Code, den ein Angreifer mit der Datei einfach übergehen würde. Das Abschalten verlangt das Masterpasswort.
- **Authenticator-Codes** (RFC 6238) für andere Konten sind entgegen dem ersten Plan enthalten, im selben Feld wie bei KeePassXC. Passwort und Code liegen dann im selben Tresor. Wer beides trennen will, nimmt für die wichtigsten Konten ein anderes Gerät.
- **Speicher:** Ein eigener Speicherverwalter überschreibt alles, was irgendein Teil des Programms freigibt. Auf Linux und macOS verbietet der Prozess das Auslesen durch andere Programme desselben Benutzers und Speicherabbilder. Dateidialoge laufen deshalb in einem eigenen Prozess ohne Zugriff auf den Tresor.
- **Sperren** hängt nicht am Fenster: Ein eigener Thread nimmt den Tresor weg, auch wenn hinter dem Sperrbildschirm nichts mehr gezeichnet wird.
- **Masterpasswort öffnen per Authenticator-App** ist nur mit Server sinnvoll: Der hält einen Teil des Schlüssels zurück, bis der Code stimmt, und begrenzt die Versuche. Das gehört zur Etappe Sync.

## Wogegen WyrmVault nicht schützt

- Schadprogramme mit Rechten des Systems, und auf Linux unter X11 auch jedes andere Programm: Es kann Tastatur und Bildschirm mitlesen.
- Ein erratbares oder anderswo benutztes Masterpasswort ohne zweiten Faktor.
- Auslagerungsdatei und Ruhezustand auf Platten ohne Verschlüsselung.
- Kopien in Verlauf oder Cloud der Zwischenablage, wenn ein fremdes Programm die Bitte um Ausschluss übergeht.
- Frühere Fassungen und Sicherungen, die noch mit einem alten, bekannten Schlüssel öffnen.
