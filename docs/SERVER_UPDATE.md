# Sicher auf Server aktualisieren (experimentell)

Aktualisiert ein vorhandenes Pack, während der Server läuft. Zu finden unter Projekte und an jeder Netzlaufwerk-Verknüpfung. Der neue Stand ist nach dem nächsten Serverneustart im Spiel. STAR startet den Server nie selbst neu.

## Ablauf

1. Beide Ordner werden per Prüfsumme verglichen: neu, geändert, unverändert, nur auf dem Server. Dateien, die nur auf dem Server liegen, bleiben liegen.
2. Die zu ersetzenden Dateien werden in den Änderungsordner der App gesichert (`changes\<Zeitstempel>_server-update`, mit Manifest `changes.json`) und geprüft.
3. Alles Neue wird nach `<Pack>\_tmp` kopiert und geprüft.
4. Direkt vor dem Austausch werden die Zieldateien erneut geprüft. Weicht eine ab, bricht das Update ab.
5. Umbenennen: zuerst neue Namen, dann Modelle und Texturen, dann Metadaten, die YMT zuletzt. Ein vorhandener Dateiinhalt wird nie beschrieben, auf Kopieren wird nie ausgewichen.
6. Alle Prüfsummen am Ziel werden kontrolliert, `_tmp` wird entfernt.

Schlägt etwas fehl, wird der alte Stand auf demselben Weg wiederhergestellt. Nach Absturz oder Verbindungsabbruch bietet die App beim nächsten Start „Fortsetzen“ oder „Zurücksetzen“ an. Ein abgeschlossenes Update lässt sich in einem geöffneten Projekt über den Sync-Verlauf rückgängig machen.

Die Prüfsummen sind BLAKE3, wie überall in STAR, nicht SHA-256.

## Grenzen

- **Der Schutz hängt am Hardlink des FXServer-Cache.** Liegen Pack und Cache nicht auf demselben Laufwerk des Servers, liefert FXServer direkt aus dem Pack ([Details](SAFE_SYNC.md#befund)). Dann erhalten neue Spieler nach dem Austausch neue Bytes zur alten Prüfsumme, und der Fehler tritt trotzdem auf. STAR kann das von außen nicht erkennen. In diesem Fall Safe Sync verwenden.
- Bereits beschädigte Cache-Dateien werden nicht repariert.
- Über SMB lässt sich eine Datei nicht ersetzen, solange sie jemand geöffnet hat. STAR versucht es je Datei 5 Sekunden lang und stellt danach den alten Stand wieder her.
- Startet der Server mitten im Austausch neu, kann er einen gemischten Stand laden.

## Andere Schreibwege

Temporäre Dateien von Direktkopie, Variantenverwaltung, Resource Builder, Texture Studio, Auto-Fix und Rückgängig liegen nicht mehr im `stream`-Ordner, sondern im Pack darüber oder in `_tmp`. Ersetzt wird überall per Umbenennen. „Direkt kopieren“ löscht weiterhin Dateien, die lokal gelöscht wurden.

## Tests

Automatisch, `cargo test -p clothing-core --lib update::`:

- Hardlinks auf ersetzte Dateien behalten den alten Inhalt, auch beim Rückgängigmachen.
- 200 Ersetzungen bei gleichzeitigem Lesen: keine halben Inhalte, keine Lesefehler.
- Abbruch beim Kopieren, gesperrte Datei mitten im Austausch, Änderung auf dem Server nach der Vorschau, unterbrochenes Update fortsetzen und zurücksetzen, Ziel nicht erreichbar.

Dieselben Tests über SMB, hier gegen die lokale administrative Freigabe gelaufen, nicht gegen einen entfernten Server:

```powershell
$env:STAR_UPDATE_UNC='\\localhost\C$'; cargo test -p clothing-core --lib update::
```

In der App mit isolierter Debug-Instanz: `node app/tests/server-update.mjs`.

**Offen, von Hand auf einem Testserver:**

- [ ] Update bei laufendem Server, danach mit geleertem Client-Cache joinen: Join klappt, alte Kleidung ist da.
- [ ] Server neu starten, wieder mit geleertem Cache joinen: neue Kleidung ist da.
- [ ] Beides mit einem Update, das `.ymt` und `.meta` ändert.
- [ ] Dasselbe über das echte Netzlaufwerk.

Bis dahin bleibt die Funktion als experimentell gekennzeichnet.
