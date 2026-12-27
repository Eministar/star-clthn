# Bekannte Einschränkungen und offene Punkte

Diese Liste ist absichtlich ehrlich: Was hier steht, ist **nicht** fertig, auch wenn es in der Spezifikation vorkommt.

## Funktioniert (getestet)

- Projekte: erstellen, öffnen, zuletzt verwendet, umbenennen, duplizieren, Infos, Ordner im Explorer öffnen, automatische und manuelle Sicherungen, Wiederherstellung.
- Import von Dateien, Ordnern, mehreren Resources, verschachtelten Strukturen; fxmanifest/__resource.lua-Auswertung; inkrementeller Re-Import; Entfernen einer Resource aus dem Projekt (ohne Dateien zu löschen).
- Erkennung von Komponenten/Props, Geschlecht, Kollektion, Drawable, Texturbuchstabe, Rasse, Cloth-Physik (YLD) aus Dateinamen und Ordnerkontext.
- RSC7-Integritätsprüfung für YDD/YTD/YLD/YMT, YTD-Texturliste (Name, Größe, Format, Mips).
- Fehleranalyse mit 24 Problemcodes in 5 Schweregraden, Lösungsvorschlag je Problem.
- **Kleidung an ein Pack anhängen** (Resource Builder): Quelle (Dateien + XML- oder binäre YMT) wird ans Ende eines Addon-Packs mit binärer oder XML-YMT übernommen – neue Nummern, umbenannte Dateien, YMT-Einträge (CPedVariationInfo, Komponenten und Props), Vorschau, Bestätigung, YMT-Sicherung, Rollback bei Fehlern, Rückgängig. Getestet an einer Kopie eines echten Durty-Packs (799 YDD); die geschriebene YMT wird vor dem Speichern neu eingelesen und geprüft. **Im Spiel noch nicht bestätigt** – der erste FiveM-Test steht aus.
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
- **YTD schreiben** (technisch implementiert, im Spiel noch nicht validiert): Layout wie die Dateien der gängigen Community-Tools. Geprüft an 3.107 echten YTDs eines Live-Packs: Neu schreiben ergibt dieselben Pixeldaten an denselben Offsets, dieselben Strides, Seitengrößen und Textur-Header; 2.091 Systemsegmente sind byteidentisch (bei den übrigen liegen gleich große Kleinblöcke in anderer Reihenfolge – das Spiel folgt Zeigern). Nicht-ASCII-Namen (Latin-1) bleiben byteweise erhalten.
- **Bildimport und Kompression**: PNG, JPG, TGA, BMP, WEBP, DDS. Kompression BC1/DXT1, BC3/DXT5, BC5/ATI2, BC7 (Intel ISPC Texture Compressor) oder unkomprimiert; Mipmaps (Lanczos, je Stufe aus dem Original); drei Profile: *Qualität* (BC7, ≤ 4096), *Ausgewogen* (DXT1/DXT5, ≤ 2048), *Klein* (DXT1/DXT5, ≤ 1024). DDS-Daten werden unverändert übernommen, wenn das Format passt. Jede Kompression meldet Größe, Format, Mips und PSNR.
- **Decoder/Export**: alle 3.109 Texturen des Test-Packs (DXT1/3/5, BC7, A8R8G8B8, A8B8G8R8) dekodieren auf allen Mip-Stufen; DDS-Export → Import ist byteidentisch. Export als PNG, DDS, YTD.
- **Texture Studio**: YTD öffnen/neu, Vorschau, Bilder hinzufügen, Textur durch Bild ersetzen, neu komprimieren, „Alle optimieren“, umbenennen, entfernen, Rückgängig (10 Schritte), Export PNG/DDS, Speichern (überschreibt erst nach Bestätigung; die alte Datei wird vorher gesichert; die geschriebene Datei wird zurückgelesen und verglichen) und Speichern unter. Stapel: Bilder → je eine YTD (überschreibt nie).
- **Resource Builder, Texturen hinzufügen**: nimmt jetzt auch Bilder; sie werden vorher in einem privaten Staging-Ordner zu YTDs komprimiert.
- **Automatische Korrekturen** (technisch implementiert, im Spiel noch nicht validiert), Seite *Fehleranalyse*:
  - *Sicher*: fehlende Mipmaps werden nur ergänzt, wenn sie in die bisherige RSC7-Grafikspeicherbelegung passen. Die größte Stufe bleibt bitgenau erhalten. DXT1 mit Transparenz wird beim Erzeugen der Mipmaps übersprungen.
  - Auf allen Stufen überspringt Auto-Fix eine YTD, wenn ihr Grafiksegment wachsen und dabei 16 MiB überschreiten würde. Das ist eine Vorsichtsgrenze des Tools. Standard und Maximal können den Speicherbedarf bis zu dieser Grenze erhöhen.
  - Beim Hinzufügen von Texturen prüft das Tool erkennbare Kategorien im Dateinamen und in internen Diffuse-Namen. Eine Textur für `teef` wird für `feet` abgewiesen. Freie Namen ohne Kategorie und die genaue Passform der Textur auf dem Modell müssen visuell geprüft werden.
  - *Standard*: zusätzlich unkomprimierte Texturen → BC7, Nicht-Zweierpotenz → nächste Zweierpotenz, Umbenennen auf den kanonischen Dateinamen (nur wenn das Ziel frei ist).
  - *Maximal*: zusätzlich Verkleinern auf die eingestellte Maximalgröße. „Alles optimieren“ erstellt die Vorschau dieser Stufe.
  - Ablauf: Vorschau (ändert nichts) → Bestätigung → je Datei Prüfung „seit der Analyse unverändert“ (Größe, Änderungszeit, BLAKE3) → geprüfte Sicherung → atomares Schreiben → Zurücklesen → Re-Import und neue Analyse. Rückgängig stellt nur Dateien wieder her, die seitdem nicht verändert wurden.
  - Nicht automatisch: alle übrigen Problemcodes (z. B. fehlende Modelle/Texturen, Lücken, Manifest, Konflikte) – die Vorschau listet sie mit Grund.
