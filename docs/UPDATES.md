# Automatische Updates

Status: **technisch implementiert.** Getestet sind:
- Unit-Tests.
- Ein lokaler Update-Durchlauf zwischen zwei Testversionen (Ergebnis in Abschnitt 6).

**Noch nicht getestet** ist ein Update zwischen zwei Versionen, die über GitHub veröffentlicht wurden. v0.3.0-rc.1 bleibt als Vorabversion vom stabilen Updatekanal ausgeschlossen. Das Upgrade von 0.2.9 ist noch zu prüfen. Solange dieser Test nicht erfolgreich war, gilt die Update-Funktion über GitHub als nicht bestätigt.

## 1. Funktionsweise

```
git tag v0.2.1 → GitHub Actions (release.yml)
    → parallel: Tests | Build + NSIS-Installer + Signatur (minisign) als Release-Entwurf
    → Windows grün → Entwurf wird veröffentlicht (*-setup.exe, .sig, latest.json, SHA256SUMS.txt)
    → macOS-Tests grün → Universal-App wird ergänzt (*_universal.dmg, *_universal.app.tar.gz, .sig, latest.json, SHA256SUMS.txt)
git push auf main → GitHub Actions (ci.yml)
    → Typprüfung + Tests, hält die Build-Caches für das nächste Release warm
App (Start oder "Nach Updates suchen")
    → https://github.com/<owner>/<repo>/releases/latest/download/latest.json
    → neuere Version? → herunterladen → Signatur prüfen → Installer (passiv) → Neustart
```

- Es wird das offizielle Plugin `tauri-plugin-updater` verwendet. Die Weboberfläche hat keinen direkten Zugriff darauf. Sie ruft nur vier eigene Befehle auf: `update_status`, `update_check`, `update_install` und `update_set_prefs`.
- Die **Update-Quelle wird beim Build festgelegt**. Im Workflow ist das `STAR_UPDATE_REPO = ${{ github.repository }}`. Lokale Builds ohne diese Variable suchen nicht nach Updates. Die App zeigt dann "Dieser Build hat keine Update-Quelle".
- Angeboten wird nur das **neueste reguläre Release**. Tags mit Zusatz wie `v0.2.0-rc.1` werden als Pre-Release veröffentlicht und nicht automatisch verteilt.
- Ein Update wird nur installiert, wenn seine Signatur zum öffentlichen Schlüssel in `app/src-tauri/tauri.conf.json` (`plugins.updater.pubkey`) passt. Beschädigte oder falsch signierte Pakete lehnt das Plugin vor der Installation ab.
- Erhalt der Daten:
  - Projekte liegen in eigenen Ordnern.
  - Einstellungen, Projektliste, Sicherungen, MCP-Protokoll und Update-Einstellungen liegen in `%APPDATA%\StarClothingManager` (macOS: `~/Library/Application Support/StarClothingManager`).
  - Der Installer ersetzt nur die Programmdateien. Diese Ordner fasst er nicht an.
- Läuft gerade eine Aufgabe (Import, Build …), wird das Update nicht gestartet.
- Unter macOS ersetzt der Updater die App durch das signierte Paket `*_universal.app.tar.gz` (Intel und Apple Silicon) und startet sie neu. Dafür muss sie in „Programme“ liegen, nicht im geöffneten DMG. Ein Update unter macOS wurde **noch nicht** durchgespielt.
- Unter Windows läuft der Installer im passiven Modus: Er zeigt nur einen Fortschrittsbalken. Danach startet die App neu.

## 2. Einstellungen in der App

**Einstellungen → Updates**, im Stil der Windows-Update-Seite:
- Status, installierte und verfügbare Version, Zeitpunkt der letzten Suche.
- Release Notes der neuen Version.
- "Nach Updates suchen" und "Herunterladen und installieren", mit Fortschrittsanzeige und den Phasen Download, Signaturprüfung und Installation.
- Fehler werden verständlich erklärt, mit "Erneut versuchen" und aufklappbaren technischen Details.
- Schalter "Beim Start nach Updates suchen" (Standard: an) und "Updates automatisch installieren" (Standard: aus).
- Gespeichert wird in `%APPDATA%\StarClothingManager\updater.json`.

## 3. Einmalige Einrichtung

### 3.1 Repository
Eingerichtet: **https://github.com/Eministar/star-clthn** (öffentlich, Remote `origin`). Die Commit-Historie verwendet die anonyme GitHub-Adresse (`…@users.noreply.github.com`).

