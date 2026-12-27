# Architektur und Machbarkeitsanalyse

Stand: 08.12.2026 · Meilenstein 1 (Foundation) abgeschlossen, Meilenstein 2 (Clothing Core) teilweise.

## 1. Machbarkeit der Anforderungen

| Bereich | Einschätzung | Begründung |
|---|---|---|
| Projektverwaltung, SQLite, Jobs, Import, Validierung | **Gut machbar, umgesetzt** | Reine Rust-Logik, keine proprietären Abhängigkeiten. |
| Dateinamen-Erkennung/Korrektur | **Umgesetzt (Erkennung)** | Namensschema ist öffentlich dokumentiert und stabil. |
| RSC7-Container (Lesen) | **Umgesetzt** | Header + Page-Flags + Deflate sind gut verstanden (CodeWalker als Referenz). |
| YTD lesen | **Umgesetzt** | Struktur `pgDictionary<grcTexture>` gen8, Version 13. |
| YTD schreiben (Varianten hinzufügen/ersetzen) | **Machbar, mittlerer Aufwand** | Erfordert korrektes Multi-Page-Layout. Ohne Abgleich mit echten Spieldateien nicht als „fertig“ auslieferbar → Meilenstein 2b. |
| YMT (CPedVariationInfo) lesen/schreiben | **Machbar, hoher Aufwand** | Binäres Meta-Format mit StructureInfos/Hashes. CodeWalker ist die einzige vollständige Referenz. |
| YDD Geometrie | **Machbar, hoher Aufwand** | Für 3D-Vorschau nötig (Vertex-Layouts, Shader-Parameter, Skinning). |
| DDS/BC-Kompression | **Gut machbar** | Ausgereifte Rust-Crates (siehe Bibliotheken). |
| Resource Builder (fxmanifest, Struktur) | **Gut machbar** | Hängt für Addon-Kleidung am YMT-Writer. |
| Resource Splitting | **Machbar, Limits zu verifizieren** | Gesichert ist nur: max. 26 Texturvarianten (a–z) je Drawable. Drawable-Limits je Kollektion/Komponente sind noch zu messen (s. LIMITATIONS). |
| 3D-Vorschau mit Charaktermodellen | **Machbar** | Basis-Ped-Assets müssen aus der Installation des Nutzers gelesen werden (RPF-Archive, verschlüsselt mit Schlüsseln aus dem eigenen Spiel). Keine Auslieferung von Spieldaten. |
| Texture Studio | **Gut machbar** | Canvas/WebGL im UI, Export über Core (PNG/DDS). |
| MCP-Server | **Umgesetzt** | Eigene schlanke Protokollschicht (JSON-RPC, stdio + Streamable HTTP über `tiny_http`), nutzt `clothing-core::Engine`. Details: [MCP.md](MCP.md). |
| Git/GitHub inkl. LFS | **Gut machbar** | Über installierte `git`-CLI (libgit2 hat keine LFS-Unterstützung). |
| Asset-Escrow-verschlüsselte Dateien | **Bewusst nicht unterstützt** | Werden erkannt und als „nicht lesbar“ gemeldet, keine Umgehung. |

## 2. UI-Framework-Entscheidung

Bewertete Optionen für eine authentische Windows-11-Oberfläche:

| Option | Fluent-Treue | Mica/Acrylic | Native Dialoge/Menüs | Rust-Integration | Ergebnis |
|---|---|---|---|---|---|
| WinUI 3 über `windows-rs` | sehr hoch | ja | ja | keine offizielle XAML-Projektion für Rust, sehr hoher Aufwand | verworfen |
| Slint (Fluent-Style) | mittel | eingeschränkt | teilweise | sehr gut | verworfen |
| egui / iced | niedrig | nein | nein | sehr gut | verworfen |
| **Tauri 2 + WebView2 + Fluent UI React v9** | **hoch** (Microsofts eigene Fluent-2-Implementierung) | **ja** (DWM-Mica über `windowEffects`) | **ja** (Datei-/Ordnerdialoge, Messageboxen, Kontextmenüs, Fenstersteuerung) | gut: komplette Logik in Rust, UI ruft Commands | **gewählt** |

Konsequenzen: WebView2 ist auf Windows 11 vorinstalliert. Speicherbedarf der WebView ca. 80–150 MB. Die UI enthält **keine** Geschäftslogik – sie zeigt Daten an und ruft `Engine`-Methoden über Tauri-Commands auf.

## 3. Struktur

```
STAR_CLTHN/
├─ crates/
│  ├─ gta-formats/      Formate: naming, rsc7, ytd (+ ytd_write), ymt, meta, texture_format, fxmanifest (keine I/O-, DB- oder UI-Abhängigkeiten)
│  ├─ texture-tools/    Bildimport, BC-Kompression, Mipmaps, Dekodierung, DDS/PNG (nutzt gta-formats)
│  ├─ mcp-server/       MCP-Protokoll, Werkzeuge, Berechtigungen, Pläne, Audit-Log; stdio + HTTP (nutzt nur clothing-core)
│  └─ clothing-core/    Engine: project, db, import, catalog, validate, jobs, settings, fsutil, merge, shopmeta, testkit, texstudio, fixes, report, watch
│     ├─ tests/         Integrationstests (synthetische Resources)
│     └─ examples/      bench_import (reproduzierbarer Performance-Test)
├─ app/
│  ├─ src-tauri/        Tauri-Adapter: nur Commands → Engine, Events, Logging
│  └─ src/              React + Fluent UI v9 (Seiten, virtualisierte Listen, i18n de/en)
└─ docs/
```

