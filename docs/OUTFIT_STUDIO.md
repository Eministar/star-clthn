# Outfit Studio · Entwicklungsstand 3A/3B

Ein Projekt öffnen, dann in Kleidung über „+ Outfit Studio“ ein Teil übernehmen oder im Studio direkt suchen. Weitere Teile links auswählen. Pro Kategorie bleibt ein Teil aktiv. Ein anderes Geschlecht erfordert ein neues Outfit. Die Häkchen blenden Teile ausschließlich in der Vorschau aus. Vor einem Seitenwechsel speichern.

Die Szene kombiniert die echten YDD-Geometrien in ihrem gemeinsamen Koordinatensystem und ordnet jedem Modell seine eigenen YTD-Materialien zu. Im Entwicklungsbranch sind die Freemode-Basisteile aus GTA V Legacy in Ruhepose verfügbar. Prop-Anker und YCD-Animation fehlen noch. Unter Einstellungen prüft STAR den GTA-V-Legacy-Pfad über FiveM, Standardordner oder manuelle Auswahl. Es werden keine Spielarchive kopiert.

Speichern legt projektlokale Daten in der zusätzlichen SQLite-Tabelle star_outfits ab. Nach einem Reimport prüft STAR die Zuordnung und die beim Import erfassten Inhalts-Hashes. Bei Änderungen muss das Teil erneut gewählt werden. JSON enthält Collection, lokalen Drawable-Index und den aus dem Buchstaben abgeleiteten Texturindex. Die tatsächliche Verfügbarkeit im Spiel ist ungeprüft. PNG exportiert die sichtbare Kombination. Beide Exporte erhalten keine globalen IDs.

Strg+K öffnet die Seitenauswahl und Katalogsuche im aktuellen Projekt. Beispiel: gender:male type:jbib resource:pack size:>1MB format:bc7. Weitere Filter sind collection: und error:. size: prüft einzelne Dateien. Das Sternsymbol merkt sich Suchregeln lokal je Projekt.

## Ebeneneditor (3C)

In der 3D-Vorschau eine Variante wählen, Texture Studio öffnen und den Ebeneneditor starten. Unterstützt sind Texturen bis 4096 Pixel Kantenlänge. Die 3D-Ansicht setzt eine passende externe Diffuse-Textur voraus. Änderungen auf der Zeichenfläche wirken sich erst nach Bestätigung auf das offene Studio-Dokument aus. Dabei gilt das gewählte Kompressionsprofil. Erst das Speichern der YTD schreibt die Kleidung auf die Platte.

Text, Rechteck, Ellipse und PNG-, JPEG- oder WebP-Bilder hinzufügen. Die gewählte Ebene durch Ziehen verschieben. Sperre, Sichtbarkeit, Reihenfolge, Größe, Drehung, Spiegelung, Deckkraft und Mischmodus je Ebene einstellen. PNG exportiert die aktuelle Ansicht ohne Hilfsraster. „Ebenen speichern“ legt den Entwurf lokal in WebView2 ab. „Öffnen“ benötigt denselben Pfad, Texturennamen, Inhalt und dieselben Maße. Nach dem Überschreiben der Basis ist der Entwurf nur mit dem wiederhergestellten Original erreichbar. Deshalb das Original aufbewahren.

### Direkt auf dem Modell

Der kurze Weg ist „Logo oder Text“ in der Kleidungsvorschau. Neue Bilder, Texte und Formen liegen dann auf der Oberfläche statt flach in der Textur. Gespeichert werden Mittelpunkt, Richtung und Größe im Modellraum. `app/src/components/decal.ts` berechnet daraus für jedes Pixel der Textur die Stelle im Bild, Dreieck für Dreieck. Damit stimmen Nähte sowie gedrehte und gespiegelte Bereiche. Abgewandte Flächen und das Innenfutter bleiben frei.

„Auf dem Modell platzieren“ schaltet je Ebene zwischen Oberfläche und flacher Textur um. Teilen sich zwei Stellen dieselben Pixel, erscheint das Element an beiden. STAR zeigt dazu einen Hinweis. Verhindern lässt es sich nur mit geänderten UVs im Modell. Malebenen liegen weiterhin in der Textur, der Pinsel trifft am Modell aber die richtige Stelle.