**Öffentlich oder privat**
- Die App lädt `latest.json` und das Installationspaket ohne Anmeldung herunter. Dafür müssen die **Releases öffentlich** erreichbar sein.
- Bei einem privaten Quellcode-Repository gibt es zwei Möglichkeiten:
  - ein zweites, öffentliches Repository nur für Releases (dann `STAR_UPDATE_REPO` im Workflow auf dieses Repository setzen und mit einem Token dorthin veröffentlichen),
  - oder einen eigenen Update-Server.
- **Zugangstokens im Programm sind ausdrücklich nicht vorgesehen.** Jeder Nutzer könnte sie auslesen.

### 3.2 Updater-Signaturschlüssel (Pflicht)
Eingerichtet: Beide Secrets sind im Repository hinterlegt (gesetzt am 09.12.2026). Das Schlüsselpaar liegt **außerhalb des Repositorys**:

| Datei | Inhalt | Wohin |
|---|---|---|
| `%USERPROFILE%\.tauri\star-clothing-updater.key` | privater Schlüssel (verschlüsselt) | **nur** GitHub-Secret `TAURI_SIGNING_PRIVATE_KEY` |
| `%USERPROFILE%\.tauri\star-clothing-updater.password.txt` | Passwort des privaten Schlüssels | **nur** GitHub-Secret `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |
| `%USERPROFILE%\.tauri\star-clothing-updater.key.pub` | öffentlicher Schlüssel | steht bereits in `tauri.conf.json` |

Secrets anlegen: Repository → Settings → Secrets and variables → Actions → New repository secret. Oder mit der GitHub CLI:

```powershell
Get-Content "$env:USERPROFILE\.tauri\star-clothing-updater.key" -Raw | gh secret set TAURI_SIGNING_PRIVATE_KEY
```
```powershell
Get-Content "$env:USERPROFILE\.tauri\star-clothing-updater.password.txt" -Raw | gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD
```

Regeln:
- Den privaten Schlüssel **sichern**, z. B. im Passwort-Manager. Geht er verloren, kann keine installierte Version mehr ein Update annehmen. Alle Nutzer müssten dann einmal manuell neu installieren.
- Den privaten Schlüssel nie committen, nie in Logs ausgeben und nie in die App einbauen. `.gitignore` schließt `*.key`, `*.pem`, `*.pfx` und `*password*.txt` aus.
- Neu erzeugen, falls nötig: `npx tauri signer generate -w "$env:USERPROFILE\.tauri\star-clothing-updater.key"`. Danach den neuen `.pub`-Inhalt in `tauri.conf.json` eintragen. Installationen mit dem alten Schlüssel nehmen Updates mit dem neuen Schlüssel **nicht** an.

### 3.3 Tauri-Update-Signatur und Windows-Code-Signatur
Das sind zwei unabhängige Dinge:

| | Tauri-Update-Signatur | Windows-Code-Signatur (Authenticode) |
|---|---|---|
| Zweck | Die App prüft, dass ein Update vom Herausgeber stammt und unverändert ist | Windows/SmartScreen zeigt einen Herausgeber an; weniger Warnungen |
| Pflicht | **Ja**, ohne sie installiert der Updater nichts | Nein, optional |
| Schlüssel | kostenloses minisign-Schlüsselpaar (oben) | kostenpflichtiges Zertifikat (OV/EV) oder Azure Trusted Signing |
| Status | eingerichtet | **nicht eingerichtet**: Die Installer sind unsigniert, SmartScreen warnt beim ersten Start ("Weitere Informationen → Trotzdem ausführen") |

Wenn später ein Code-Signatur-Zertifikat hinzukommt: Es wird in `bundle.windows` (`certificateThumbprint` bzw. `signCommand`) eingetragen, das Zertifikat als Secret gespeichert. Die Update-Signatur bleibt davon unberührt.

## 4. Ein Release erstellen

```powershell
.\scripts\set-version.ps1 0.2.1
```
Setzt die Version in `tauri.conf.json`, `app/package.json` und `Cargo.toml`. Danach optional einen Abschnitt `## v0.2.1` in `CHANGELOG.md` schreiben; er wird zu den Release Notes. Ohne diesen Abschnitt werden die Commit-Titel seit dem letzten Tag verwendet.

```powershell
git commit -am "Release v0.2.1"
```
```powershell
git tag v0.2.1
```
```powershell
git push --follow-tags
```

Der Workflow `Release` läuft automatisch und bricht ab, wenn:
- der Tag nicht zur Version passt,
- die Signatur-Secrets fehlen,
- ein Test oder die Typprüfung fehlschlägt.

Bis dahin bleibt das Release ein Entwurf, den die App nicht sieht. So wird nie ein ungetesteter Build verteilt.

