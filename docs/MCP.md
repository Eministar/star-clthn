# MCP-Server – STAR Clothing Manager

Status: **technisch implementiert und automatisiert getestet, mit Claude Code 2.1 als echtem Client geprüft (stdio und HTTP). Nicht im Spiel getestet.** Kein Ergebnis eines MCP-Werkzeugs bestätigt FiveM-Kompatibilität.

Der MCP-Server macht die Funktionen des Programms für KI-Assistenten nutzbar (Claude Code, Claude Desktop, Codex, Cursor, VS Code, Gemini CLI und jeder andere MCP-Client). Er verwendet **dieselbe Core-Engine** wie die Desktop-App (`clothing-core`). Es gibt keine zweite Implementierung der Logik. Sicherungen, Vorschauen, Rückgängig und Validierung sind dieselben wie in der Oberfläche.

- Protokoll: Model Context Protocol, Versionen `2025-06-18`, `2025-03-26`, `2024-11-05` (JSON-RPC 2.0).
- Transporte: **stdio** und **Streamable HTTP** (`POST /mcp`).
- Läuft vollständig lokal. Keine Cloud, keine kostenpflichtigen APIs, keine Telemetrie. Das Programm überträgt keine Projektdaten an Dritte. Was der Client mit gelesenen Daten macht (z. B. an sein Sprachmodell senden), entscheidet der Client.

## 1. Installation

Nach der Installation der App ist nichts weiter nötig. Der Server steckt in der Programmdatei:

| Aufruf | Zweck |
|---|---|
| `star-clothing-app.exe --mcp-stdio` | Headless-Server über stdio (ohne Fenster). So starten Clients den Server. |
| `star-clothing-app.exe --mcp-http [--port N]` | Headless-HTTP-Server ohne Fenster. |
| `star-mcp.exe [--http] [--port N]` | Eigenständige Variante (Workspace-Binary `crates/mcp-server`, für Entwicklung und Tests). |

Weitere Schalter: `--project <Ordner>` öffnet beim Start ein Projekt, `--data-dir <Ordner>` nutzt einen anderen Datenordner (z. B. für Tests).

In der App: **Integrationen**. Dort stehen Status, Adresse, Berechtigungen, freigegebene Ordner, verbundene Clients, Werkzeugliste, Protokoll und Verbindungstest sowie ein Einrichtungsassistent mit kopierfertigen Konfigurationen. Der Assistent setzt dabei den tatsächlichen Pfad der EXE ein.

## 2. Transporte

### stdio (empfohlen)
Der Client startet `star-clothing-app.exe --mcp-stdio` selbst (macOS: `/Applications/STAR Clothing Manager.app/Contents/MacOS/star-clothing-app --mcp-stdio`). Das funktioniert auch, wenn die App geschlossen ist. Jede Nachricht ist eine JSON-Zeile auf stdin/stdout. Protokolle gehen in `%LOCALAPPDATA%\…\logs\mcp.log`, nicht auf stdout. `tools/call` läuft in eigenen Threads, deshalb blockieren lange Aufrufe weder `ping` noch Abbruch.

### Streamable HTTP
In der App unter **Integrationen → HTTP-Endpunkt in der App** einschalten. Standardadresse: `http://127.0.0.1:47821/mcp`.

- `initialize` vergibt eine `Mcp-Session-Id`. Folgeanfragen ohne Sitzung erhalten 400, Anfragen mit unbekannter Sitzung 404.
- Notifications werden mit 202 beantwortet.
- Hat der Client `Accept: text/event-stream` gesetzt und ein `progressToken` gesendet, kommt die Antwort als SSE-Stream mit Fortschrittsmeldungen.
- `DELETE /mcp` beendet die Sitzung. `GET /mcp` liefert 405 (der Server sendet nichts unaufgefordert).
- `GET /health` ist eine einfache Lebendprüfung ohne Daten.
- Schutz vor DNS-Rebinding: Anfragen mit fremdem `Origin` werden mit 403 abgewiesen.
- Standardmäßig wird nur auf `127.0.0.1` gelauscht. Netzwerkzugriff (`0.0.0.0`) lässt sich nur mit Zugriffstoken einschalten (`Authorization: Bearer <Token>`, sonst 401). Die Verbindung ist **unverschlüsselt**: nur in vertrauenswürdigen Netzen verwenden.

Läuft der HTTP-Endpunkt in der App, aktualisiert sich die Oberfläche nach jeder ändernden Werkzeugausführung (Ereignis `mcp-activity`).

### App und Headless gleichzeitig
Beide Prozesse dürfen parallel laufen. Schreibende Vorgänge (Import, Analyse, Korrekturen, Varianten, Packs, Rückgängig) nehmen eine Betriebssystem-Dateisperre pro Projekt bzw. Zielordner (`<Datenordner>\locks`). Ein zweiter Schreibvorgang wird mit einer klaren Meldung abgelehnt, statt gleichzeitig zu schreiben. Lesen ist immer möglich (SQLite im WAL-Modus).

### Live-Fenster
Beim ersten Werkzeugaufruf einer Sitzung öffnet STAR ein eigenes Fenster mit allen Schritten. Das gilt für stdio aus der Desktop-App und für den HTTP-Endpunkt, nicht für das eigenständige `star-mcp`. Wer es schließt, bekommt es in derselben Sitzung erst wieder, wenn der Assistent gestaltet. Abschalten: „KI-Assistenten → KI bei der Arbeit zusehen“.

