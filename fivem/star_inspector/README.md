# STAR Inspector

Experimentelle Resource für einen privaten lokalen Testserver. Keine Freigabe für öffentliche Server. Im Spiel noch nicht abgenommen.

1. Ordner star_inspector in die Test-Resources legen. FXServer und STAR müssen für diese Variante auf demselben Rechner laufen. Der Desktop lauscht bei aktivierter Sitzung nur auf Loopback.
2. Unter Integrationen in STAR eine lokale Sitzung starten. In der Serverkonsole `set star_inspector_token <Sitzungstoken>` eingeben. Den Wert weder replizieren noch in eine gemeinsame Konfigurationsdatei eintragen.
3. Nur dem Testkonto das ACE-Recht `command.starinspect` erteilen. Resource mit `ensure star_inspector` starten. Für Fotos ist screenshot-basic optional.
4. Eine Einzelprüfung über STAR oder über preview_fivem mit bestätigtem apply_plan vorbereiten. Innerhalb von 90 Sekunden im Spiel mit `/starinspect inspect`, `/starinspect check` oder `/starinspect apply` abrufen. Eine separate Zustimmung zum Foto erfolgt über den Zusatz photo. Das Ergebnis in STAR oder mit get_fivem_result lesen.
5. Die Prüfung betrifft den eigenen Ped. Bei einer Abweichung nach dem Anwenden versucht der Client die ursprünglichen Werte wiederherzustellen. Vorherigen Zustand dokumentieren und das Ergebnis im Spiel prüfen. Sitzung danach in STAR schließen und Resource stoppen.

Das Plugin ist unabhängig vom Safe-Sync-Agenten. Es prüft keine FXServer-Downloads und aktiviert keine Clothing-Updates.

