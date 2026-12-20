# Messwerte Windows Legacy · 16.12.2026

Zwei lokale Release-Läufe mit `cargo run --release --locked -p clothing-core --example bench_import -- 25000 10 8 --preview`. Der zweite Stand hält die Cache-Verbindung offen und verwendet WAL. Es liefen weitere Entwicklungsaufgaben parallel.

| Messwert | Ausgangslauf | Zweiter Lauf |
|---|---:|---:|
| Erstimport von 275.000 Dateien | 31,40 s | 26,55 s |
| Validierung | 1,82 s | 2,39 s |
| Unveränderter Reimport | 6,31 s | 8,43 s |
| 100 Einträge ab 12.500 | 15,38 ms | 18,58 ms |
| Suche jbib_01 | 381,03 ms | 409,74 ms |
| 40 Modellbilder neu / Cache | 634,74 / 593,05 ms | 66,41 / 26,73 ms |
| 40 Texturbilder neu / Cache | 625,07 / 602,92 ms | 73,63 / 29,58 ms |
| Datenbank | 203 MiB | 203 MiB |

25.000 synthetische Modelldateien und 250.000 synthetische Texturdateien. Der Test misst Indexierung und Cache mit kleinen, einfachen Ressourcen. Er belegt weder flüssiges Scrollen bei realer Geometrie noch die Verarbeitung von 100 GB. GPU, Netzwerk, FiveM und automatische Upgrades wurden hier nicht gemessen.

## RC2 unter Windows

`cargo run --release --locked -p clothing-core --example bench_import -- 25000 10 8 --preview` erzeugte 275.000 kleine synthetische Dateien in 120,31 s. Import 23,79 s, Validierung 2,15 s mit vier Befunden, unveränderter Folgeimport 8,35 s. Katalogseite mit 100 Zeilen 21,83 ms, Suche 528,35 ms, SQLite 203 MB. Streaming-Bericht 3,53 s. 40 Modell-Thumbnails kalt 72,55 ms, warm 32,30 ms. Das misst weder 100 GB echter Inhalte noch die Bildrate der Galerie.