„Speichern“ legt das Design als neue Farbe an oder ersetzt die geöffnete. Beides läuft über denselben Plan wie „Farben bearbeiten“, mit Sicherung und Rückgängig. Gehört das Teil zu keiner Collection oder enthält die YTD mehrere Texturen, steht dort „Ins Studio übernehmen“. Formen, Entwürfe, PNG und die 2D-Textur liegen unter „Mehr“.

`node tests/decal.mjs` prüft die Berechnung ohne App, `node tests/design-on-model.mjs` den ganzen Weg in einer isolierten Debug-Instanz.

## Skelett in der Freemode-Vorschau

„Skelett“ zeigt die Knochen der lokalen YFT in der Grundpose als türkisfarbene Linien. Die Zahl daneben gibt die Anzahl geladener Knochen an. Bei der getesteten Steam-Legacy-Installation sind es jeweils 128. STAR liest die Hierarchie und berechnet die Positionen aus den lokalen Drehungen, Verschiebungen und Skalierungen. Die Linien dienen der Orientierung. Bei vorhandenen Gewichten steuert das Rig die Kleidung mit prozeduralen Posen und einer Zeitleiste. Die Schnittprüfung bleibt statisch.

Für die Steam-Installation genügt der lokale CodeWalker-Index. Bei einer eigenen entpackten Quelle gehören `mp_m_freemode_01.yft` und `mp_f_freemode_01.yft` direkt neben die gleichnamigen Modellordner im konfigurierten Freemode-Verzeichnis.

## Windows-Test

Debug-Build mit eigenem STAR_TEST_DATA_DIR, WEBVIEW2_USER_DATA_FOLDER und WebView2-Debug-Port 9331 starten. STAR_PREVIEW_SAMPLES auf eine Kopie mit stream, genau einem weiblichen feet_000 und teef_000 derselben Collection samt YTDs setzen. In app den Befehl `node tests/outfit-layers.mjs` ausführen. Der Test prüft Auswahl und getrennte Varianten im gespeicherten Outfit, zwei Ebenen mit erneutem Laden, Übergabe des Canvas an das Studio über Tauri, Undo und unveränderte Quelldateien. Im Entwicklungsbranch prüft er zusätzlich den ZIP-Export bei vorhandenem Manifest, die abgewiesene Speicherung der Schuhtextur als Kette sowie das Speichern und Wiederöffnen einer separaten Schuh-YTD. Er prüft keine Ingame-Darstellung und keinen produktiven Schreibvorgang.

## Galerie nach RC1

In der 3D-Vorschau die Kachelgröße und den Bildtyp über das Zahnrad einstellen. Ein Rechtsklick öffnet das Menü für Vorschau, Texture Studio und eigene Titelbilder. STAR legt ein PNG oder JPEG als verkleinertes Bild im Projekt ab. Es erscheint im Modus „Automatisch“. Einzelne Varianten verwenden weiterhin ihre eigene Textur. Ein Reimport behält das Titelbild bei unverändertem Quellpfad und gleicher GTA-Identität.

Mit Strg+Klick bis zu 500 Teile markieren. Über „PNG“ die Auswahl vorbereiten, als einzelne Bilder in einen Ordner schreiben oder alle zugehörigen Texturvarianten exportieren. Die Obergrenze liegt bei 20.000 Varianten pro Auftrag. Der Export überspringt bereits vorhandene Dateien und meldet das Ergebnis mit der Anzahl erfolgreicher Bilder über den Auftragsstatus. Beim Abbrechen bleiben bereits erstellte Bilder erhalten. Ohne aktivierten Cache hat die Vorbereitung keinen dauerhaften Effekt.

## Organisation

In den Kleidungsdetails „☆ Tags“ öffnen. Tags durch Leerzeichen oder Kommas trennen. In der Listenansicht mit Strg+Klick mehrere Einträge markieren und oben Tags gemeinsam hinzufügen oder entfernen. Die Farbe ergibt sich aus dem Namen. Die Regeln tag:FIB, favorite:true, resolution:>2048 und edited:7d lassen sich kombinieren. Die letzte Regel prüft Änderungen der Organisationsdaten in den vergangenen sieben Tagen. Die Zuordnung setzt denselben Quellpfad und dieselbe GTA-Identität voraus.

