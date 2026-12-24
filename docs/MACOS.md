# macOS

Ein Paket für alle Macs: Die App ist ein Universal Binary für **Intel (x86_64)** und **Apple Silicon (arm64)**.

## Systemvoraussetzungen

| macOS | Stand |
|---|---|
| 12 Monterey und neuer | voller Funktionsumfang |
| 10.13 High Sierra bis 11 Big Sur | Mindestversion; **keine interaktive 3D-Ansicht**: Das System-WebKit kennt dort kein WebGL 2. Galerie und Vorschaubilder rendert der Rust-Kern, sie brauchen es nicht. |

Älter als 10.13 geht nicht: Das ist die Untergrenze von Tauri.

Die Oberfläche nutzt das WebKit des Systems, das so alt ist wie das System selbst. Deshalb werden macOS-Builds auf Safari-11-Syntax umgerechnet und enthalten Polyfills (`app/src/mac/legacy.ts`). Windows-Builds enthalten sie nicht.

**Prüfstand:** Die CI ist so eingerichtet: Sie baut die App, testet auf Apple Silicon und Intel (macOS 15), startet sie und prüft, dass die Intel-Binärdatei nur Bibliotheken voraussetzt, die es unter 10.13 gibt (`scripts/check-macos.sh`). Das Fehlen neuer Browserfunktionen wird simuliert (`app/tests/mac-ui.mjs`). Auf einem echten Mac mit macOS 10.13 bis 14 wurde die App **noch nicht** getestet.

## Installieren

1. DMG öffnen und die App in „Programme“ ziehen.
2. Die App ist nur ad hoc signiert und nicht von Apple beglaubigt. Beim ersten Start warnt macOS deshalb:
   - bis macOS 14: Rechtsklick auf die App → **Öffnen** → **Öffnen**
   - ab macOS 15: einmal starten, dann **Systemeinstellungen → Datenschutz & Sicherheit → Dennoch öffnen**

Ohne diese Warnung geht es nur mit einem Apple-Developer-Konto (kostenpflichtig) für Signatur und Beglaubigung.

Daten liegen in `~/Library/Application Support/StarClothingManager`, neue Projekte in `~/Documents/Clothing Projects`.

## Oberfläche

Auf dem Mac sieht die App wie eine Mac-App aus: durchscheinende Seitenleiste, Fensterknöpfe und Titel in der Symbolleiste, San Francisco, Systemakzentfarbe, Mac-Bedienelemente, Menüleiste. Die Regeln stehen in `app/src/mac/` und gelten nur unter `html.mac`; Windows bleibt unverändert. Fenster und Paket beschreibt `app/src-tauri/tauri.macos.conf.json`.

| Kürzel | Funktion |
|---|---|
| ⌘N / ⌘O | Neues Projekt / Projekt öffnen |
| ⌘1 … ⌘9 | Seite wechseln |
| ⌘, | Einstellungen |
| ⌃⌘S | Seitenleiste ein- und ausblenden |

## Bauen

Nur auf einem Mac möglich (Xcode Command Line Tools, Rust, Node.js ≥ 20):

```bash
rustup target add x86_64-apple-darwin aarch64-apple-darwin
cd app && npm install
npx tauri dev
npx tauri build --target universal-apple-darwin
```

Ohne Mac: In GitHub unter Actions → CI → „Run workflow“ entsteht das DMG als Artefakt `macos-app`. Releases enthalten es automatisch, siehe [UPDATES.md](UPDATES.md).
