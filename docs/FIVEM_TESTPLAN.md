# FiveM-Prüfplan für v0.3.0-rc.1

Status offen. Für alle Schritte Kopien und einen separaten Testserver verwenden.

1. Unveränderten Stand laden. Collection, Geschlecht, Slot, lokalen Drawable-Index und Variante für Schuhe und Kette mit demselben Index festhalten. Vergleichsbilder erstellen und Dateihashes sichern.
2. Beide Teile im Outfit Studio auswählen, Varianten getrennt wechseln, speichern und nach erneutem Import öffnen. Zuordnungen mit dem Ausgangszustand vergleichen.
3. Nur eine Schuhvariante bearbeiten. Vor dem Speichern die Bildvorschau prüfen. Nach dem Speichern Hashes vergleichen. Die Kette und weitere Varianten müssen unverändert sein.
4. Bearbeitete Kopie in FiveM laden. Alle Kombinationen der beiden Slots im Stand und in Bewegung kontrollieren. Auf fehlende Materialien und vertauschte Texturen achten.
5. Mit jeweils frischer Kopie für Auto-Fix, Variantenwechsel, Merge und Synchronisierung wiederholen. Die geplanten Änderungen, YMT-Referenzen und Collection-IDs mit dem Ergebnis vergleichen. Bei Abweichung Test abbrechen, Protokoll und betroffene Dateien sichern.
6. Sicherung zurückspielen und Dateihashes sowie Darstellung erneut prüfen. Server-Build, Client-Build und Testergebnis dokumentieren.

## Kurztest „In FiveM testen“

1. `fivem/star_inspector` in die Resources des Testservers kopieren, `ensure star_inspector` und das zu testende Pack starten. Dem Testkonto `command.starinspect` erlauben.
2. In STAR unter Integrationen → FiveM Inspector die lokale Sitzung starten und den kopierten Befehl in die Serverkonsole einfügen.
3. Als passender Freemode-Charakter verbinden. In STAR ein Teil wählen, „In FiveM testen“ klicken und im Spiel `/starinspect apply` eingeben.
4. Erwartet: Status `ok` im Inspector und sichtbar richtiges Modell mit richtiger Textur. Zweite Variante wiederholen.

Automatisiert geprüft (23.12.2026): `app/tests/game-test.mjs` in der Desktop-App. Dazu ein lokaler Durchlauf App → echter FXServer → App mit **simuliertem** Spieler. Ein echter Client war nicht beteiligt.

## Bereits lokal geprüft

Mit dem Core aus Tag v0.2.9 wurde ein Wegwerfprojekt mit sechs kopierten Dateien, Anzeigenamen, deutscher Sprache und dunklem Design angelegt. Der RC1-Debug-Build hat das Projekt mit derselben ID und den gespeicherten Werten geöffnet. Nach dem Speichern von Outfit und Favorit und erneutem Öffnen waren die alten und neuen Daten vorhanden. Der signierte Installer und die Darstellung im Spiel wurden damit nicht getestet.
