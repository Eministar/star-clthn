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
- Rückgängig ist reihenfolgesicher: Eine ältere Zusammenführung lässt sich nicht zurücknehmen, solange eine neuere dieselbe YMT verändert hat.
- Binäre YMT lesen/schreiben: alle 9 Datenblöcke echter YMTs bleiben nach Roundtrip byteidentisch.
- UI: Navigation, Kleidungsliste und Texturliste virtualisiert (getestet mit 10.000 Items / 100.000 Texturen), Filter, Suche, Detailansicht, eigene Bezeichnungen, native Kontextmenüs/Dialoge, Drag-and-drop, Hell/Dunkel/Akzentfarbe, Deutsch/Englisch.

## Noch nicht umgesetzt

| Funktion | Status | Voraussetzung |
|---|---|---|
| Texturvarianten ersetzen/löschen/umbenennen, Texturen *innerhalb* einer YTD bearbeiten | nicht verfügbar (Hinzufügen ganzer .ytd-Dateien geht) | YTD-Writer mit verifiziertem Page-Layout |
| Dateien umbenennen / „Alle sicheren Fehler beheben“ | nicht verfügbar | Änderungs-Pipeline mit Vorschau + Bestätigung + Backup (Meilenstein 3) |
| YMT neu erzeugen (Pack ohne YMT) | nicht verfügbar; Bearbeiten bestehender binärer YMTs geht | Schema-Vorlage ohne Spieldateien |
| Anhängen: Shop-Meta / pedalternatevariations | werden nicht angepasst (für FiveM nicht nötig) | – |
| Anhängen in ein Ziel mit XML-YMT | nicht verfügbar (klare Fehlermeldung) | XML-Writer |
| Texturkompression, Mipmap-Erzeugung | nicht verfügbar; Probleme werden erkannt | BC-Encoder-Integration (Meilenstein 3) |
| Splitting, ZIP-Export, Neuerstellung kompletter Packs | nicht verfügbar | – |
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
