# Changelog

## v0.5.1

- **Unsichtbare Kleidung behoben:** Teile mit Hautton-Modell (`_r`), die ohne ihre YMT importiert wurden, bekamen im Paket den falschen Wert (`propMask`) und waren im Spiel unsichtbar. Betroffene Teile bitte entfernen und neu importieren.

## v0.5.0

**Nicht im Spiel (FiveM) getestet.** Geprüft sind Programm und Dateien am PC. Neue Packs zuerst mit Kopien auf einem Testserver ausprobieren, siehe [Testplan](docs/FIVEM_TESTPLAN.md).

- **Vier neue Räume im Showroom:** Behörde, Umkleide, Boutique und Straße bei Nacht. Der Raum wird unter dem Bild gewählt, gemerkt und lässt die Kleidung auf der Bühne stehen.
- **Ketten hängen auf einem Aufsteller** statt frei neben der Stange. Der Showroom erkennt Ketten an ihrer Form.
- **Glanz genauer:** Glanzkarten zählen jetzt wie in GTA im Quadrat. In v0.4.0 glänzten Stoffe noch zu stark.

## v0.4.0

**Nicht im Spiel (FiveM) getestet.** Geprüft sind Programm und Dateien am PC. Neue Packs zuerst mit Kopien auf einem Testserver ausprobieren, siehe [Testplan](docs/FIVEM_TESTPLAN.md).

- **Echter Glanz in der Vorschau:** Stärke und Schärfe des Glanzes kommen jetzt aus dem Modell. Vorher glänzten alle Teile mit Glanzkarte gleich, dadurch sah zum Beispiel ein Stoffsakko aus wie Leder. Gilt für 3D-Vorschau, Showroom, Outfit Studio und Produktbilder.
- Der Regler „Glanz“ startet beim Wert aus dem Modell.
- MCP: `list_model_materials` zeigt zusätzlich `specularIntensity` und `specularFalloff`.
- Grenzen: Licht und Shader von GTA werden weiterhin nur angenähert. Teile ohne gespeicherte Glanzwerte sehen aus wie bisher. An den Packs selbst ändert sich nichts.

## v0.3.1

**Nicht im Spiel (FiveM) getestet.** Geprüft sind Programm und Dateien am PC. Neue Packs zuerst mit Kopien auf einem Testserver ausprobieren, siehe [Testplan](docs/FIVEM_TESTPLAN.md).

- **Logo und Text direkt auf der Kleidung:** In der Vorschau „Logo oder Text“ wählen, ein Bild aus dem Explorer auf das Modell ziehen oder Text eintippen. Verschieben, drehen und vergrößern geht mit der Maus. Das Ergebnis steht sofort in der echten Textur, auch über Nähte hinweg.
- **Mit einem Klick speichern:** „Als neue Farbe“ oder „Diese Farbe ersetzen“. Vorher wird gesichert, beides lässt sich rückgängig machen.
- **Aufgeräumter Ebeneneditor:** Oben stehen nur noch Zurück, Rückgängig, Bild, Text, Malen und Speichern. Alles andere liegt unter „Mehr“ und „Mehr Einstellungen“.
- **Aufgeräumter Farbdialog:** Er zeigt nur Knöpfe, die gerade etwas bewirken.
- **KI bei der Arbeit zusehen:** Arbeitet ein Assistent über MCP, öffnet sich ein eigenes Fenster mit jedem Schritt. Gestaltet er Kleidung, siehst du live, wie Bilder und Texte auf das 3D-Modell kommen. Abschaltbar unter „KI-Assistenten“.
- **Neues MCP-Werkzeug `design_clothing`:** Assistenten setzen Logos, Bilder, Texte und Formen auf das Modell und bekommen Bilder zur Kontrolle zurück. In das Pack kommt das Ergebnis erst nach Plan und Bestätigung.
- STAR sagt Bescheid, wenn eine Stelle gespiegelt ist oder die Textur an mehreren Stellen genutzt wird.
- Zeichenabstand für Text, Strg+Z und Strg+Y im Ebeneneditor.
- Grenzen: nur externe Texturen (YTD), keine eingebetteten. Das Live-Fenster ist unter Windows geprüft, auf dem Mac nicht.

## v0.3.0

**Nicht im Spiel (FiveM) getestet.** Geprüft sind Programm und Dateien am PC. Neue Packs zuerst mit Kopien auf einem Testserver ausprobieren, siehe [Testplan](docs/FIVEM_TESTPLAN.md).

