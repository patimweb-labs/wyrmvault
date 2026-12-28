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