`design_clothing` arbeitet in diesem Fenster und öffnet es deshalb immer. Der Assistent sendet die vollständige Liste der Elemente, der Nutzer sieht zu, wie sie auf das Modell kommen. Zurück kommen Bilder der benutzten Seiten und `stagedFile`. Das Pack bleibt unverändert, bis `preview_add_texture_variation` und `apply_variant_change` mit Bestätigungscode gelaufen sind.

Das Fenster ist eine eigene Instanz (`--mcp-view`). Es liest das lokale Protokoll `audit.jsonl` und tauscht Aufträge über `<Datenordner>\mcp\live` aus. `node tests/ai-live.mjs` prüft den ganzen Weg mit einem echten stdio-Client.

## 3. Client-Konfiguration

`<EXE>` steht für den vollständigen Pfad, z. B. `C:\Program Files\STAR Clothing Manager\star-clothing-app.exe`. Die App zeigt unter **Integrationen → Einrichtung** dieselben Beispiele mit dem echten Pfad.

**Claude Code**
```powershell
claude mcp add --transport stdio --scope user star-clothing -- "<EXE>" --mcp-stdio
```
```powershell
claude mcp add --transport http --scope user star-clothing http://127.0.0.1:47821/mcp
```
Mit Token zusätzlich `--header "Authorization: Bearer <TOKEN>"` angeben.

**Claude Desktop**: `%APPDATA%\Claude\claude_desktop_config.json`, macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
```json
{ "mcpServers": { "star-clothing": { "command": "<EXE>", "args": ["--mcp-stdio"] } } }
```

**Cursor**: `%USERPROFILE%\.cursor\mcp.json`
```json
{ "mcpServers": { "star-clothing": { "command": "<EXE>", "args": ["--mcp-stdio"] } } }
```
Für HTTP: `{ "mcpServers": { "star-clothing": { "url": "http://127.0.0.1:47821/mcp" } } }`

**VS Code**: `.vscode\mcp.json`
```json
{ "servers": { "star-clothing": { "type": "stdio", "command": "<EXE>", "args": ["--mcp-stdio"] } } }
```
Für HTTP: `"type": "http", "url": "http://127.0.0.1:47821/mcp"`

**Codex**: `%USERPROFILE%\.codex\config.toml`
```toml
[mcp_servers.star_clothing]
command = '<EXE>'
args = ["--mcp-stdio"]
startup_timeout_sec = 30
```
Für HTTP: `url = "http://127.0.0.1:47821/mcp"`. Den Token gibt man mit `bearer_token_env_var = "STAR_MCP_TOKEN"` an.

**Gemini CLI**: `%USERPROFILE%\.gemini\settings.json`
```json
{ "mcpServers": { "star-clothing": { "command": "<EXE>", "args": ["--mcp-stdio"], "timeout": 600000 } } }
```
Für HTTP: `"httpUrl": "http://127.0.0.1:47821/mcp"`

Geprüft wurden Claude Code (stdio und HTTP, Version 2.1.339) sowie der eingebaute Selbsttest. Die anderen Konfigurationen folgen der jeweiligen Client-Dokumentation, wurden aber mangels installierter Clients **nicht** mit diesen Clients getestet.

## 4. Berechtigungen und Sicherheit

| Stufe | Erlaubt |
|---|---|
| **Nur Lesen** (Standard) | Alles ansehen; Vorschauen, Vergleichsbilder und Pläne erstellen. Keine Änderungen an Dateien oder Projekten. |
| **Bearbeiten** | Zusätzlich bestätigte Änderungen: Projekt anlegen/öffnen, Import, Analyse, Korrekturen, Varianten ohne Indexänderung, Packs erstellen/erweitern, Texturen konvertieren, Rückgängig. |
| **Erweiterter Zugriff** | Zusätzlich destruktive Pläne: Varianten mit Indexänderung (verschiebt Kleidungsnummern im Spiel), Datenbank aus Sicherung wiederherstellen. |

Regeln:
- Die Stufe lässt sich **nur in der App** ändern. MCP-Werkzeuge können Berechtigungen, Token und Freigaben weder lesen noch ändern. `get_project_settings` gibt keine geheimen Werte aus.
- **Plan → Vorschau → Bestätigung → Ausführung → Validierung.** Jede Änderung braucht zuerst einen Plan (`preview_*`). Der Plan liefert `planId` und `confirmationToken`. Ausgeführt wird nur mit beiden Werten.
  - Der Token gilt für genau diesen Plan, nur einmal und höchstens 30 Minuten.
  - Vor der Ausführung wird neu geplant. Haben sich Dateien geändert, wird die Ausführung abgelehnt ("…hat sich seit der Vorschau geändert. Bitte Vorschau neu erstellen.").
- Jede Dateiänderung läuft über die Transaktionsschicht. Davor wird gesichert, danach automatisch validiert, und sie ist über `undo_operation` rückgängig machbar. Originaldateien werden vorher gesichert.
- Dateizugriff nur in freigegebenen Ordnern. Immer freigegeben sind:
  - der Projektordner,
  - das geöffnete Projekt und seine Quellordner,
  - zuletzt verwendete Projekte,
  - der interne Staging-Ordner,
  - die in der App freigegebenen Ordner.

  Pfade müssen absolut sein; `..` wird abgelehnt.
