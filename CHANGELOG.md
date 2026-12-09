# Changelog

Alle Funktionen sind technisch implementiert und automatisiert getestet. **Nicht im Spiel (FiveM) getestet.** Vor dem Einsatz auf einem Server bitte mit Kopien testen (siehe `docs/FIVEM_TESTPLAN.md`).

## v0.2.0

Erste Version mit automatischen Updates.

### Neu
- **Automatische Updates:**
  - Die App sucht beim Start nach neuen Versionen.
  - Release Notes werden angezeigt, Updates lassen sich mit einem Klick installieren.
  - Nur korrekt signierte Updates werden installiert.
  - Projekte, Einstellungen und Datenbanken bleiben erhalten.
  - Zu finden unter Einstellungen → Updates.
- **Kleidungs- und Texturvorschau** direkt in der App.
- **Variantenverwaltung:**
  - Texturvarianten hinzufügen, ersetzen, duplizieren, löschen und umsortieren.
  - YMT und Shop-Meta werden angepasst, mit Vorschau, Sicherung und Rückgängig.
- **MCP-Server für KI-Assistenten** (Claude, Codex, Cursor, VS Code, Gemini CLI):
  - Läuft lokal, über stdio oder HTTP.
  - Drei Berechtigungsstufen.
  - Jede Änderung braucht einen bestätigten Plan.
  - Einrichtung unter Integrationen.
- **Auto-Fix mit drei Sicherheitsstufen**, Build-Berichte (JSON/CSV/HTML), Live-Überwachung der Quellordner.
- **Texture Studio:**
  - YTD öffnen, Texturen ersetzen, neu komprimieren (BC1/BC3/BC5/BC7) und exportieren.
  - Bilder in YTD umwandeln.
- **Resource Builder:** neue Packs, vorhandene Packs erweitern, Splitting, ID-Mapping, Testdurchlauf ohne Schreiben.

### Verbessert
- Aufgeräumte Oberfläche:
  - klarere Kleidungsliste;
  - Probleme gruppiert, mit deutschen Lösungshinweisen;
  - übersichtlichere Kompressionsoptionen.
- Installer mit eigenem Design und deutscher Oberfläche.

### Hinweise
- **Einmal von Hand installieren:** Ab dieser Version kommen Updates automatisch. Ältere Testversionen (0.1.0) müssen einmal manuell auf 0.2.0 aktualisiert werden.
- **Windows-SmartScreen:** Der Installer ist nicht mit einem Windows-Zertifikat signiert. SmartScreen kann deshalb beim ersten Start warnen („Weitere Informationen“ → „Trotzdem ausführen“). Prüfsummen stehen in `SHA256SUMS.txt`.