- **Berichte**: Export als HTML (eigenständige Seite, ohne externe Ressourcen), JSON (vollständig) oder CSV (eine Zeile je Hinweis, Formel-Injection neutralisiert). Jeder Bericht trägt den Hinweis, dass er keine bestätigte FiveM-Kompatibilität ist.
- **Live-Überwachung** (Einstellung, standardmäßig aus): Änderungen an Ressourcendateien in importierten Ordnern lösen nach 1,5 s Ruhe einen inkrementellen Re-Import mit Analyse aus; läuft gerade ein anderer Vorgang, wird gewartet. Die Überwachung verändert keine Dateien.
- Rückgängig ist reihenfolgesicher: Eine ältere Zusammenführung lässt sich nicht zurücknehmen, solange eine neuere dieselbe YMT verändert hat.
- Binäre YMT lesen/schreiben: alle 9 Datenblöcke echter YMTs bleiben nach Roundtrip byteidentisch.
- XML-YMT lesen/schreiben (CodeWalker-Schreibweise, dazu die ältere mit `hash_…`-Namen): Binär → XML → binär ergibt bei echten YMTs dieselben Datenblöcke. Unbekannte Elemente führen zu einem Fehler statt zu stillem Datenverlust. XML-Ziele bleiben beim Anhängen und in der Variantenverwaltung XML. **Ob FiveM XML-YMTs im `stream`-Ordner lädt, ist nicht geprüft.** Für den Server die binäre Fassung verwenden („YMT vergleichen“ → „Als binäre YMT…“).
- **Sicher auf Server aktualisieren** ist experimentell. Dateiebene lokal und über eine lokale SMB-Freigabe getestet, kein echter Join ohne Cache. Siehe [SERVER_UPDATE.md](SERVER_UPDATE.md).
- YMTs vergleichen: Unterschiede je Slot und Drawable-Nummer.
- UI: Navigation, Kleidungsliste und Texturliste virtualisiert (getestet mit 10.000 Items / 100.000 Texturen), Filter, Suche, Detailansicht, eigene Bezeichnungen, native Kontextmenüs/Dialoge, Drag-and-drop, Hell/Dunkel/Akzentfarbe, Deutsch/Englisch.
- **Varianten-Generator** (technisch implementiert, im Spiel noch nicht bestätigt): Umfärben nach Helligkeit, optional nur Pixel nahe einer Farbe (RGB-Abstand, daher werden ähnlich helle graue Teile mitgefärbt). Aufgenähte Schriftzüge in der Textur werden ohne diese Einschränkung mitgefärbt. Logo als PNG, JPG, WEBP, TGA, BMP oder DDS ohne Drehung und ohne SVG. Eine Platzierung gilt für alle gewählten Varianten. YTDs mit mehreren Texturen brauchen genau eine mit `_diff_` im Namen. Geändert wird nur die YTD, nicht eine im YDD eingebettete Normal-Map.
- **UV-Ansicht**: zeigt UV0 der ersten LOD für die geöffnete Textur. Nur verfügbar, wenn die Textur über ein Kleidungsstück geöffnet wurde. UVs lassen sich nicht bearbeiten.
- **Marketing Studio**, erste Stufe: feste Ansichten mit Phong-Beleuchtung und Schlagschatten. Texturen werden mit höchstens 2048 px gerendert. Props in Outfits werden ausgelassen, weil die Position am Ped fehlt. Nicht enthalten: Freemode-Ped, freie Platzierung, HDRI, Reflexionen, Kleiderbügel, 3D-Hintergründe, Animationen, 8K, Teilen von Vorlagen als Datei und MCP-Steuerung.