- Es gibt kein Werkzeug, das Shell-Befehle oder beliebige Programme ausführt.
- **Protokoll**: Jeder Aufruf (Werkzeug, Stufe, Argumente gekürzt, Ergebnis, Dauer, Client, Sitzung) wird in `<Datenordner>\mcp\audit.jsonl` geschrieben, auch abgelehnte und lesende Aufrufe. Rotation bei 5 MB. Argumente, deren Name "token" enthält, werden geschwärzt.
- Stabile IDs: `itemId`, `fileId`, `issueId`, `resourceId` sind Datenbank-IDs des Projekts. Sie bleiben über erneute Importe stabil, solange die Datei an derselben Stelle liegt.

## 5. Ergebnisse, Fortschritt, Abbruch, große Projekte

- Jedes Ergebnis enthält `structuredContent` (JSON) und dieselben Daten als Text. Bildwerkzeuge liefern zusätzlich PNG-Inhalte (`type: image`).
- Fehler in Werkzeugen kommen als `isError: true` mit einer deutschen Klartextmeldung. Das gilt auch für ungültige Argumente (mit Feldangabe, z. B. "limit: höchstens 200") und fehlende Berechtigung. Protokollfehler kommen als JSON-RPC-Fehler: `-32602` bei unbekanntem Werkzeug, `-32601` bei unbekannter Methode, `-32700` bei ungültigem JSON.
- Lange Vorgänge (Import, Analyse, Korrekturen, Packs, Varianten, Konvertierung) laufen als Job:
  - `wait: true` (Standard) wartet bis `timeoutSeconds`, sendet dabei `notifications/progress` (wenn ein `progressToken` gesetzt ist) und liefert danach entweder das Ergebnis oder die `jobId`.
  - Mit `get_job_status`, `wait_for_job`, `cancel_job` lässt sich weiterarbeiten.
  - `notifications/cancelled` bricht den laufenden Aufruf und den zugehörigen Job ab.
- Listen sind immer gefiltert und seitenweise: `offset`/`limit`, höchstens 200 Einträge pro Aufruf, dazu `total`. Antworten über 200 KB werden gekürzt und als gekürzt gekennzeichnet. Auch bei Projekten mit über 100 000 Dateien werden nie ungefilterte Gesamtlisten ausgegeben.

## 6. Beispielabläufe

Alle Abläufe sind in `crates/mcp-server/tests/mcp.rs` automatisiert nachgestellt.

**Projekt prüfen und sicher korrigieren** (Stufe Bearbeiten)
1. `list_projects` → `open_project {path}`
2. `validate_project` (wartet auf den Job) → `get_errors {severity: 1, limit: 50}`
3. `preview_fixes {level: "safe"}` → dem Nutzer `summary` zeigen
4. `compare_fix_preview {fileId, textureIndex}` → Vorher/Nachher-PNG
5. Nach Zustimmung: `fix_errors {planId, confirmationToken}` → Ergebnis enthält die neue Validierung
6. Falls nötig: `get_change_history` → `preview_undo` → `undo_operation`

**Texturvarianten umsortieren** (Bearbeiten; mit Indexänderung Erweitert)
1. `search_clothing {search: "jbib 5"}` → `get_texture_mapping {itemId}`
2. `preview_reorder_texture_variations {itemId, order: ["c","a","b"]}` zeigt Zeilen, Dateioperationen und Indexänderungen
3. `apply_variant_change {planId, confirmationToken}` → `undo_operation` stellt den alten Zustand wieder her

**Neues Pack aus Ordnern bauen**
`preview_import {paths}` → `preview_create_clothing_pack {…}` → `get_clothing_id_mapping` → `create_clothing_pack {planId, confirmationToken}` → `export_clothing_id_mapping`

## 7. Werkzeugreferenz

Erzeugt mit `cargo run -p mcp-server --example tool_reference`. Die vollständigen JSON-Schemas liefert `tools/list`. Clients sehen alle Werkzeuge. Werkzeuge oberhalb der eingestellten Stufe werden beim Aufruf mit einer Erklärung abgelehnt. `get_capabilities` zeigt, was gerade nutzbar ist.

