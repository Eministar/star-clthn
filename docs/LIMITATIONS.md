# Bekannte Einschränkungen und offene Punkte

Diese Liste ist absichtlich ehrlich: Was hier steht, ist **nicht** fertig, auch wenn es in der Spezifikation vorkommt.

## Funktioniert (getestet)

- Projekte: erstellen, öffnen, zuletzt verwendet, umbenennen, duplizieren, Infos, Ordner im Explorer öffnen, automatische und manuelle Sicherungen, Wiederherstellung.
- Import von Dateien, Ordnern, mehreren Resources, verschachtelten Strukturen; fxmanifest/__resource.lua-Auswertung; inkrementeller Re-Import; Entfernen einer Resource aus dem Projekt (ohne Dateien zu löschen).
- Erkennung von Komponenten/Props, Geschlecht, Kollektion, Drawable, Texturbuchstabe, Rasse, Cloth-Physik (YLD) aus Dateinamen und Ordnerkontext.
- RSC7-Integritätsprüfung für YDD/YTD/YLD/YMT, YTD-Texturliste (Name, Größe, Format, Mips).
- Fehleranalyse mit 24 Problemcodes in 5 Schweregraden, Lösungsvorschlag je Problem.
- **Kleidung an ein Pack anhängen** (Resource Builder): Quelle (Dateien + XML- oder binäre YMT) wird ans Ende eines Addon-Packs mit binärer YMT übernommen – neue Nummern, umbenannte Dateien, YMT-Einträge (CPedVariationInfo, Komponenten und Props), Vorschau, Bestätigung, YMT-Sicherung, Rollback bei Fehlern, Rückgängig. Getestet an einer Kopie eines echten Durty-Packs (799 YDD); die geschriebene YMT wird vor dem Speichern neu eingelesen und geprüft. **Im Spiel noch nicht bestätigt** – der erste FiveM-Test steht aus.
- **Texturen zu einem bestehenden Teil hinzufügen** (Resource Builder, Tab „Texturen hinzufügen“): fertige .ytd-Dateien werden als nächste Buchstaben angehängt (Komponenten und Props), Rassen-Suffix und `texId` werden vom Teil übernommen (`uni` = 0, `whi` = 1 – an 3.076 echten Texturen geprüft). Gleiche Sicherung/Rückgängig wie beim Anhängen. Im Spiel noch nicht bestätigt.
- **Resource Builder v0.2** (technisch implementiert, im Spiel noch nicht validiert):
  - *Selektiver Import*: mehrere Quellordner, Liste aller erkannten Teile (virtualisiert) mit Auswahl je Teil und je Texturbuchstabe, Filter nach Geschlecht/Suche, unvollständige Teile werden markiert und nicht übernommen.
  - *Duplikaterkennung*: Modelle, die byteidentisch (Größe, dann BLAKE3) schon im Ziel liegen, werden markiert und standardmäßig übersprungen.
  - *Neues Pack*: erzeugt Resource-Ordner, YMT(s) von Grund auf (Schema byteidentisch zu echten YMTs), Shop-Meta je Sammlung und `fxmanifest.lua`. Mit echten Daten geprüft (KAITO → neues Pack; Probelauf neroclothing_6 → neues Pack mit 799 Modellen / 3.107 Texturen in ~0,5 s).
  - *Automatisches Splitting*: Ist eine Sammlung für einen Slot voll (Standard 255, einstellbar), wird im selben Pack eine neue Sammlung (`<name>_2`, …) mit eigener YMT und Shop-Meta angelegt und im fxmanifest eingetragen. Bestehende Nummern ändern sich nie; der Probelauf meldet neue Sammlungen ausdrücklich.
  - *Shop-Meta*: Bei neuen Sammlungen wird eine erzeugt; bei bestehenden wird die Shop-Meta mit passendem `dlcName` ergänzt (abschaltbar). Fehlt sie, gibt es eine Warnung – das Teil ist trotzdem per Nummer nutzbar.
  - *ID-Mapping*: Zuordnung alt → neu (Sammlung, Nummer, Buchstabe) als CSV/JSON exportierbar; wird bei jeder Ausführung zusätzlich im Sicherungsordner abgelegt.
  - *Dry Run*: Vorschau zeigt Modelle, Texturen, Größe, jede neu erzeugte und jede geänderte Datei; vor der Ausführung wird der Plan neu berechnet und muss exakt übereinstimmen.
  - Geänderte Dateien (YMT, Shop-Meta, fxmanifest) werden vor dem Schreiben gesichert und atomar ersetzt; Rückgängig stellt sie wieder her, sofern sie danach nicht verändert wurden.