## Noch nicht umgesetzt

| Funktion | Status | Voraussetzung |
|---|---|---|
| Normal-/Specular-Maps in YDD-eingebetteten Texturen | nicht bearbeitbar (YDD-Schreiben fehlt) | YDD-Writer |
| `pedalternatevariations.meta` | wird übernommen, wenn vorhanden, aber nicht für neue Teile ergänzt (nur für Haar-/Masken-Alternativen relevant) | Eintragsformat an echten Beispielen prüfen |
| Sammlung pro Teil manuell wählen | im Core vorhanden (`Selection.collection`), noch nicht in der UI | – |
| Aufteilen in *mehrere Resources* | nicht verfügbar (Splitting innerhalb einer Resource und ZIP-Export gehen) | – |
| Freemode-Ped | Kopf, Haare, Torso, Beine und Füße aus lokalem GTA V Legacy mit prozeduralen Posen vorhanden. Hauttönung, Prop-Anker und echte YCD-Animationen fehlen | Prop-Anker- und YCD-Leser |
| Git/LFS, Plugins | nicht verfügbar | – |
| YDD schreiben, YLD-Inhalt lesen | nicht verfügbar | Roundtrip-Tests mit echten Dateien |
| Wiederaufnahme unterbrochener Jobs | teilweise: Re-Import überspringt bereits verarbeitete Dateien automatisch | – |

## Fachliche Unsicherheiten

- **Drawable-Limits**: Aus dem YMT-Format belegt sind max. 255 Drawables je Komponente bzw. Props je Anker und Kollektion (Index ist ein Byte; das Anhängen prüft das) sowie 26 Texturvarianten (a–z). `numAvailTex` ist ebenfalls ein Byte und läuft bei großen Packs über – das tun auch Durty-Packs, es wird identisch fortgeschrieben. Weitere FiveM-Limits (z. B. Streaming-Speicher) sind nicht gemessen.
- **YLD-Ressourcenversion** wird gelesen, aber nicht gegen einen Sollwert geprüft (YTD = 13, YDD = 165 werden geprüft).
- **Unbekannte Ped-Modelle** (nicht `mp_m/mp_f_freemode_01`): Ped und Kollektion lassen sich im Präfix nicht sicher trennen; solche Items werden indiziert, geschlechtsspezifische Prüfungen entfallen.
- **Roundtrip-Tests mit echten Spieldateien** fehlen: die Tests nutzen synthetische RSC7/YTD-Dateien mit identischem Layout. Echte Beispieldateien (vom Nutzer bereitgestellt, nicht im Repository) sollten als lokale Testsuite ergänzt werden.
- **Asset Escrow**: verschlüsselte Dateien werden als „Nicht lesbare Ressource“ gemeldet. Es gibt bewusst keine Entschlüsselung.
- **Feld-Vorgaben neuer Texturen** (VFT-Wert, Flags an 0x30, `TextureUsage` 0x14 = Diffuse) sind von der Mehrheit der echten Dateien übernommen; das Spiel setzt VFTs beim Laden selbst. Dateien mit VFT 0 werden ebenfalls geladen (942 Beispiele im Test-Pack). Bei bestehenden Texturen bleiben alle unbekannten Felder unverändert.

## Kleidungsvorschau

