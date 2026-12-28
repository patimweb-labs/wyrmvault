# Arbeitsauftrag · WyrmVault

Lies README.md und ARCHITEKTUR.md. Arbeite nur hier. Beginne mit den ersten beiden Etappen und dokumentiere nach jeder Etappe Testbefehle, Messwerte, offene Risiken und Plattformlücken in docs/STATUS.md. Verwende isolierte Testsysteme und synthetische Daten. Veröffentliche nichts automatisch.

## Abnahmereihenfolge

- [ ] **V0 · Formatfreigabe**. Mindestens zwei verfügbare Bibliotheksoptionen oder eine begründete Einzelwahl bewerten. Synthetische KDBX-Testdateien mit einem Referenzclient erstellen. In WyrmVault lesen, ändern, speichern und mit KeePass oder KeePassXC erneut prüfen. Gegenrichtung wiederholen. Feldwerte, UUIDs, Anhänge und Historie vergleichen. Bei Verlust Schreibzugriff für das betroffene Profil sperren.
- [ ] **V1 · Offline-Tresor**. Ohne Netzwerk neuen Tresor anlegen, Zugang generieren, Notiz speichern, suchen, sperren, neu öffnen. Falsches Masterpasswort, beschädigte Datei, volle Platte und Abbruch während Speichern prüfen. Original oder vollständig geprüfte neue Fassung muss lesbar bleiben. Keine echten Zugangsdaten in Tests.
- [ ] **V2 · Vertraulichkeit**. Nach Systemsperre, Standby, Benutzerwechsel und Timeout dürfen auch beim Wiederaufwachen keine alten Details erscheinen. Zwischenablage mit neuem Fremdinhalt nicht leeren. Logs, temporäre Dateien und Diagnosen auf synthetische Markierungen prüfen. Plattformgrenzen offen dokumentieren.
- [ ] **V3 · Wiederherstellung**. Verschlüsselte Sicherung auf frischem Gerät ohne Server öffnen. Frühere Version unter neuem Namen wiederherstellen, aktuelle Datei erhalten. Geändertes Masterpasswort mit alten Sicherungen erklären. Verarbeitungsgrenzen für große, defekte und unbekannte Formate testen.
- [ ] **V4 · Selbst gehosteter Sync**. Zwei Geräte bearbeiten offline denselben Eintrag. Beide Fassungen bleiben erhalten. Änderung gegen Löschung, drittes Gerät mit altem Stand, parallele Uploads, Serverausfall und abgelaufene Anmeldung prüfen. Fremdkonto darf weder Dateien noch Versionslisten lesen. Serverbackup ohne lokale Schlüssel wiederherstellen.
- [ ] **V5 · Freigabe**. Bedrohungsmodell und unabhängige Prüfung der Speicher-, Format-, Update- und Synchronisationspfade dokumentieren. Bis zur Abnahme nur synthetische Testtresore empfehlen. Browserintegration bleibt außerhalb dieser Freigabe.

## Vor der Beta

- [ ] Rust-Workspace mit getrennten Builds für Desktop und Server. CI für Windows, macOS und Linux mit Formatprüfung, Clippy, Tests und Prüfung der Abhängigkeiten und Lizenzen. Testprotokoll echter Geräte zusätzlich zu CI.
- [ ] Deutsche und englische Oberfläche, helle und dunkle Darstellung, Tastaturnavigation, sichtbarer Fokus, 200 % Skalierung. Fehler nennen Ursache und nächsten Schritt.
- [ ] Dockerfile, compose.yaml, .env.example ohne Geheimnisse, Healthcheck, dokumentierte Ports, TLS-Einrichtung, Backup, Restore und Update mit Rückweg auf frischem Linux-Host testen.
- [ ] Pakete mit verifizierbaren Signaturen, macOS-Notarisierung, Update- und Deinstallationstest. Bedrohungsmodell, SECURITY.md, Datenschutz und unabhängige Sicherheitsprüfung vor öffentlicher Freigabe. Ungeprüfte Funktionen und verfehlte Zielwerte ausweisen.