| Werkzeug | Stufe | Art | Beschreibung | Parameter (* = Pflicht) |
|---|---|---|---|---|
| `get_application_info` | Nur Lesen | lesend | Version, Datenordner, Berechtigungsstufe und ob ein Projekt geöffnet ist. |  |
| `get_capabilities` | Nur Lesen | lesend | Freigegebene Werkzeuge, Berechtigungsstufe, erlaubte Ordner und welche Funktionen (noch) nicht implementiert sind. |  |
| `get_supported_formats` | Nur Lesen | lesend | Lesbare/schreibbare GTA-Dateiformate, Texturformate, Bildformate. |  |
| `diagnose_connection` | Nur Lesen | lesend | Prüft Server, Sitzung, Projekt, laufende Aufgaben und HTTP-Konfiguration. |  |
| `get_logs` | Nur Lesen | lesend | Letzte Zeilen der Anwendungs- und MCP-Protokolle. | `contains`, `lines` |
| `list_projects` | Nur Lesen | lesend | Geöffnetes Projekt, zuletzt verwendete Projekte und Projekte im Projektordner. |  |
| `get_project` | Nur Lesen | lesend | Kennzahlen des geöffneten Projekts (Dateien, Teile, Probleme je Schwere, Größe). |  |
| `get_project_stats` | Nur Lesen | lesend | Projektkennzahlen plus Texturformate, Problemgruppen und Resources. |  |
| `create_project` | Bearbeiten | ändernd | Neues leeres Projekt anlegen und öffnen. | `name`*, `parentDir` |
| `open_project` | Bearbeiten | ändernd | Projekt öffnen (Ordner oder project.json). Wechselt auch das Projekt in der Desktop-App, wenn der Server dort läuft. | `path`* |
| `close_project` | Bearbeiten | ändernd | Geöffnetes Projekt schließen. |  |
| `get_project_settings` | Nur Lesen | lesend | Anwendungseinstellungen (ohne geheime Werte). |  |
| `update_project_settings` | Bearbeiten | ändernd | Analyse- und Arbeitseinstellungen ändern. MCP-Berechtigungen sind ausgenommen. | `autoBackupHours`, `backupsToKeep`, `language`, `maxTextureSize`, `watchSources`, `workerThreads` |
| `list_backups` | Nur Lesen | lesend | Datenbanksicherungen des Projekts. |  |
| `create_backup` | Bearbeiten | ändernd | Sicherung der Projektdatenbank anlegen. |  |
| `preview_restore_backup` | Erweiterter Zugriff | lesend | Plan zum Wiederherstellen einer Datenbanksicherung (destruktiv; Ausführung mit apply_plan und Erweitertem Zugriff). | `fileName`* |
| `get_game_status` | Nur Lesen | lesend | Lokale Installation und Archivunterstützung prüfen. |  |
| `render_outfit` | Nur Lesen | lesend | Gemeinsame statische Szene, optional mit lokalem Freemode-Körper. Keine Prop-Anker. | `body`, `hair`, `head`, `picks`*, `skin`, `torso`, `view` |
| `analyze_clipping` | Nur Lesen | lesend | Prüft 2 bis 16 YDD-Datei-IDs in Originalposition. Geometrische Schnitte sind keine bestätigten Darstellungsfehler. | `gender`, `hair`, `head`, `ids`*, `skin`, `torso` |
| `list_outfits` | Nur Lesen | lesend | Gespeicherte Kombinationen. Null markiert veränderte Teile. |  |
| `preview_outfit` | Nur Lesen | lesend | Kombination aus Item- und YTD-Datei-IDs prüfen. | `name`*, `picks`* |
| `create_outfit` | Bearbeiten | destruktiv | Geprüftes Outfit speichern. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `export_resources_zip` | Bearbeiten | ändernd | Vollständig indexierte Clothing-Resources als neues ZIP speichern, ohne Überschreiben. | `outputPath`*, `resources`* |
| `resource_groups` | Nur Lesen | lesend | Collections und Kategorien mit YDD/YTD-Zahlen, Größe und Problemfällen. | `limit`, `offset`, `resourceId`* |
| `list_clothing` | Nur Lesen | lesend | Kleidungsstücke mit Filtern und Seiten (höchstens 200 je Aufruf). | `collection`, `gender`, `kind`, `limit`, `offset`, `onlyWithIssues`, `order`, `resourceId`, `search`, `slot` |
| `search_clothing` | Nur Lesen | lesend | Volltextsuche über Kleidungsstücke (Name, Nummer, Sammlung, Anzeigename). | `collection`, `gender`, `kind`, `limit`, `offset`, `onlyWithIssues`, `order`, `resourceId`, `search`*, `slot` |
| `get_clothing` | Nur Lesen | lesend | Details eines Kleidungsstücks: Modelle, Physik, Texturvarianten mit Formaten, Probleme, YMT-Varianten. | `itemId`* |
| `annotate_clothing` | Bearbeiten | ändernd | Projektmetadaten mit aktueller Revision aus get_clothing speichern. | `annotation`*, `itemId`* |
| `rename_clothing` | Bearbeiten | ändernd | Anzeigenamen eines Kleidungsstücks im Projekt setzen (Dateinamen bleiben gleich). | `itemId`*, `label` |
| `import_clothing` | Bearbeiten | ändernd | Ordner oder Dateien ins Projekt einlesen und analysieren (die Dateien selbst werden nicht verändert). | `paths`*, `timeoutSeconds`, `wait` |
| `list_resources` | Nur Lesen | lesend | Importierte Resources (Quellordner) mit Manifest, Dateien, Teilen, Größe. |  |
| `get_resource` | Nur Lesen | lesend | Eine Resource mit ihren Sammlungen (YMTs). | `resourceId`* |
| `list_collections` | Nur Lesen | lesend | Sammlungen (YMT) aller oder einer Resource mit Anzahl Teile je Slot. | `resourceId` |
| `read_ymt` | Nur Lesen | lesend | Inhalt einer YMT: Komponenten und Props mit Drawables, Texturanzahl und Rasse je Variante. | `path`*, `slot` |
| `compare_ymt` | Nur Lesen | lesend | Unterschiede zweier YMTs (binär oder XML) je Slot und Drawable: Texturen, Rassen, Flags, Ausdruckswerte, Props, DLC-Name. | `left`*, `limit`, `right`* |
| `convert_ymt` | Bearbeiten | ändernd | Binäre YMT als XML oder XML-YMT als binäre YMT in eine neue Datei speichern (überschreibt nichts). | `outputPath`*, `path`* |
| `validate_ymt` | Nur Lesen | lesend | Prüft, ob die YMT lesbar ist und zu den Dateien im Projekt passt. | `path`* |
| `list_textures` | Nur Lesen | lesend | Texturen aller YTDs mit Format, Größe, Mipmaps; filterbar nach Problemen. | `format`, `limit`, `minEdge`, `offset`, `problem`, `search` |
| `get_texture` | Nur Lesen | lesend | Eine Texturdatei (YTD) mit allen enthaltenen Texturen. | `fileId`* |
| `get_render_capabilities` | Nur Lesen | lesend | Verfügbare Formate, Renderer und Grenzen. |  |
| `get_model_info` | Nur Lesen | lesend | Drawables, LODs und Materialien eines YDD. | `fileId`, `itemId` |
| `list_model_materials` | Nur Lesen | lesend | Materialien und Texturverweise pro Drawable. | `fileId`, `itemId` |
| `list_model_lods` | Nur Lesen | lesend | Verfügbare LOD-Stufen pro Drawable. | `fileId`, `itemId` |
| `get_model_preview` | Nur Lesen | lesend | Gerendertes PNG des ausgewählten YDD-Drawables. | `drawable`, `fileId`, `itemId`, `lod`, `maxEdge`, `variantFileId`, `view` |
| `render_clothing` | Nur Lesen | lesend | Rendert Kleidung mit Kamera und optionaler YTD-Variante. | `drawable`, `fileId`, `itemId`, `lod`, `maxEdge`, `variantFileId`, `view` |
| `render_texture_variation` | Nur Lesen | lesend | Rendert ein YDD mit einer konkreten YTD-Variante. | `drawable`, `fileId`, `itemId`, `lod`, `maxEdge`, `variantFileId`*, `view` |
| `batch_thumbnails` | Bearbeiten | ändernd | PNG für Auswahl vorbereiten oder in vorhandenen Ordner exportieren. Keine Überschreibungen. | `itemIds`*, `mode`, `outputDir`, `projectId`*, `timeoutSeconds`, `variants`, `wait` |
| `set_cover` | Bearbeiten | ändernd | PNG/JPEG als Titelbild setzen oder mit clear entfernen. | `clear`, `itemId`*, `path`, `projectId`*, `revision`* |
| `get_clothing_thumbnail` | Nur Lesen | lesend | Liefert ein zwischengespeichertes Vorschau-PNG. | `itemId`*, `mode`, `variantFileId` |
| `compare_texture_variations` | Nur Lesen | lesend | Gibt zwei YTD-Texturen als PNG zur visuellen Prüfung aus. | `channel`, `leftFileId`*, `leftTextureIndex`, `mip`, `rightFileId`*, `rightTextureIndex` |
| `get_texture_preview` | Nur Lesen | lesend | PNG-Vorschau einer Textur (als Bild), z. B. um eine Variante anzusehen. | `channel`, `fileId`, `maxEdge`, `mip`, `path`, `textureIndex` |
| `export_texture` | Bearbeiten | ändernd | Eine Textur als PNG oder DDS speichern (überschreibt nichts). | `fileId`*, `outputPath`*, `textureIndex` |
| `convert_image_to_ytd` | Bearbeiten | ändernd | Ein Bild in eine YTD umwandeln (Kompression nach Profil, Mipmaps). | `file`*, `maxEdge`, `outputDir`*, `profile`, `timeoutSeconds`, `wait` |
| `batch_convert_textures` | Bearbeiten | ändernd | Mehrere Bilder in YTDs umwandeln. | `files`*, `maxEdge`, `outputDir`*, `profile`, `timeoutSeconds`, `wait` |
| `get_texture_mapping` | Nur Lesen | lesend | Texturvarianten (a–z) eines Kleidungsstücks mit Datei, Rasse, Größe, Anzeigename und freien Plätzen. | `itemId`* |
| `preview_variant_change` | Nur Lesen | lesend | Allgemeine Variantenänderung: gewünschte Liste in neuer Reihenfolge angeben (vorhandene per Buchstabe, neue per Datei). Zeigt Indexänderungen, Dateioperationen, YMT/Shop-Meta-Anpassung. | `itemId`*, `labels`, `variants`* |
| `preview_generated_variants` | Nur Lesen | lesend | Farbvarianten und/oder Logo aus vorhandenen Varianten erzeugen. Je Buchstabe und Farbe entsteht eine Variante, Schattierung bleibt erhalten. Hängt hinten an, mit replace werden die gewählten Varianten ersetzt. Bilder zeigen höchstens die ersten 8 Ergebnisse. | `colors`, `itemId`*, `letters`*, `logo`, `only`, `replace` |
| `preview_add_texture_variation` | Nur Lesen | lesend | Neue Varianten (YTD oder Bilder) hinten anhängen. Bestehende Indizes bleiben gleich. | `files`*, `itemId`* |
| `preview_replace_texture` | Nur Lesen | lesend | Eine Variante durch eine andere Datei ersetzen (gleicher Index, anderer Inhalt). | `file`*, `itemId`*, `letter`* |
| `preview_delete_texture_variation` | Nur Lesen | lesend | Varianten entfernen; nachfolgende rücken auf (Indexänderung!). | `itemId`*, `letters`* |
| `preview_reorder_texture_variations` | Nur Lesen | lesend | Neue Reihenfolge aller Varianten angeben, z. B. ["c","a","b"]. | `itemId`*, `order`* |
| `preview_duplicate_texture` | Nur Lesen | lesend | Kopien vorhandener Varianten hinten anhängen. | `itemId`*, `letters`* |
| `set_variant_labels` | Bearbeiten | ändernd | Anzeigenamen der Varianten (Position a, b, …) setzen; ändert keine Dateien. | `itemId`*, `labels`* |
| `apply_variant_change` | Bearbeiten | destruktiv | Führt einen Variantenplan aus (Sicherung, Rückgängig möglich). Pläne mit Indexänderungen brauchen Erweiterten Zugriff. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `validate_project` | Bearbeiten | ändernd | Fehleranalyse neu ausführen. | `timeoutSeconds`, `wait` |
| `get_errors` | Nur Lesen | lesend | Gefundene Probleme mit Filtern (Schwere 0 kritisch … 4 Hinweis, Code) und Gruppenübersicht. | `code`, `limit`, `offset`, `severity` |
| `get_error_details` | Nur Lesen | lesend | Ein Problem mit betroffenen Dateien und Kleidungsstück. | `issueId`* |
| `find_duplicates` | Nur Lesen | lesend | Byte-identische Modelle/Texturen im Projekt. | `ext`, `limit`, `offset` |
| `preview_fixes` | Nur Lesen | lesend | Plan der automatischen Korrekturen: safe = nur verlustfrei (Mipmaps), standard = + Kompression/Zweierpotenz/Umbenennen, maximum = + Verkleinern. | `level` |
| `preview_optimization` | Nur Lesen | lesend | Wie preview_fixes mit Stufe safe. Für weitere Änderungen die gewünschte Stufe bei preview_fixes angeben. |  |
| `compare_fix_preview` | Nur Lesen | lesend | Bilder einer Textur vor und nach der geplanten Korrektur plus PSNR. | `actionIndex`, `fileId`, `maxEdge`, `planId`*, `textureIndex` |
| `fix_errors` | Bearbeiten | destruktiv | Führt einen Korrekturplan aus (Sicherung, erneute Analyse, Rückgängig möglich). Verlustbehaftete Pläne brauchen Erweiterten Zugriff. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `optimize_project` | Bearbeiten | destruktiv | Führt einen Plan aus preview_optimization aus. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `get_layer_document` | Nur Lesen | lesend | Lokalen Entwurf zur aktuellen YTD lesen. Maximal 128 KiB. | `fileId`*, `index`* |
| `save_layer_document` | Bearbeiten | destruktiv | JSON-Liste mit Studio-Ebenen speichern. Vorher get_layer_document aufrufen. Schreibt keine YTD. | `document`*, `fileId`*, `index`*, `revision`*, `source`* |
| `design_clothing` | Bearbeiten | ändernd | Logos, Bilder, Texte und Formen direkt auf das 3D-Modell setzen. Der Nutzer sieht im Live-Fenster zu. Immer die vollständige Liste der Elemente senden, von unten nach oben; bereits gezeigte bleiben stehen. Ohne x und y kommt ein Element vorne auf Brust oder Oberschenkel. Liefert Bilder jeder benutzten Seite und eine vorbereitete YTD (stagedFile). Das Pack ändert sich erst über preview_add_texture_variation oder preview_variant_change. | `elements`*, `itemId`*, `variantFileId` |
| `get_model_rig` | Nur Lesen | lesend | Gewichte und Knochenzuordnung eines YDD. | `fileId`* |
| `get_freemode_rig` | Nur Lesen | lesend | Lokale YFT-Hierarchie in Ruhepose mit Knochen-IDs. | `gender`* |
| `streaming_report` | Bearbeiten | ändernd | Geschätzter Speicher, LODs, Duplikate, 15 größte Einträge. Optional vollständiger JSON-Export. | `outputPath`, `projectId`*, `resourceId`*, `timeoutSeconds`, `wait` |
| `get_build_report` | Nur Lesen | lesend | Bericht über Projekt, Quellen, Texturformate, Slots und Probleme. |  |
| `export_build_report` | Bearbeiten | ändernd | Bericht als .html, .json oder .csv speichern. | `outputPath`* |
| `preview_import` | Nur Lesen | lesend | Listet Kleidungsstücke in Quellordnern (für selektiven Import), Duplikate gegen ein Ziel markiert; filterbar nach Geschlecht/Slot. | `gender`, `limit`, `offset`, `slot`, `sources`*, `target` |
| `preview_append_clothing_pack` | Nur Lesen | lesend | Plant das Anhängen von Kleidung an ein bestehendes Pack: neue Nummern, Sammlungsüberlauf, Dateien, ID-Mapping. | `maxPerCollection`, `selection`, `shopMeta`, `skipDuplicates`, `sources`*, `target`* |
| `preview_create_clothing_pack` | Nur Lesen | lesend | Plant ein neues Pack (YMT, Shop-Meta, fxmanifest) aus Quellordnern; der Zielordner muss leer sein oder fehlen. | `maxPerCollection`, `selection`, `shopMeta`, `skipDuplicates`, `sources`*, `target`* |
| `get_clothing_id_mapping` | Nur Lesen | lesend | Altes → neues Nummern-/Textur-Mapping eines Builder- oder Variantenplans. | `planId`* |
| `export_clothing_id_mapping` | Bearbeiten | ändernd | ID-Mapping eines Plans als .csv oder .json speichern. | `outputPath`*, `planId`* |
| `append_clothing_pack` | Bearbeiten | ändernd | Führt einen Plan aus preview_append_clothing_pack aus (Sicherung, Rückgängig möglich). | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `create_clothing_pack` | Bearbeiten | ändernd | Führt einen Plan aus preview_create_clothing_pack aus. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `list_jobs` | Nur Lesen | lesend | Laufende und letzte Hintergrundaufgaben. |  |
| `get_job_status` | Nur Lesen | lesend | Status, Fortschritt, Fehler und Ergebnis einer Aufgabe. | `includeResult`, `jobId`* |
| `get_job_result` | Nur Lesen | lesend | Ergebnis einer abgeschlossenen Aufgabe. | `jobId`* |
| `wait_for_job` | Nur Lesen | lesend | Wartet mit Fortschrittsmeldungen auf das Ende einer Aufgabe. | `jobId`*, `timeoutSeconds` |
| `cancel_job` | Bearbeiten | ändernd | Bricht eine laufende Aufgabe ab; begonnene Änderungen werden zurückgerollt. | `jobId`* |
| `get_change_history` | Nur Lesen | lesend | Rückgängig machbare Änderungen: Variantenänderungen, Korrekturen, Builder-Läufe. |  |
| `preview_undo` | Nur Lesen | lesend | Plan zum Rückgängigmachen einer Änderung aus get_change_history. | `backupDir`* |
| `undo_operation` | Bearbeiten | ändernd | Führt einen Plan aus preview_undo aus. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `apply_plan` | Bearbeiten | destruktiv | Führt einen beliebigen bestätigten Plan aus (planId + confirmationToken). Destruktive Pläne brauchen Erweiterten Zugriff. | `confirmationToken`*, `planId`*, `timeoutSeconds`, `wait` |
| `safe_sync` | Erweiterter Zugriff | lesend | Ohne linkId Verknüpfungen lesen. status prüft die Integrität, probe plant einen Kompatibilitätstest und stage plant den Upload neben die Resource. Änderungen nur nach apply_plan. Aktivierung separat beim Serverstart. | `action`, `linkId` |
| `preview_fivem` | Erweiterter Zugriff | lesend | Lokalen Einzeltest vorbereiten. inspect liest aktuelle Slots. check und apply benötigen projectId und picks. Foto nur mit zusätzlicher Freigabe im Spiel. | `action`*, `photo`, `picks`, `projectId` |
| `get_fivem_result` | Erweiterter Zugriff | lesend | Lokalen letzten Test und Wartestatus lesen. Screenshot nur mit passender screenshotId aus report.id. | `screenshotId` |