| Bereich | Unterstützt | Grenzen |
|---|---|---|
| Texturen | PC-Legacy-YTD (RSC7 v13). Dictionary-Einträge, Mips, RGBA/RGB/Alpha/R/G/B, Vergleich und PNG-Export in der Auflösung der gewählten Mip-Stufe. BC1/2/3/4/5/7 und die vom Texture Studio unterstützten unkomprimierten Formate. | YTD-Änderungen aus dem Texture Studio erscheinen nach dem Speichern. Bei externen Dateiänderungen aktualisiert die Quellordnerüberwachung die Ansicht, wenn sie in den Einstellungen aktiviert ist. |
| Geometrie | PC-Legacy-YDD (RSC7 v165), mehrere Drawables und LODs, Dreiecksmeshes mit Vertex-Deklarationen, Normalen, Tangenten, UV0, Materialindizes und eingelesene Skin-Attribute. Geprüft mit männlichen und weiblichen Komponenten und Props. | Das Mesh bleibt in seiner gespeicherten Pose und lokalen Orientierung. Die Anwendung lädt keine GTA-Installation ein. Gen9, Asset Escrow, YLD-Stoffsimulation und Anbringen am Ped sind offen. |
| Materialien | Diffuse-/TextureSampler mit eingebetteten oder verknüpften Texturen. Bei umnummerierten Packs wird eine abweichende Diffuse-ID nur bei eindeutiger Zuordnung im selben Slot gebunden. Desktop rendert zusätzlich BumpSampler und SpecSampler als Normal-/Specular-Map sowie Cutout und Blending für die entsprechenden Render-Buckets. | GTA-spezifische Shader, Detail-Layer, Farbpaletten und Tints, Beleuchtung und komplexes Alpha-Sorting können im Spiel anders aussehen. Der MCP-Renderer erzeugt Diffuse-Bilder mit einfacher Beleuchtung und Transparenz. |
| Ressourcen | WebGL 2 im Desktop, CPU-Rasterizer für PNG-Render und 3D-Thumbnails. LRU für maximal acht YDDs und 64 MiB Bufferdaten. Galerie und Variantenstreifen fordern sichtbare Thumbnails im Hintergrund an. Der persistente Thumbnail-Cache ist begrenzbar und neu erzeugbar. | Bis zu 128 MiB je expandierter Ressource, 500.000 Vertices und 1.500.000 Indizes pro gerenderter LOD sowie 24 Materialtexturen pro Drawable in der Vorschau. Ausstehende UI-Anfragen werden beim Wechsel verworfen. Ein bereits begonnener nativer Parse- oder Decode-Schritt läuft zu Ende. |

Der Vergleich mit CodeWalker umfasste vier reale YDDs und sechs LODs. Drawable- und Modellanzahl, Meshes, Vertex- und Dreieckszahlen sowie Shader-Indizes stimmten überein. Außerdem wurden zwei unterschiedliche Variantenpaare als PNG gerendert und in WebView2 Kamerawechsel, Variantenwechsel, Texturvergleich und Vorschaufenster geprüft. Diese Prüfungen belegen die Darstellung in der Vorschau. Eine visuelle Referenz aus GTA V, eine Langzeitmessung von RAM/VRAM und die Charakteransicht stehen aus.

Ein synthetischer Lauf mit 10.000 Kleidungsstücken und 100.000 YTD-Dateien hat einen mittleren Ausschnitt mit 40 Modell- und 40 Textur-Thumbnails erzeugt und erneut aus dem Cache geladen. Das misst Hintergrundarbeit und Paging. Der Lauf bildet kein 3D-Rendering aller Teile und keine Speichermessung mit einem realen Pack dieser Größe ab.

```powershell
# Kleines lokales FiveM-Testpack mit männlichen und weiblichen Komponenten/Props.
$env:STAR_PREVIEW_SAMPLES = 'C:\Pfad\zum\Testpack'
cargo test -p clothing-core --test preview_samples -- --ignored --nocapture
# Optional enthält STAR_PREVIEW_CODEWALKER den Pfad zur JSON-Referenz.
# Format pro YDD-Dateiname: Array pro Drawable mit je einem Array von
# {lod, models, meshes, vertices, triangles, shaders} für jede vorhandene LOD.

# In einem separaten Terminal eine frische Dev-App mit WebView2-Debug-Port starten.
$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9331'
cd app
npm run tauri dev
# In einem zweiten Terminal in app, mit STAR_PREVIEW_SAMPLES wie oben.
npm run test:preview
```
- **BC7** wird vom Spiel geladen (414 BC7-Texturen im Test-Pack laufen auf einem Live-Server). Ob BC5 für Kleidungs-Diffuse sinnvoll ist, hängt vom Shader ab – das Profil wählt BC5 nie automatisch.
- Die Analyse prüft Kompression nur anhand der Formate (z. B. unkomprimiert, fehlende Mips). Ob eine Normal-Map mit falschem Format gespeichert ist, kann erst mit Shader-Informationen aus der YDD sicher erkannt werden.

## v0.3.0-rc.1

Der GTA-Pfadtest bestätigt keine Lesbarkeit der RPF-Archive. Basiskörper, Prop-Anker, Skelette, Animationen und geometrische Clipping-Prüfung fehlen. Der Editor rastert bis 4096 Pixel und zeigt ausschließlich zugeordnete externe Diffuse-Texturen live. Entwürfe sind lokal an das unveränderte Original gebunden. Die neuen Resource-, Git-, Inspector- und Sync-Workflows sowie der Lasttest mit 250.000 Texturen stehen aus. Siehe [Outfit Studio](OUTFIT_STUDIO.md).
