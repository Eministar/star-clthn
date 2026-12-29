# Abnahme 0.3.0 · codex/v030

v0.3.0 ist die stabile Version. Schreibfunktionen sind im Spiel noch nicht bestätigt, deshalb zuerst mit Kopien testen. RC1 enthält den ersten Stand von Outfits, Suche, Organisation und Ebenen. RC2 ergänzt gewichtete Freemode-Posen, Gruppen und Masken, Schnellansicht, Streaming-Bericht, Inspector, Versionswahl und [Safe Sync](SAFE_SYNC.md). Keine Produktionsfreigabe.

| Bereich | Bereits vorhanden | Offene Abnahme |
|---|---|---|
| 1, 3, 4 | Legacy-Pfadsuche, offene RPF7-Archive, lokale YDD-Basisteile mit Kopf-, Haar- und Torsowahl, YFT mit Gewichten und prozeduralen Posen, gemeinsame Szene, Outfit-Revisionen, JSON und PNG | Haut, weitere Torso-Kombinationen, Prop-Anker und YCD |
| 2 | Virtuelle Galerie, Größenwahl, Mehrfachauswahl, eigene Bilder, PNG-Export, CPU-Renderer, Cache und Warteschlange | Interaktiver Lasttest mit 25.000 Teilen |
| 5 | Statische Schnittlinien, Körperoption, Fokus und Bericht | animierte Geometrie und Einordnung |
| 6 | Ebenen, Texte, Bilder, Formen, PNG, Live-Diffuse und Studio-Übernahme, Gruppen, Masken, Malwerkzeuge | Vorlagen, UV und Varianten |
| 7–10 | Gruppierte Katalogansicht, Merge-Pläne, ZIP mit Hashprüfung | Verwaltung, eigenständige Splits, Konfliktvergleich, persistente Builds, XML-YMT und Undo |
| 11–14 | Streaming-Bericht, Safe Sync mit Journal, Inspector-Sitzung | Profile, Git/LFS, echte Client-Abnahme |
| 15–16 | MCP-Tools, Fluent UI, Suchpalette | vollständige Aufgabenabdeckung, Panelsteuerung und Übersetzungen |
| 17–20 | Rust-Tests, WebView2-Test, Versionswechsel, 0.2.9-Projektkopie zweimal geöffnet | 100-GB-Test, Laufzeitdaten, FiveM, Installer-Upgrade und Freigabe |

## Archivprüfung

Geprüft wurden [rage-rpf](https://crates.io/crates/rage-rpf/0.5.1), [rpf-archive](https://crates.io/crates/rpf-archive/0.10.0) und [rage-engine-formats](https://docs.rs/rage-engine-formats/latest/rage_engine_formats/). Für die Legacy-Pipeline wird der MIT-lizenzierte RPF7-Leser von rage-rpf verwendet. Die erkannte lokale x64v.rpf trägt die NG-Kennung. Der optionale lokale CodeWalker-Adapter hat 3600 Einträge in beiden Unterarchiven indexiert. Der Windows-Test hat pro Geschlecht sechs Basisteile geladen. STAR extrahiert keine Schlüssel aus der ausführbaren Datei, umgeht keinen Schutz und liefert keine Spieldateien mit. Die Clip-Unterstützung der geprüften Enhanced-Bibliothek belegt keine Kompatibilität mit Legacy-YCD.