## 8. Fehlersuche

| Symptom | Ursache / Lösung |
|---|---|
| Client meldet "server disconnected" bei stdio | Pfad zur EXE prüfen (Anführungszeichen bei Leerzeichen). `logs\mcp.log` im Datenordner ansehen. In der App: **Integrationen → stdio testen**. |
| `Port 47821 kann nicht geöffnet werden` | Port ist belegt (z. B. eine zweite Instanz). Anderen Port wählen. |
| HTTP 401 | Token fehlt oder ist falsch (`Authorization: Bearer …`). |
| HTTP 403 | Der Client sendet einen fremden `Origin` (Browser). Nur lokale Origins sind erlaubt. |
| HTTP 400/404 "Sitzung" | Client hat `Mcp-Session-Id` nicht mitgesendet oder die Sitzung wurde in der App getrennt; neu verbinden. |
| "wird gerade von einer anderen Instanz bearbeitet" | App und Headless-Server schreiben gleichzeitig ins selbe Projekt. Warten, bis der andere Vorgang fertig ist. |
| "…seit der Vorschau geändert" | Dateien haben sich seit der Vorschau geändert. Neue Vorschau erstellen. |
| "liegt außerhalb der freigegebenen Ordner" | Ordner in der App unter **Integrationen → Freigegebene Ordner** freigeben. |
| Werkzeug "benötigt Bearbeiten" | Stufe in der App erhöhen. Absichtlich nicht per MCP möglich. |

