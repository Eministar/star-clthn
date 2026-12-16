# Outfit Studio · Entwicklungsstand 3A/3B

Ein Projekt öffnen, dann in Kleidung über „+ Outfit Studio“ ein Teil übernehmen oder im Studio direkt suchen. Weitere Teile links auswählen. Pro Kategorie bleibt ein Teil aktiv. Ein anderes Geschlecht erfordert ein neues Outfit. Die Häkchen blenden Teile ausschließlich in der Vorschau aus. Vor einem Seitenwechsel speichern.

Die Szene kombiniert die echten YDD-Geometrien in ihrem gemeinsamen Koordinatensystem und ordnet jedem Modell seine eigenen YTD-Materialien zu. Freemode-Basiskörper, Skelett, Prop-Anker und YCD-Animation fehlen. Die installierte rage-formats-Bibliothek unterstützt hier keinen direkten RPF-Zugriff. Unter Einstellungen prüft STAR den GTA-V-Legacy-Pfad über FiveM, Standardordner oder manuelle Auswahl. Es werden keine Spielarchive kopiert.

Speichern legt projektlokale Daten in der zusätzlichen SQLite-Tabelle star_outfits ab. Nach einem Reimport prüft STAR die Zuordnung und die beim Import erfassten Inhalts-Hashes. Bei Änderungen muss das Teil erneut gewählt werden. JSON enthält Collection, lokalen Drawable-Index und den aus dem Buchstaben abgeleiteten Texturindex. Die tatsächliche Verfügbarkeit im Spiel ist ungeprüft. PNG exportiert die sichtbare Kombination. Beide Exporte erhalten keine globalen IDs.

Strg+K öffnet die Seitenauswahl und Katalogsuche im aktuellen Projekt. Beispiel: gender:male type:jbib resource:pack size:>1MB format:bc7. Weitere Filter sind collection: und error:. size: prüft einzelne Dateien. Das Sternsymbol merkt sich Suchregeln lokal je Projekt.