macOS läuft getrennt, weil GitHub oft lange keinen freien Mac-Rechner hat. Bis die Mac-Pakete ergänzt sind, meldet die App auf dem Mac, dass es für ihr System noch kein Paket gibt. Bricht der Mac-Teil ab, reicht es, die fehlgeschlagenen Jobs neu zu starten.

**Dauer:** Tests und Build laufen gleichzeitig und nutzen die Caches, die `ci.yml` beim letzten Push auf `main` gespeichert hat. GitHub erlaubt einem Tag nur den Zugriff auf Caches von `main`, nicht auf die eines anderen Tags. Es reicht, dass `main` irgendwann vorher einmal durch CI gelaufen ist; geänderte Abhängigkeiten werden nachkompiliert. Ohne jeden Cache wird alles neu gebaut (≈ 15 min).

Ein vorhandener Tag lässt sich unter Actions → Release → "Run workflow" erneut bauen.

## 5. Fehlerbehebung

| Meldung in der App | Ursache |
|---|---|
| Keine Verbindung zum Update-Server | offline, Proxy/Firewall, GitHub nicht erreichbar |
| Noch keine Version mit Update-Daten veröffentlicht | es gibt noch kein reguläres Release mit `latest.json` (Pre-Releases zählen nicht) |
| Signatur ungültig | Paket beschädigt oder mit anderem Schlüssel signiert; nichts wurde installiert |
| Kein Paket für dieses System | `latest.json` enthält keinen Eintrag `windows-x86_64` bzw. `darwin-x86_64` / `darwin-aarch64` |
| Es laufen noch Aufgaben | Import/Build abwarten |
| Dieser Build hat keine Update-Quelle | lokal gebaut, nicht über den Release-Workflow |

Protokoll: `%APPDATA%\StarClothingManager\logs\app.log` (Einträge `update check`, `update downloaded and verified`).

## 6. Testprotokoll

| Datum | Test | Ergebnis |
|---|---|---|
| 09.12.2026 | Unit-Tests (Repo-Slug, Zeitformat, Einstellungen inkl. defekter Datei) | bestanden |
| 09.12.2026 | Lokal: Testversion 0.1.0 findet beim Start Version 0.1.1 auf einem lokalen Server, zeigt Release Notes | bestanden |
| 09.12.2026 | Lokal: manipuliertes Paket (1 Byte verändert, Originalsignatur) | abgelehnt mit "Signatur ungültig" (Log: `update download rejected code="signature"`), 0.1.0 blieb installiert – bestanden |
| 09.12.2026 | Lokal: "Erneut versuchen" nach Ablehnung | sucht neu, findet das gültige Paket – bestanden |
| 09.12.2026 | Lokal: Installation 0.1.0 → 0.1.1 (signiert mit dem echten Release-Schlüssel), passiver Installer | heruntergeladen, Signatur geprüft, installiert, App automatisch neu gestartet; danach "Du bist auf dem neuesten Stand, Version 0.1.1"; Dateiversion und Uninstall-Eintrag 0.1.1 – bestanden |
| 09.12.2026 | Lokal: Datenerhalt | `settings.json` und `recent-projects.json` vor/nach Update und nach Deinstallation byte-identisch (SHA-256) – bestanden |
| – | GitHub: Update zwischen zwei veröffentlichten Releases | **noch nicht durchgeführt** |

Testaufbau lokal: Testbuilds mit `productName` "STAR Update Test" und eigener `identifier` (die echte Installation blieb unberührt), Update-Quelle `STAR_UPDATE_ENDPOINT=http://127.0.0.1:47950/latest.json` mit `dangerousInsecureTransportProtocol` nur in diesen Testbuilds. Offizielle Builds erlauben ausschließlich HTTPS.

Hinweis: Der Installer beendet beim Update alle laufenden Prozesse namens `star-clothing-app.exe`, auch Entwicklungs-Builds (`npx tauri dev`). Für Endnutzer ist das gewollt (die App muss geschlossen sein); beim Entwickeln vor einem Update-Test die Dev-App schließen.

## Versionswahl ab RC2

In den Einstellungen Versionen laden und die gewünschte stabile Version oder einen Release Candidate wählen. Der Katalog berücksichtigt bis zu 100 GitHub-Releases mit Windows-Installer, Signatur und latest.json. Der Download wird vor dem Speichern oder Installieren mit dem integrierten Update-Schlüssel geprüft. Die Wahl des RC-Kanals schaltet automatische Installation aus. Vor einem Downgrade eine Projektkopie und den aktuellen Installer aufbewahren. Alte Versionen verfügen teilweise über keine Versionswahl. Die Signatur betrifft das Tauri-Update. Für separat veröffentlichte Werkzeuge die Prüfsummen vergleichen.