- **Schlauer Import** unter „Packs bauen“: ZIP, RAR, 7z, TAR, unverschlüsselte RPF, Ordner oder einzelne Dateien auswählen oder ins Fenster ziehen, auch Archive in Archiven. Erkannt werden beliebige Unterordner, alles lose in einem Ordner, Kopien wie „(1)“ und Dateien mit zufälligen Namen, zum Beispiel aus Discord. Dafür liest das Programm den Inhalt der Modelle, Texturen, YMT und Shop-Meta. Ist Mann oder Frau nicht erkennbar, fragt es nach. Passt eine Textur zu mehreren Modellen, meldet es das, statt zu raten.
- **Neue Nummern sofort sichtbar**: Neben jedem Teil steht ohne weiteren Klick, welche Nummer es im Zielpack bekommt. Packs aus dem Projekt und frühere Ziele stehen zur Auswahl.
- **Einführung**: Beim ersten Start zeigt das Programm in neun kurzen Schritten, wo was ist. Jederzeit wieder über „Einführung“ in der Seitenleiste.
- **Übersicht in großen Packs**: Über der Kleidung steht jede Kleidungsart mit ihrer Anzahl. Ein Klick zeigt nur diese Art. Teile heißen überall verständlich, zum Beispiel „Hose 12“ statt nur `lowr_012`.
- **Showroom** (neu): 3D-Laden, in dem bis zu fünf Teile mit eigenem Logo hängen. Speichert das Bild als PNG in 3840×2160.
- Aufgeräumte Oberfläche: weniger Einträge in der Seitenleiste, die Startseite zeigt den nächsten sinnvollen Schritt. „3D-Vorschau“ ist jetzt Teil von „Kleidung“, das Marketing Studio heißt „Produktbilder“ und liegt neben dem Showroom.
- „In FiveM testen“ in Kleidung und Outfit Studio: schickt die aktuelle Auswahl ohne vorheriges Speichern an den FiveM Inspector. Bestätigung im Spiel mit `/starinspect apply`. Im Spiel noch nicht abgenommen.
- Varianten-Generator „Farben & Logo“: Farbvarianten und Logo aus vorhandenen Varianten, mit Live-Vorschau, als neue Varianten oder als Ersatz. YMT, Shop-Meta, Sicherung und Rückgängig wie bei der Variantenverwaltung. Auch über MCP (`preview_generated_variants`). Im Spiel noch nicht bestätigt.
- **Marketing Studio** (neue Seite): Produktbilder aus den echten YDD-Modellen und YTD-Texturen. Vorne, vorne und hinten, drei Ansichten oder alle Varianten, gespeicherte Outfits, acht Vorlagen und eigene Vorlagen, Branding-Profile mit Logo, Stapelexport als PNG, WebP oder JPEG bis 4096 px. Bestehende Dateien werden nie überschrieben. Die STAR-Signatur ist standardmäßig aus.
- UV-Ansicht im Ebenen-Editor mit Export als PNG.
- XML-YMTs lassen sich bearbeiten, zwischen binär und XML umwandeln und vergleichen („YMT vergleichen“ unter Kleidung, MCP `compare_ymt` und `convert_ymt`). Umwandeln schreibt nur neue Dateien.
- **Sicher auf Server aktualisieren** (experimentell): aktualisiert ein Pack bei laufendem Server nur durch Umbenennen, mit Vorschau, Sicherung, Rücknahme bei Fehlern und Wiederaufnahme nach einem Absturz. [Ablauf, Grenzen und offene Tests](docs/SERVER_UPDATE.md).
- Temporäre Dateien liegen beim Schreiben in Packs nicht mehr im `stream`-Ordner.
- STAR Community: Discord in der Seitenleiste, auf der Startseite und unter „Über“, ein einmaliger Hinweis beim ersten Start. Exporte bleiben davon unberührt.
- Dokumentation an den tatsächlichen Stand angepasst, neuer [Entwicklungsplan](docs/ROADMAP.md).

## v0.3.0-rc.2

**Vorabversion für Tests mit Kopien.** Stable bleibt bei 0.2.9. Vor einem Downgrade Projekt und Daten sichern und den Installer für die Rückkehr speichern.

