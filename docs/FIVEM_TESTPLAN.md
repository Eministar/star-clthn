# FiveM-Spieltest

**Stand:** Keine von STAR erzeugte oder veränderte Datei ist bisher im Spiel bestätigt. Alle Prüfungen in `cargo test` sind Datei- und Strukturtests. Erst wenn die Testfälle unten im Spiel bestanden sind, gilt die jeweilige Funktion als FiveM-kompatibel. Ergebnisse bitte in die Tabelle am Ende eintragen.

## Vorbereitung

1. **Testserver statt Live-Server** verwenden. Eine Kopie des Packs anlegen, z. B. `neroclothing_6` → `neroclothing_6_startest`. Die Kopie bekommt eine eigene Sammlung erst, wenn sie neu erzeugt wird. Zum Anhängen genügt es, den Originalordner auf dem Testserver zu verwenden und vorher zu sichern.
2. Spieler-Ped: `mp_m_freemode_01` bzw. `mp_f_freemode_01`.
3. Nach jedem Testfall in STAR im Resource Builder auf **FiveM-Testressource** klicken und den Ordner `resources` des Testservers wählen. Es entsteht `star_clothing_test` mit den erwarteten Werten aus den YMTs.
4. In der `server.cfg` (oder Konsole):
   ```
   ensure neroclothing_6
   ensure star_clothing_test
   ```
   Nach Änderungen: `refresh`, `restart neroclothing_6`, `restart star_clothing_test`. Bei Kleidung ist ein Reconnect des Clients am zuverlässigsten.

## Befehle im Spiel (Chat oder F8)

| Befehl | Wirkung |
|---|---|
| `/startest` | Vergleicht für das aktuelle Geschlecht jede Sammlung: Anzahl Teile je Komponente/Prop-Anker, Anzahl Texturen je Teil, Gültigkeit laut Spiel. Ergebnis grün/rot im Chat. |
| `/starcoll <name>` | Sammlung für die folgenden Befehle wählen, z. B. `mp_m_neroclothing_6` |
| `/starwear <komp> <teil> <textur>` | Teil anziehen (lokale Nummer innerhalb der Sammlung), z. B. `/starwear 11 109 0` |
| `/starprop <anker> <prop> <textur>` | Prop aufsetzen, z. B. `/starprop 0 10 0` |
| `/starcycle <komp> <teil>` | Alle Texturen eines Teils nacheinander je 2 s zeigen |

Komponenten: 1 Maske, 3 Oberkörper, 4 Hose, 5 Tasche, 6 Schuhe, 7 Accessoire, 8 Unterhemd, 9 Weste, 10 Decals, 11 Oberteil. Prop-Anker: 0 Kopf, 1 Augen, 2 Ohren, 6 linkes Handgelenk, 7 rechtes Handgelenk.

**Lokal vs. global:** STAR und die Testbefehle verwenden *lokale* Nummern innerhalb der Sammlung (z. B. `jbib_109`). Kleidungsmenüs mit `SetPedComponentVariation` verwenden *globale* Nummern = alle vorher geladenen Sammlungen + lokale Nummer. Die globale Nummer hängt von Spielversion und Ladereihenfolge ab und ist deshalb kein Prüfkriterium.

`/startest` erkennt falsche Zählungen in der YMT und nicht ladbare Teile. Es erkennt **nicht**, ob eine Textur richtig aussieht. Dafür ist die Sichtprüfung (`/starcycle`) da: kein Lila/Schachbrett, kein unsichtbares Teil, keine Verformung.

## Testfälle

### T1 – Pack anhängen (Komponenten)
- STAR: Resource Builder → *Pack anhängen*, Quelle `KAITO PB-Visuals`, Ziel `neroclothing_6` → Vorschau → Anhängen.
- Erwartet in der Vorschau: `jbib_000 → jbib_109`, `jbib_001 → jbib_110`.
- Im Spiel (männlich): `/startest` → 0 fehlerhaft. `/starcoll mp_m_neroclothing_6`, `/starwear 11 109 0`, `/starwear 11 110 0` → beide Oberteile sichtbar und korrekt texturiert.
- Gegenprobe: `/starwear 11 108 0` (bestehendes Teil) sieht aus wie vorher.

