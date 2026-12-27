# Verwendete Bibliotheken und Lizenzen

Alle Abhängigkeiten sind Open Source unter permissiven Lizenzen. Es werden keine proprietären Spielassets mitgeliefert und kein Code aus GTA V verwendet.

## Rust

| Crate | Zweck | Lizenz |
|---|---|---|
| tauri 2, tauri-build, tauri-plugin-dialog, tauri-plugin-opener | Desktop-Shell, native Dialoge, Explorer | MIT / Apache-2.0 |
| rusqlite (feature `bundled`, `backup`) + SQLite | Projektdatenbank | MIT; SQLite: Public Domain |
| rayon | Begrenzter Worker-Pool | MIT / Apache-2.0 |
| blake3 | Datei-Hashes | CC0-1.0 / Apache-2.0 |
| flate2 (miniz_oxide) | RSC7-Deflate | MIT / Apache-2.0 |
| walkdir | Verzeichnis-Scan | MIT / Unlicense |
| serde, serde_json | Serialisierung | MIT / Apache-2.0 |
| thiserror | Fehlertypen | MIT / Apache-2.0 |
| uuid, chrono, dirs | IDs, Zeit, Standardpfade | MIT / Apache-2.0 |
| tracing, tracing-subscriber, tracing-appender | Logging | MIT |
| winreg | Windows-Akzentfarbe | MIT |
| core-js, resize-observer-polyfill | Polyfills, nur im macOS-Build | MIT |
| image (png, jpeg/zune-jpeg, tga, bmp, webp/image-webp) | Bildimport, PNG-Export | MIT / Apache-2.0 |
| intel_tex_2 + ispc_rt (Intel ISPC Texture Compressor, vorkompilierte Kernel) | BC1/BC3/BC5/BC7-Kompression | MIT / Apache-2.0 |
| bcdec_rs | BC-Dekodierung (Vorschau, PNG-Export) | MIT |
| rage-formats, rage-render | Nativer YDD-Reader und CPU-Rendering für MCP und Thumbnails | Unlicense |
| tokio (sync) | Begrenzung paralleler Tauri-Vorschauarbeit | MIT |
| ddsfile | DDS lesen/schreiben | MIT |
| base64 | Vorschaubilder an die UI | MIT / Apache-2.0 |
| notify | Live-Überwachung der Quellordner | CC0-1.0 |
| tempfile (nur Tests) | Testverzeichnisse | MIT / Apache-2.0 |

## Frontend

| Paket | Zweck | Lizenz |
|---|---|---|
| @fluentui/react-components, @fluentui/react-icons | Fluent 2 Komponenten, Fluent System Icons | MIT |
| @tanstack/react-virtual | Virtualisierte Listen | MIT |
| react, react-dom | UI | MIT |
| three | Interaktiver WebGL-Viewer | MIT |
| playwright-core (nur Tests) | WebView2-Integrationstests | Apache-2.0 |
| @tauri-apps/api, plugin-dialog, plugin-opener | Bridge zur Rust-Seite | MIT / Apache-2.0 |
| vite, typescript, @vitejs/plugin-react (Build) | Build-Werkzeuge | MIT / Apache-2.0 |

## Referenzen für GTA-Dateiformate (kein Code übernommen)

| Projekt | Nutzung | Lizenz / Hinweis |
|---|---|---|
| CodeWalker (dexyfex) | Referenz für RSC7-Page-Flags, `grcTexture`-Layout, künftig YMT/YDD | Lizenz vor jeder Code-Übernahme erneut prüfen; bisher nur Strukturwissen verwendet |
| Sollumz | Referenz für XML-Repräsentationen | GPL-3.0 – **kein Code übernehmen**, nur Formatwissen |
| docs.gta.clothing (Durty Cloth Tool) | Funktionale Referenz | Closed Source, keine Code-Nutzung |

## Geplante Abhängigkeiten (noch nicht eingebunden)

| Crate | Zweck | Lizenz |
|---|---|---|
| image_dds / intel_tex_2 / bcdec_rs | BC1–BC7-Kompression und -Dekodierung | MIT / Apache-2.0 |
| image | PNG-Import/Export | MIT / Apache-2.0 |
| rmcp | MCP-Server (offizielles Rust-SDK) | MIT / Apache-2.0 |
| wgpu | 3D-Vorschau (falls nativ statt WebGL) | MIT / Apache-2.0 |
| zip | ZIP-Export | MIT |
| git-CLI (extern, optional) | Git/GitHub/LFS | GPL-2.0 (separates Programm, nicht gelinkt) |

## v0.3.0-rc.1

Keine neuen Laufzeitabhängigkeiten. Die Zeichenfläche nutzt Canvas 2D und lokal installierte Schriften. Der Build enthält keine GTA-Modelle, Spielarchive, kopierten Testdateien oder Schriften.

## Entwicklungsbranch nach RC1

Der ZIP-Export verwendet zip 9.9.0 (MIT) und tempfile (MIT oder Apache-2.0) als Laufzeitabhängigkeiten.

Der offene RPF7-Lesepfad nutzt [rage-rpf 0.5.1](https://crates.io/crates/rage-rpf/0.5.1) unter MIT. STAR liefert weder Schlüssel noch Spieldateien mit.
