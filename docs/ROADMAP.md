# Entwicklungsplan

Stand 23.12.2026, Basis v0.3.0-rc.2. Begriffe: **implementiert** = Code und Oberfläche vorhanden, **getestet** = automatisiert geprüft, **bestätigt** = in FiveM mit echtem Client gesehen. Bestätigt ist bisher keine Schreibfunktion.

## Vergleich

Grundlage sind nur die öffentlichen Seiten der Projekte (gelesen am 23.12.2026), keine eigenen Tests der Programme: [Durty Cloth Tool](https://gta.clothing/), [Build Options](https://docs.gta.clothing/basics/essential-knowledge/build-options), [grzyClothTool](https://github.com/grzybeek/grzyClothTool/releases), [Sollumz](https://github.com/Sollumz/Sollumz), [CodeWalker](https://github.com/dexyfex/CodeWalker).

| Funktion | Durty | grzy | STAR |
|---|---|---|---|
| Vorschau am Freemode-Ped | ja | ja | ja, ohne Prop-Anker und Hauttönung |
| Absatzhöhe, Haare unter Hüten | ja | ja | **fehlt** |
| YLD-Physik in der Vorschau | ja, mit Wind | ja | **fehlt**, nur Erkennung |
| Textur-/UV-Optimierung | ja | ja | Texturen ja, **UV fehlt** |
| Polygonreduktion, LOD-Erzeugung | ja | nicht dokumentiert | **fehlt**, braucht YDD-Writer |
| GLB-Export | ja (Ultimate) | nicht dokumentiert | **fehlt** |
| FiveM Enhanced | ja | ja | **fehlt** |
| Singleplayer | ja | ja | fehlt, nicht geplant |
| MCP-Server | nicht dokumentiert | ja | ja |
| Test im laufenden Spiel | Clothing Inspector | nicht dokumentiert | Inspector, unbestätigt |
| Getrennter Upload bis zum Neustart | nicht dokumentiert | nicht dokumentiert | Safe Sync, unbestätigt |

Sollumz und grzyClothTool stehen unter GPL-3.0. Deren Code wird nicht übernommen. Die CodeWalker-Lizenz ist vor jeder Nutzung über den bestehenden lokalen Adapter hinaus zu prüfen.

## Reihenfolge

Jeder Meilenstein ist für sich auslieferbar. Der nächste beginnt erst, wenn der vorige getestet ist.

| # | Ergebnis | Hängt ab von |
|---|---|---|
| 1 | „In FiveM testen“, Community, korrekte Doku | – (erledigt, Abnahme im Spiel offen) |
| 2 | **Spielabnahme**: Pack, YTD, Auto-Fix, Variantenwechsel und Safe Sync mit echtem Client | Nutzer am Spiel |
| 3 | Varianten-Generator: Farbvarianten und ein Logo auf viele Varianten, YMT und Shop-Meta über die vorhandene Transaktion | – (erledigt, Abnahme im Spiel offen) |
| 4 | UV-Overlay im Ebenen-Editor, UV-Export als PNG | – (erledigt) |
| 5 | Prop-Anker, Hauttönung, Absatzhöhe | GTA-Archive lokal einlesen (CodeWalker, .NET 8), sonst nicht prüfbar |
| 6 | Marketing Studio, erste Stufe: Mehrfachansicht, Hintergrund, Logo, Branding-Profil, Stapelexport | – (erledigt, weitere Stufen offen) |
| 7 | XML-YMT schreiben, Metadaten-Vergleich | – (erledigt, Abnahme im Spiel offen) |
| 7b | Sicheres Update bei laufendem Server | – (erledigt, [Joins auf dem Testserver offen](SERVER_UPDATE.md#tests)) |
| 8 | YDD-Writer mit Roundtrip, danach eingebettete Texturen und GLB | Meilenstein 2 |
| 9 | FiveM Enhanced, YLD lesen | echte Beispieldateien |

## Bewusst zurückgestellt

Plugins, Git/LFS, FBX, Model-Sculpting, PDF-Kataloge, 8K- und Videoexport, 3D-Logos und konfigurierbare Arbeitsbereiche. Sie lösen kein aktuell belegtes Problem und vergrößern die Fläche vor der Spielabnahme.

## STAR-Signatur

Der Auftrag widerspricht sich bei Marketingbildern: einmal „vollständig frei von STAR-Werbung“, einmal „STAR-Signatur standardmäßig aktiviert“. Umgesetzt ist die Signatur als Schalter, standardmäßig aus.