### T2 – Textur an bestehendes Teil (uni)
- STAR: *Texturen hinzufügen* → Männlich, `jbib`, Nummer z. B. `0`, eine beliebige gültige `.ytd` wählen (z. B. aus KAITO) → Hinzufügen.
- Im Spiel: `/startest` → 0 fehlerhaft. `/starcycle 11 0` zeigt die bisherigen Texturen und am Ende die neue.

### T3 – Textur an Teil mit `_whi`-Texturen
- STAR: *Texturen hinzufügen* → Männlich, `lowr`, Nummer `0` (hat `lowr_diff_000_a_whi`). Die Vorschau muss einen Dateinamen auf `_whi.ytd` zeigen.
- Im Spiel: `/startest`, `/starcycle 4 0` → neue Textur erscheint.

### T4 – Prop-Textur
- STAR: *Texturen hinzufügen* → Männlich, `p_head`, Nummer `0`, eine `.ytd`.
- Im Spiel: `/startest`, `/starprop 0 0 1` → Hut mit neuer Textur.

### T5 – Rückgängig
- STAR: alle Einträge unter *Letzte Zusammenführungen* von oben nach unten rückgängig machen.
- Im Spiel nach Neustart: `/startest` → 0 fehlerhaft, Anzahl Teile wie vor T1.

### T6 – Neues Pack von Grund auf
- STAR: Resource Builder → *Pack anhängen* → „Neues Pack erstellen“, Name z. B. `star_test`, Speicherort = `resources` des Testservers, Quelle `KAITO PB-Visuals` → Vorschau → Anhängen.
- `ensure star_test` in der server.cfg.
- Im Spiel (männlich): `/startest` → Sammlung `mp_m_star_test` geladen, 0 fehlerhaft. `/starcoll mp_m_star_test`, `/starwear 11 0 0`, `/starwear 11 1 0`.

### T7 – Automatisches Splitting
- STAR: Ziel = Kopie eines Packs, *Erweiterte Optionen* → „Max. Teile je Slot“ auf die aktuelle Anzahl eines Slots setzen (z. B. 109 für jbib in neroclothing_6) → Vorschau muss „Neue Sammlungen: mp_m_…_2“ zeigen → Anhängen.
- Im Spiel: `/startest` → beide Sammlungen geladen, 0 fehlerhaft; `/starcoll mp_m_neroclothing_6_2`, `/starwear 11 0 0`.

### T8 – Shop-Meta
- Nach T1/T6 in einem Kleidungsmenü, das Shop-Metas liest (falls auf dem Server vorhanden), prüfen, ob die neuen Teile erscheinen. Nicht jedes Menü nutzt Shop-Metas; ein Fehlen ist dann kein Fehler von STAR.

### T9 – Von STAR geschriebene YTD
- Texture Studio: eine YTD eines Testpacks öffnen (Kopie!), „Alle optimieren“ mit Profil *Ausgewogen*, Speichern.
- Im Spiel: `/starcycle <komp> <teil>` → Textur sichtbar, kein Lila/Schachbrett, auf Entfernung kein Flimmern (Mipmaps).
- Dasselbe mit Profil *Qualität* (BC7).

### T10 – Bild als neue Variante
- Resource Builder → *Texturen hinzufügen*, als Datei ein PNG wählen → Vorschau → Hinzufügen.
- Im Spiel: `/startest`, `/starcycle` → neue Variante sichtbar.

### T11 – Automatische Korrekturen
- Kopie eines Testpacks importieren, *Fehleranalyse* → Stufe *Sicher* → Vorschau → Ausführen.
- Im Spiel: betroffene Teile mit `/starcycle` prüfen – Textur unverändert, auf Entfernung kein Flimmern.
- Dasselbe mit *Standard* (BC7, Zweierpotenz, Umbenennen) und *Maximal* (Verkleinern); danach *Rückgängig* und prüfen, ob die Originale wieder da sind.

## Ergebnisprotokoll

| Test | Datum | Spielversion (Build) | `/startest` | Sichtprüfung | Bemerkung |
|---|---|---|---|---|---|
| T1 | | | | | |
| T2 | | | | | |
| T3 | | | | | |
| T4 | | | | | |
| T5 | | | | | |
| T6 | | | | | |
| T7 | | | | | |
| T8 | | | | | |
| T9 | | | | | |
| T10 | | | | | |
| T11 | | | | | |

Bei Fehlern bitte die F8-Ausgabe von `/startest`, die Serverkonsole beim Start der Resource und die betroffene YMT (aus STARs Sicherungsordner) aufbewahren.