- Rückgängig ist reihenfolgesicher: Eine ältere Zusammenführung lässt sich nicht zurücknehmen, solange eine neuere dieselbe YMT verändert hat.
- Binäre YMT lesen/schreiben: alle 9 Datenblöcke echter YMTs bleiben nach Roundtrip byteidentisch.
- UI: Navigation, Kleidungsliste und Texturliste virtualisiert (getestet mit 10.000 Items / 100.000 Texturen), Filter, Suche, Detailansicht, eigene Bezeichnungen, native Kontextmenüs/Dialoge, Drag-and-drop, Hell/Dunkel/Akzentfarbe, Deutsch/Englisch.

## Noch nicht umgesetzt

| Funktion | Status | Voraussetzung |
|---|---|---|
| Texturvarianten ersetzen/löschen/umbenennen, Texturen *innerhalb* einer YTD bearbeiten | nicht verfügbar (Hinzufügen ganzer .ytd-Dateien geht) | YTD-Writer mit verifiziertem Page-Layout |
| Dateien umbenennen / „Alle sicheren Fehler beheben“ | nicht verfügbar | Änderungs-Pipeline mit Vorschau + Bestätigung + Backup (Meilenstein 3) |
| `pedalternatevariations.meta` | wird übernommen, wenn vorhanden, aber nicht für neue Teile ergänzt (nur für Haar-/Masken-Alternativen relevant) | Eintragsformat an echten Beispielen prüfen |
| Sammlung pro Teil manuell wählen | im Core vorhanden (`Selection.collection`), noch nicht in der UI | – |
| Anhängen in ein Ziel mit XML-YMT | nicht verfügbar (klare Fehlermeldung) | XML-Writer |
| Texturkompression, Mipmap-Erzeugung | nicht verfügbar; Probleme werden erkannt | BC-Encoder-Integration (Meilenstein 3) |
| Aufteilen in *mehrere Resources*, ZIP-Export | nicht verfügbar (Splitting innerhalb einer Resource geht) | – |
| Texture Studio, 3D-Vorschau, Thumbnails | nicht verfügbar (eigene Seite) | Meilenstein 4 |
| MCP-Server, Git/GitHub | nicht verfügbar (eigene Seite) | Meilenstein 5 |
| Wiederaufnahme unterbrochener Jobs | teilweise: Re-Import überspringt bereits verarbeitete Dateien automatisch | – |

## Fachliche Unsicherheiten

- **Drawable-Limits**: Aus dem YMT-Format belegt sind max. 255 Drawables je Komponente bzw. Props je Anker und Kollektion (Index ist ein Byte; das Anhängen prüft das) sowie 26 Texturvarianten (a–z). `numAvailTex` ist ebenfalls ein Byte und läuft bei großen Packs über – das tun auch Durty-Packs, es wird identisch fortgeschrieben. Weitere FiveM-Limits (z. B. Streaming-Speicher) sind nicht gemessen.
- **YLD-Ressourcenversion** wird gelesen, aber nicht gegen einen Sollwert geprüft (YTD = 13, YDD = 165 werden geprüft).
- **Unbekannte Ped-Modelle** (nicht `mp_m/mp_f_freemode_01`): Ped und Kollektion lassen sich im Präfix nicht sicher trennen; solche Items werden indiziert, geschlechtsspezifische Prüfungen entfallen.
- **Roundtrip-Tests mit echten Spieldateien** fehlen: die Tests nutzen synthetische RSC7/YTD-Dateien mit identischem Layout. Echte Beispieldateien (vom Nutzer bereitgestellt, nicht im Repository) sollten als lokale Testsuite ergänzt werden.
- **Asset Escrow**: verschlüsselte Dateien werden als „Nicht lesbare Ressource“ gemeldet. Es gibt bewusst keine Entschlüsselung.
- Die Analyse prüft Kompression nur anhand der Formate (z. B. unkomprimiert, fehlende Mips). Ob eine Normal-Map mit falschem Format gespeichert ist, kann erst mit Shader-Informationen aus der YDD sicher erkannt werden.
