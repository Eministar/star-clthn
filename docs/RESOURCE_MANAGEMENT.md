# Resource Explorer im Entwicklungsbranch

In Kleidung oder 3D-Vorschau „Resource Explorer“ öffnen. Der Pfeil neben der Resource lädt die Zusammenfassung aus dem Projektindex. Bei gleichen Namen hilft der Quellpfad. Unter einer Collection die gewünschte Kombination aus Geschlecht, Typ und Slot wählen. Die Pfadleiste führt eine Ebene zurück. Die Auswahl gilt für Galerie, kompakte Liste und Detailansicht. Die Filter enthalten eine Sortierung nach Anzeigename, lokaler Nummer oder Anzahl der Texturvarianten.

YDD und YTD zählen zugeordnete Dateien. Die Größe umfasst alle zugeordneten Dateien der Gruppe. Das Warnsymbol zählt Kleidungsstücke mit mindestens einem indexierten Befund. Der Wert der Resource schließt auch Dateien ohne Zuordnung ein. Eine erneute Validierung aktualisiert die Befunde.

Dieser Explorer ist lesend. Verschieben, Aufteilen und die automatische Anpassung von Metadaten sind hier noch nicht verfügbar. Für die bestehende Zusammenführung im Builder nur Kopien verwenden und das Mapping vor einer Übernahme prüfen.

## ZIP im Entwicklungsbranch nach RC1

Resources mit Manifest neu importieren, damit der Index auch dessen BLAKE3-Prüfsumme enthält. Im Resource Explorer die gewünschten Resources anhaken und ZIP auswählen. Jede Resource erhält ihren eigenen Unterordner im Archiv. Die Filter der Galerie beschränken den Export nicht.

Der Export unterstützt reine Clothing-Resources mit fxmanifest.lua oder __resource.lua sowie YDD, YTD, YLD, YMT und META. Er speichert die vorhandenen Bytes ohne erneute Kompression. Zusätzliche Skripte und nicht indexierte Dateien blockieren den Vorgang. Quelldateien bleiben unverändert. Bereits erfasste kritische Befunde und Fehler, abweichende Hashes, fehlende Dateien und doppelte Resource-Namen führen zum Abbruch. Die temporäre Datei wird erst nach Abschluss als neues ZIP bereitgestellt. Vor dem Export eine aktuelle Validierung ausführen. Die Prüfung ersetzt keinen Start in FiveM.

## Schnellansicht in RC2

Über die Startseite, Drag-and-drop oder nach Installation im Explorer über Öffnen mit lassen sich ZIP, YDD und YTD separat prüfen. Bei einer einzelnen Datei sucht STAR im selben Ordner passende Varianten. Das geöffnete Projekt wird dabei nicht zusammengeführt. Luan und VOID enthielten je zwei sichtbare Modelle mit insgesamt zwei bzw. drei Varianten. Der explizite ZIP-Import legt eine Arbeitskopie der unterstützten Clothing-Dateien an. Ordner mit entpackten Dateien sind ebenfalls möglich. RAR und 7z vorher entpacken.
