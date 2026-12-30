# STAR Clothing Manager

[Abnahmestand und offene Anforderungen](docs/V030_STATUS.md)

[Entwicklungsstand v0.5.0 und Bedienung von Outfit Studio und Ebeneneditor](docs/OUTFIT_STUDIO.md)

Anwendung für Windows 11 und macOS (ab 10.13, Intel und Apple Silicon) zur Verwaltung, Analyse und (künftig) Bearbeitung und Erstellung von FiveM-Clothing-Packs. Ausgelegt auf sehr große Packs (> 10.000 Modelle, > 100.000 Texturen). Vollständig lokal: kein Konto, keine Cloud, keine Telemetrie.

- Kernlogik in Rust (`crates/`), Oberfläche mit Tauri 2 + Fluent UI v9 (Mica, Akzentfarbe, Hell/Dunkel, Deutsch/Englisch).
- [Resource Explorer und ZIP-Export im Entwicklungsbranch](docs/RESOURCE_MANAGEMENT.md)
- Architektur und Machbarkeit: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
- Was funktioniert und was nicht: [docs/LIMITATIONS.md](docs/LIMITATIONS.md)
- macOS (Installation, Mindestversion, Bauen): [docs/MACOS.md](docs/MACOS.md)
- Lizenzen: [docs/LICENSES.md](docs/LICENSES.md)

## Voraussetzungen

- Windows 11 (WebView2 ist vorinstalliert) oder macOS, siehe [docs/MACOS.md](docs/MACOS.md)
- Rust (stable, MSVC) und Node.js ≥ 20

## Entwickeln

```powershell
cd app
npm install
npx tauri dev
```

## Tests und Benchmark

```powershell
cargo test --workspace
cargo run --release -p clothing-core --example bench_import -- 10000 10
cargo run --release -p clothing-core --example bench_import -- 10000 10 8 --preview
```

## Showroom

**Showroom** stellt bis zu fünf Teile in einen fertig beleuchteten 3D-Raum (Laden, Behörde, Umkleide, Boutique oder Straße bei Nacht) und speichert davon ein PNG in 3840 × 2160. An der Wand steht der Projektname oder ein eigenes Logo (am besten PNG oder SVG mit durchsichtigem Hintergrund). Blender ist dafür nicht nötig.

Die Räume entstehen in `app/showroom/build_room.py`; das Skript baut einen Raum (`store`, `agency`, `locker`, `boutique` oder `street`) und schreibt die `.blend`-Datei sowie Modell und berechnetes Licht nach `app/src/assets`:

```powershell
& "C:\Program Files\Blender Foundation\Blender 5.3\blender.exe" --background --factory-startup --python app/showroom/build_room.py -- agency
```

## Kleidungsvorschau

Ein Klick auf ein Teil in **Kleidung** öffnet die Vorschau im Detailbereich. Die Seite startet als Galerie; über das Auswahlfeld in der Filterzeile lässt sie sich auf eine Liste umstellen (die Wahl bleibt gespeichert). Unter dem Modell oder der Textur lässt sich die YTD-Variante wechseln. Mit **Alt+Enter** öffnet sich die aktuelle Vorschau im Vollbild. Mit **0** wird die fokussierte Ansicht zurückgesetzt. In der Texturansicht zoomen **+/−** oder **Strg+Mausrad**, die Pfeiltasten und Ziehen verschieben das Bild.

Die Dateiformate, Rendering-Grenzen und reproduzierbaren Tests sind in [docs/LIMITATIONS.md](docs/LIMITATIONS.md#kleidungsvorschau) beschrieben.

## Release-Build (Installer)

```powershell
cd app
npx tauri build
```

## Meilensteine

Aktueller Plan und Vergleich mit anderen Tools: [docs/ROADMAP.md](docs/ROADMAP.md)

| # | Inhalt | Status |
|---|---|---|
| 1 | Foundation: Workspace, Core Engine, UI, Navigation, Projekte, SQLite, Jobs, Logging | fertig |
| 2 | Clothing Core: Import, Namensschema, Zuordnung, YTD und YMT (binär und XML) lesen/schreiben | technisch implementiert, im Spiel nicht bestätigt |
| 3 | Fehlerkorrektur, Kompression, Builder, Splitting | technisch implementiert, im Spiel noch nicht validiert: Builder, Splitting, neues Pack, YTD-Schreiben, Kompression, Auto-Fix (3 Stufen), Berichte, Live-Überwachung |
| 4 | Texture Studio, 3D-Vorschau, Outfits | Ebenen-Editor, Galerie, Outfit Studio, Freemode-Körper, UV-Ansicht und Marketing Studio implementiert. Hauttönung, Prop-Anker und YCD offen |
| 5 | MCP-Server, Git/GitHub/LFS, Plugins | MCP-Server technisch implementiert, automatisiert und mit Claude Code getestet (siehe [docs/MCP.md](docs/MCP.md)); Git/LFS, Plugins offen |
