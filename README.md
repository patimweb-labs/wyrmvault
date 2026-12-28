# WyrmVault · Ein Passworttresor, der offline funktioniert

Der Tresor liegt verschlüsselt auf deinem Gerät. Du kannst ihn ohne Konto anlegen, mit einem langen Masterpasswort öffnen und auf einem zweiten Gerät mit einem kompatiblen KeePass-Programm lesen. Wer mehrere Rechner nutzt, kann einen eigenen Synchronisationsserver dazuschalten.

## Erste fünf Minuten

1. **Tresor erstellen oder öffnen**. Speicherort und Masterpasswort wählen oder eine vorhandene KDBX-Datei zunächst schreibgeschützt prüfen. Beim Anlegen erklären, dass ein Kontoreset den Tresor nicht entsperrt.
2. **Ersten Zugang speichern**. Titel, Benutzername, Passwort, Website, Notiz, Gruppe und Favorit. Ein Generator bietet zufällige Passwörter und Passphrasen. Geheimnisse bleiben standardmäßig verdeckt.
3. **Zugang finden**. Lokale Suche über Titel, Website und Benutzername. Eine Tastenkombination kopiert das Passwort. Eine sichtbare Uhr zeigt, wann die Zwischenablage geleert werden soll.
4. **Sicherung prüfen**. Eine verschlüsselte Kopie an einem zweiten Ort speichern und probeweise öffnen. Die App zeigt getrennt an, wann zuletzt gesichert und wann zuletzt synchronisiert wurde.
5. **Optional zweites Gerät hinzufügen**. Beim eigenen Server anmelden, verschlüsselten Tresor laden und lokal entsperren. Bei gleichzeitig geänderten Daten beide Fassungen behalten und Unterschiede lokal prüfen.

## Oberfläche

Eine goldene Drachenklaue um ein Schloss als Bildmarke. Links Gruppen, mittig Treffer, rechts Details. Bei geringer Breite wechselt die App zwischen Liste und Detail. Die Sperransicht zeigt weder Treffer noch letzte Einträge. „Sperren“ bleibt stets erreichbar. Keine extern geladenen Website-Symbole.

## Umfang

V1 enthält Logins, sichere Notizen, Generator, Favoriten, lokale Suche, Sperre und verschlüsselte Sicherungen. Optionaler Sync folgt nach der lokalen Abnahme. Browsererweiterung, Autofill, TOTP, Passkeys und geteilte Tresore brauchen eigene Sicherheitsprüfungen. Keine automatische Übergabe von Geheimnissen an andere Wyrm-Apps.

**Planungsstand** · Noch keine ausführbare Anwendung. [Architektur](ARCHITEKTUR.md) · [Arbeitsauftrag für Claude](CLAUDE.md)