Diagnosewerkzeuge: `diagnose_connection`, `get_logs {contains: "ERROR"}`, in der App die Reiter **Protokoll** und **Verbindungstest**.

## 9. Grenzen

- Nicht im Spiel getestet. Kein Ergebnis eines MCP-Werkzeugs bestätigt Kompatibilität mit FiveM oder GTA V.
- Keine MCP-Resources oder Prompts: `resources/list` und `prompts/list` liefern leere Listen. Alles läuft über Werkzeuge.
- Keine serverseitigen Benachrichtigungen ohne Anfrage (`GET /mcp` → 405) und keine Sitzungswiederaufnahme nach Neustart.
- HTTP ohne TLS. Netzwerkzugriff nur in vertrauenswürdigen Netzen.
- Keine OAuth-Autorisierung, nur ein statischer Bearer-Token.
- Werkzeuge für Resource Explorer, Splitting und den zentralen Export kommen hinzu, sobald die jeweilige Funktion in der App existiert. Es werden keine Platzhalter-Werkzeuge registriert.
- Modellbilder kommen als PNG in MCP-`image`-Inhalten. Wähle mit `fileId` eine YDD-Datei oder verwende mit `itemId` das erste YDD des Kleidungsstücks. Ohne `variantFileId` wird die erste zugehörige YTD-Variante verwendet. `view` akzeptiert `front`, `back`, `left`, `right`, `top`, `iso` oder Gradangaben wie `30:15`. Rendering-Warnungen und die tatsächliche LOD stehen in `structuredContent`. Die [Rendering-Grenzen](LIMITATIONS.md#kleidungsvorschau) gelten auch für MCP.
- Client-Konfigurationen für Claude Desktop, Codex, Cursor, VS Code und Gemini CLI sind nach deren Dokumentation erstellt, aber nicht mit den Clients selbst getestet.

## Entwicklungsstand 0.3
`get_game_status` prüft die lokale Legacy-Installation. `list_outfits` liefert gespeicherte Zuordnungen im aktuellen Projekt. `preview_outfit` erwartet einen Namen und `picks` mit itemId und bei vorhandenen Varianten der YTD-Datei-ID variantId. `create_outfit` benötigt den Plan und ein einmaliges Bestätigungstoken. `search_clothing` unterstützt die Filter aus OUTFIT_STUDIO.md.

## Projektorganisation

get_clothing liefert annotation mit revision, tags, favorite, notes und description. Für annotate_clothing (Edit) itemId und das vollständig bearbeitete annotation-Objekt übergeben. Bei abgewiesener Revision neu lesen und Änderungen vergleichen. search_clothing unterstützt tag:FIB, favorite:true, resolution:>2048 und edited:7d. Der Canvas-Ebeneneditor ist über MCP noch nicht steuerbar.

Im Entwicklungsbranch nach RC1 nimmt analyze_clipping ein Array ids mit 2 bis 16 unterschiedlichen YDD-Datei-IDs entgegen. hits enthält Indizes in models und Schnittsegmente in GTA-Koordinaten. Bei truncated ist der Bericht unvollständig. Die Analyse wertet keine Körper oder Posen aus.

resource_groups liefert im Entwicklungsbranch die gruppierten Katalogdaten einer resourceId mit offset und limit. Für list_clothing und search_clothing lassen sich resourceId, collection (exakter Wert), gender, kind und slot kombinieren. order akzeptiert name, index oder textures.

export_resources_zip benötigt Edit, resources mit 1–256 Resource-IDs und outputPath als erlaubten absoluten Pfad zu einer neuen ZIP-Datei. Der Export folgt denselben [Einschränkungen](RESOURCE_MANAGEMENT.md) wie die Oberfläche.

render_outfit nimmt picks wie preview_outfit entgegen und liefert ein echtes 768×768-PNG. Optional sind view, body, torso und skin. Verschiedene Bildinhalte mit derselben Shader-Texturkennung führen zum Abbruch. analyze_clipping kann mit gender, torso und skin lokale Basisteile einbeziehen.

## Galerie im Entwicklungsbranch

- `batch_thumbnails` benötigt `projectId` und `itemIds` mit bis zu 500 Einträgen. Der Modus `auto`, `model` oder `texture` steuert die Darstellung. Mit `variants: true` werden alle Varianten einzeln erzeugt. Ohne `outputDir` wird nur der Cache befüllt. Der Ausgabeordner muss bereits existieren. Vorhandene PNGs bleiben erhalten. Mit `wait: false` gibt der Aufruf sofort die Auftrags-ID zurück.
- `set_cover` benötigt `projectId`, `itemId` und die aktuelle `annotation.revision` aus `get_clothing`. Genau eine Aktion wählen, entweder den absoluten PNG- oder JPEG-Pfad in `path` oder `clear: true`. Danach die Revision erneut abrufen. `get_clothing_thumbnail` meldet bei eigenen Titelbildern `kind: custom`.

## RC2

safe_sync verwendet bestehende Links des geöffneten Projekts. Ohne linkId werden diese aufgelistet. status prüft den Plan oder ein ausstehendes Paket. probe und stage benötigen Full, Nutzerzustimmung und apply_plan. Konflikte zuerst in STAR lösen. Weitere Hinweise in [Safe Sync](SAFE_SYNC.md).

preview_fivem plant einen einmaligen Test. get_fivem_result liest die Rückmeldung. Für die Einrichtung siehe [Inspector](../fivem/star_inspector/README.md). get_layer_document und save_layer_document arbeiten auf den Ebenenentwürfen. Die Revision verhindert das versehentliche Überschreiben eines neueren Standes.