- Safe Sync lädt neben die aktive Resource. [Anleitung und Testgrenzen](https://github.com/Eministar/star-clthn/blob/v0.3.0-rc.2/docs/SAFE_SYNC.md). Aktivierung nur mit star-deploy vor dem Serverstart. Kein Nachweis für echte Client-Downloads oder SMB. Keine Produktionsfreigabe.
- Transaktionen prüfen Sicherung und Austausch. Push und Rücksicherung schützen bestehende Hardlinks im lokalen Test.
- ZIP- und Ordner-Schnellansicht, einzelne YDD/YTD über Öffnen mit, getrennter Import.
- Signierter Versionswechsel mit optionalen Release Candidates.
- Lokale Freemode-Basisteile, gewichtete Posen, Zeitleiste und Ebenenentwürfe mit Gruppen, Masken und Verlauf.
- Streaming-Bericht und experimenteller FiveM Inspector. Der Inspector ist im Spiel noch nicht abgenommen.


- Statische Schnittlinien zwischen YDD-Modellen mit JSON-Bericht, Materialtests im Einzelmodell.
- Resource Explorer mit Gruppierung, Filterung, Sortierung und geprüftem ZIP-Export für reine Clothing-Resources.
- MCP für Geometrieanalyse, Gruppierung und ZIP-Export.

## v0.3.0-rc.1

**Vorabversion für Tests mit Kopien.** Keine bestätigte FiveM-Kompatibilität. Die Kombination zeigt die Kleidungsmodelle ohne Freemode-Körper. Posen, Clipping-Prüfung, der neue Resource Explorer und die zusätzlichen Sync- und Git-Funktionen sind noch offen.

- Tags, Favoriten, Beschreibung, Notizen und Sammelbearbeitung über Strg+Klick.

- GTA-V-Legacy-Pfad, Outfit Studio mit gemeinsamer 3D-Szene, JSON und PNG, projektlokale Outfits und MCP.
- Strg+K, kombinierte Suchfilter, gespeicherte Abfragen und Ebeneneditor mit Modellvorschau.
- Grenzen und Testumfang siehe [Entwicklungsstand](docs/OUTFIT_STUDIO.md).

 **Nicht im Spiel (FiveM) getestet.** Vor dem Einsatz auf einem Server bitte mit Kopien testen (siehe `docs/FIVEM_TESTPLAN.md`).

## v0.2.11

- macOS-Version für Intel und Apple Silicon ab macOS 10.13 High Sierra, mit eigener Mac-Oberfläche: durchscheinende Seitenleiste, Symbolleiste, Menüleiste und Mac-Bedienelemente. Siehe docs/MACOS.md.
- Import, Builder und Sync ignorieren die Metadaten-Dateien `._*`, die macOS auf Netz- und USB-Laufwerken anlegt.

## v0.2.10

- Projekte direkt von der Startseite und unter „Projekte“ öffnen. Das aktive Projekt bleibt in der Navigation sichtbar. Neue Projekte bieten sofort den Import an.
- In Einstellungen → Updates lassen sich jetzt stabile Versionen und optional Release Candidates auswählen. Standardmäßig bleibt der stabile Kanal aktiv.
- Installer direkt herunterladen oder die Version wechseln. STAR prüft die Update-Signatur vor dem Speichern oder Installieren.
- Vor einem Downgrade Projekte sichern und den Installer für die Rückkehr speichern. Versionen bis einschließlich 0.2.9 enthalten keine Versionsauswahl.

Alle Funktionen sind technisch implementiert und automatisiert getestet. **Nicht im Spiel (FiveM) getestet.** Vor dem Einsatz auf einem Server bitte mit Kopien testen (siehe `docs/FIVEM_TESTPLAN.md`).

## v0.2.9

### Schutz vor falschen Texturzuordnungen
- Resource Builder und Variantenverwaltung prüfen die Kategorie im Dateinamen und in erkennbaren internen Texturnamen. Eine als Kette erkennbare Textur lässt sich so nicht versehentlich als Schuhtextur hinzufügen.
- Bei mehreren passenden Kollektionen verlangt der Builder eine eindeutige Auswahl über die Variantenverwaltung.
- Die Schnellaktion „Mipmaps prüfen“ verwendet die Stufe „Sicher“. Sie überspringt Dateien, deren Grafiksegment durch zusätzliche Mipmaps wachsen würde.
- Die DXT1-Kodierung bricht ab, wenn Transparenz verloren ginge. Bei transparenten Bildern können DXT5 oder BC7 verwendet werden.
- Auto-Fix prüft Dateiinhalt und Sicherung vor dem Schreiben. Übersprungene Dateien können erneut wiederhergestellt werden. Das Texture Studio erkennt externe Änderungen beim Speichern.

### Hinweise
- Frei benannte oder bewusst umgewidmete Texturen bitte am Modell prüfen. Die Ursache vertauschter Texturen in FiveM ist noch offen. Vor dem Servereinsatz an einer Pack-Kopie testen.

## v0.2.8

### Verbessert
- Push/Pull zeigt jetzt auch den Schritt nach dem Vergleichen an: „Prüfsummen werden berechnet 120 / 450“. Vorher blieb die Leiste dabei bis zu einer Minute ohne Bewegung stehen.

## v0.2.7

### Behoben
- **Abbrechen meldete fälschlich „Rückabwicklung unvollständig“:** Wurde ein Push oder Pull beim Kopieren abgebrochen, lagen die Originale noch unverändert am Ziel – die Rückabwicklung hielt das für einen Fehler. Das ist jetzt korrekt erkannt; der Abbruch endet ohne Fehlermeldung.

### Verbessert
- **Abbrechen ist sichtbar:** Nach dem Klick auf ✕ zeigt die Aufgabenleiste sofort „Wird abgebrochen …“ und danach den Fortschritt der Rücknahme, statt scheinbar nichts zu tun.

## v0.2.6

### Verbessert
- **Fortschritt bei Push und Pull:** Die Aufgabenleiste zeigt jetzt jede Phase mit Dateizahlen – Ordner lesen, vergleichen, „Sicherung wird erstellt 120 / 450“, „Dateien werden kopiert 37 / 450“, übernehmen und Sync-Stand speichern. Vorher stand dort lange nur „Startet“ bzw. eine Schrittzahl (z. B. 8 / 1.800), die nicht der Dateizahl entsprach.
- Gilt auch für alle anderen Dateiänderungen (Korrekturen, Umbenennen), die über das Änderungsprotokoll laufen.

## v0.2.5

### Verbessert
- **Konflikte gesammelt auflösen:** „Alle: lokale Version“, „Alle: Laufwerk-Version“ und „Jeweils die neuere“ entscheiden alle Konflikte mit einem Klick – danach z. B. „Push (450)“.
- Pro Datei steht, welche Seite neuer ist („lokal neuer“ / „Laufwerk neuer“), dazu eine Zusammenfassung.
- Kompakte Konfliktliste: eine Zeile pro Datei, lange Pfade zeigen das Dateiende, bei vielen Konflikten erst 50 mit „Alle anzeigen“.

## v0.2.4

### Verbessert
- **Netzlaufwerk-Sync deutlich schneller:**
  - Dateien mit gleicher Größe und gleichem Änderungsdatum gelten als identisch und werden nicht mehr gelesen (wie bei robocopy/rsync). Kopierte Packs werden dadurch in Sekunden statt Minuten verglichen.
  - Dateien, deren Inhalt verglichen werden muss, werden parallel gelesen (8 gleichzeitig) – übers Netzwerk ein Vielfaches schneller.
  - Neue Fortschrittsphase „Lese geänderte Dateien … von …“.

## v0.2.3

### Verbessert
- **Netzlaufwerk-Sync zeigt den Fortschritt:** Beim Vergleichen siehst du, welcher Ordner gerade gelesen wird, wie viele Dateien schon verglichen sind (mit Balken und Prozent), wie viel gelesen wurde und welche Datei gerade dran ist.
- Ein laufender Vergleich lässt sich mit **Abbrechen** stoppen.
- Die automatische Prüfung im Hintergrund und ein Klick auf „Prüfen“ lesen das Laufwerk nicht mehr doppelt gleichzeitig.

## v0.2.2

### Neu
- **Netzlaufwerk-Sync** (Projekte → Netzlaufwerk-Sync):
  - Einen lokalen Pack-Ordner mit einem Ordner auf dem Netzlaufwerk verknüpfen (z. B. `Z:\Server\mein-pack` oder `\\server\freigabe\mein-pack`).
  - Die App prüft alle zwei Minuten und meldet, wenn sich auf dem Laufwerk etwas geändert hat.
  - **Pull** holt Änderungen vom Laufwerk, **Push** überträgt lokale Änderungen – jeweils mit Dateiliste und Bestätigung.
  - Dateien, die auf beiden Seiten geändert wurden, werden nie automatisch überschrieben: Du wählst pro Datei, welche Version gilt.
  - Überschriebene oder gelöschte Dateien werden vorher gesichert; jede Synchronisierung lässt sich rückgängig machen.
  - Während eines Push ist das Laufwerk für andere gesperrt.

### Behoben
- „Im Explorer anzeigen“ bei Projekten, der Log-Ordner und der MCP-Audit-Ordner meldeten „Not allowed to open path“.

### Intern
- Release-Builds laufen schneller: Tests und Build parallel, Build-Cache von `main`.

## v0.2.1

- Texturen nach Größe sortierbar, überarbeitete Kleidungsvorschau.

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
