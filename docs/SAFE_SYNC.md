# Safe Sync für FiveM (RC, nur Testsysteme)

Entscheidend ist der Zeitraum **nach dem Upload bis zum nächsten Start**. Dort muss ein Spieler ohne Cache weiterhin jedes Byte der beim Start registrierten Version abrufen können. Safe Sync lässt den aktiven Resource-Baum und den FXServer-Cache während des Uploads und anschließend unangetastet. Alle Spieler behalten bis zur Aktivierung die alte Version.

## Befund

[ResourceStreamComponent.cpp](https://github.com/citizenfx/fivem/blob/master/code/components/citizen-server-impl/src/ResourceStreamComponent.cpp) versucht einen Hardlink unter stream_cache/z plus SHA-1 zu erzeugen. Bei Erfolg setzt es loadDiskPath. [FilesHttpHandler.cpp](https://github.com/citizenfx/fivem/blob/master/code/components/citizen-server-impl/src/FilesHttpHandler.cpp) benutzt andernfalls onDiskPath. Überschreiben des Inhalts beschädigt im ersten Fall auch die verlinkten Bytes. Im zweiten kann selbst ein erfolgreicher Austausch des Dateinamens die neuen Bytes unter der alten Registrierung liefern. Bereits existierende Links, SMB und ein vorgeschalteter Downloadserver müssen separat geprüft werden. Der konkrete Auslieferungspfad auf NERO-V ist unbekannt.

[Durty Build Options](https://docs.gta.clothing/basics/essential-knowledge/build-options) beschreibt den Export in einen Ausgabeordner. [grzyClothTool BuildResourceHelper](https://github.com/grzybeek/grzyClothTool/blob/master/grzyClothTool/Helpers/BuildResourceHelper.cs) begrenzt das Aufräumen auf build_output und schreibt auch Dateien direkt. [FileHelper](https://github.com/grzybeek/grzyClothTool/blob/master/grzyClothTool/Helpers/FileHelper.cs) löscht teils vor dem Kopieren, [SaveHelper](https://github.com/grzybeek/grzyClothTool/blob/master/grzyClothTool/Helpers/SaveHelper.cs) sichert Projektstände. [BuildWindow](https://github.com/grzybeek/grzyClothTool/blob/master/grzyClothTool/Views/BuildWindow.xaml.cs) steuert den Build. Daraus folgt keine Zusage für die spätere Übertragung. Keine Übernahme von GPL-Code.

## Schreibwege in STAR

- sync.rs plante Delete und Copy mit Tempdatei. Ein Entfernen des Namens allein verändert bestehende Hardlinks im NTFS-Test nicht. Die konkrete Ursache des Produktionsfehlers ist daher offen. txn.rs prüft nun Sicherung, temporäre Datei und Ergebnis und ersetzt gleichnamige Paare ohne vorheriges Löschen. Wiederherstellung erfolgt ebenfalls über geprüfte temporäre Dateien. Auch der direkte Pull und die Variantenoperationen nutzen Transaktionen.
- Resource Builder, Merge, YMT-Generierung und Rücksicherung schreiben über merge.rs, neue temporäre Kopien oder fsutil::write_atomic. Texture Studio verwendet diese Funktion für YTD, Exporte und Restore. Die direkte Kopie im Studio ist eine lokale Sicherung. Auto-Fix benennt unter anderem per rename um. Der separate PNG-Helfer in texture-tools schreibt direkt. Keine dieser Einzeloperationen garantiert eine einheitliche aktive Serverversion.
- Lokale Projekte, Ausgaben, Editor, Auto-Fix, Restore und normale Direktkopien nur auf Arbeitskopien verwenden. Keine zweiten Werkzeuge auf das aktive Ziel schreiben lassen. Frühere beschädigte Caches werden nicht repariert.

## Einrichten

1. Einen vollständigen lokalen Resource-Ordner mit fxmanifest.lua oder __resource.lua und einen vorhandenen Zielordner derselben Resource in der Netzlaufwerkansicht verknüpfen. Ziel und Nachbarordner dürfen ausschließlich berechtigte Serveradministratoren beschreiben. Dateien im Upload können ausführbare Ressourcen enthalten. Keine fremden Shares, Symlinks, verschachtelten Laufwerke oder überlappenden Links verwenden.
2. Auf dem Server star-deploy außerhalb der Resources ablegen. Unter Windows die Prüfsumme mit SHA256SUMS.txt vergleichen. Unter Linux mit cargo build --release --locked -p clothing-core --bin star-deploy bauen. **Alle Startwege** müssen nach vollständigem Ende des alten FXServer und vor dem neuen Prozess den folgenden Schritt ausführen. Beispiel für PowerShell mit dem tatsächlichen lokalen Serverpfad.

```powershell
$ErrorActionPreference = 'Stop'
& 'C:\STAR\star-deploy.exe' prestart 'D:\server\resources\clothes'
if ($LASTEXITCODE -ne 0) { throw 'Safe Sync prüfen. Server bleibt gestoppt.' }
# Erst jetzt den bisherigen FXServer-Start ausführen
```

Ein txAdmin-interner Restart kann einen externen Wrapper umgehen. Ohne nachgewiesenen Hook bleibt ein Upload ausstehend. Kein automatischer Eingriff in txAdmin, server.cfg oder die Restartzeiten. Der Agent erkennt laufende Server nicht selbst. Niemals prestart oder rollback bei laufendem Server ausführen.

3. In STAR vergleichen, fremde Änderungen zuerst übernehmen oder Konflikte bewusst lokal auflösen. Safe Sync prüft die vollständigen Dateibäume, testet separat im Nachbarordner Austausch und Hardlink, zeigt Änderungen und Verlauf. Ein erfolgreicher Test sagt nichts über den tatsächlichen HTTP-Pfad. Bei fehlendem Hardlink bleibt das Verfahren auf die Aktivierung im Stillstand beschränkt. Direkt kopieren umgeht diese Trennung.
4. Für Restart bereitstellen. Im Nachbarordner .star-deploy-RESOURCE liegen Journal, Plan und BLAKE3-geprüfte Originale und neue Inhalte. Speicherplatz für beide Versionen bereithalten. Es erfolgt keine automatische Bereinigung. Nach Abbruch denselben Plan erneut bereitstellen. Vollständige geprüfte Blobs werden wiederverwendet. Bei pending ist der Upload abgeschlossen. Safe Sync erneut aufrufen, um die Prüfung und den Status zu aktualisieren.
5. prestart prüft alle Dateien, setzt Änderungen einzeln ein und prüft das Gesamtergebnis. Bei Fehler bleibt der Start gesperrt. Nach Beheben der Ursache prestart erneut ausführen. Während applying werden nur alte oder geplante Inhalte akzeptiert. rollback RESOURCE stellt den zuletzt aktiven oder teilweise eingespielten Plan wieder her. cancel RESOURCE verwirft die Freigabe vor Aktivierung. Erst nach erfolgreicher Prüfung starten. Kein atomarer Verzeichnistausch. Ein abgebrochener Upload lässt die aktive Fassung stehen. Die Sperre gilt zwischen kooperierenden STAR-Prozessen, externe Schreibzugriffe müssen ausgeschlossen sein. Keine Garantie gegen Stromausfall, defekte SMB-Sperren oder unzuverlässige Write-Caches.
6. MCP safe_sync mit Full listet Links, action status prüft, probe und stage erfordern apply_plan mit Bestätigung. MCP aktiviert keine Resource.

## Reproduktion

- cargo test --locked -p clothing-core --lib deploy:: prüft u. a. Konflikte, Prüfsummen, parallele Sperren, Wiederaufnahme nach teilweise ausgeführtem Plan und Hardlinks beider Versionen beim Rollback.
- cargo build --locked -p clothing-core --bin star-deploy. STAR_AGENT auf die erzeugte Datei, STAR_FX_EXE auf FXServer.exe und STAR_FX_BASE auf den lokalen Testdatenordner setzen. python scripts/test-fx-stream.py verwendet eine temporäre Kopie von resources/[test]/neroclothing_test und str_test_min.cfg mit lokalem Port 30125. Es braucht einen freien Port und eine gültige Testlizenz. Mehrere Starts können ein Lizenzlimit auslösen. Keine Konfiguration oder Assets einchecken.
- Windows/NTFS, echte Testdateien, laufender FXServer. Überschreiben brach SHA-1, Löschen und Neuerstellen sowie separater Austausch erhielten ihn. Nach Safe-Sync-Upload blieben Resource und alle geprüften Cache-Dateien gleich. Nach prestart und Neustart wurden geänderte sowie zusätzliche YDD/YTD im Cache geprüft. Die Testkopien prüfen Bytes, keine spielbaren Zuordnungen. Beim ersten Rollback fehlte im Test ein Cache-Eintrag, weiterer Start durch HTTP 429 der Lizenzprüfung begrenzt. Ohne gültigen Client verweigerte FXServer den Download mit HTTP 403.
- Manuelle Abnahme mit zwei Testprofilen und einem gültig gebauten Pack einschließlich YMT, Shop-Metadaten und Manifest. Vorher den Inhalt der Resource und stream_cache per SHA-1 protokollieren. Mit neuem Client verbinden, trennen, Upload vollständig abschließen, ohne Restart mit neuem Profil und anschließend mit geleertem Resource-Cache verbinden. Downloads im Clientprotokoll und alte Kleidung im Spiel prüfen. Den Versuch mit dem produktionsgleichen Proxy wiederholen. Laufendes Spiel und gespeicherte Caches anderer Nutzer unberührt lassen. Nach regulärem Start neue Prüfsummen und neue Kleidung kontrollieren. Danach bei gestopptem Server rollback und erneuten Kaltstart prüfen.
- Offen bleiben echte Client-Verbindungen, SMB mit Verbindungsabbruch und Dateisperren, Linux, kompletter Ordnerwechsel, Neustart mitten im realen Auftrag und die produktive Startintegration. Vor diesen Tests keine Produktionsfreigabe.