## Entwicklungsbranch nach RC1

„Clipping“ prüft 2 bis 16 sichtbare Modelle in der ersten LOD-Stufe. Rote Linien zeigen strikte Dreiecksschnitte in den ursprünglichen Modellkoordinaten, auch hinter sichtbaren Flächen. Berührungen, koplanare Bereiche, Selbstüberschneidungen, Animation, Körper und verdeckte Bereiche im Spiel werden nicht bewertet. 250.000 Dreiecke sind die Obergrenze. Nach 25 Millionen Paarprüfungen oder 4096 Treffern zeigt die App ein Teilergebnis. JSON berechnet den Bericht neu und schreibt eine neue Datei.

Unter „Rendering und Materialien“ im Einzelmodell einen Shader auswählen. Ausblenden, Farbe, Glanz, Deckkraft und Alpha-Schwelle verändern die Phong-Vorschau. „Original“ deaktiviert die Testwerte. Der Wechsel der Variante oder LOD verwirft sie. Es wird keine YDD geschrieben.

## Freemode in der Entwicklung nach RC1

Unter Einstellungen einen lokalen Ordner mit streamedpeds_mp.rpf (offen) oder den Unterordnern mp_m_freemode_01 und mp_f_freemode_01 auswählen. Ohne separate Quelle wird mods/x64v.rpf oder x64v.rpf aus Legacy geprüft. Der Leser unterstützt offene RPF7-Verzeichnisse und unkomprimierte Unterarchive. Verschlüsselte Verzeichnisse werden abgelehnt.

Im Outfit Studio „Freemode“ aktivieren. Der erste Artikel bestimmt das Geschlecht. head, uppr, lowr und feet werden ergänzt, sofern kein sichtbarer Artikel den Slot belegt. Beispiel für das erwartete Format ist head_000_r.ydd mit head_diff_000_a_whi.ytd. Torso wählt den lokalen uppr-Index, YTD den Variantenbuchstaben. Dies ersetzt keine Hauttönung. Für kompatible Teile gibt es Stand, T-Pose, Sitzen, Gehen und Sprint. Prop-Anker fehlen. Das Fadenkreuz zentriert jeweils den nächsten Schnitt. Körperoptionen gelten nur für die Vorschau. Die lokale Legacy-Vorschau wurde mit echten Basisteilen geprüft.

## Steam Legacy und CodeWalker

In den Einstellungen GTA V automatisch erkennen lassen. „Mit CodeWalker einlesen“ öffnet eine native Dateiauswahl. Nur die CodeWalker.Core.dll aus der eigenen vertrauenswürdigen CodeWalker-Installation auswählen. Sie wird zusammen mit den dortigen SharpDX-Abhängigkeiten in einem lokalen .NET-8-Prozess ausgeführt. Er öffnet x64v.rpf lesend. STAR speichert Eintragsnamen, Offsets und Dateiflags im lokalen Vorschauordner. Die DLL wird weder installiert noch beim Start automatisch ausgeführt. Nach einer Änderung des Spielarchivs den Index aktualisieren. Ein separat eingestellter Freemode-Ordner hat Vorrang.

Bei vorhandenem Index liest die Vorschau Kopf, Haare, Arme, Oberteil, Hose und Schuhe automatisch passend zum Geschlecht. Kopf, Haare und Torso sind im Viewer auswählbar. Die Buchstaben ändern nur Hose und Schuhe. Die Auswahl der Basisteile gilt für die aktuelle Vorschau. Die Hautfarbe des gesamten Körpers wird nicht angeglichen. Sichtbare Kleidung ersetzt die jeweiligen Basisteile. Die Schnittprüfung lässt Überschneidungen zwischen zwei Standardteilen aus. Die Zahl der Schnittlinien zählt Dreieckspaare und entspricht keiner Fehleranzahl. Ein nicht standardisierter Diffuse-Name kann für die Vorschau über übereinstimmende Normal- und Specular-Slots auf eine einzelne passende YTD-Textur abgebildet werden. Die App kennzeichnet dies und schreibt dabei keine Änderung.