Abhängigkeitsrichtung: `app` → `clothing-core` → `texture-tools` → `gta-formats`. Der MCP-Server (`crates/mcp-server`) hängt ebenfalls nur von `clothing-core` ab – keine doppelte Logik. Die App bindet ihn ein (HTTP-Endpunkt in der App, `--mcp-stdio`/`--mcp-http` für den Betrieb ohne Fenster). Schreibende Vorgänge beider Prozesse sind über Betriebssystem-Dateisperren (`clothing-core::locks`) gegeneinander abgesichert.

## 4. Kernkonzepte

### Projekte
Ordner mit `project.json` (Manifest), `project.db` (SQLite, WAL), `backups/`, `cache/`. Jedes Projekt hat eine eigene Datenbank. Importierte Dateien werden **referenziert, nicht kopiert und nie verändert**. Änderungen (Bezeichnungen, Import, Analyse) werden transaktional sofort gespeichert; es gibt keinen „ungespeicherten“ Zustand. Sicherungen nutzen die SQLite-Online-Backup-API (konsistent auch bei offener DB); vor jeder Wiederherstellung wird automatisch der aktuelle Stand gesichert, die Quelle wird per `quick_check` geprüft.

### Import
1. Discovery: `fxmanifest.lua`/`__resource.lua`-Ordner und lose Ordner mit `stream/` werden als Resource erkannt, verschachtelte Strukturen werden der jeweils tiefsten Resource zugeordnet.
2. Verarbeitung in einem **begrenzten Rayon-Pool** (Standard: Kerne−1, max. 8), in Blöcken à 256 Dateien; pro Block eine Transaktion, Fortschritt und Abbruchprüfung.
3. Pro Datei: BLAKE3-Hash, RSC7-Header, vollständige Dekompression (Integritätsprüfung), YTD-Texturliste. Dateien > 1 GB werden abgewiesen.
4. Inkrementell: unveränderte Dateien (Größe + mtime) werden übersprungen; gelöschte Dateien werden aus dem Index entfernt; nur geänderte Resources werden neu gruppiert.
5. Gruppierung: Dateinamen → `ItemKey (ped, collection, slot, drawable)`. Benutzerbezeichnungen bleiben über Neugruppierungen erhalten.

Nie werden alle Modelle/Texturen gleichzeitig geladen: Speicherbedarf ≈ Worker × größte Datei.

### Validierung
14 Regelgruppen als SQL über den Index (keine Datei-I/O), atomar in die Tabelle `issues` geschrieben. Jedes Problem hat Schweregrad (Kritisch, Fehler, Warnung, Optimierung, Info), stabilen Code, Parameter (für Lokalisierung), englische Meldung, konkreten Lösungsvorschlag, betroffene Dateien/Item.

### Jobs
`JobManager` startet Hintergrund-Threads, liefert gedrosselte Fortschrittsereignisse (≤ 10/s), unterstützt Abbruch und fängt Panics ab. Die UI erhält Events (`job-update`) und friert nie ein.

## 5. Bibliotheken und Lizenzen

Siehe [LICENSES.md](LICENSES.md).

## 6. Performance (reproduzierbar)

```powershell
cargo run --release -p clothing-core --example bench_import -- 10000 10
```

Messung auf dem Entwicklungsrechner (Windows 11, 8 Worker, NVMe), 10.000 Drawables + 100.000 YTDs = 110.000 Dateien:

| Schritt | Zeit |
|---|---|
| Erstimport | 12,8 s (≈ 8.600 Dateien/s) |
| Vollständige Analyse | 1,0 s |
| Erneuter Import ohne Änderungen | 3,8 s |
| Seitenabfrage (100 Zeilen, Offset 5.000) | 8,6 ms |
| Suche | 6,5 ms |
| Datenbankgröße | 81 MB |

Die synthetischen Dateien sind klein; gemessen wird der Indexierungs-Overhead. Bei realen 100-GB-Packs dominiert der Lese-/Hash-Durchsatz des Datenträgers (BLAKE3 ist nicht der Engpass).

Ein früherer Lauf zeigte 520 s für die Analyse (korrelierte Unterabfrage in der YMT-Regel); behoben durch CTE – genau dafür existiert der Benchmark.

## v0.3.0-rc.1

Im Core speichern outfits und organization zusätzliche Tabellen beim ersten Schreibzugriff. Bestehende Tabellen bleiben unangetastet. Änderungen prüfen Revisionen. Die UI speichert Ebenen in IndexedDB und übergibt das gerasterte PNG an texstudio. Dessen Prüfung vergleicht Index, Namen, Maße und Inhalt vor dem Ersetzen. OutfitScene nutzt den WebGL-Viewer mit getrennten Materialgruppen pro Datei.

## Entwicklungsbranch nach RC1

preview/clipping prüft statische Geometrie in GTA-Koordinaten. Der Resource Explorer gruppiert zuerst pro Kleidungsstück und anschließend pro Collection und Slot. archive gleicht den tatsächlichen Verzeichnisinhalt mit dem SQLite-Index ab und prüft beim Schreiben des ZIP-Archivs die Hashes. Die Manifest-Prüfsumme liegt in meta. Bereits vorhandene Projekte benötigen hierfür einen erneuten Import.
